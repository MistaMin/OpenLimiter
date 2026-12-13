//! Building blocks: delay lines, the split-filter line, the true-peak reader, the sliding
//! maximum, the level follower and the safety limiter. Everything here is allocated once
//! (`alloc`) and then runs without allocation; nothing can run off the end of a buffer.
//!
//! The filters work through a block in pieces of up to `CHUNK` samples and form their sums for
//! four consecutive output samples at a time: one lane per sample, each lane the sum a single
//! evaluation makes (the same products, rounded, added in the same order).

/// Taps per phase of the 4x reconstruction filter.
const TP_TAPS: usize = 16;
/// Delay in samples between a sample going in and its peak reading coming out.
pub const TP_DELAY: usize = 8;
/// The detector and the true-peak reader work at this multiple of the sample rate.
pub const OVERSAMPLE: usize = 4;
/// The module works through a block in pieces of this many samples.
pub const CHUNK: usize = 64;
/// Samples the true-peak reader keeps in one run of memory: the 15 before a piece, several
/// pieces, and three more that a group of four windows may read past the newest sample.
const TP_LINE: usize = TP_TAPS - 1 + 6 * CHUNK + 3;

// ---------------------------------------------------------------------------------------------

#[derive(Default)]
pub struct Delay {
    buf: Vec<f32>,
    pos: usize,
}

impl Delay {
    pub fn alloc(&mut self, len_pow2: usize) {
        let len = len_pow2.max(2).next_power_of_two();
        self.buf = vec![0.0; len];
        self.pos = 0;
    }

    pub fn clear(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.pos = 0;
    }

    /// Stores `x` and returns the sample from `d` samples ago (`d = 0` returns `x`).
    #[inline]
    pub fn push(&mut self, x: f32, d: usize) -> f32 {
        let len = self.buf.len();
        if len == 0 {
            return x;
        }
        // the mask comes from the length, so no index below can be out of range
        let m = len - 1;
        let p = self.pos & m;
        self.buf[p] = x;
        let r = self.buf[p.wrapping_sub(d) & m];
        self.pos = (p + 1) & m;
        r
    }
}

// ---------------------------------------------------------------------------------------------

/// The newest samples of the split filter in one run of memory: `reach` of history before the
/// samples of the piece being worked on.
#[derive(Default)]
pub struct Splitter {
    line: Vec<f32>,
    reach: usize,
    wp: usize,
}

impl Splitter {
    /// `len_pow2`: how far back a read may go, as the ring length of old (a power of two).
    pub fn alloc(&mut self, len_pow2: usize) {
        let len = len_pow2.max(2).next_power_of_two();
        self.reach = len;
        self.line = vec![0.0; 2 * len + CHUNK + 3];
        self.wp = len;
    }

    pub fn clear(&mut self) {
        self.line.iter_mut().for_each(|v| *v = 0.0);
        self.wp = self.reach;
    }

    /// Appends up to `CHUNK` samples and returns where the first one sits, for the reads.
    #[inline]
    pub fn push_block(&mut self, x: &[f32]) -> usize {
        let n = x.len().min(CHUNK);
        if self.wp + n + 3 > self.line.len() {
            self.line.copy_within(self.wp - self.reach..self.wp, 0);
            self.wp = self.reach;
        }
        let at = self.wp;
        if let Some(dst) = self.line.get_mut(at..at + n) {
            dst.copy_from_slice(&x[..n]);
            self.wp = at + n;
        }
        at
    }

    /// For each sample of the piece at `at`: the sample pushed `d` pushes before it.
    #[inline]
    pub fn delayed_block(&self, at: usize, d: usize, out: &mut [f32]) {
        let d = d & self.reach.wrapping_sub(1);
        match at.checked_sub(d).and_then(|a| self.line.get(a..a + out.len())) {
            Some(src) => out.copy_from_slice(src),
            None => out.iter_mut().for_each(|v| *v = 0.0),
        }
    }

    /// For each sample of the piece at `at`: the symmetric FIR centred `d` samples before it,
    /// using `taps[d - half ..= d + half]`.
    #[inline]
    pub fn fir_block(&self, at: usize, taps: &[f32], d: usize, half: usize, out: &mut [f32]) {
        let half = half.min(d);
        let len = 2 * half + 1;
        let n = out.len();
        let first = at.checked_sub(d + half).filter(|_| d + half < self.reach);
        let (Some(first), Some(t)) = (first, taps.get(d - half..d - half + len)) else {
            out.iter_mut().for_each(|v| *v = 0.0);
            return;
        };
        let Some(x) = self.line.get(first..first + n + len + 2) else {
            out.iter_mut().for_each(|v| *v = 0.0);
            return;
        };
        let mut i = 0;
        while i + 4 <= n {
            out[i..i + 4].copy_from_slice(&dot4(&x[i..i + len + 3], t));
            i += 4;
        }
        while i < n {
            out[i] = dot(&x[i..i + len], t);
            i += 1;
        }
    }
}

/// Eight running sums, one per position in a group of eight taps.
#[inline(always)]
fn mac8(acc: &mut [f32; 8], x: &[f32; 8], t: &[f32; 8]) {
    for ((a, x), t) in acc.iter_mut().zip(x).zip(t) {
        *a += x * t;
    }
}

/// The eight sums added up, then the taps left over after the last full group, in order.
#[inline(always)]
fn finish(acc: &[f32; 8], x: &[f32], t: &[f32]) -> f32 {
    let mut s = (acc[0] + acc[4]) + (acc[1] + acc[5]) + (acc[2] + acc[6]) + (acc[3] + acc[7]);
    for (x, y) in x.iter().zip(t.iter()) {
        s += x * y;
    }
    s
}

#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0.0f32; 8];
    let (ca, ra) = a.as_chunks::<8>();
    let (cb, rb) = b.as_chunks::<8>();
    for (x, y) in ca.iter().zip(cb) {
        mac8(&mut acc, x, y);
    }
    finish(&acc, ra, rb)
}

/// `dot` of four windows that start one sample apart (`x` holds `t.len() + 3` samples): the
/// four sets of sums side by side, the taps read once.
#[inline]
fn dot4(x: &[f32], t: &[f32]) -> [f32; 4] {
    let len = t.len();
    let (Some(x0), Some(x1), Some(x2), Some(x3)) = (x.get(..len), x.get(1..len + 1), x.get(2..len + 2), x.get(3..len + 3)) else {
        return [0.0; 4];
    };
    let mut acc = [[0.0f32; 8]; 4];
    let (ct, rt) = t.as_chunks::<8>();
    let ((c0, r0), (c1, r1), (c2, r2), (c3, r3)) = (x0.as_chunks::<8>(), x1.as_chunks::<8>(), x2.as_chunks::<8>(), x3.as_chunks::<8>());
    for ((((t, a), b), c), d) in ct.iter().zip(c0).zip(c1).zip(c2).zip(c3) {
        mac8(&mut acc[0], a, t);
        mac8(&mut acc[1], b, t);
        mac8(&mut acc[2], c, t);
        mac8(&mut acc[3], d, t);
    }
    [finish(&acc[0], r0, rt), finish(&acc[1], r1, rt), finish(&acc[2], r2, rt), finish(&acc[3], r3, rt)]
}

// ---------------------------------------------------------------------------------------------

/// Four floats side by side: one NEON register on aarch64, an array elsewhere. Lane by lane
/// both do the same IEEE operations, so they give the same bits. `mac` is a multiplication and
/// then an addition, the product rounded first: never a fused multiply-add.
#[cfg(target_arch = "aarch64")]
#[allow(unsafe_code)]
mod f4 {
    use core::arch::aarch64::*;

    #[derive(Clone, Copy)]
    pub struct F4(float32x4_t);

    // SAFETY, for every block below: NEON is part of every aarch64 target Rust builds for, and
    // the two memory accesses go through references to exactly four floats.
    impl F4 {
        #[inline(always)]
        pub fn splat(v: f32) -> Self {
            F4(unsafe { vdupq_n_f32(v) })
        }
        #[inline(always)]
        pub fn load(v: &[f32; 4]) -> Self {
            F4(unsafe { vld1q_f32(v.as_ptr()) })
        }
        #[inline(always)]
        pub fn get(self) -> [f32; 4] {
            let mut o = [0.0f32; 4];
            unsafe { vst1q_f32(o.as_mut_ptr(), self.0) };
            o
        }
        /// `self + x * h`.
        #[inline(always)]
        pub fn mac(self, x: Self, h: Self) -> Self {
            F4(unsafe { vaddq_f32(self.0, vmulq_f32(x.0, h.0)) })
        }
    }
}

#[cfg(not(target_arch = "aarch64"))]
mod f4 {
    #[derive(Clone, Copy)]
    pub struct F4([f32; 4]);

    impl F4 {
        #[inline(always)]
        pub fn splat(v: f32) -> Self {
            F4([v, v, v, v])
        }
        #[inline(always)]
        pub fn load(v: &[f32; 4]) -> Self {
            F4(*v)
        }
        #[inline(always)]
        pub fn get(self) -> [f32; 4] {
            self.0
        }
        /// `self + x * h`.
        #[inline(always)]
        pub fn mac(self, x: Self, h: Self) -> Self {
            let (a, x, h) = (self.0, x.0, h.0);
            F4([a[0] + x[0] * h[0], a[1] + x[1] * h[1], a[2] + x[2] * h[2], a[3] + x[3] * h[3]])
        }
    }
}

use f4::F4;

/// Reads the true peak of a signal: the largest magnitude among each sample and the three
/// values a 4x reconstruction puts between it and the next sample (section 70.3).
pub struct TruePeak {
    /// The taps by tap index, then by phase (the fourth entry is padding, zero).
    ht: [[f32; 4]; TP_TAPS],
    line: [f32; TP_LINE],
    /// Where the next sample goes in `line`; the 15 before it are the history.
    wp: usize,
}

/// Four consecutive windows against the three phases: `out[phase][k]` is the reconstructed
/// value of the window that starts `k` samples into `w`. One lane per window.
#[inline(always)]
fn rows4(ht: &[[f32; 4]; TP_TAPS], w: &[f32; TP_TAPS + 3]) -> [[f32; 4]; OVERSAMPLE - 1] {
    let (mut a0, mut a1, mut a2) = (F4::splat(0.0), F4::splat(0.0), F4::splat(0.0));
    for (j, h) in ht.iter().enumerate() {
        let Some(x) = w.get(j..).and_then(|s| s.first_chunk::<4>()) else { break };
        let x = F4::load(x);
        a0 = a0.mac(x, F4::splat(h[0]));
        a1 = a1.mac(x, F4::splat(h[1]));
        a2 = a2.mac(x, F4::splat(h[2]));
    }
    [a0.get(), a1.get(), a2.get()]
}

/// One window against the three phases, one lane per phase (the fourth lane is padding).
#[inline(always)]
fn rows1(ht: &[[f32; 4]; TP_TAPS], w: &[f32; TP_TAPS]) -> [f32; 4] {
    let mut acc = F4::splat(0.0);
    for (h, x) in ht.iter().zip(w) {
        acc = acc.mac(F4::splat(*x), F4::load(h));
    }
    acc.get()
}

impl Default for TruePeak {
    fn default() -> Self {
        Self::new()
    }
}

impl TruePeak {
    pub fn new() -> Self {
        let mut h = [[0.0f32; TP_TAPS]; 3];
        for (p, row) in h.iter_mut().enumerate() {
            let frac = (p + 1) as f64 / 4.0;
            let mut sum = 0.0;
            let mut tmp = [0.0f64; TP_TAPS];
            for (j, t) in tmp.iter_mut().enumerate() {
                // window slot j holds x[n - 15 + j]; the wanted instant is n - 8 + frac
                let a = 7.0 - j as f64 + frac;
                let s = if a.abs() < 1.0e-12 { 1.0 } else { (std::f64::consts::PI * a).sin() / (std::f64::consts::PI * a) };
                let u = std::f64::consts::PI * a / 8.0;
                // Blackman-Harris style 3-term window over +-8 samples
                let w = 0.42 + 0.5 * u.cos() + 0.08 * (2.0 * u).cos();
                *t = s * w.max(0.0);
                sum += *t;
            }
            for (o, t) in row.iter_mut().zip(tmp.iter()) {
                *o = (*t / sum) as f32;
            }
        }
        let mut ht = [[0.0f32; 4]; TP_TAPS];
        for (p, row) in h.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                ht[j][p] = *v;
            }
        }
        Self { ht, line: [0.0; TP_LINE], wp: TP_TAPS - 1 }
    }

    pub fn clear(&mut self) {
        self.line = [0.0; TP_LINE];
        self.wp = TP_TAPS - 1;
    }

    /// Takes up to `CHUNK` samples. Writes to `d` each sample from `TP_DELAY` samples before,
    /// and to `mags`, when given, the magnitudes of the 4x reconstruction from that sample up
    /// to (not including) the next one, in time order.
    #[inline]
    pub fn block(&mut self, x: &[f32], d: &mut [f32], mags: Option<&mut [[f32; OVERSAMPLE]]>) {
        let n = x.len().min(CHUNK).min(d.len());
        if self.wp + n + 3 > TP_LINE {
            self.line.copy_within(self.wp - (TP_TAPS - 1)..self.wp, 0);
            self.wp = TP_TAPS - 1;
        }
        let p0 = self.wp;
        let Some(dst) = self.line.get_mut(p0..p0 + n) else { return };
        dst.copy_from_slice(&x[..n]);
        self.wp = p0 + n;
        if let Some(old) = self.line.get(p0 - TP_DELAY..p0 - TP_DELAY + n) {
            d[..n].copy_from_slice(old);
        }
        let Some(mags) = mags else { return };
        let n = n.min(mags.len());
        let mut i = 0;
        while i < n {
            // the window of the sample at p0 + i starts 15 before it
            let Some(from) = self.line.get(p0 + i - (TP_TAPS - 1)..) else { return };
            if i + 4 <= n {
                let Some(w) = from.first_chunk::<{ TP_TAPS + 3 }>() else { return };
                let acc = rows4(&self.ht, w);
                for (k, (m, v)) in mags[i..i + 4].iter_mut().zip(&d[i..i + 4]).enumerate() {
                    *m = [v.abs(), acc[0][k].abs(), acc[1][k].abs(), acc[2][k].abs()];
                }
                i += 4;
            } else {
                let Some(w) = from.first_chunk::<TP_TAPS>() else { return };
                let acc = rows1(&self.ht, w);
                mags[i] = [d[i].abs(), acc[0].abs(), acc[1].abs(), acc[2].abs()];
                i += 1;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------

/// Maximum over the last `window` values.
///
/// What it returns is what a monotonic queue returns that drops entries older than the window
/// (also while the window changes): the largest value pushed from `start` on, where `start`
/// only moves forward, to `count - window + 1` whenever that is further. While no NaN is in
/// reach the values of the window are kept as two stacks: an older part with, for each value,
/// the largest from it to the end of that part, and a newer part with one running maximum;
/// when the older part is used up the whole window becomes the older part (one pass, once a
/// window). No step depends on how the values compare, so nothing is mispredicted.
///
/// A NaN makes the queue of old return other things than a maximum (its comparisons with NaN
/// are false), so from a NaN until it has left the window that queue itself runs, rebuilt from
/// the kept values. The values must not mix zeros of both signs (they are magnitudes, or the
/// limiter's `-gain`).
#[derive(Default)]
pub struct SlideMax {
    /// Per push count: the value, and for the older part the largest from it to that part's end.
    ring: Vec<[f32; 2]>,
    /// Pushes so far; the oldest push still in the window; where the newer part begins.
    n: usize,
    start: usize,
    split: usize,
    /// The largest value of the newer part (-inf while it is empty).
    back: f32,
    /// The queue of old runs (a NaN came), and the push count of the latest NaN.
    queue: bool,
    nan_at: usize,
    /// The queue of old: values, their push counts, and its ends.
    val: Vec<f32>,
    idx: Vec<usize>,
    head: usize,
    tail: usize,
}

impl SlideMax {
    pub fn alloc(&mut self, len_pow2: usize) {
        let len = len_pow2.max(4).next_power_of_two();
        self.ring = vec![[0.0; 2]; len];
        self.val = vec![0.0; len];
        self.idx = vec![0; len];
        self.clear();
    }

    pub fn clear(&mut self) {
        self.n = 0;
        self.start = 0;
        self.split = 0;
        self.back = f32::NEG_INFINITY;
        self.head = 0;
        self.tail = 0;
        self.queue = false;
    }

    /// One push of the queue of old.
    fn queue_push(&mut self, v: f32, at: usize, window: usize) -> f32 {
        let m = self.val.len().wrapping_sub(1);
        if self.idx.len() != self.val.len() || self.val.is_empty() {
            return v;
        }
        while self.tail != self.head {
            let b = self.tail.wrapping_sub(1) & m;
            if self.val[b] <= v {
                self.tail = b;
            } else {
                break;
            }
        }
        self.val[self.tail & m] = v;
        self.idx[self.tail & m] = at;
        self.tail = (self.tail + 1) & m;
        while self.head != self.tail && self.idx[self.head & m] + window <= at {
            self.head = (self.head + 1) & m;
        }
        if self.head == self.tail {
            // cannot happen (the newest entry never expires); keep the queue sane anyway
            self.head = self.tail.wrapping_sub(1) & m;
        }
        self.val[self.head & m]
    }

    /// A push while a NaN is, or comes, in reach: the queue of old does it.
    #[cold]
    #[inline(never)]
    fn push_with_nan(&mut self, v: f32, window: usize, before: usize, start: usize) -> f32 {
        let m = self.ring.len().wrapping_sub(1);
        let n = self.n;
        if !self.queue {
            // the queue as it stands before this value: the window's values pushed in order
            self.queue = true;
            self.head = 0;
            self.tail = 0;
            for j in before..n {
                let old = self.ring[j & m][0];
                self.queue_push(old, j, n + 1);
            }
        }
        self.ring[n & m][0] = v;
        self.start = start;
        self.n = n + 1;
        if v.is_nan() {
            self.nan_at = n;
        }
        let out = self.queue_push(v, n, window);
        if self.nan_at < start {
            // the NaN has left: the two stacks take over, rebuilt at the next push
            self.queue = false;
            self.split = start;
        }
        out
    }

    #[inline]
    pub fn push(&mut self, v: f32, window: usize) -> f32 {
        if self.ring.is_empty() {
            return v;
        }
        // the mask comes from the length, so no index below can be out of range
        let m = self.ring.len() - 1;
        let window = window.clamp(1, m.saturating_sub(1).max(1));
        let n = self.n;
        let before = self.start;
        let start = before.max((n + 1).saturating_sub(window));
        if self.queue | v.is_nan() {
            return self.push_with_nan(v, window, before, start);
        }
        let mut run = (n, before, self.split, self.back);
        let out = plain_push(&mut self.ring, &mut run, v, window);
        (self.n, self.start, self.split, self.back) = run;
        out
    }

    /// Four pushes, the results in the same order. The running values stay in registers
    /// between them.
    #[inline]
    pub fn push4(&mut self, v: [f32; 4], window: usize) -> [f32; 4] {
        if self.ring.len() < 4 || self.queue || v.iter().any(|x| x.is_nan()) {
            return [self.push(v[0], window), self.push(v[1], window), self.push(v[2], window), self.push(v[3], window)];
        }
        let window = window.clamp(1, (self.ring.len() - 1).saturating_sub(1).max(1));
        let mut run = (self.n, self.start, self.split, self.back);
        let ring = &mut self.ring[..];
        let out = [
            plain_push(ring, &mut run, v[0], window),
            plain_push(ring, &mut run, v[1], window),
            plain_push(ring, &mut run, v[2], window),
            plain_push(ring, &mut run, v[3], window),
        ];
        (self.n, self.start, self.split, self.back) = run;
        out
    }
}

/// One push of the two stacks. `run` is (pushes so far, oldest push in the window, where the
/// newer part begins, the newer part's largest value); `v` is not NaN, `window` is clamped.
#[inline(always)]
fn plain_push(ring: &mut [[f32; 2]], run: &mut (usize, usize, usize, f32), v: f32, window: usize) -> f32 {
    // the mask comes from the length, so no index below can be out of range
    let m = ring.len().wrapping_sub(1);
    if ring.is_empty() {
        return v;
    }
    let n = run.0;
    let start = run.1.max((n + 1).saturating_sub(window));
    run.0 = n + 1;
    run.1 = start;
    if window == 1 {
        // a window of one value is that value; left as the pass below leaves it
        ring[n & m] = [v, v];
        run.2 = n + 1;
        run.3 = f32::NEG_INFINITY;
        return v;
    }
    if start >= run.2 {
        // the older part is used up: the whole window becomes the older part
        let mut best = v;
        ring[n & m] = [v, v];
        let mut j = n;
        while j > start {
            j -= 1;
            best = best.max(ring[j & m][0]);
            ring[j & m][1] = best;
        }
        run.2 = n + 1;
        run.3 = f32::NEG_INFINITY;
        best
    } else {
        ring[n & m][0] = v;
        run.3 = run.3.max(v);
        ring[start & m][1].max(run.3)
    }
}

// ---------------------------------------------------------------------------------------------

/// Per-sample coefficients of the level follower.
#[derive(Clone, Copy, Default)]
pub struct Timing {
    /// One-pole step towards a louder input.
    pub attack: f64,
    /// One-pole step of the rectified-level average that picks the release stage.
    pub average: f64,
    /// Per-sample multipliers of the fast and slow release stages.
    pub fast: f64,
    pub slow: f64,
    /// Samples the level is held after the last attack step.
    pub hold: u32,
    pub switch: f64,
}

/// Attack / hold / staged-release level follower (sections 22, 24, 39.4; `REPORT.md`, "Model").
///
/// * Input above the level: move towards it with the attack step.
/// * Otherwise wait out the hold, then decay exponentially (a straight line in dB): at the
///   fast rate while the level is above `switch` times the averaged input, at the slow rate
///   otherwise. A steady tone therefore sits in the slow stage, and its level settles below
///   the true peak by an amount set by attack and slow release.
#[derive(Clone, Copy, Default)]
pub struct Follower {
    p: f64,
    avg: f64,
    hold: u32,
}

impl Follower {
    #[inline]
    pub fn step(&mut self, v: f64, t: &Timing) -> f64 {
        self.avg += (v - self.avg) * t.average;
        if v > self.p {
            self.p += (v - self.p) * t.attack;
            self.hold = t.hold;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.p *= if self.p > t.switch * self.avg { t.fast } else { t.slow };
            if self.p < 1.0e-30 {
                self.p = flushed();
            }
        }
        if self.avg < 1.0e-30 {
            self.avg = flushed();
        }
        self.p
    }
}

/// Zero, from a call that is kept out of line: the two flushes above stay branches that are
/// almost never taken, instead of a compare and a select on every step of the recursions.
#[cold]
#[inline(never)]
fn flushed() -> f64 {
    0.0
}

// ---------------------------------------------------------------------------------------------

/// Stereo-linked look-ahead peak limiter with a hard ceiling.
///
/// Wanted gain per sample `t = min(1, ceiling / peak)`; minimum of `t` over `w + 1` samples;
/// a fixed exponential release that never rises above that minimum; a `w`-sample moving
/// average; applied to the signal delayed by `w - 1`. Every averaged term is at most the gain
/// the delayed sample needs, so no sample exceeds the ceiling.
#[derive(Default)]
pub struct Limiter {
    tp: Option<Box<[TruePeak; 2]>>,
    dl: [Delay; 2],
    smin: SlideMax,
    ring: Vec<f64>,
    pos: usize,
    sum: f64,
    rel: f64,
    w: usize,
    krel: f64,
    /// Scratch of `process_block`: delayed left and right, and their reconstructed magnitudes.
    work: Vec<f32>,
    mags: Vec<[f32; OVERSAMPLE]>,
}

impl Limiter {
    pub fn alloc(&mut self, w: usize, krel: f64) {
        let w = w.max(2);
        self.w = w;
        self.krel = krel;
        self.tp = Some(Box::new([TruePeak::new(), TruePeak::new()]));
        let len = (w + 2).next_power_of_two();
        self.dl[0].alloc(len);
        self.dl[1].alloc(len);
        self.smin.alloc((w + 4).next_power_of_two());
        self.ring = vec![1.0; len];
        self.work = vec![0.0; 2 * CHUNK];
        self.mags = vec![[0.0; OVERSAMPLE]; 2 * CHUNK];
        self.clear();
    }

    pub fn clear(&mut self) {
        if let Some(tp) = self.tp.as_mut() {
            tp[0].clear();
            tp[1].clear();
        }
        self.dl[0].clear();
        self.dl[1].clear();
        self.smin.clear();
        self.ring.iter_mut().for_each(|v| *v = 1.0);
        self.pos = 0;
        self.sum = self.w as f64;
        self.rel = 1.0;
    }

    /// Samples of delay through the limiter.
    pub fn delay(&self) -> usize {
        TP_DELAY + self.w.max(1) - 1
    }

    /// Limits the pair in place and returns the lowest gain applied (1 when it never limits).
    #[inline]
    pub fn process_block(&mut self, left: &mut [f32], right: &mut [f32], ceiling: f32, true_peak: bool) -> f32 {
        let mut lowest = 1.0f32;
        let len = self.ring.len();
        let Some(tp) = self.tp.as_mut() else { return lowest };
        if len == 0 || self.work.len() < 2 * CHUNK || self.mags.len() < 2 * CHUNK {
            return lowest;
        }
        // the mask comes from the length, so no index below can be out of range
        let mask = len - 1;
        let w = self.w;
        let (dl, dr) = self.work.split_at_mut(CHUNK);
        let (ma, mb) = self.mags.split_at_mut(CHUNK);
        for (cl, cr) in left.chunks_mut(CHUNK).zip(right.chunks_mut(CHUNK)) {
            let n = cl.len().min(cr.len());
            if true_peak {
                tp[0].block(cl, &mut dl[..n], Some(&mut ma[..n]));
                tp[1].block(cr, &mut dr[..n], Some(&mut mb[..n]));
            } else {
                tp[0].block(cl, &mut dl[..n], None);
                tp[1].block(cr, &mut dr[..n], None);
            }
            let (mut rel, mut sum, mut pos) = (self.rel, self.sum, self.pos);
            for i in 0..n {
                let (a, b) = (dl[i], dr[i]);
                let pk = if true_peak { ma[i].iter().chain(mb[i].iter()).fold(0.0f32, |m, v| m.max(*v)) } else { a.abs().max(b.abs()) };
                let t = if pk > ceiling { ceiling / pk } else { 1.0 };
                let m = -self.smin.push(-t, w + 1) as f64;
                rel = m.min(rel + (1.0 - rel) * self.krel);
                let p = pos & mask;
                let old = self.ring[p.wrapping_sub(w) & mask];
                self.ring[p] = rel;
                pos = (p + 1) & mask;
                sum += rel - old;
                let g = ((sum / w as f64) as f32).clamp(0.0, 1.0);
                let mut yl = self.dl[0].push(a, w - 1) * g;
                let mut yr = self.dl[1].push(b, w - 1) * g;
                if !true_peak {
                    // rounding guard only: by construction the samples are already within the ceiling
                    yl = yl.clamp(-ceiling, ceiling);
                    yr = yr.clamp(-ceiling, ceiling);
                }
                cl[i] = yl;
                cr[i] = yr;
                if g < lowest {
                    lowest = g;
                }
            }
            (self.rel, self.sum, self.pos) = (rel, sum, pos);
        }
        lowest
    }
}
