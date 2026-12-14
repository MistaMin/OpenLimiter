//! Building blocks: delay line, sliding maximum, level follower, key filter, true-peak reader
//! and the ceiling limiter. Everything is allocated once (`alloc`) and then runs without
//! allocation; ring sizes are powers of two and every index is masked.

/// Taps per phase of the 8x reconstruction filter.
const TP_TAPS: usize = 64;
/// Delay in samples between a sample going into the true-peak reader and coming out.
pub const TP_DELAY: usize = 32;
/// Kaiser window shape of the reconstruction kernel.
const TP_KAISER_BETA: f64 = 8.0;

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
    /// Samples stored since the ring was last zeroed, up to its length: the slots before them
    /// read as 0 (`begin`). `clear` zeroes the whole ring, as 5334247 does, so that the first
    /// block after a reset has nothing to zero.
    valid: usize,
}

impl Delay {
    pub fn alloc(&mut self, len: usize) {
        let len = len.max(2).next_power_of_two();
        self.buf = vec![0.0; len];
        self.mask = len - 1;
        self.clear();
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
        self.valid = self.buf.len();
    }

    /// Stores `x` and returns the sample from `d` samples ago (`d = 0` returns `x`).
    #[inline]
    pub fn push(&mut self, x: f32, d: usize) -> f32 {
        if self.buf.is_empty() {
            return x;
        }
        let m = self.mask;
        self.buf[self.pos & m] = x;
        let r = self.buf[(self.pos + m + 1 - (d & m)) & m];
        self.pos = (self.pos + 1) & m;
        r
    }

    /// Before `n` calls of `push` with the delay `d`: zeroes the slots they read that were not
    /// stored since `clear` (at most `n`), and counts the `n` as stored. A ring that is full
    /// costs one comparison.
    #[inline]
    pub fn begin(&mut self, d: usize, n: usize) {
        let len = self.buf.len();
        if self.valid >= len {
            return;
        }
        let m = self.mask;
        let d = d & m;
        // Push `i` reads the slot `d - i` behind `pos`: stored since `clear` when that is at
        // most `valid`, or in this block when it is not behind `pos` at all.
        for i in 0..d.saturating_sub(self.valid).min(n) {
            self.buf[(self.pos + len - d + i) & m] = 0.0;
        }
        self.valid = (self.valid + n).min(len);
    }
}

// ---------------------------------------------------------------------------------------------

/// Maximum over the last `window` values: the dynamics crate's.
pub use dynamics::parts::{SlideMax, CHUNK};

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

/// Second-order Butterworth high- or low-pass (transposed direct form II, f64), or a wire.
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    /// The two states, each for both channels side by side.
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

    pub fn clear(&mut self) {
        self.s = [[0.0; 2]; 2];
    }

    /// One sample of each channel, side by side: each lane is the single-channel recursion,
    /// operation for operation.
    #[inline]
    pub fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        if !self.on {
            return x;
        }
        let (b, a, [s0, s1]) = (self.b, self.a, self.s);
        let y: [f64; 2] = std::array::from_fn(|c| b[0] * x[c] + s0[c]);
        let n0: [f64; 2] = std::array::from_fn(|c| b[1] * x[c] - a[0] * y[c] + s1[c]);
        let n1: [f64; 2] = std::array::from_fn(|c| b[2] * x[c] - a[1] * y[c]);
        let flush = |v: f64| if v.abs() < 1.0e-30 { 0.0 } else { v };
        self.s = [n0.map(flush), n1.map(flush)];
        y
    }
}

// ---------------------------------------------------------------------------------------------

/// Reads the true peak: the largest magnitude among each sample and the seven values an 8x
/// windowed-sinc reconstruction (64 taps per phase, Kaiser window) puts between it and the
/// next sample.
pub struct TruePeak {
    h: [[f32; TP_TAPS]; OVERSAMPLE - 1],
    /// `h` by tap, the phases side by side (and a zero, for whole lanes).
    ht: [[f32; 8]; TP_TAPS],
    /// The largest sum of a phase's tap magnitudes, with a margin for 64 roundings.
    reach: f64,
    buf: [f32; 2 * TP_TAPS],
    pos: usize,
}

impl Default for TruePeak {
    fn default() -> Self {
        Self::new()
    }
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
        for (p, row) in h.iter().enumerate() {
            for (j, &v) in row.iter().enumerate() {
                ht[j][p] = v;
            }
        }
        // Each step rounds by at most 2^-24 of its size: 64 of them are under 4e-6.
        let reach = h.iter().map(|row| row.iter().map(|v| v.abs() as f64).sum::<f64>()).fold(0.0, f64::max) * (1.0 + 1.0e-4);
        Self { h, ht, reach, buf: [0.0; 2 * TP_TAPS], pos: 0 }
    }

    pub fn clear(&mut self) {
        self.buf = [0.0; 2 * TP_TAPS];
        self.pos = 0;
    }

    /// Stores `x`; returns the sample from `TP_DELAY` samples ago and the largest magnitude of
    /// it and the seven reconstructed values after it (with `true_peak = false`, its magnitude).
    #[inline]
    pub fn push(&mut self, x: f32, true_peak: bool) -> (f32, f32) {
        let p = self.pos & (TP_TAPS - 1);
        self.buf[p] = x;
        self.buf[p + TP_TAPS] = x;
        self.pos = (p + 1) & (TP_TAPS - 1);
        let d = self.buf[self.pos + TP_TAPS - 1 - TP_DELAY];
        let mut pk = d.abs();
        if true_peak {
            let w = &self.buf[self.pos..self.pos + TP_TAPS];
            for row in self.h.iter() {
                let mut v = 0.0f32;
                for j in 0..TP_TAPS {
                    v += w[j] * row[j];
                }
                pk = pk.max(v.abs());
            }
        }
        (d, pk)
    }

    /// `push` for each sample of `x` in turn: the delayed samples into `d`, the largest
    /// magnitudes into `pk`. Eight samples' 64-tap sums run side by side (`rows`), each lane
    /// `push`'s sum in `push`'s order, so each lane is `push`'s value to the last bit. When no
    /// reconstructed value of a group of eight can reach `below` (the largest magnitude it
    /// reads times the largest sum of tap magnitudes, with a margin for the rounding of 64
    /// steps, is under it), its sums are not taken and `pk` is the sample's own magnitude: that
    /// is over `below` exactly when the full peak is, and is the full peak then.
    pub fn push_block(&mut self, x: &[f32], true_peak: bool, below: f32, d: &mut [f32], pk: &mut [f32]) {
        let len = x.len().min(CHUNK);
        // The 63 samples before the part, oldest first, then the part, then lanes' spare room.
        let mut lin = [0.0f32; TP_TAPS - 1 + CHUNK + 3];
        lin[..TP_TAPS - 1].copy_from_slice(&self.buf[self.pos + 1..self.pos + TP_TAPS]);
        lin[TP_TAPS - 1..TP_TAPS - 1 + len].copy_from_slice(&x[..len]);
        for &v in &x[..len] {
            let p = self.pos;
            self.buf[p] = v;
            self.buf[p + TP_TAPS] = v;
            self.pos = (p + 1) & (TP_TAPS - 1);
        }
        for (i, (d, pk)) in d[..len].iter_mut().zip(&mut pk[..len]).enumerate() {
            *d = lin[i + TP_TAPS - 1 - TP_DELAY];
            *pk = d.abs();
        }
        if !true_peak {
            return;
        }
        let mut sums = [[0.0f32; 8]; rows::PHASES];
        for i0 in (0..len).step_by(8) {
            let Ok(x) = <&[f32; rows::SPAN]>::try_from(&lin[i0..i0 + rows::SPAN]) else {
                break;
            };
            let (mut top, mut nan) = (0.0f32, false);
            for v in &x[..TP_TAPS - 1 + (len - i0).min(8)] {
                top = top.max(v.abs());
                nan |= v.is_nan();
            }
            if !nan && (top as f64) * self.reach + 1.0e-30 < below as f64 {
                continue;
            }
            rows::run(&self.ht, x, &mut sums);
            for (l, pk) in pk[i0..len.min(i0 + 8)].iter_mut().enumerate() {
                for sum in &sums {
                    *pk = pk.max(sum[l].abs());
                }
            }
        }
    }
}

/// The seven phase sums of the true-peak reader for eight neighbouring samples, as lanes: lane
/// `l` of phase `p` is `push`'s sum for sample `l`, one chain over the 64 taps in tap order,
/// product then addition (never fused), so every sum is the same bits. Eight samples make
/// fourteen independent chains, enough to keep the adders busy.
mod rows {
    use super::{OVERSAMPLE, TP_TAPS};

    pub const PHASES: usize = OVERSAMPLE - 1;
    /// Samples read for eight sums: the 63 before the first and the eight.
    pub const SPAN: usize = TP_TAPS - 1 + 8;
    /// Phase sums by phase, then sample.
    pub type Sums = [[f32; 8]; PHASES];

    #[cfg(target_arch = "aarch64")]
    #[inline]
    #[allow(unsafe_code)]
    pub fn run(ht: &[[f32; 8]; TP_TAPS], x: &[f32; SPAN], out: &mut Sums) {
        use core::arch::aarch64::*;
        // SAFETY: NEON is part of every aarch64 target Rust builds for. The loads of `x` start
        // at `j` and `j + 4` for `j` under 64 and read four values: they end at most at 71, the
        // length of `x`. The loads of a tap row read its eight values; each store writes the
        // eight values of one row of `out`.
        unsafe {
            let mut a = [vdupq_n_f32(0.0); PHASES];
            let mut b = [vdupq_n_f32(0.0); PHASES];
            for (j, h) in ht.iter().enumerate() {
                let xa = vld1q_f32(x.as_ptr().add(j));
                let xb = vld1q_f32(x.as_ptr().add(j + 4));
                let h0 = vld1q_f32(h.as_ptr());
                let h1 = vld1q_f32(h.as_ptr().add(4));
                macro_rules! phase {
                    ($p:literal, $h:ident, $lane:literal) => {
                        a[$p] = vaddq_f32(a[$p], vmulq_laneq_f32::<$lane>(xa, $h));
                        b[$p] = vaddq_f32(b[$p], vmulq_laneq_f32::<$lane>(xb, $h));
                    };
                }
                phase!(0, h0, 0);
                phase!(1, h0, 1);
                phase!(2, h0, 2);
                phase!(3, h0, 3);
                phase!(4, h1, 0);
                phase!(5, h1, 1);
                phase!(6, h1, 2);
            }
            for p in 0..PHASES {
                vst1q_f32(out[p].as_mut_ptr(), a[p]);
                vst1q_f32(out[p].as_mut_ptr().add(4), b[p]);
            }
        }
    }

    #[cfg(not(target_arch = "aarch64"))]
    #[inline]
    pub fn run(ht: &[[f32; 8]; TP_TAPS], x: &[f32; SPAN], out: &mut Sums) {
        *out = [[0.0; 8]; PHASES];
        for (j, h) in ht.iter().enumerate() {
            for (acc, &h) in out.iter_mut().zip(h) {
                for (l, a) in acc.iter_mut().enumerate() {
                    *a += x[j + l] * h;
                }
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
#[derive(Default)]
pub struct Limiter {
    tp: [TruePeak; 2],
    dl: [Delay; 2],
    smin: SlideMax,
    ring: Vec<f64>,
    mask: usize,
    pos: usize,
    /// Gains stored since the ring was last set to 1, up to its length: the slots before them
    /// read as 1 (`begin`). `clear` sets the whole ring, as 5334247 does.
    valid: usize,
    sum: f64,
    rel: f64,
    w: usize,
    krel: f64,
    ones: u32,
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
        self.mask = len - 1;
        self.clear();
    }

    pub fn clear(&mut self) {
        self.tp[0].clear();
        self.tp[1].clear();
        self.dl[0].clear();
        self.dl[1].clear();
        self.smin.clear();
        self.ring.fill(1.0);
        self.pos = 0;
        self.valid = self.ring.len();
        self.sum = self.w as f64;
        self.rel = 1.0;
        self.ones = u32::MAX;
    }

    /// Before `n` calls of `process`: writes 1 into the slots of the gain ring they read that
    /// were not stored since `clear`, and the same for the delay lines (see `Delay::begin`).
    #[inline]
    pub fn begin(&mut self, n: usize) {
        self.dl[0].begin(self.w.wrapping_sub(1), n);
        self.dl[1].begin(self.w.wrapping_sub(1), n);
        let len = self.ring.len();
        if self.valid >= len {
            return;
        }
        // Call `i` reads the slot `w - i` behind `pos`, before it stores.
        for i in 0..self.w.saturating_sub(self.valid).min(n) {
            self.ring[(self.pos + len - self.w + i) & self.mask] = 1.0;
        }
        self.valid = (self.valid + n).min(len);
    }

    /// Samples of delay through the limiter.
    pub fn delay(&self) -> usize {
        TP_DELAY + self.w.max(1) - 1
    }

    /// Returns the limited pair and the gain applied. With `on = false` the signal is only
    /// delayed (gain 1).
    #[inline]
    pub fn process(&mut self, l: f32, r: f32, ceiling: f32, true_peak: bool, on: bool) -> (f32, f32, f32) {
        if self.ring.is_empty() {
            return (l, r, 1.0);
        }
        let (dl, pa) = self.tp[0].push(l, true_peak && on);
        let (dr, pb) = self.tp[1].push(r, true_peak && on);
        let pk = pa.max(pb);
        let t = if on && pk > ceiling { (ceiling / pk) as f64 } else { 1.0 };
        let m = -self.smin.push(-t, self.w + 1);
        self.rel = m.min(self.rel + (1.0 - self.rel) * self.krel);
        let old = self.ring[(self.pos + self.mask + 1 - self.w) & self.mask];
        self.ring[self.pos & self.mask] = self.rel;
        self.pos = (self.pos + 1) & self.mask;
        self.sum += self.rel - old;
        if self.rel == 1.0 {
            self.ones = self.ones.saturating_add(1);
            if self.ones as usize >= self.w {
                // the whole average window is 1: remove rounding drift, unity is exact
                self.sum = self.w as f64;
            }
        } else {
            self.ones = 0;
        }
        let g = ((self.sum / self.w as f64) as f32).clamp(0.0, 1.0);
        let mut yl = self.dl[0].push(dl, self.w - 1) * g;
        let mut yr = self.dl[1].push(dr, self.w - 1) * g;
        if on {
            // rounding guard only: by construction the samples are already within the ceiling
            yl = yl.clamp(-ceiling, ceiling);
            yr = yr.clamp(-ceiling, ceiling);
        }
        (yl, yr, g)
    }

    /// `process` for each pair of `l`/`r` in turn, in place, the gains applied into `g`: the
    /// true-peak readers and the window's minimum by blocks, the release and the average
    /// sample by sample as `process` has them.
    pub fn process_block(&mut self, l: &mut [f32], r: &mut [f32], g: &mut [f32], ceiling: f32, true_peak: bool, on: bool) {
        let n = l.len().min(r.len()).min(g.len()).min(CHUNK);
        if self.ring.is_empty() {
            g[..n].fill(1.0);
            return;
        }
        let tp = true_peak && on;
        let (mut dl, mut pa, mut dr, mut pb) = ([0.0f32; CHUNK], [0.0f32; CHUNK], [0.0f32; CHUNK], [0.0f32; CHUNK]);
        self.tp[0].push_block(&l[..n], tp, ceiling, &mut dl[..n], &mut pa[..n]);
        self.tp[1].push_block(&r[..n], tp, ceiling, &mut dr[..n], &mut pb[..n]);
        let mut t = [0.0f64; CHUNK];
        for ((t, &pa), &pb) in t[..n].iter_mut().zip(&pa[..n]).zip(&pb[..n]) {
            let pk = pa.max(pb);
            *t = -(if on && pk > ceiling { (ceiling / pk) as f64 } else { 1.0 });
        }
        self.smin.push_block(&mut t[..n], self.w + 1);
        for i in 0..n {
            let m = -t[i];
            self.rel = m.min(self.rel + (1.0 - self.rel) * self.krel);
            let old = self.ring[(self.pos + self.mask + 1 - self.w) & self.mask];
            self.ring[self.pos & self.mask] = self.rel;
            self.pos = (self.pos + 1) & self.mask;
            self.sum += self.rel - old;
            if self.rel == 1.0 {
                self.ones = self.ones.saturating_add(1);
                if self.ones as usize >= self.w {
                    self.sum = self.w as f64;
                }
            } else {
                self.ones = 0;
            }
            let gain = ((self.sum / self.w as f64) as f32).clamp(0.0, 1.0);
            let mut yl = self.dl[0].push(dl[i], self.w - 1) * gain;
            let mut yr = self.dl[1].push(dr[i], self.w - 1) * gain;
            if on {
                yl = yl.clamp(-ceiling, ceiling);
                yr = yr.clamp(-ceiling, ceiling);
            }
            (l[i], r[i], g[i]) = (yl, yr, gain);
        }
    }
}

// ---------------------------------------------------------------------------------------------

/// Moving average over the last `len` values (look-ahead ramp). After a hold of the same
/// length it makes a step into a straight ramp that reaches the held value exactly `len - 1`
/// samples later: with an audio delay of `len - 1`, the ramp ends on the onset sample.
/// The running sum is recomputed once per ring turn, so it never drifts.
#[derive(Default)]
pub struct BoxAvg {
    buf: Vec<f64>,
    mask: usize,
    pos: usize,
    len: usize,
    sum: f64,
    turn: usize,
    /// Values stored since the history was last set, up to the ring's length: the slots before
    /// them read as `base` (`begin`). `clear` and `fill` write the whole ring, as 5334247 does,
    /// so that the first block after a reset has nothing to write.
    filled: usize,
    base: f64,
}

impl BoxAvg {
    pub fn alloc(&mut self, len: usize) {
        let cap = len.max(4).next_power_of_two();
        self.buf = vec![0.0; cap];
        self.mask = cap - 1;
        self.clear();
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
        self.filled = self.buf.len();
        self.base = 0.0;
        self.pos = 0;
        self.len = 0;
        self.sum = 0.0;
        self.turn = 0;
    }

    /// Before `n` calls of `push` with the window `len`: writes `base` into the slots they read
    /// that were not stored since the history was set, and counts the `n` as stored. A ring
    /// that is full costs one comparison.
    #[inline]
    pub fn begin(&mut self, len: usize, n: usize) {
        let cap = self.buf.len();
        if self.filled >= cap {
            return;
        }
        let m = self.mask;
        let len = len.min(m);
        if len > 1 {
            // Push `i` reads the slot `len - i` behind `pos`; the first push of a new window
            // adds up all `len - 1` slots behind `pos` (a sum by ring turn comes only after a
            // full turn of pushes, when nothing is unstored).
            let newest = if len != self.len { self.filled + 1 } else { (len - n.min(len)).max(self.filled) + 1 };
            for k in newest..=len {
                self.buf[(self.pos + cap - k) & m] = self.base;
            }
        }
        self.filled = (self.filled + n).min(cap);
    }

    #[inline]
    pub fn push(&mut self, v: f64, len: usize) -> f64 {
        if self.buf.is_empty() || len <= 1 {
            if !self.buf.is_empty() {
                self.buf[self.pos] = v;
                self.pos = (self.pos + 1) & self.mask;
                self.len = 0;
            }
            return v;
        }
        let m = self.mask;
        let len = len.min(m);
        self.buf[self.pos] = v;
        self.turn += 1;
        if len != self.len || self.turn > m {
            self.len = len;
            self.turn = 0;
            self.sum = (0..len).map(|k| self.buf[(self.pos + m + 1 - k) & m]).sum();
        } else {
            self.sum += v - self.buf[(self.pos + m + 1 - len) & m];
        }
        self.pos = (self.pos + 1) & m;
        self.sum / len as f64
    }
}

