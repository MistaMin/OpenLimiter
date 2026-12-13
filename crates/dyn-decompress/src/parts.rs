//! Building blocks: delay line, sliding maximum, level follower, key filter, true-peak reader
//! and the ceiling limiter. Everything is allocated once (`alloc`) and then runs without
//! allocation; ring sizes are powers of two and every index is masked.

/// Taps per phase of the 8x reconstruction filter.
const TP_TAPS: usize = 64;
/// Delay in samples between a sample going into the true-peak reader and coming out.
pub const TP_DELAY: usize = 32;
/// Kaiser window shape of the reconstruction kernel.
const TP_KAISER_BETA: f64 = 8.0;
/// The true-peak reader and the limiter work through a block in pieces of this many samples.
pub const CHUNK: usize = 64;
/// Samples the reader keeps in one run of memory: the 63 before a piece, several pieces, and
/// three more that a group of four windows may read past the newest sample.
const TP_LINE: usize = TP_TAPS - 1 + 6 * CHUNK + 3;

/// Modified Bessel function of the first kind, order 0 (series).
fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..40 {
        term *= q / (k as f64 * k as f64);
        sum += term;
    }
    sum
}
/// The true-peak reader looks at this many points per sample period.
pub const OVERSAMPLE: usize = 8;

#[inline]
pub fn one_pole(time_s: f64, sr: f64) -> f64 {
    let n = time_s * sr;
    if n <= 1.0e-3 {
        1.0
    } else {
        1.0 - (-1.0 / n).exp()
    }
}

// ---------------------------------------------------------------------------------------------

#[derive(Default)]
pub struct Delay {
    buf: Vec<f32>,
    mask: usize,
    pos: usize,
}

impl Delay {
    pub fn alloc(&mut self, len: usize) {
        let len = len.max(2).next_power_of_two();
        self.buf = vec![0.0; len];
        self.mask = len - 1;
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

/// Maximum over the last `window` values.
///
/// What it returns is the largest value pushed from `start` on, where `start` only moves
/// forward: to `count - window + 1` whenever that is further (the rule of a monotonic queue
/// that drops entries older than the window, also while the window changes). The values of
/// the window are kept as two stacks: an older part with, for each value, the largest from it
/// to the end of that part, and a newer part with one running maximum. When the older part is
/// used up the whole window becomes the older part (one pass, once a window). No step depends
/// on how the values compare, so nothing is mispredicted on noisy levels.
///
/// The values must not be NaN and must not mix zeros of both signs (levels are magnitudes or
/// roots, the limiter's are `-gain`): then every maximum is the bit pattern a queue returns.
#[derive(Default)]
pub struct SlideMax {
    /// The values by push count, and for the older part the largest from each to its end.
    v: Vec<f64>,
    suf: Vec<f64>,
    /// Pushes so far; the oldest push still in the window; where the newer part begins.
    n: usize,
    start: usize,
    split: usize,
    /// The largest value of the newer part (-inf while it is empty).
    back: f64,
}

impl SlideMax {
    pub fn alloc(&mut self, len: usize) {
        let len = len.max(4).next_power_of_two();
        self.v = vec![0.0; len];
        self.suf = vec![0.0; len];
        self.clear();
    }

    pub fn clear(&mut self) {
        self.n = 0;
        self.start = 0;
        self.split = 0;
        self.back = f64::NEG_INFINITY;
    }

    #[inline]
    pub fn push(&mut self, v: f64, window: usize) -> f64 {
        let (val, suf) = (&mut self.v[..], &mut self.suf[..]);
        if val.is_empty() || suf.len() != val.len() || window <= 1 {
            return v;
        }
        // the mask comes from the length, so no index below can be out of range
        let m = val.len() - 1;
        let window = window.clamp(1, m.saturating_sub(1).max(1));
        let n = self.n;
        val[n & m] = v;
        let start = self.start.max((n + 1).saturating_sub(window));
        self.start = start;
        self.n = n + 1;
        if start >= self.split {
            let mut best = f64::NEG_INFINITY;
            let mut j = n + 1;
            while j > start {
                j -= 1;
                best = best.max(val[j & m]);
                suf[j & m] = best;
            }
            self.split = n + 1;
            self.back = f64::NEG_INFINITY;
            best
        } else {
            self.back = self.back.max(v);
            suf[start & m].max(self.back)
        }
    }
}

// ---------------------------------------------------------------------------------------------

/// Attack / hold / release follower on a linear level.
///
/// * input at or above the level: `p += (v - p) * attack` (one pole, time constant = attack
///   time), and the hold restarts;
/// * input below the level for more than `hold` samples: `p = max(v, p * release)`
///   (exponential decay, time constant = release time, 8.686 dB per time constant).
#[derive(Clone, Copy, Default)]
pub struct Follower {
    p: f64,
    hold: u32,
}

impl Follower {
    #[inline]
    pub fn step(&mut self, v: f64, attack: f64, release: f64, hold: u32) -> f64 {
        if v >= self.p {
            self.p += (v - self.p) * attack;
            self.hold = hold;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.p = (self.p * release).max(v);
            if self.p < 1.0e-30 {
                self.p = 0.0;
            }
        }
        self.p
    }

    pub fn level(&self) -> f64 {
        self.p
    }
}

// ---------------------------------------------------------------------------------------------

/// Second-order Butterworth high- or low-pass (transposed direct form II, f64), or a wire,
/// for the two channels at once: one design, a state per channel, the channels side by side.
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    s: [[f64; 2]; 2],
    on: bool,
}

impl Biquad {
    /// `high`: high-pass, else low-pass. `on = false` passes the signal unchanged.
    pub fn design(&mut self, high: bool, f: f64, sr: f64, on: bool) {
        self.on = on;
        if !on {
            return;
        }
        let f = f.clamp(1.0, 0.45 * sr);
        let w = std::f64::consts::TAU * f / sr;
        let (sn, cs) = w.sin_cos();
        let alpha = sn / std::f64::consts::SQRT_2; // Q = 1/sqrt(2)
        let a0 = 1.0 + alpha;
        let (b0, b1) = if high { ((1.0 + cs) / 2.0, -(1.0 + cs)) } else { ((1.0 - cs) / 2.0, 1.0 - cs) };
        self.b = [b0 / a0, b1 / a0, b0 / a0];
        self.a = [-2.0 * cs / a0, (1.0 - alpha) / a0];
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    pub fn clear(&mut self) {
        self.s = [[0.0; 2]; 2];
    }

    /// One sample of each channel. Each lane is the single-channel recursion, operation for
    /// operation.
    #[inline]
    pub fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        if !self.on {
            return x;
        }
        let (b, a) = (self.b, self.a);
        let [s0, s1] = self.s;
        let y: [f64; 2] = std::array::from_fn(|c| b[0] * x[c] + s0[c]);
        let n0: [f64; 2] = std::array::from_fn(|c| b[1] * x[c] - a[0] * y[c] + s1[c]);
        let n1: [f64; 2] = std::array::from_fn(|c| b[2] * x[c] - a[1] * y[c]);
        self.s = [n0.map(|v| if v.abs() < 1.0e-30 { 0.0 } else { v }), n1.map(|v| if v.abs() < 1.0e-30 { 0.0 } else { v })];
        y
    }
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

/// Reads the true peak: the largest magnitude among each sample and the seven values an 8x
/// windowed-sinc reconstruction (64 taps per phase, Kaiser window) puts between it and the
/// next sample.
///
/// A reconstructed value is the sum over the 64 newest samples of sample times tap, added in
/// tap order from zero, in single precision, the product rounded before the addition. The sums
/// are worked out four output samples at a time: one lane per sample, every lane in that
/// order, so each is the value a sum on its own gives.
pub struct TruePeak {
    /// The taps by tap index, then by phase (the eighth entry is padding, zero).
    ht: [[f32; 8]; TP_TAPS],
    /// 1.0001 times the largest sum of tap magnitudes of a phase.
    bound: f64,
    line: [f32; TP_LINE],
    /// Where the next sample goes in `line`; the 63 before it are the history.
    wp: usize,
    /// How many of the newest samples in a row are too small to reach `ceiling` (see `block`).
    quiet: u32,
    ceiling: f32,
}

impl Default for TruePeak {
    fn default() -> Self {
        Self::new()
    }
}

/// Four consecutive windows against the seven phases: `out[phase][k]` is the reconstructed
/// value of the window that starts `k` samples into `w`. One lane per window.
#[inline(always)]
fn rows4(ht: &[[f32; 8]; TP_TAPS], w: &[f32; TP_TAPS + 3]) -> [[f32; 4]; OVERSAMPLE - 1] {
    let mut acc = [F4::splat(0.0); OVERSAMPLE - 1];
    for (j, h) in ht.iter().enumerate() {
        let Some(x) = w.get(j..).and_then(|s| s.first_chunk::<4>()) else { break };
        let x = F4::load(x);
        for (a, hr) in acc.iter_mut().zip(h) {
            *a = a.mac(x, F4::splat(*hr));
        }
    }
    acc.map(F4::get)
}

/// One window against the seven phases, one lane per phase (the eighth lane is padding).
#[inline(always)]
fn rows1(ht: &[[f32; 8]; TP_TAPS], w: &[f32; TP_TAPS]) -> [f32; 8] {
    let (mut lo, mut hi) = (F4::splat(0.0), F4::splat(0.0));
    for (h, x) in ht.iter().zip(w) {
        let (Some(a), Some(b)) = (h.first_chunk::<4>(), h.last_chunk::<4>()) else { break };
        lo = lo.mac(F4::splat(*x), F4::load(a));
        hi = hi.mac(F4::splat(*x), F4::load(b));
    }
    let (lo, hi) = (lo.get(), hi.get());
    [lo[0], lo[1], lo[2], lo[3], hi[0], hi[1], hi[2], hi[3]]
}

impl TruePeak {
    pub fn new() -> Self {
        let mut h = [[0.0f32; TP_TAPS]; OVERSAMPLE - 1];
        for (p, row) in h.iter_mut().enumerate() {
            let frac = (p + 1) as f64 / OVERSAMPLE as f64;
            let mut sum = 0.0;
            let mut tmp = [0.0f64; TP_TAPS];
            for (j, t) in tmp.iter_mut().enumerate() {
                // slot j holds x[n - 63 + j]; the wanted instant is n - 32 + frac
                let a = (TP_DELAY - 1) as f64 - j as f64 + frac;
                let s = if a.abs() < 1.0e-12 { 1.0 } else { (std::f64::consts::PI * a).sin() / (std::f64::consts::PI * a) };
                let u = a / TP_DELAY as f64;
                let w = if u.abs() < 1.0 { bessel_i0(TP_KAISER_BETA * (1.0 - u * u).sqrt()) / bessel_i0(TP_KAISER_BETA) } else { 0.0 };
                *t = s * w;
                sum += *t;
            }
            for (o, t) in row.iter_mut().zip(tmp.iter()) {
                *o = (*t / sum) as f32;
            }
        }
        let mut ht = [[0.0f32; 8]; TP_TAPS];
        let mut most = 0.0f64;
        for (p, row) in h.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                ht[j][p] = *v;
            }
            most = most.max(row.iter().map(|v| v.abs() as f64).sum());
        }
        Self { ht, bound: most * 1.0001, line: [0.0; TP_LINE], wp: TP_TAPS - 1, quiet: TP_TAPS as u32, ceiling: 0.0 }
    }

    pub fn clear(&mut self) {
        self.line = [0.0; TP_LINE];
        self.wp = TP_TAPS - 1;
        // a history of zeros can reach no ceiling
        self.quiet = TP_TAPS as u32;
    }

    /// Takes up to `CHUNK` samples. Writes to `d` each sample from `TP_DELAY` samples before,
    /// and to `pk` the peak of it: its magnitude, and with `true_peak` the largest magnitude of
    /// it and the seven reconstructed values after it wherever that can be above `ceiling`.
    ///
    /// Where it cannot, the reconstruction is not worked out: a reconstructed value is at most
    /// the largest magnitude in its 64-sample window times the sum of the tap magnitudes of its
    /// phase (times `(1 + 2^-24)^64` for the rounding of the single-precision sum, far inside
    /// the 1.0001 of `bound`). While that product stays under `ceiling` for the whole window,
    /// the true peak is under `ceiling` too, and the caller only asks whether it is above.
    #[inline]
    pub fn block(&mut self, x: &[f32], true_peak: bool, ceiling: f32, d: &mut [f32], pk: &mut [f32]) {
        let n = x.len().min(CHUNK).min(d.len()).min(pk.len());
        if self.wp + n + 3 > TP_LINE {
            self.line.copy_within(self.wp - (TP_TAPS - 1)..self.wp, 0);
            self.wp = TP_TAPS - 1;
        }
        let p0 = self.wp;
        let Some(dst) = self.line.get_mut(p0..p0 + n) else { return };
        dst.copy_from_slice(&x[..n]);
        self.wp = p0 + n;
        if let Some(old) = self.line.get(p0 - TP_DELAY..p0 - TP_DELAY + n) {
            for ((o, m), v) in d.iter_mut().zip(pk.iter_mut()).zip(old) {
                *o = *v;
                *m = v.abs();
            }
        }
        if ceiling != self.ceiling {
            // the count below was taken against another ceiling
            self.ceiling = ceiling;
            self.quiet = 0;
        }
        let limit = ceiling as f64;
        let mut need = [false; CHUNK];
        let mut q = self.quiet;
        for (f, v) in need.iter_mut().zip(&x[..n]) {
            q = if (v.abs() as f64) * self.bound < limit { q.saturating_add(1) } else { 0 };
            *f = q < TP_TAPS as u32;
        }
        self.quiet = q;
        if !true_peak {
            return;
        }
        let mut i = 0;
        while i < n {
            // the window of the sample at p0 + i starts 63 before it
            let Some(from) = self.line.get(p0 + i - (TP_TAPS - 1)..) else { return };
            if i + 4 <= n {
                if need[i] | need[i + 1] | need[i + 2] | need[i + 3] {
                    let Some(w) = from.first_chunk::<{ TP_TAPS + 3 }>() else { return };
                    let acc = rows4(&self.ht, w);
                    for row in &acc {
                        for (m, v) in pk[i..i + 4].iter_mut().zip(row) {
                            *m = m.max(v.abs());
                        }
                    }
                }
                i += 4;
            } else {
                if need[i] {
                    let Some(w) = from.first_chunk::<TP_TAPS>() else { return };
                    let acc = rows1(&self.ht, w);
                    for v in &acc[..OVERSAMPLE - 1] {
                        pk[i] = pk[i].max(v.abs());
                    }
                }
                i += 1;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------

/// Stereo-linked look-ahead peak limiter with a hard ceiling.
///
/// Wanted gain per sample `t = min(1, ceiling / peak)`; minimum of `t` over `w + 1` samples;
/// an exponential release that never rises above that minimum; a `w`-sample moving average;
/// applied to the signal delayed by `w - 1`. Every averaged term is at most the gain the
/// delayed sample needs, so no sample (or 8x reconstructed value, in true-peak mode) exceeds
/// the ceiling. The delay is the same whether the limiter is engaged or not.
pub struct Limiter {
    tp: [TruePeak; 2],
    dl: [Delay; 2],
    smin: SlideMax,
    ring: Vec<f64>,
    pos: usize,
    sum: f64,
    rel: f64,
    w: usize,
    krel: f64,
    ones: u32,
    /// Scratch of `process_block`: delayed left and right, peak of left and right.
    work: [[f32; CHUNK]; 4],
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            tp: [TruePeak::new(), TruePeak::new()],
            dl: [Delay::default(), Delay::default()],
            smin: SlideMax::default(),
            ring: Vec::new(),
            pos: 0,
            sum: 0.0,
            rel: 0.0,
            w: 0,
            krel: 0.0,
            ones: 0,
            work: [[0.0; CHUNK]; 4],
        }
    }
}

impl Limiter {
    pub fn alloc(&mut self, w: usize, krel: f64) {
        let w = w.max(2);
        self.w = w;
        self.krel = krel;
        let len = (w + 2).next_power_of_two();
        self.dl[0].alloc(len);
        self.dl[1].alloc(len);
        self.smin.alloc(w + 4);
        self.ring = vec![1.0; len];
        self.clear();
    }

    pub fn clear(&mut self) {
        self.tp[0].clear();
        self.tp[1].clear();
        self.dl[0].clear();
        self.dl[1].clear();
        self.smin.clear();
        self.ring.iter_mut().for_each(|v| *v = 1.0);
        self.pos = 0;
        self.sum = self.w as f64;
        self.rel = 1.0;
        self.ones = u32::MAX;
    }

    /// Samples of delay through the limiter.
    pub fn delay(&self) -> usize {
        TP_DELAY + self.w.max(1) - 1
    }

    /// Limits the pair in place and returns the lowest gain applied. With `on = false` the
    /// signal is only delayed (gain 1).
    #[inline]
    pub fn process_block(&mut self, left: &mut [f32], right: &mut [f32], ceiling: f32, true_peak: bool, on: bool) -> f32 {
        let mut lowest = 1.0f32;
        let len = self.ring.len();
        if len == 0 {
            return lowest;
        }
        // the mask comes from the length, so no index below can be out of range
        let mask = len - 1;
        let w = self.w;
        for (cl, cr) in left.chunks_mut(CHUNK).zip(right.chunks_mut(CHUNK)) {
            let n = cl.len().min(cr.len());
            let [dl, dr, pa, pb] = &mut self.work;
            self.tp[0].block(cl, true_peak && on, ceiling, &mut dl[..n], &mut pa[..n]);
            self.tp[1].block(cr, true_peak && on, ceiling, &mut dr[..n], &mut pb[..n]);
            let (mut rel, mut sum, mut pos, mut ones) = (self.rel, self.sum, self.pos, self.ones);
            for i in 0..n {
                let pk = pa[i].max(pb[i]);
                let t = if on && pk > ceiling { (ceiling / pk) as f64 } else { 1.0 };
                let m = -self.smin.push(-t, w + 1);
                rel = m.min(rel + (1.0 - rel) * self.krel);
                let p = pos & mask;
                let old = self.ring[p.wrapping_sub(w) & mask];
                self.ring[p] = rel;
                pos = (p + 1) & mask;
                sum += rel - old;
                if rel == 1.0 {
                    ones = ones.saturating_add(1);
                    if ones as usize >= w {
                        // the whole average window is 1: remove rounding drift, unity is exact
                        sum = w as f64;
                    }
                } else {
                    ones = 0;
                }
                let g = ((sum / w as f64) as f32).clamp(0.0, 1.0);
                let mut yl = self.dl[0].push(dl[i], w - 1) * g;
                let mut yr = self.dl[1].push(dr[i], w - 1) * g;
                if on {
                    // rounding guard only: by construction the samples are already within the ceiling
                    yl = yl.clamp(-ceiling, ceiling);
                    yr = yr.clamp(-ceiling, ceiling);
                }
                cl[i] = yl;
                cr[i] = yr;
                lowest = lowest.min(g);
            }
            (self.rel, self.sum, self.pos, self.ones) = (rel, sum, pos, ones);
        }
        lowest
    }
}
