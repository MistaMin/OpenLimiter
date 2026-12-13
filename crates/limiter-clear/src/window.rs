//! Fixed-capacity running-window helpers. Everything is allocated once in `with_window`;
//! `run` never allocates, locks or panics.

/// Maximum of the last `window` pushed values.
///
/// Worked in blocks of `window` values: the maximum of the block being filled so far, and for
/// the block before it the maximum from each position to its end, made once when that block
/// was full. The last `window` values are the end of the block before and the start of this
/// one, so their maximum is the larger of the two. The maximum of the same integers is the
/// same integer whatever the order it is taken in, so this returns what a queue of candidates
/// returns, without the queue's branches on the data. The time before the first push counts
/// as zero.
///
/// It takes integers. The detector's peaks go in as the bits of their single-precision
/// values: those are never NaN and never `-0.0` (absolute values, a value that is not finite
/// replaced by `+0.0`), and for such values the order of the bits as integers is the order of
/// the values, `+0.0` being 0.
pub struct SlidingMax {
    /// The block being filled.
    block: Vec<u32>,
    /// Per position, the maximum of the block before from there to its end; one more
    /// entry, always zero, past the end.
    after: Vec<u32>,
    /// Maximum of the block being filled so far.
    run: u32,
    pos: usize,
}

impl SlidingMax {
    pub fn empty() -> Self {
        Self { block: Vec::new(), after: Vec::new(), run: 0, pos: 0 }
    }

    pub fn with_window(window: usize) -> Self {
        let window = window.max(1);
        Self { block: vec![0; window], after: vec![0; window + 1], run: 0, pos: 0 }
    }

    pub fn clear(&mut self) {
        for v in self.after.iter_mut() {
            *v = 0;
        }
        self.run = 0;
        self.pos = 0;
    }

    /// Pushes `input` value by value; `out[i]` is the maximum of the window that ends with
    /// `input[i]`.
    #[inline]
    pub fn run(&mut self, input: &[u32], out: &mut [u32]) {
        let n = input.len().min(out.len());
        let window = self.block.len().min(self.after.len());
        if window == 0 {
            out[..n].copy_from_slice(&input[..n]);
            return;
        }
        let (block, after) = (&mut self.block[..window], &mut self.after[..window]);
        let mut pos = if self.pos >= window { 0 } else { self.pos };
        let mut run = self.run;
        let mut i = 0;
        while i < n {
            if pos == 0 {
                run = 0;
            }
            // Positions `pos .. end` of this block; the last one of a block has no `after`.
            let len = (window - pos).min(n - i);
            let end = pos + len;
            let (src, dst) = (&input[i..i + len], &mut out[i..i + len]);
            run = scan::prefix_max(run, src, dst, &mut block[pos..end]);
            let inner = len - usize::from(end == window);
            for (o, a) in dst[..inner].iter_mut().zip(after[pos + 1..pos + 1 + inner].iter()) {
                *o = (*o).max(*a);
            }
            if end == window {
                // The block is full: it is the window. Its maxima to the end for the next one.
                scan::suffix_max(block, after);
                pos = 0;
            } else {
                pos = end;
            }
            i += len;
        }
        self.pos = pos;
        self.run = run;
    }
}

/// The envelope chain of the lift law in one pass: the maximum of the last `hold` values,
/// then the mean of the last `n1` of those, then the mean of the last `n2` of those.
/// `out[i]` is what `m2.run(m1.run(hold.run(input)))` gives for `input[i]`, the same
/// operations on the same values; the three run side by side with their state in
/// registers, in stretches where none of them reaches the end of its buffer.
pub fn envelope(hold: &mut SlidingMax, m1: &mut BoxMean, m2: &mut BoxMean, input: &[u32], out: &mut [u32]) {
    let n = input.len().min(out.len());
    let window = hold.block.len();
    let (n1, n2) = (m1.buf.len(), m2.buf.len());
    let plain = window > 0 && hold.after.len() == window + 1 && n1 > 0 && n2 > 0 && m1.m != 0 && m2.m != 0;
    if !plain {
        // shortcut: the three passes one after the other, for lengths the joint pass does not take
        let (mut a, mut b) = ([0u32; 32], [0u32; 32]);
        for (src, dst) in input[..n].chunks(32).zip(out[..n].chunks_mut(32)) {
            let k = src.len();
            hold.run(src, &mut a[..k]);
            m1.run(&a[..k], &mut b[..k]);
            m2.run(&b[..k], dst);
        }
        return;
    }
    let (block, after) = (&mut hold.block[..window], &mut hold.after[..window + 1]);
    let (buf1, buf2) = (&mut m1.buf[..n1], &mut m2.buf[..n2]);
    let (mut pos, mut run) = (if hold.pos >= window { 0 } else { hold.pos }, hold.run);
    let (mut p1, mut s1, k1) = (if m1.pos >= n1 { 0 } else { m1.pos }, m1.sum, m1.m as u128);
    let (mut p2, mut s2, k2) = (if m2.pos >= n2 { 0 } else { m2.pos }, m2.sum, m2.m as u128);
    let mut i = 0;
    while i < n {
        if pos == 0 {
            run = 0;
        }
        let seg = (window - pos).min(n1 - p1).min(n2 - p2).min(n - i);
        let src = &input[i..i + seg];
        let dst = &mut out[i..i + seg];
        let (blk, aft) = (&mut block[pos..pos + seg], &after[pos + 1..pos + 1 + seg]);
        let (b1, b2) = (&mut buf1[p1..p1 + seg], &mut buf2[p2..p2 + seg]);
        for j in 0..seg {
            let v = src[j];
            run = run.max(v);
            blk[j] = v;
            // (`after[window]` is zero: the last position of a block is its own maximum)
            let h = aft[j].max(run);
            let old = b1[j];
            b1[j] = h;
            s1 = s1.wrapping_add(h as u64).wrapping_sub(old as u64);
            let q = ((s1 as u128 * k1) >> 64) as u32;
            let old = b2[j];
            b2[j] = q;
            s2 = s2.wrapping_add(q as u64).wrapping_sub(old as u64);
            dst[j] = ((s2 as u128 * k2) >> 64) as u32;
        }
        pos += seg;
        if pos == window {
            scan::suffix_max(block, &mut after[..window]);
            pos = 0;
        }
        p1 += seg;
        if p1 == n1 {
            p1 = 0;
        }
        p2 += seg;
        if p2 == n2 {
            p2 = 0;
        }
        i += seg;
    }
    (hold.pos, hold.run) = (pos, run);
    (m1.pos, m1.sum) = (p1, s1);
    (m2.pos, m2.sum) = (p2, s2);
}

/// Running maxima of integers, forward and backward; four lanes at a time on aarch64. A
/// maximum of integers does not depend on the order it is taken in, so both forms give the
/// same values.
#[allow(unsafe_code)]
mod scan {
    /// `dst[j] = max(run, src[..=j])` and `keep[j] = src[j]`; returns the last maximum
    /// (`run` when empty).
    #[cfg(target_arch = "aarch64")]
    #[inline]
    pub fn prefix_max(mut run: u32, src: &[u32], dst: &mut [u32], keep: &mut [u32]) -> u32 {
        use core::arch::aarch64::*;
        let n = src.len().min(dst.len()).min(keep.len());
        let mut i = 0;
        // SAFETY: NEON is part of every aarch64 target Rust builds for; loads and stores are
        // at `i .. i + 4` with `i + 4 <= n`, inside all three slices.
        unsafe {
            let zero = vdupq_n_u32(0);
            let mut carry = vdupq_n_u32(run);
            while i + 4 <= n {
                let mut v = vld1q_u32(src.as_ptr().add(i));
                vst1q_u32(keep.as_mut_ptr().add(i), v);
                v = vmaxq_u32(v, vextq_u32::<3>(zero, v));
                v = vmaxq_u32(v, vextq_u32::<2>(zero, v));
                v = vmaxq_u32(v, carry);
                vst1q_u32(dst.as_mut_ptr().add(i), v);
                carry = vdupq_laneq_u32::<3>(v);
                i += 4;
            }
            run = vgetq_lane_u32::<0>(carry);
        }
        for j in i..n {
            keep[j] = src[j];
            run = run.max(src[j]);
            dst[j] = run;
        }
        run
    }

    /// `dst[j] = max(src[j..])` (zero past the end).
    #[cfg(target_arch = "aarch64")]
    #[inline]
    pub fn suffix_max(src: &[u32], dst: &mut [u32]) {
        use core::arch::aarch64::*;
        let n = src.len().min(dst.len());
        let mut i = n;
        let mut m = 0u32;
        while !i.is_multiple_of(4) {
            i -= 1;
            m = m.max(src[i]);
            dst[i] = m;
        }
        // SAFETY: as above; `i` is a multiple of 4 and at most `n`, the accesses are at
        // `i - 4 .. i`.
        unsafe {
            let zero = vdupq_n_u32(0);
            let mut carry = vdupq_n_u32(m);
            while i >= 4 {
                i -= 4;
                let mut v = vld1q_u32(src.as_ptr().add(i));
                v = vmaxq_u32(v, vextq_u32::<1>(v, zero));
                v = vmaxq_u32(v, vextq_u32::<2>(v, zero));
                v = vmaxq_u32(v, carry);
                vst1q_u32(dst.as_mut_ptr().add(i), v);
                carry = vdupq_laneq_u32::<0>(v);
            }
        }
    }

    #[cfg(not(target_arch = "aarch64"))]
    #[inline]
    pub fn prefix_max(mut run: u32, src: &[u32], dst: &mut [u32], keep: &mut [u32]) -> u32 {
        for ((d, s), k) in dst.iter_mut().zip(src.iter()).zip(keep.iter_mut()) {
            *k = *s;
            run = run.max(*s);
            *d = run;
        }
        run
    }

    #[cfg(not(target_arch = "aarch64"))]
    #[inline]
    pub fn suffix_max(src: &[u32], dst: &mut [u32]) {
        let mut m = 0u32;
        for (d, s) in dst.iter_mut().zip(src.iter()).rev() {
            m = m.max(*s);
            *d = m;
        }
    }
}

/// Mean of the last `n` pushed values, on integers so the running sum never drifts and a
/// constant input gives exactly that constant back.
///
/// The quotient `sum / n` is taken as the high half of `sum * m`, `m = ceil(2^64 / n)`. With
/// `m n = 2^64 + e`, `0 <= e < n`, that is `sum / n + sum e / (n 2^64)`; for `sum < n 2^32`
/// the second term is under `n 2^-32`, which for `n < 2^16` is under `1 / n`, the least
/// distance from `sum / n` up to the next integer, so the floor is the same.
/// `tests/window.rs` holds it.
pub struct BoxMean {
    buf: Vec<u32>,
    pos: usize,
    sum: u64,
    m: u64,
}

/// Longest window the multiply-high quotient is exact for; longer ones divide.
pub const MEAN_EXACT_LEN: usize = 1 << 16;

/// `ceil(2^64 / n)` for `2 <= n`.
pub fn mean_multiplier(n: usize) -> u64 {
    u64::MAX / n as u64 + 1
}

impl BoxMean {
    pub fn empty() -> Self {
        Self { buf: Vec::new(), pos: 0, sum: 0, m: 0 }
    }

    pub fn with_len(n: usize) -> Self {
        let n = n.max(1);
        let m = if (2..MEAN_EXACT_LEN).contains(&n) { mean_multiplier(n) } else { 0 };
        Self { buf: vec![0; n], pos: 0, sum: 0, m }
    }

    pub fn clear(&mut self) {
        for v in self.buf.iter_mut() {
            *v = 0;
        }
        self.pos = 0;
        self.sum = 0;
    }

    /// Pushes `input` value by value; `out[i]` is the mean of the `n` values that end with
    /// `input[i]` (the time before the first push counts as zeros).
    #[inline]
    pub fn run(&mut self, input: &[u32], out: &mut [u32]) {
        let len = input.len().min(out.len());
        let n = self.buf.len();
        if n == 0 {
            out[..len].copy_from_slice(&input[..len]);
            return;
        }
        let buf = &mut self.buf[..];
        let mut pos = if self.pos >= n { 0 } else { self.pos };
        let mut sum = self.sum;
        let m = self.m;
        let mut i = 0;
        while i < len {
            let seg = (n - pos).min(len - i);
            let (src, dst, slots) = (&input[i..i + seg], &mut out[i..i + seg], &mut buf[pos..pos + seg]);
            if m != 0 {
                for j in 0..seg {
                    let (v, old) = (src[j], slots[j]);
                    slots[j] = v;
                    // `sum` holds `old`, so the true value is never negative and fits.
                    sum = sum.wrapping_add(v as u64).wrapping_sub(old as u64);
                    dst[j] = ((sum as u128 * m as u128) >> 64) as u32;
                }
            } else {
                for j in 0..seg {
                    let (v, old) = (src[j], slots[j]);
                    slots[j] = v;
                    sum = sum.wrapping_add(v as u64).wrapping_sub(old as u64);
                    dst[j] = (sum / n as u64) as u32;
                }
            }
            pos += seg;
            if pos == n {
                pos = 0;
            }
            i += seg;
        }
        self.pos = pos;
        self.sum = sum;
    }
}
