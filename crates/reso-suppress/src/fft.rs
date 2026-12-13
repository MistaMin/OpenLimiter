//! `eq_core::fft::Fft`, the in-place radix-2 complex FFT of the suppressor's frames, with the
//! same butterflies in the same order of operations: the same bits out for the same bits in. What
//! changes is the layout: the transform gathers its input in bit-reversed order into separate
//! real and imaginary rows (the values eq-core's swaps leave in place), runs each stage over them
//! with its twiddles in a row of their own, in the order it uses them (the inverse's conjugated
//! once in `new`), and writes the result back. Plain slices the compiler puts in vector lanes;
//! every multiply and add of a butterfly stays a separate rounding (Rust never fuses them).
#![forbid(unsafe_code)]

use eq_core::cx::C32;

pub struct Fft {
    n: usize,
    rev: Vec<u32>,
    /// Per stage of length `len`, its `len / 2` twiddles from offset `len / 2 - 1`: real parts,
    /// imaginary parts forward, imaginary parts inverse.
    wr: Vec<f32>,
    wi: Vec<f32>,
    wi_inv: Vec<f32>,
    /// The rows a transform works in.
    re: Vec<f32>,
    im: Vec<f32>,
    /// eq-core's transform and its buffer, for frames `fits` refuses.
    #[cfg(not(target_arch = "aarch64"))]
    whole: eq_core::fft::Fft,
    #[cfg(not(target_arch = "aarch64"))]
    buf: Vec<C32>,
}

/// On aarch64 the rows give the reference's bits for every input (NaN included). Elsewhere they
/// give them for numbers only: an infinity or NaN inside a transform comes out with other NaN
/// bits. A frame whose values are all at most `SAFE` in magnitude makes neither: each stage at
/// most doubles the largest magnitude (`|a ± w·b| <= |a| + |b|`, `|w| <= 1`), so 2^17 points of
/// 1.42e30 (two parts at 1e30) stay below 2e35, far under `f32::MAX`, and no infinity, so no NaN, can arise.
/// Any other frame (huge, infinite or NaN) runs through eq-core's FFT, which is the reference.
#[cfg(not(target_arch = "aarch64"))]
const SAFE: f32 = 1.0e30;

#[cfg(not(target_arch = "aarch64"))]
fn fits(x: &[f32]) -> bool {
    x.iter().fold(true, |a, v| a & (v.abs() <= SAFE))
}

impl Fft {
    /// `order` is log2 of the size. Allocates.
    pub fn new(order: u32) -> Self {
        let n = 1usize << order;
        // eq-core's table, value for value.
        let twiddle: Vec<C32> = (0..n / 2)
            .map(|k| {
                let a = -2.0 * std::f64::consts::PI * k as f64 / n as f64;
                C32::new(a.cos() as f32, a.sin() as f32)
            })
            .collect();
        let rev = (0..n)
            .map(|i| {
                let (mut x, mut y) = (i, 0u32);
                for _ in 0..order {
                    y = (y << 1) | (x & 1) as u32;
                    x >>= 1;
                }
                y
            })
            .collect();
        let (mut wr, mut wi, mut wi_inv) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
        let mut len = 2;
        while len <= n {
            let step = n / len;
            for k in 0..len / 2 {
                let w = twiddle[k * step];
                wr.push(w.re);
                wi.push(w.im);
                wi_inv.push(-w.im);
            }
            len <<= 1;
        }
        Fft {
            n,
            rev,
            wr,
            wi,
            wi_inv,
            re: vec![0.0; n],
            im: vec![0.0; n],
            #[cfg(not(target_arch = "aarch64"))]
            whole: eq_core::fft::Fft::new(order),
            #[cfg(not(target_arch = "aarch64"))]
            buf: vec![C32::ZERO; n],
        }
    }

    /// Unscaled. The engine gathers its frames itself (`rev`, `forward_rows`); this is the
    /// reference the tests compare with.
    #[cfg(test)]
    pub fn forward(&mut self, buf: &mut [C32]) {
        self.run(buf, false);
    }

    /// Scaled by 1/N. The engine uses `inverse_real`; this is the reference the tests compare with.
    #[cfg(test)]
    pub fn inverse(&mut self, buf: &mut [C32]) {
        self.run(buf, true);
    }

    #[cfg(test)]
    fn run(&mut self, buf: &mut [C32], inverse: bool) {
        let n = self.n;
        if buf.len() < n {
            return;
        }
        let buf = &mut buf[..n];
        let (re, im) = (&mut self.re[..n], &mut self.im[..n]);
        // eq-core swaps `i` and `rev[i]`: slot `i` then holds what was at `rev[i]`.
        for ((r, i), &from) in re.iter_mut().zip(im.iter_mut()).zip(&self.rev) {
            let v = buf[from as usize];
            (*r, *i) = (v.re, v.im);
        }
        stages(re, im, &self.wr, if inverse { &self.wi_inv } else { &self.wi });
        if inverse {
            let s = 1.0 / n as f32;
            for ((v, &r), &i) in buf.iter_mut().zip(re.iter()).zip(im.iter()) {
                *v = C32 { re: r * s, im: i * s };
            }
        } else {
            for ((v, &r), &i) in buf.iter_mut().zip(re.iter()).zip(im.iter()) {
                *v = C32 { re: r, im: i };
            }
        }
    }

    /// Slot `i` of the rows `forward_rows` takes holds input sample `rev()[i]`.
    pub fn rev(&self) -> &[u32] {
        &self.rev
    }

    /// `forward` of rows `n` long already in bit-reversed order (slot `i` holding sample
    /// `rev()[i]`), in place: the same bits as `forward` of the samples in their own order.
    pub fn forward_rows(&mut self, re: &mut [f32], im: &mut [f32]) {
        let n = self.n;
        if re.len() < n || im.len() < n {
            return;
        }
        #[cfg(not(target_arch = "aarch64"))]
        if !(fits(&re[..n]) && fits(&im[..n])) {
            let buf = &mut self.buf[..n];
            for ((&r, &i), &from) in re.iter().zip(im.iter()).zip(&self.rev) {
                buf[from as usize] = C32::new(r, i);
            }
            self.whole.forward(buf);
            for ((r, i), v) in re[..n].iter_mut().zip(im[..n].iter_mut()).zip(buf.iter()) {
                (*r, *i) = (v.re, v.im);
            }
            return;
        }
        stages(&mut re[..n], &mut im[..n], &self.wr, &self.wi);
    }

    /// `inverse` of a real signal's spectrum given as bins `0..=n / 2` in two rows, the bins above
    /// being their mirror image (`conj`), keeping the real parts only: there the same bits as
    /// `inverse` of the whole spectrum.
    pub fn inverse_real(&mut self, in_re: &[f32], in_im: &[f32], out: &mut [f32]) {
        let n = self.n;
        let h = n / 2;
        if in_re.len() <= h || in_im.len() <= h || out.len() < n {
            return;
        }
        let (in_re, in_im) = (&in_re[..=h], &in_im[..=h]);
        #[cfg(not(target_arch = "aarch64"))]
        if !(fits(in_re) && fits(in_im)) {
            let buf = &mut self.buf[..n];
            for (b, (&r, &i)) in buf.iter_mut().zip(in_re.iter().zip(in_im)) {
                *b = C32::new(r, i);
            }
            for i in 1..h {
                buf[n - i] = buf[i].conj();
            }
            self.whole.inverse(buf);
            for (v, b) in out[..n].iter_mut().zip(buf.iter()) {
                *v = b.re;
            }
            return;
        }
        let (re, im) = (&mut self.re[..n], &mut self.im[..n]);
        for ((r, i), &from) in re.iter_mut().zip(im.iter_mut()).zip(&self.rev) {
            // Bin `from`, or above the middle the mirror image of bin `n - from` (`conj`: the
            // imaginary part's sign flipped), without a branch.
            let from = from as usize;
            let j = from.min(n - from);
            let flip = u32::from(from > h) << 31;
            (*r, *i) = (in_re[j], f32::from_bits(in_im[j].to_bits() ^ flip));
        }
        stages(re, im, &self.wr, &self.wi_inv);
        let s = 1.0 / n as f32;
        for (v, &r) in out[..n].iter_mut().zip(re.iter()) {
            *v = r * s;
        }
    }
}

/// Every stage over the rows, in eq-core's order.
fn stages(re: &mut [f32], im: &mut [f32], wr_all: &[f32], wi_all: &[f32]) {
    let n = re.len();
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        let (wr, wi) = (&wr_all[half - 1..len - 1], &wi_all[half - 1..len - 1]);
        match half {
            1 => stage::<1>(re, im, wr, wi),
            2 => stage::<2>(re, im, wr, wi),
            4 => stage::<4>(re, im, wr, wi),
            _ => {
                for (gr, gi) in re.chunks_exact_mut(len).zip(im.chunks_exact_mut(len)) {
                    let (ar, br) = gr.split_at_mut(half);
                    let (ai, bi) = gi.split_at_mut(half);
                    group(ar, ai, br, bi, wr, wi);
                }
            }
        }
        len <<= 1;
    }
}

/// `b.mul(w)`, then `a.add(b)` and `a.sub(b)`, as eq-core writes them.
#[inline(always)]
fn butterfly(ar: &mut f32, ai: &mut f32, br: &mut f32, bi: &mut f32, wr: f32, wi: f32) {
    let tr = *br * wr - *bi * wi;
    let ti = *br * wi + *bi * wr;
    let (xr, xi) = (*ar, *ai);
    *ar = xr + tr;
    *ai = xi + ti;
    *br = xr - tr;
    *bi = xi - ti;
}

/// One group of a stage: its own slices, which the compiler knows do not overlap.
fn group(ar: &mut [f32], ai: &mut [f32], br: &mut [f32], bi: &mut [f32], wr: &[f32], wi: &[f32]) {
    let h = ar.len();
    let (ai, br, bi, wr, wi) = (&mut ai[..h], &mut br[..h], &mut bi[..h], &wr[..h], &wi[..h]);
    for k in 0..h {
        butterfly(&mut ar[k], &mut ai[k], &mut br[k], &mut bi[k], wr[k], wi[k]);
    }
}

/// A stage of groups `2 * H` long, `H` a constant: the groups side by side in lanes.
// `as_chunks_mut` would need `2 * H` as a constant expression, which stable Rust has not.
#[allow(clippy::chunks_exact_to_as_chunks)]
#[inline(always)]
fn stage<const H: usize>(re: &mut [f32], im: &mut [f32], wr: &[f32], wi: &[f32]) {
    let (Ok(wr), Ok(wi)) = (<&[f32; H]>::try_from(wr), <&[f32; H]>::try_from(wi)) else { return };
    for (gr, gi) in re.chunks_exact_mut(2 * H).zip(im.chunks_exact_mut(2 * H)) {
        let (ar, br) = gr.split_at_mut(H);
        let (ai, bi) = gi.split_at_mut(H);
        for k in 0..H {
            butterfly(&mut ar[k], &mut ai[k], &mut br[k], &mut bi[k], wr[k], wi[k]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / 16_777_216.0 - 0.5
    }

    /// Bit for bit eq-core's FFT, both ways, at orders 1 to 17, on noise, on zeros of both signs,
    /// on a block padded with zeros, and on finite extremes (±1e30, subnormals). No infinity or
    /// NaN: there the whole forms keep eq-core's bits on aarch64 only; the engine's forms, which
    /// the module runs, are checked with them in `the_half_spectrum_forms`.
    #[test]
    fn the_bits_of_eq_core() {
        let mut seed = 0x1234_5678u32;
        for order in 1..=17u32 {
            let n = 1usize << order;
            let (mut ours, theirs) = (Fft::new(order), eq_core::fft::Fft::new(order));
            for case in 0..4 {
                let input: Vec<C32> = (0..n)
                    .map(|i| match case {
                        0 => C32::new(noise(&mut seed), noise(&mut seed)),
                        1 => C32::new(if i % 3 == 0 { -0.0 } else { 0.0 }, if i % 5 == 0 { -0.0 } else { 0.0 }),
                        2 => C32::new(if i < n / 2 { noise(&mut seed) } else { 0.0 }, 0.0),
                        _ => C32::new([1e30, -0.0, -1e30, 1e-40][i % 4], noise(&mut seed)),
                    })
                    .collect();
                for inverse in [false, true] {
                    let (mut a, mut b) = (input.clone(), input.clone());
                    if inverse {
                        ours.inverse(&mut a);
                        theirs.inverse(&mut b);
                    } else {
                        ours.forward(&mut a);
                        theirs.forward(&mut b);
                    }
                    let bits = |v: &[C32]| v.iter().map(|c| (c.re.to_bits(), c.im.to_bits())).collect::<Vec<_>>();
                    assert!(bits(&a) == bits(&b), "order {order}, case {case}, inverse {inverse}");
                }
            }
        }
    }

    /// The engine's forms against the whole ones: `forward_rows` of a real frame gathered in
    /// bit-reversed order is `forward` of it, `inverse_real` the real parts of `inverse` of the
    /// mirrored spectrum, bit for bit, on noise, signed zeros, extremes, subnormals, NaN of both
    /// signs with payloads, infinities and finite values up to `f32::MAX`. The whole forms are the
    /// reference on aarch64 (the reference build's NaN bits there); elsewhere eq-core's FFT is (the
    /// guard in `forward_rows` and `inverse_real`).
    #[test]
    fn the_half_spectrum_forms() {
        let mut seed = 0x9e37_79b9u32;
        for order in 1..=14u32 {
            let n = 1usize << order;
            let h = n / 2;
            let mut fft = Fft::new(order);
            #[cfg(not(target_arch = "aarch64"))]
            let reference = eq_core::fft::Fft::new(order);
            #[cfg(target_arch = "aarch64")]
            let mut reference = Fft::new(order);
            for case in 0..6 {
                let value = |i: usize, seed: &mut u32| match case {
                    0 => noise(seed),
                    1 => [0.0, -0.0][i % 2],
                    2 => [1e30, -0.0, -1e30, 1e-40][i % 4],
                    3 => [f32::NAN, noise(seed), -f32::INFINITY, 1e-42][i % 4],
                    4 => [f32::MAX, -f32::MAX, noise(seed), 3e30, -1e30][i % 5],
                    _ => [f32::from_bits(0xffc0_1234), f32::from_bits(0x7f80_0001 + (*seed >> 10)), noise(seed), f32::INFINITY][i % 4],
                };
                let x: Vec<f32> = (0..n).map(|i| value(i, &mut seed)).collect();
                let mut whole: Vec<C32> = x.iter().map(|&v| C32::new(v, 0.0)).collect();
                reference.forward(&mut whole);
                let mut re: Vec<f32> = fft.rev().iter().map(|&from| x[from as usize]).collect();
                let mut im = vec![0.0f32; n];
                fft.forward_rows(&mut re, &mut im);
                for k in 0..n {
                    assert_eq!((re[k].to_bits(), im[k].to_bits()), (whole[k].re.to_bits(), whole[k].im.to_bits()), "forward order {order} case {case} bin {k}");
                }
                let (sr, si): (Vec<f32>, Vec<f32>) = (0..=h).map(|_| (value(seed as usize, &mut seed), value(seed as usize >> 3, &mut seed))).unzip();
                let mut whole: Vec<C32> = (0..n).map(|i| if i <= h { C32::new(sr[i], si[i]) } else { C32::ZERO }).collect();
                for i in 1..h {
                    whole[n - i] = whole[i].conj();
                }
                reference.inverse(&mut whole);
                let mut out = vec![0.0f32; n];
                fft.inverse_real(&sr, &si, &mut out);
                for k in 0..n {
                    assert_eq!(out[k].to_bits(), whole[k].re.to_bits(), "inverse order {order} case {case} sample {k}");
                }
            }
        }
    }

    /// Microseconds per transform of 2,048 (the engine's at 48 kHz), eq-core's and this one.
    #[test]
    #[ignore = "a measurement"]
    fn cost() {
        let mut seed = 1u32;
        let (mut ours, theirs) = (Fft::new(11), eq_core::fft::Fft::new(11));
        let input: Vec<C32> = (0..2048).map(|_| C32::new(noise(&mut seed), noise(&mut seed))).collect();
        let mut buf = input.clone();
        for turn in 0..3 {
            let start = std::time::Instant::now();
            for _ in 0..200 {
                buf.copy_from_slice(&input);
                theirs.inverse(&mut buf);
            }
            let eq = start.elapsed().as_secs_f64() * 1e6 / 200.0;
            let start = std::time::Instant::now();
            for _ in 0..200 {
                buf.copy_from_slice(&input);
                ours.inverse(&mut buf);
            }
            let lanes = start.elapsed().as_secs_f64() * 1e6 / 200.0;
            println!("FFT 2048 turn {turn}: eq-core {eq:.1} us, lanes {lanes:.1} us");
        }
    }
}
