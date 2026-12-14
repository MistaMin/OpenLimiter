//! In-place radix-2 complex FFT. Tables are built in `new` (allocates); `forward` and `inverse`
//! never allocate. The forward transform is unscaled, the inverse is scaled by 1/N, as in the
//! FFT the original used.
//!
//! Speed without changing a bit: every butterfly is the same IEEE-754 single-precision
//! arithmetic as the plain loop (`b * w` as two products and one subtraction or addition, then
//! `a + t` and `a - t`; no fused multiply-add, no reordering), in the same stage order. What
//! changed is around it: the twiddles of each stage are stored contiguously (the same values as
//! `twiddle[k * n / len]`, and for the inverse the same values with the imaginary part negated),
//! the bit reversal is a list of swaps, forward and inverse are separate loops, and on aarch64
//! four butterflies of one stage run side by side in NEON lanes. The inverse's 1/N scaling is
//! done in the last stage's store (the same two roundings: the sum, then the product).

use crate::cx::C32;

pub struct Fft {
    n: usize,
    /// Twiddles per stage, stage of half-length `h` at offset `h - 1`: `w[k] = e^{-2 pi i k / 2h}`.
    forward: Vec<C32>,
    /// The same with the imaginary parts negated (the NEON inverse).
    #[cfg_attr(not(target_arch = "aarch64"), allow(dead_code))]
    inverse: Vec<C32>,
    /// log2 of the size.
    order: u32,
    /// Bit-reversal permutation as swaps `(i, j)`, `i < j`, below `TILE_ORDER * 2`.
    swaps: Vec<(u32, u32)>,
}

/// Rows of the bit-reversal tiles: 16 values (128 bytes, a cache line or two).
const TILE_ORDER: u32 = 4;
const TILE: usize = 1 << TILE_ORDER;

impl Fft {
    /// `order` is log2 of the size.
    pub fn new(order: u32) -> Self {
        let n = 1usize << order;
        let mut twiddle = Vec::with_capacity(n / 2);
        for k in 0..n / 2 {
            let a = -2.0 * std::f64::consts::PI * k as f64 / n as f64;
            twiddle.push(C32::new(a.cos() as f32, a.sin() as f32));
        }
        let mut forward = Vec::with_capacity(n.saturating_sub(1));
        let mut inverse = Vec::with_capacity(n.saturating_sub(1));
        let mut len = 2;
        while len <= n {
            let step = n / len;
            for k in 0..len / 2 {
                let w = twiddle[k * step];
                forward.push(w);
                inverse.push(C32::new(w.re, -w.im));
            }
            len <<= 1;
        }
        let mut swaps = Vec::new();
        for i in 0..n {
            let mut x = i;
            let mut y = 0;
            for _ in 0..order {
                y = (y << 1) | (x & 1);
                x >>= 1;
            }
            if y > i && order < 2 * TILE_ORDER {
                swaps.push((i as u32, y as u32));
            }
        }
        Fft { n, forward, inverse, order, swaps }
    }

    pub fn size(&self) -> usize {
        self.n
    }

    /// `buf[p] = old buf[reverse(p)]`, as the swaps of the plain loop leave it.
    ///
    /// From 256 points up the index is split into `a | b | c` (4, order - 8 and 4 bits);
    /// reversed it is `rev(c) | rev(b) | rev(a)`, so the 256 values with middle bits `b` and
    /// those with `rev(b)` trade places among themselves. Each such pair of tiles is read row by
    /// row (16 neighbours) and written row by row, instead of one random swap per value.
    fn permute(&self, buf: &mut [C32]) {
        if self.order < 2 * TILE_ORDER {
            for &(i, j) in &self.swaps {
                buf.swap(i as usize, j as usize);
            }
            return;
        }
        let mid_bits = self.order - 2 * TILE_ORDER;
        let row = 1usize << (self.order - TILE_ORDER);
        let rev4 = |x: usize| (x as u32).reverse_bits() as usize >> (32 - TILE_ORDER);
        let mut ta = [[C32::ZERO; TILE]; TILE];
        let mut tb = [[C32::ZERO; TILE]; TILE];
        for b in 0..1usize << mid_bits {
            let b2 = if mid_bits == 0 { 0 } else { (b as u32).reverse_bits() as usize >> (32 - mid_bits) };
            if b2 < b {
                continue;
            }
            for (a, r) in ta.iter_mut().enumerate() {
                let o = a * row + b * TILE;
                r.copy_from_slice(&buf[o..o + TILE]);
            }
            if b2 != b {
                for (a, r) in tb.iter_mut().enumerate() {
                    let o = a * row + b2 * TILE;
                    r.copy_from_slice(&buf[o..o + TILE]);
                }
            }
            let other = if b2 != b { &tb } else { &ta };
            for a in 0..TILE {
                let o = a * row + b * TILE;
                let ra = rev4(a);
                for (c, v) in buf[o..o + TILE].iter_mut().enumerate() {
                    *v = other[rev4(c)][ra];
                }
            }
            if b2 != b {
                for a in 0..TILE {
                    let o = a * row + b2 * TILE;
                    let ra = rev4(a);
                    for (c, v) in buf[o..o + TILE].iter_mut().enumerate() {
                        *v = ta[rev4(c)][ra];
                    }
                }
            }
        }
    }

    pub fn forward(&self, buf: &mut [C32]) {
        let n = self.n;
        if buf.len() < n {
            return;
        }
        let buf = &mut buf[..n];
        self.permute(buf);
        Self::stages(buf, &self.forward, 1);
    }

    /// The stages of half-length `from`, `2 * from`, ... on a bit-reversed `buf` (forward).
    fn stages(buf: &mut [C32], table: &[C32], from: usize) {
        #[cfg(target_arch = "aarch64")]
        if buf.len() >= 8 {
            // SAFETY: `buf` holds a power of two (>= 8) values and each stage table `h` values
            // (see `new`).
            unsafe { neon::run::<false>(buf, table, from, None) };
            return;
        }
        portable::passes(buf, table, false, from);
    }

    /// `forward` of `x` followed by +0.0 up to the transform size (`x.len() <= size()`),
    /// written to `buf`, with the same bits. After bit reversal each run of `n / 2^c` slots
    /// (`2^c >= x.len()`) holds one input and then zeros; the first stages only spread that
    /// value over its run (`v + w * 0` and `v - w * 0` are `v` when neither part of `v` is zero
    /// or NaN), so they are skipped for such runs and done as before for the others.
    pub fn forward_padded(&self, x: &[C32], buf: &mut [C32]) {
        let n = self.n;
        if buf.len() < n {
            return;
        }
        let buf = &mut buf[..n];
        let len = x.len().min(n);
        let c = len.next_power_of_two().trailing_zeros();
        let run = n >> c;
        if run < 8 {
            buf[..len].copy_from_slice(&x[..len]);
            buf[len..].fill(C32::ZERO);
            self.forward(buf);
            return;
        }
        for (j, block) in buf.chunks_exact_mut(run).enumerate() {
            let i = if c == 0 { 0 } else { j.reverse_bits() >> (usize::BITS - c) };
            let v = if i < len { x[i] } else { C32::ZERO };
            let spreads = v.re != 0.0 && v.im != 0.0 && !v.re.is_nan() && !v.im.is_nan();
            if spreads || i >= len {
                block.fill(v);
            } else {
                block.fill(C32::ZERO);
                block[0] = v;
                Self::stages(block, &self.forward, 1);
            }
        }
        Self::stages(buf, &self.forward, run);
    }

    pub fn inverse(&self, buf: &mut [C32]) {
        let n = self.n;
        if buf.len() < n {
            return;
        }
        let buf = &mut buf[..n];
        self.permute(buf);
        let s = 1.0 / n as f32;
        #[cfg(target_arch = "aarch64")]
        if n >= 8 {
            // SAFETY: as in `stages`.
            unsafe { neon::run::<true>(buf, &self.inverse, 1, Some(s)) };
            return;
        }
        portable::passes(buf, &self.forward, true, 1);
        for v in buf.iter_mut() {
            *v = v.scale(s);
        }
    }
}

mod portable {
    use crate::cx::C32;

    /// The stages from half-length `from` on, in order, one butterfly at a time, written as the original
    /// loop (twiddle read from the forward table, conjugated in place for the inverse), so that
    /// a compiler folds it the same way: on x86-64 that decides the sign of a NaN made by an
    /// overflow.
    pub(super) fn passes(buf: &mut [C32], table: &[C32], inverse: bool, from: usize) {
        let n = buf.len();
        let mut len = 2 * from;
        while len <= n {
            let half = len / 2;
            let tw = &table[half - 1..len - 1];
            let mut start = 0;
            while start < n {
                let (lo, hi) = buf[start..start + len].split_at_mut(half);
                for k in 0..half {
                    let mut w = tw[k];
                    if inverse {
                        w.im = -w.im;
                    }
                    let a = lo[k];
                    let b = hi[k].mul(w);
                    lo[k] = a.add(b);
                    hi[k] = a.sub(b);
                }
                start += len;
            }
            len <<= 1;
        }
    }
}

#[cfg(target_arch = "aarch64")]
mod neon {
    use crate::cx::C32;
    use core::arch::aarch64::*;

    /// `a + b` per lane with `a` as the first operand of the machine add, whatever the compiler
    /// would prefer: where both are NaN the result is `a`'s NaN (quieted), except where `b`'s
    /// is signalling and `a`'s quiet: then `b`'s (quieted), as the reference's `fadd` does too.
    /// Equal to `vaddq_f32(a, b)` in every other bit.
    #[inline(always)]
    unsafe fn add_first(a: float32x4_t, b: float32x4_t) -> float32x4_t {
        let r: float32x4_t;
        // SAFETY: one vector add on registers; no memory, stack or flags touched.
        unsafe { core::arch::asm!("fadd {r:v}.4s, {a:v}.4s, {b:v}.4s", r = lateout(vreg) r, a = in(vreg) a, b = in(vreg) b, options(pure, nomem, nostack, preserves_flags)) };
        r
    }

    /// `b * w` as `C32::mul` computes it: re = br*wr - bi*wi, im = br*wi + bi*wr. Where two NaNs
    /// meet, the one the reference build's scalar loop kept: in the forward transform the
    /// source order; in the inverse (`w` the conjugated twiddle) its compiler had folded the
    /// conjugation into im = bi*wr - br*(-wi), so `bi`'s NaN wins there (an unoptimised build
    /// kept the source order).
    #[inline(always)]
    unsafe fn cmul<const INV: bool>(br: float32x4_t, bi: float32x4_t, wr: float32x4_t, wi: float32x4_t) -> (float32x4_t, float32x4_t) {
        let im = if INV && cfg!(not(debug_assertions)) { add_first(vmulq_f32(bi, wr), vmulq_f32(br, wi)) } else { add_first(vmulq_f32(br, wi), vmulq_f32(bi, wr)) };
        (vsubq_f32(vmulq_f32(br, wr), vmulq_f32(bi, wi)), im)
    }

    /// One butterfly lane-wise: returns (a + b*w, a - b*w).
    #[inline(always)]
    unsafe fn bfly<const INV: bool>(ar: float32x4_t, ai: float32x4_t, br: float32x4_t, bi: float32x4_t, wr: float32x4_t, wi: float32x4_t) -> [float32x4_t; 4] {
        let (tr, ti) = cmul::<INV>(br, bi, wr, wi);
        [add_first(ar, tr), add_first(ai, ti), vsubq_f32(ar, tr), vsubq_f32(ai, ti)]
    }

    #[inline(always)]
    unsafe fn zip64_lo(a: float32x4_t, b: float32x4_t) -> float32x4_t {
        vreinterpretq_f32_f64(vzip1q_f64(vreinterpretq_f64_f32(a), vreinterpretq_f64_f32(b)))
    }

    #[inline(always)]
    unsafe fn zip64_hi(a: float32x4_t, b: float32x4_t) -> float32x4_t {
        vreinterpretq_f32_f64(vzip2q_f64(vreinterpretq_f64_f32(a), vreinterpretq_f64_f32(b)))
    }

    #[inline(always)]
    unsafe fn scaled(v: [float32x4_t; 4], s: Option<float32x4_t>) -> [float32x4_t; 4] {
        match s {
            Some(s) => [vmulq_f32(v[0], s), vmulq_f32(v[1], s), vmulq_f32(v[2], s), vmulq_f32(v[3], s)],
            None => v,
        }
    }

    /// Stages run block by block below this half-length (a block of `BLOCK` values and the
    /// twiddles of its stages stay in the first-level cache), then over the whole buffer.
    const BLOCK: usize = 8192;

    /// The stages of half-length `from`, `2 * from`, ... `n / 2` on `buf` (`n = buf.len()`), in
    /// order per butterfly. `scale` (the inverse's 1/N) is applied as the last stage stores.
    /// Needs `n >= 8`, a power of two, `from` a power of two (1 or >= 8), and
    /// `table.len() >= n - 1`.
    pub(super) unsafe fn run<const INV: bool>(buf: &mut [C32], table: &[C32], from: usize, scale: Option<f32>) {
        let n = buf.len();
        debug_assert!(n >= 8 && n.is_power_of_two() && table.len() >= n - 1);
        debug_assert!(from == 1 || (from >= 8 && from.is_power_of_two()));
        let p = buf.as_mut_ptr() as *mut f32;
        let s = scale.map(|s| vdupq_n_f32(s));
        if n > BLOCK && from < BLOCK {
            // Every butterfly below half-length BLOCK stays inside its block of BLOCK values.
            let mut b = 0;
            while b < n {
                let q = p.add(2 * b);
                if from == 1 {
                    first3::<INV>(q, BLOCK, table, None);
                }
                stages::<INV>(q, BLOCK, table, from.max(8), None);
                b += BLOCK;
            }
            stages::<INV>(p, n, table, BLOCK, s);
            return;
        }
        if from == 1 {
            first3::<INV>(p, n, table, if n == 8 { s } else { None });
        }
        stages::<INV>(p, n, table, from.max(8), s);
    }

    /// Stages of half-length 1, 2 and 4 on each group of eight of `p[..n]`, in registers.
    unsafe fn first3<const INV: bool>(p: *mut f32, n: usize, table: &[C32], s8: Option<float32x4_t>) {
        let tw = table.as_ptr() as *const f32;
        let w1r = vdupq_n_f32(table[0].re);
        let w1i = vdupq_n_f32(table[0].im);
        let w2r_arr = [table[1].re, table[2].re, table[1].re, table[2].re];
        let w2i_arr = [table[1].im, table[2].im, table[1].im, table[2].im];
        let (w2r, w2i) = (vld1q_f32(w2r_arr.as_ptr()), vld1q_f32(w2i_arr.as_ptr()));
        let w4 = vld2q_f32(tw.add(2 * 3));
        let mut i = 0;
        while i < n {
            let q = p.add(2 * i);
            let x = vld2q_f32(q); // c0..c3
            let y = vld2q_f32(q.add(8)); // c4..c7
            // Half 1: pairs (c0 c1) (c2 c3) (c4 c5) (c6 c7).
            let o = bfly::<INV>(vuzp1q_f32(x.0, y.0), vuzp1q_f32(x.1, y.1), vuzp2q_f32(x.0, y.0), vuzp2q_f32(x.1, y.1), w1r, w1i);
            // o: a' = [c0 c2 c4 c6], b' = [c1 c3 c5 c7]. Half 2: (c0 c2) (c1 c3) (c4 c6) (c5 c7).
            let o = bfly::<INV>(vtrn1q_f32(o[0], o[2]), vtrn1q_f32(o[1], o[3]), vtrn2q_f32(o[0], o[2]), vtrn2q_f32(o[1], o[3]), w2r, w2i);
            // o: a'' = [c0 c1 c4 c5], b'' = [c2 c3 c6 c7]. Half 4: (c0 c4) (c1 c5) (c2 c6) (c3 c7).
            let o = bfly::<INV>(zip64_lo(o[0], o[2]), zip64_lo(o[1], o[3]), zip64_hi(o[0], o[2]), zip64_hi(o[1], o[3]), w4.0, w4.1);
            let o = scaled(o, s8);
            vst2q_f32(q, float32x4x2_t(o[0], o[1]));
            vst2q_f32(q.add(8), float32x4x2_t(o[2], o[3]));
            i += 8;
        }
    }

    /// Stages of half-length `half` (>= 8), `2 * half`, ... `n / 2` on `p[..n]`, two at a time
    /// (half h then 2h on blocks of 4h), four butterflies a lane; `s` scales the last stage.
    unsafe fn stages<const INV: bool>(p: *mut f32, n: usize, table: &[C32], mut half: usize, s: Option<float32x4_t>) {
        let tw = table.as_ptr() as *const f32;
        while half < n {
            if 4 * half > n {
                // One stage left: the last one.
                let t1 = tw.add(2 * (half - 1));
                let mut k = 0;
                while k < half {
                    let pa = p.add(2 * k);
                    let pb = p.add(2 * (k + half));
                    let a = vld2q_f32(pa);
                    let b = vld2q_f32(pb);
                    let w = vld2q_f32(t1.add(2 * k));
                    let o = scaled(bfly::<INV>(a.0, a.1, b.0, b.1, w.0, w.1), s);
                    vst2q_f32(pa, float32x4x2_t(o[0], o[1]));
                    vst2q_f32(pb, float32x4x2_t(o[2], o[3]));
                    k += 4;
                }
                break;
            }
            let last = 4 * half == n;
            let sl = if last { s } else { None };
            let t1 = tw.add(2 * (half - 1));
            let t2 = tw.add(2 * (2 * half - 1));
            let mut start = 0;
            while start < n {
                let mut k = 0;
                while k < half {
                    let pa = p.add(2 * (start + k));
                    let pb = pa.add(2 * half);
                    let pc = pb.add(2 * half);
                    let pd = pc.add(2 * half);
                    let a = vld2q_f32(pa);
                    let b = vld2q_f32(pb);
                    let c = vld2q_f32(pc);
                    let d = vld2q_f32(pd);
                    let w1 = vld2q_f32(t1.add(2 * k));
                    let ab = bfly::<INV>(a.0, a.1, b.0, b.1, w1.0, w1.1);
                    let cd = bfly::<INV>(c.0, c.1, d.0, d.1, w1.0, w1.1);
                    let wa = vld2q_f32(t2.add(2 * k));
                    let wb = vld2q_f32(t2.add(2 * (k + half)));
                    let ac = scaled(bfly::<INV>(ab[0], ab[1], cd[0], cd[1], wa.0, wa.1), sl);
                    let bd = scaled(bfly::<INV>(ab[2], ab[3], cd[2], cd[3], wb.0, wb.1), sl);
                    vst2q_f32(pa, float32x4x2_t(ac[0], ac[1]));
                    vst2q_f32(pc, float32x4x2_t(ac[2], ac[3]));
                    vst2q_f32(pb, float32x4x2_t(bd[0], bd[1]));
                    vst2q_f32(pd, float32x4x2_t(bd[2], bd[3]));
                    k += 4;
                }
                start += 4 * half;
            }
            half <<= 2;
        }
    }
}
