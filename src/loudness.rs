//! From RadarVU (`dsp/src/loudness.rs`), the owner's own verified engine, changed here only for
//! speed: every result is the same to the bit (see "Speed" below).
#![allow(dead_code)]

//! Loudness: ITU-R BS.1770-5 K-weighting, gating and true peak, with the EBU Tech 3341 time scales
//! (momentary 0.4 s, short-term 3 s) and the EBU Tech 3342 loudness range.
//!
//! Energy is kept in 1 ms sub-blocks, so every window is a sliding rectangular window and the
//! 400 ms gating blocks (75 % overlap, one every 100 ms) are exact at any sample rate.
//! A mono input is one channel with weight 1, as BS.1770 defines it. Stereo is L + R, both weight 1.
//!
//! This engine is the verified implementation shared with ArcVu; the EBU 3341/3342 calibration
//! tests live at the bottom and must not be weakened.
//!
//! Speed (OpenLimiter): frames are processed a block at a time (`process_block`), with the same
//! arithmetic in the same order as one frame at a time, so every reading is the same to the bit.
//! Stereo runs both channels in the two lanes of one f64 vector on aarch64 (a multiply, then an
//! add: never a fused multiply-add, which rounds once instead of twice). Maxima are gathered over
//! a block before they reach `tp_max` and `sample_max`: a maximum of values that are never NaN or
//! -0 (absolute values, a running maximum that starts at 0) does not depend on the order. The
//! gated statistics skip histogram bins that were never filled: they hold +0.0, and adding +0.0 to
//! a sum that is never -0 changes no bit. Adds that can meet two NaNs keep the reference build's
//! operand order (`add_first`), so the NaN that survives is the same too.

pub const FLOOR: f32 = -200.0;
const RING: usize = 30_008;
const BINS: usize = 10_000; // 0.01 LU steps from -70 to +30 LUFS
const BIN_LU: f64 = 0.01;
const ABS_GATE: f64 = -70.0;
const OFFSET: f64 = -0.691;
/// Frames per inner run of `process_block` (the true-peak filter's history plus this many sit on the stack).
const CHUNK: usize = 64;
/// Taps of the true-peak filter, and the history it needs before a frame.
const TP_TAPS: usize = 12;
const TP_HIST: usize = TP_TAPS - 1;

/// `a + b` with `a` as the first operand of the machine add, whatever the compiler would prefer:
/// where both are NaN the result is `a`'s NaN (quieted), except on aarch64 where `b` is a
/// signalling NaN and `a` a quiet one: `fadd` then returns `b`'s (quieted), as the reference's
/// adds, the same instruction, do. Plain `+` is commutative to the compiler, which then picks
/// either NaN. Equal to `a + b` in every other bit.
#[inline(always)]
pub(crate) fn add_first(a: f64, b: f64) -> f64 {
    #[cfg(target_arch = "aarch64")]
    {
        let r: f64;
        // SAFETY: one scalar add on registers; no memory, stack or flags touched.
        unsafe { core::arch::asm!("fadd {r:d}, {a:d}, {b:d}", r = lateout(vreg) r, a = in(vreg) a, b = in(vreg) b, options(pure, nomem, nostack, preserves_flags)) };
        r
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut r = a;
        // SAFETY: one SSE2 scalar add on registers (SSE2 is part of every x86_64 target); no
        // memory, stack or flags touched.
        unsafe { core::arch::asm!("addsd {r}, {b}", r = inout(xmm_reg) r, b = in(xmm_reg) b, options(pure, nomem, nostack, preserves_flags)) };
        r
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        a + b
    }
}

/// Where two NaNs meet in one of the meter's adds, the result is the NaN the reference build
/// kept, and its code had reordered some adds: optimised, the biquads' `z1` took `z2` first on
/// aarch64 and the sub-block sum took the frame's energy first; unoptimised on x86_64, the
/// compound adds (`x += e`) took `e` first. Other unoptimised builds keep the source's order.
const Z2_FIRST: bool = cfg!(all(not(debug_assertions), target_arch = "aarch64"));
const ENERGY_FIRST: bool = cfg!(any(not(debug_assertions), target_arch = "x86_64"));
const SQUARE_FIRST: bool = cfg!(all(debug_assertions, target_arch = "x86_64"));

#[derive(Clone, Copy, Default)]
struct Biquad { b0: f64, b1: f64, b2: f64, a1: f64, a2: f64, z1: f64, z2: f64 }

impl Biquad {
    fn run(&mut self, x: f64) -> f64 {
        let y = add_first(self.b0 * x, self.z1);
        let d = self.b1 * x - self.a1 * y;
        self.z1 = if Z2_FIRST { add_first(self.z2, d) } else { add_first(d, self.z2) };
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Stage 1 (head shelf) and stage 2 (RLB high-pass). At 48 kHz these are the BS.1770 Table 1 and 2
/// values; other rates keep the same frequency response through the analogue prototype.
pub fn k_weighting(sr: f64) -> ([f64; 5], [f64; 5]) {
    if (sr - 48_000.0).abs() < 0.5 {
        return ([1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585],
                [1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621]);
    }
    let (f0, g, q) = (1681.974450955533_f64, 3.999843853973347_f64, 0.7071752369554196_f64);
    let k = (std::f64::consts::PI * f0 / sr).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let s1 = [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0,
              2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
    let (f0, q) = (38.13547087602444_f64, 0.5003270373238773_f64);
    let k = (std::f64::consts::PI * f0 / sr).tan();
    let a0 = 1.0 + k / q + k * k;
    let s2 = [1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
    (s1, s2)
}

fn biquad(c: [f64; 5]) -> Biquad { Biquad { b0: c[0], b1: c[1], b2: c[2], a1: c[3], a2: c[4], z1: 0.0, z2: 0.0 } }

/// BS.1770-5 Annex 2, 4x interpolating FIR, 12 taps per phase (rows are taps, columns are phases).
const TP_FIR: [[f64; 4]; 12] = [
    [0.0017089843750, -0.0291748046875, -0.0189208984375, -0.0083007812500],
    [0.0109863281250, 0.0292968750000, 0.0330810546875, 0.0148925781250],
    [-0.0196533203125, -0.0517578125000, -0.0582275390625, -0.0266113281250],
    [0.0332031250000, 0.0891113281250, 0.1015625000000, 0.0476074218750],
    [-0.0594482421875, -0.1665039062500, -0.2003173828125, -0.1022949218750],
    [0.1373291015625, 0.4650878906250, 0.7797851562500, 0.9721679687500],
    [0.9721679687500, 0.7797851562500, 0.4650878906250, 0.1373291015625],
    [-0.1022949218750, -0.2003173828125, -0.1665039062500, -0.0594482421875],
    [0.0476074218750, 0.1015625000000, 0.0891113281250, 0.0332031250000],
    [-0.0266113281250, -0.0582275390625, -0.0517578125000, -0.0196533203125],
    [0.0148925781250, 0.0330810546875, 0.0292968750000, 0.0109863281250],
    [-0.0083007812500, -0.0189208984375, -0.0291748046875, 0.0017089843750],
];

/// Counts and energies of block loudness values in 0.01 LU bins, for the gated statistics.
/// `lo..hi` covers every bin filled since the last clear (empty: `lo == hi`); the bins outside
/// are zero, so the sums skip them.
struct Histogram { count: Vec<u32>, energy: Vec<f64>, lo: usize, hi: usize }

impl Histogram {
    fn new() -> Self { Self { count: vec![0; BINS], energy: vec![0.0; BINS], lo: 0, hi: 0 } }
    fn clear(&mut self) {
        self.count[self.lo..self.hi].iter_mut().for_each(|c| *c = 0);
        self.energy[self.lo..self.hi].iter_mut().for_each(|e| *e = 0.0);
        (self.lo, self.hi) = (0, 0);
    }
    fn add(&mut self, loudness: f64, z: f64) {
        if loudness <= ABS_GATE { return; }
        let i = (((loudness - ABS_GATE) / BIN_LU) as usize).min(BINS - 1);
        self.count[i] += 1;
        self.energy[i] += z;
        (self.lo, self.hi) = if self.lo == self.hi { (i, i + 1) } else { (self.lo.min(i), self.hi.max(i + 1)) };
    }
    /// First bin above the threshold that sits `rel` LU below the absolute-gated mean, or None when empty.
    fn relative_start(&self, rel: f64) -> Option<usize> {
        let (lo, hi) = (self.lo, self.hi);
        let (n, e) = self.count[lo..hi].iter().zip(&self.energy[lo..hi]).fold((0u64, 0.0f64), |a, (c, e)| (a.0 + *c as u64, a.1 + e));
        if n == 0 { return None; }
        let threshold = OFFSET + 10.0 * (e / n as f64).log10() + rel;
        Some((((threshold - ABS_GATE) / BIN_LU).floor() + 1.0).clamp(0.0, BINS as f64) as usize)
    }
    fn integrated(&self) -> Option<f64> {
        let start = self.relative_start(-10.0)?;
        let (from, hi) = (start.max(self.lo), self.hi);
        let (n, e) = (from..hi.max(from)).fold((0u64, 0.0f64), |a, i| (a.0 + self.count[i] as u64, a.1 + self.energy[i]));
        if n == 0 { return None; }
        Some(OFFSET + 10.0 * (e / n as f64).log10())
    }
    fn range(&self) -> Option<f64> {
        let start = self.relative_start(-20.0)?;
        let (from, hi) = (start.max(self.lo), self.hi);
        let n: u64 = self.count[from..hi.max(from)].iter().map(|c| *c as u64).sum();
        if n == 0 { return None; }
        let pick = |percent: f64| -> f64 {
            // Tech 3342 reference: sorted(round((n - 1) * p / 100 + 1)), one-based.
            let rank = (((n - 1) as f64) * percent / 100.0 + 1.0).round() as u64;
            let mut seen = 0u64;
            for i in from..hi.max(from) {
                seen += self.count[i] as u64;
                if seen >= rank { return ABS_GATE + (i as f64 + 0.5) * BIN_LU; }
            }
            ABS_GATE + (BINS as f64) * BIN_LU
        };
        Some(pick(95.0) - pick(10.0))
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Readings {
    pub momentary: f32,
    pub short_term: f32,
    pub sliding: f32,
    pub integrated: f32,
    pub range: f32,
    pub true_peak: f32,
    pub max_momentary: f32,
    pub max_short_term: f32,
    /// 1 once 60 s have been measured since the reset (the range reading is not stable before that).
    pub range_stable: i32,
    /// Seconds measured since the reset.
    pub elapsed: f32,
    /// Highest absolute sample value since the reset, in dBFS.
    pub sample_peak: f32,
}

pub struct Loudness {
    sr: f64,
    stage1: [Biquad; 2],
    stage2: [Biquad; 2],
    tp_hist: [[f64; 24]; 2],
    tp_pos: usize,
    tp_max: f64,
    sample_max: f64,
    /// Whether the true peak and the sample peak are measured (see `set_peaks`).
    peaks: bool,
    ring_e: Vec<f64>,
    ring_n: Vec<u32>,
    n_sub: u64,
    sub_energy: f64,
    sub_start: u64,
    samples: u64,
    edge: f64,
    win: [usize; 3],
    win_e: [f64; 3],
    win_n: [u64; 3],
    integrated_hist: Histogram,
    range_hist: Histogram,
    integrated: f64,
    range: f64,
    max_m: f64,
    max_s: f64,
}

fn db(z: f64) -> f64 { if z < 1.0e-14 { FLOOR as f64 } else { OFFSET + 10.0 * z.log10() } }

/// The K-weighting filters' state, as `[stage 1 L, stage 1 R, stage 2 L, stage 2 R]` of `[z1, z2]`.
pub type KState = [[f64; 2]; 4];

impl Loudness {
    pub fn new(sample_rate: f64) -> Self {
        let mut l = Self {
            sr: 48_000.0, stage1: [Biquad::default(); 2], stage2: [Biquad::default(); 2],
            tp_hist: [[0.0; 24]; 2], tp_pos: 0, tp_max: 0.0, sample_max: 0.0, peaks: true,
            ring_e: vec![0.0; RING], ring_n: vec![0; RING], n_sub: 0, sub_energy: 0.0, sub_start: 0,
            samples: 0, edge: 48.0, win: [400, 3000, 10_000], win_e: [0.0; 3], win_n: [0; 3],
            integrated_hist: Histogram::new(), range_hist: Histogram::new(),
            integrated: FLOOR as f64, range: 0.0, max_m: FLOOR as f64, max_s: FLOOR as f64,
        };
        l.set_sample_rate(sample_rate);
        l
    }

    pub fn set_sample_rate(&mut self, sample_rate: f64) {
        self.sr = sample_rate.clamp(8_000.0, 768_000.0);
        let (s1, s2) = k_weighting(self.sr);
        self.stage1 = [biquad(s1); 2];
        self.stage2 = [biquad(s2); 2];
        self.reset();
    }

    pub fn sample_rate(&self) -> f64 { self.sr }

    /// Off: the true peak and the sample peak are not measured (they read as silence), which saves
    /// most of the work for a meter whose peaks nobody reads. Every other reading is unchanged.
    pub fn set_peaks(&mut self, on: bool) { self.peaks = on; }

    /// The K-weighting coefficients `(stage 1, stage 2)` as `[b0, b1, b2, a1, a2]`.
    pub fn k_coefficients(&self) -> ([f64; 5], [f64; 5]) {
        let c = |b: &Biquad| [b.b0, b.b1, b.b2, b.a1, b.a2];
        (c(&self.stage1[0]), c(&self.stage2[0]))
    }

    /// The K-weighting filters' state now.
    pub fn k_state(&self) -> KState {
        let z = |b: &Biquad| [b.z1, b.z2];
        [z(&self.stage1[0]), z(&self.stage1[1]), z(&self.stage2[0]), z(&self.stage2[1])]
    }

    /// Length of the extra sliding window, 1 to 30 s.
    pub fn set_window(&mut self, seconds: f32) {
        let w = ((seconds.clamp(1.0, 30.0) * 1000.0).round() as usize).min(RING - 8);
        if w == self.win[2] { return; }
        self.win[2] = w;
        let (mut e, mut n) = (0.0, 0u64);
        let have = (self.n_sub as usize).min(w);
        for k in 0..have {
            let i = (self.n_sub as usize - 1 - k) % RING;
            e += self.ring_e[i];
            n += self.ring_n[i] as u64;
        }
        self.win_e[2] = e;
        self.win_n[2] = n;
    }

    pub fn reset(&mut self) {
        for c in 0..2 {
            self.stage1[c].z1 = 0.0; self.stage1[c].z2 = 0.0;
            self.stage2[c].z1 = 0.0; self.stage2[c].z2 = 0.0;
        }
        self.tp_hist = [[0.0; 24]; 2];
        self.tp_max = 0.0;
        self.sample_max = 0.0;
        self.ring_e.iter_mut().for_each(|v| *v = 0.0);
        self.ring_n.iter_mut().for_each(|v| *v = 0);
        self.n_sub = 0; self.sub_energy = 0.0; self.sub_start = 0; self.samples = 0;
        self.edge = self.sr / 1000.0;
        self.win_e = [0.0; 3];
        self.win_n = [0; 3];
        self.integrated_hist.clear();
        self.range_hist.clear();
        self.integrated = FLOOR as f64;
        self.range = 0.0;
        self.max_m = FLOOR as f64;
        self.max_s = FLOOR as f64;
    }

    /// One frame. With `stereo` false only `l` is measured (a mono input, weight 1).
    pub fn process(&mut self, l: f32, r: f32, stereo: bool) {
        self.process_block(&[l], &[r], stereo, None);
    }

    /// Frames `l[i]`, `r[i]`, exactly as `process` one at a time (`r` is not read when `stereo`
    /// is false). With `avg = Some((a, coef))` every frame's K-weighted power `p` also drives the
    /// exponential average `a += (p - a) * coef`: `p` is the sum over both channels, and for a
    /// mono input twice the one channel's (a two-channel meter fed the same signal twice).
    pub fn process_block(&mut self, l: &[f32], r: &[f32], stereo: bool, mut avg: Option<(&mut f64, f64)>) {
        let n = if stereo { l.len().min(r.len()) } else { l.len() };
        let mut i = 0;
        while i < n {
            // Frames up to and with the one that closes the 1 ms sub-block: the first count of
            // frames that is not below `threshold`.
            let threshold = self.edge - 1.0e-9;
            let due = threshold.ceil() - self.samples as f64;
            let m = if due >= 1.0 { due.min(CHUNK as f64) as usize } else { 1 }.min(n - i);
            let (l, r) = (&l[i..i + m], if stereo { &r[i..i + m] } else { &l[i..i + m] });
            let avg = avg.as_mut().map(|(a, c)| (&mut **a, *c));
            match (stereo, self.peaks) {
                #[cfg(target_arch = "aarch64")]
                // SAFETY: NEON is part of every aarch64 target Rust builds for.
                (true, true) => unsafe { simd::stereo::<true>(self, l, r, avg) },
                #[cfg(target_arch = "aarch64")]
                // SAFETY: as above.
                (true, false) => unsafe { simd::stereo::<false>(self, l, r, avg) },
                _ => self.frames(l, r, stereo, avg),
            }
            i += m;
            if self.samples as f64 >= threshold {
                let n = (self.samples - self.sub_start) as u32;
                self.sub_start = self.samples;
                let e = std::mem::take(&mut self.sub_energy);
                self.push(e, n);
                self.edge = (self.n_sub + 1) as f64 * self.sr / 1000.0;
            }
        }
    }

    /// Frames inside one sub-block, one at a time (the reference arithmetic). `r` has `l`'s length.
    fn frames(&mut self, l: &[f32], r: &[f32], stereo: bool, mut avg: Option<(&mut f64, f64)>) {
        let channels = if stereo { 2 } else { 1 };
        for (&l, &r) in l.iter().zip(r) {
            let input = [l as f64, r as f64];
            let mut energy = 0.0;
            for (c, &x) in input.iter().enumerate().take(channels) {
                let y = self.stage2[c].run(self.stage1[c].run(x));
                energy = if SQUARE_FIRST { add_first(y * y, energy) } else { add_first(energy, y * y) };
                if self.peaks {
                    self.sample_max = self.sample_max.max(x.abs());
                    // True peak: the four interpolated phases of the unweighted signal.
                    let h = &mut self.tp_hist[c];
                    h[self.tp_pos] = x;
                    h[self.tp_pos + 12] = x;
                    let taps = &h[self.tp_pos + 1..self.tp_pos + 13];
                    for p in 0..4 {
                        let mut acc = 0.0;
                        for (fir, tap) in TP_FIR.iter().zip(taps) {
                            acc += fir[p] * tap;
                        }
                        self.tp_max = self.tp_max.max(acc.abs());
                    }
                }
            }
            self.tp_pos = (self.tp_pos + 1) % 12;
            self.sub_energy = if ENERGY_FIRST { add_first(energy, self.sub_energy) } else { add_first(self.sub_energy, energy) };
            self.samples += 1;
            if let Some((a, coef)) = avg.as_mut() {
                let p = if stereo { energy } else { energy + energy };
                **a += (p - **a) * *coef;
            }
        }
    }

    pub fn process_interleaved(&mut self, samples: &[f32], channels: usize) {
        if channels == 0 { return; }
        for frame in samples.chunks_exact(channels) {
            self.process(frame[0], if channels > 1 { frame[1] } else { 0.0 }, channels > 1);
        }
    }

    fn push(&mut self, e: f64, n: u32) {
        let index = self.n_sub as usize % RING;
        self.ring_e[index] = e;
        self.ring_n[index] = n;
        for w in 0..3 {
            self.win_e[w] += e;
            self.win_n[w] += n as u64;
            if self.n_sub as usize >= self.win[w] {
                let old = (self.n_sub as usize - self.win[w]) % RING;
                self.win_e[w] = (self.win_e[w] - self.ring_e[old]).max(0.0);
                self.win_n[w] -= self.ring_n[old] as u64;
            }
        }
        self.n_sub += 1;
        if self.n_sub >= 400 { self.max_m = self.max_m.max(self.window_db(0)); }
        if self.n_sub >= 3000 { self.max_s = self.max_s.max(self.window_db(1)); }
        if self.n_sub.is_multiple_of(100) {
            if self.n_sub >= 400 {
                let z = self.win_e[0] / self.win_n[0].max(1) as f64;
                self.integrated_hist.add(db(z), z);
                self.integrated = self.integrated_hist.integrated().unwrap_or(FLOOR as f64);
            }
            if self.n_sub >= 3000 {
                let z = self.win_e[1] / self.win_n[1].max(1) as f64;
                self.range_hist.add(db(z), z);
                self.range = self.range_hist.range().unwrap_or(0.0);
            }
        }
    }

    fn window_db(&self, w: usize) -> f64 {
        db(self.win_e[w] / self.win_n[w].max(1) as f64)
    }

    pub fn readings(&self) -> Readings {
        let heard = self.n_sub > 0;
        let tp = if self.tp_max > 1.0e-9 { 20.0 * self.tp_max.log10() } else { FLOOR as f64 };
        Readings {
            momentary: if heard { self.window_db(0) as f32 } else { FLOOR },
            short_term: if heard { self.window_db(1) as f32 } else { FLOOR },
            sliding: if heard { self.window_db(2) as f32 } else { FLOOR },
            integrated: self.integrated as f32,
            range: self.range as f32,
            true_peak: tp as f32,
            max_momentary: self.max_m as f32,
            max_short_term: self.max_s as f32,
            range_stable: (self.n_sub >= 60_000) as i32,
            elapsed: (self.n_sub as f32) / 1000.0,
            sample_peak: if self.sample_max > 1.0e-9 { (20.0 * self.sample_max.log10()) as f32 } else { FLOOR },
        }
    }
}

/// The stereo inner run on aarch64: both channels in the two lanes of one f64 vector.
#[cfg(target_arch = "aarch64")]
mod simd {
    use super::{add_first, Loudness, CHUNK, ENERGY_FIRST, TP_FIR, TP_HIST, TP_TAPS, Z2_FIRST};
    use std::arch::aarch64::*;

    /// `a + b` lane by lane with `a` as the first operand of the machine add (see `add_first`).
    #[inline(always)]
    unsafe fn add2(a: float64x2_t, b: float64x2_t) -> float64x2_t {
        let r: float64x2_t;
        // SAFETY: one vector add on registers; no memory, stack or flags touched.
        unsafe { core::arch::asm!("fadd {r:v}.2d, {a:v}.2d, {b:v}.2d", r = lateout(vreg) r, a = in(vreg) a, b = in(vreg) b, options(pure, nomem, nostack, preserves_flags)) };
        r
    }

    /// `l` and `r` have the same length, at most `CHUNK`, inside one sub-block.
    #[target_feature(enable = "neon")]
    pub(super) unsafe fn stereo<const PEAKS: bool>(s: &mut Loudness, l: &[f32], r: &[f32], avg: Option<(&mut f64, f64)>) {
        let m = l.len().min(r.len()).min(CHUNK);
        // Interleaved frames (L, R) as f64; with peaks, the true-peak filter's history first.
        let mut buf = [0.0f64; 2 * (CHUNK + TP_HIST)];
        let first = if PEAKS { TP_HIST } else { 0 };
        if PEAKS {
            for k in 0..TP_HIST {
                buf[2 * k] = s.tp_hist[0][s.tp_pos + 1 + k];
                buf[2 * k + 1] = s.tp_hist[1][s.tp_pos + 1 + k];
            }
        }
        for (j, (&a, &b)) in l[..m].iter().zip(&r[..m]).enumerate() {
            buf[2 * (first + j)] = a as f64;
            buf[2 * (first + j) + 1] = b as f64;
        }
        let pair = |a: f64, b: f64| vsetq_lane_f64::<1>(b, vdupq_n_f64(a));
        let (s1, s2) = (s.stage1[0], s.stage2[0]);
        let [b10, b11, b12, a11, a12] = [s1.b0, s1.b1, s1.b2, s1.a1, s1.a2].map(|v| vdupq_n_f64(v));
        let [b20, b21, b22, a21, a22] = [s2.b0, s2.b1, s2.b2, s2.a1, s2.a2].map(|v| vdupq_n_f64(v));
        let mut z11 = pair(s.stage1[0].z1, s.stage1[1].z1);
        let mut z12 = pair(s.stage1[0].z2, s.stage1[1].z2);
        let mut z21 = pair(s.stage2[0].z1, s.stage2[1].z1);
        let mut z22 = pair(s.stage2[0].z2, s.stage2[1].z2);
        // Coefficient pairs per tap: phases 0 and 1, phases 2 and 3.
        let c01: [float64x2_t; TP_TAPS] = std::array::from_fn(|k| pair(TP_FIR[k][0], TP_FIR[k][1]));
        let c23: [float64x2_t; TP_TAPS] = std::array::from_fn(|k| pair(TP_FIR[k][2], TP_FIR[k][3]));
        let mut sub = s.sub_energy;
        let mut peak = vdupq_n_f64(0.0);
        let mut tp = vdupq_n_f64(0.0);
        let (mut avg_v, coef, have_avg) = match &avg {
            Some((a, c)) => (**a, *c, true),
            None => (0.0, 0.0, false),
        };
        let base = buf.as_ptr();
        for j in 0..m {
            let x = vld1q_f64(base.add(2 * (first + j)));
            // Stage 1, then stage 2: y = b0 x + z1; z1 = b1 x - a1 y + z2; z2 = b2 x - a2 y.
            let y = add2(vmulq_f64(b10, x), z11);
            let d = vsubq_f64(vmulq_f64(b11, x), vmulq_f64(a11, y));
            z11 = if Z2_FIRST { add2(z12, d) } else { add2(d, z12) };
            z12 = vsubq_f64(vmulq_f64(b12, x), vmulq_f64(a12, y));
            let w = add2(vmulq_f64(b20, y), z21);
            let d = vsubq_f64(vmulq_f64(b21, y), vmulq_f64(a21, w));
            z21 = if Z2_FIRST { add2(z22, d) } else { add2(d, z22) };
            z22 = vsubq_f64(vmulq_f64(b22, y), vmulq_f64(a22, w));
            let sq = vmulq_f64(w, w);
            let energy = add_first(vgetq_lane_f64::<0>(sq), vgetq_lane_f64::<1>(sq));
            sub = if ENERGY_FIRST { add_first(energy, sub) } else { add_first(sub, energy) };
            if have_avg {
                avg_v += (energy - avg_v) * coef;
            }
            if PEAKS {
                peak = vmaxnmq_f64(peak, vabsq_f64(x));
                // Taps k = 0..12 are frames j..=j + 11 of `buf`; the newest is this frame.
                let t = base.add(2 * j);
                let x0 = vld1q_f64(t);
                let mut p0 = vmulq_laneq_f64::<0>(x0, c01[0]);
                let mut p1 = vmulq_laneq_f64::<1>(x0, c01[0]);
                let mut p2 = vmulq_laneq_f64::<0>(x0, c23[0]);
                let mut p3 = vmulq_laneq_f64::<1>(x0, c23[0]);
                for (k, (&ca, &cb)) in c01.iter().zip(&c23).enumerate().skip(1) {
                    let xk = vld1q_f64(t.add(2 * k));
                    p0 = vaddq_f64(p0, vmulq_laneq_f64::<0>(xk, ca));
                    p1 = vaddq_f64(p1, vmulq_laneq_f64::<1>(xk, ca));
                    p2 = vaddq_f64(p2, vmulq_laneq_f64::<0>(xk, cb));
                    p3 = vaddq_f64(p3, vmulq_laneq_f64::<1>(xk, cb));
                }
                let a = vmaxnmq_f64(vabsq_f64(p0), vabsq_f64(p1));
                let b = vmaxnmq_f64(vabsq_f64(p2), vabsq_f64(p3));
                tp = vmaxnmq_f64(tp, vmaxnmq_f64(a, b));
            }
        }
        if let Some((a, _)) = avg {
            *a = avg_v;
        }
        s.sub_energy = sub;
        s.stage1[0].z1 = vgetq_lane_f64::<0>(z11);
        s.stage1[1].z1 = vgetq_lane_f64::<1>(z11);
        s.stage1[0].z2 = vgetq_lane_f64::<0>(z12);
        s.stage1[1].z2 = vgetq_lane_f64::<1>(z12);
        s.stage2[0].z1 = vgetq_lane_f64::<0>(z21);
        s.stage2[1].z1 = vgetq_lane_f64::<1>(z21);
        s.stage2[0].z2 = vgetq_lane_f64::<0>(z22);
        s.stage2[1].z2 = vgetq_lane_f64::<1>(z22);
        if PEAKS {
            s.sample_max = s.sample_max.max(vmaxnmvq_f64(peak));
            s.tp_max = s.tp_max.max(vmaxnmvq_f64(tp));
            // The ring as the frame-by-frame run leaves it: frame j went to slot (tp_pos + j) % 12.
            for j in m.saturating_sub(TP_TAPS)..m {
                let slot = (s.tp_pos + j) % TP_TAPS;
                for c in 0..2 {
                    let v = buf[2 * (first + j) + c];
                    s.tp_hist[c][slot] = v;
                    s.tp_hist[c][slot + TP_TAPS] = v;
                }
            }
        }
        s.tp_pos = (s.tp_pos + m) % TP_TAPS;
        s.samples += m as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48_000.0;

    fn tone(l: &mut Loudness, seconds: f64, dbfs: f64) {
        tone_at(l, seconds, dbfs, 1000.0, 0.0);
    }

    fn tone_at(l: &mut Loudness, seconds: f64, dbfs: f64, hz: f64, phase_deg: f64) {
        let amp = 10f64.powf(dbfs / 20.0);
        let n = (seconds * l.sample_rate()).round() as usize;
        let p = phase_deg.to_radians();
        for i in 0..n {
            let v = (amp * (std::f64::consts::TAU * hz * i as f64 / l.sample_rate() + p).sin()) as f32;
            l.process(v, v, true);
        }
    }

    fn silence(l: &mut Loudness, seconds: f64) {
        for _ in 0..(seconds * l.sample_rate()).round() as usize { l.process(0.0, 0.0, true); }
    }

    fn near(value: f32, expect: f64, tol: f64, what: &str) {
        assert!((value as f64 - expect).abs() <= tol, "{what}: {value} vs {expect} +/- {tol}");
    }

    #[test]
    fn k_weighting_at_other_rates_matches_the_48k_table_where_both_exist() {
        let (f0, g, q) = (1681.974450955533_f64, 3.999843853973347_f64, 0.7071752369554196_f64);
        let k = (std::f64::consts::PI * f0 / SR).tan();
        let vh = 10f64.powf(g / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        let b0 = (vh + vb * k / q + k * k) / a0;
        let a1 = 2.0 * (k * k - 1.0) / a0;
        let (table1, _) = k_weighting(SR);
        assert!((b0 - table1[0]).abs() < 1.0e-6 && (a1 - table1[3]).abs() < 1.0e-6);
    }

    #[test]
    fn ebu_3341_case_1_to_2_calibration_tone() {
        let mut l = Loudness::new(SR);
        tone(&mut l, 20.0, -23.0);
        let r = l.readings();
        near(r.momentary, -23.0, 0.1, "M"); near(r.short_term, -23.0, 0.1, "S"); near(r.integrated, -23.0, 0.1, "I");
        let mut l = Loudness::new(SR);
        tone(&mut l, 20.0, -33.0);
        near(l.readings().integrated, -33.0, 0.1, "I at -33");
    }

    #[test]
    fn ebu_3341_case_3_and_4_the_relative_gate() {
        let mut l = Loudness::new(SR);
        tone(&mut l, 10.0, -36.0); tone(&mut l, 60.0, -23.0); tone(&mut l, 10.0, -36.0);
        near(l.readings().integrated, -23.0, 0.1, "case 3");
        let mut l = Loudness::new(SR);
        tone(&mut l, 20.0, -26.0); tone(&mut l, 20.1, -20.0); tone(&mut l, 20.0, -26.0);
        near(l.readings().integrated, -23.0, 0.1, "case 4");
    }

    #[test]
    fn ebu_3341_case_9_short_term_of_alternating_tones() {
        let mut l = Loudness::new(SR);
        for _ in 0..5 { tone(&mut l, 1.34, -20.0); tone(&mut l, 1.66, -30.0); }
        near(l.readings().short_term, -23.0, 0.1, "S");
    }

    #[test]
    fn ebu_3341_case_12_momentary_of_alternating_tones() {
        let mut l = Loudness::new(SR);
        for _ in 0..25 { tone(&mut l, 0.18, -20.0); tone(&mut l, 0.22, -30.0); }
        near(l.readings().momentary, -23.0, 0.1, "M");
    }

    #[test]
    fn ebu_3341_case_10_and_13_the_maximum_over_bursts() {
        for i in 0..20 {
            let mut l = Loudness::new(SR);
            silence(&mut l, i as f64 * 0.02);
            tone(&mut l, 0.4, -23.0);
            silence(&mut l, 1.0);
            near(l.readings().max_momentary, -23.0, 0.1, "max M");
        }
        for i in [0usize, 7, 19] {
            let mut l = Loudness::new(SR);
            silence(&mut l, i as f64 * 0.15);
            tone(&mut l, 3.0, -23.0);
            silence(&mut l, 1.0);
            near(l.readings().max_short_term, -23.0, 0.1, "max S");
        }
    }

    #[test]
    fn ebu_3342_loudness_range_cases_1_to_4() {
        let run = |levels: &[f64]| -> f32 {
            let mut l = Loudness::new(SR);
            for lv in levels { tone(&mut l, 20.0, *lv); }
            l.readings().range
        };
        near(run(&[-20.0, -30.0]), 10.0, 1.0, "case 1");
        near(run(&[-20.0, -15.0]), 5.0, 1.0, "case 2");
        near(run(&[-40.0, -20.0]), 20.0, 1.0, "case 3");
        near(run(&[-50.0, -35.0, -20.0, -35.0, -50.0]), 15.0, 1.0, "case 4");
    }

    #[test]
    fn true_peak_matches_ebu_3341_cases_15_to_19() {
        let tp = |hz_div: f64, amp_db: f64, phase: f64| -> f32 {
            let mut l = Loudness::new(SR);
            let amp = 10f64.powf(amp_db / 20.0);
            let n = (0.2 * SR) as usize;
            let fade = (0.01 * SR) as usize;
            for i in 0..n {
                let edge = i.min(n - 1 - i);
                let w = if edge < fade { 0.5 - 0.5 * (std::f64::consts::PI * edge as f64 / fade as f64).cos() } else { 1.0 };
                let v = (w * amp * (std::f64::consts::TAU * i as f64 / hz_div + phase.to_radians()).sin()) as f32;
                l.process(v, v, true);
            }
            l.readings().true_peak
        };
        let within = |v: f32, expect: f64, what: &str| assert!(v as f64 >= expect - 0.4 && v as f64 <= expect + 0.2, "{what}: {v} vs {expect}");
        within(tp(4.0, -6.0206, 0.0), -6.0, "case 15");
        within(tp(4.0, -6.0206, 45.0), -6.0, "case 16");
        within(tp(6.0, -6.0206, 60.0), -6.0, "case 17");
        within(tp(8.0, -6.0206, 67.5), -6.0, "case 18");
        within(tp(4.0, 20.0 * 1.41f64.log10(), 45.0), 3.0, "case 19");
    }

    #[test]
    fn the_sliding_window_follows_its_length() {
        let mut l = Loudness::new(SR);
        l.set_window(10.0);
        tone(&mut l, 10.0, -30.0); tone(&mut l, 5.0, -20.0);
        let r = l.readings();
        let expect = 10.0 * ((10f64.powf(-2.0) + 10f64.powf(-3.0)) / 2.0).log10();
        near(r.sliding, expect, 0.15, "10 s window");
        l.set_window(2.0);
        near(l.readings().sliding, -20.0, 0.1, "2 s window");
    }

    #[test]
    fn other_sample_rates_read_the_same_level() {
        for sr in [44_100.0, 88_200.0, 96_000.0] {
            let mut l = Loudness::new(sr);
            tone(&mut l, 12.0, -23.0);
            near(l.readings().integrated, -23.0, 0.15, &format!("I at {sr}"));
        }
    }

    #[test]
    fn mono_is_a_single_channel_and_reset_clears() {
        let mut l = Loudness::new(SR);
        let amp = 10f32.powf(-23.0 / 20.0);
        for i in 0..(SR as usize * 6) { l.process(amp * (std::f32::consts::TAU * 1000.0 * i as f32 / SR as f32).sin(), 0.0, false); }
        near(l.readings().short_term, -26.0, 0.15, "mono reads 3 dB under dual mono");
        l.reset();
        let r = l.readings();
        assert!(r.integrated <= FLOOR && r.true_peak <= FLOOR && r.elapsed == 0.0);
    }

    #[test]
    fn the_copied_engine_matches_the_plugin_engine() {
        let mut original = Loudness::new(48_000.0);
        let mut copied = codec_preview::Loudness::new(48_000.0);
        for i in 0..(48_000 * 6) {
            let t = i as f64 / 48_000.0;
            let v = (0.18 * (std::f64::consts::TAU * 997.0 * t).sin()
                + 0.07 * (std::f64::consts::TAU * 63.0 * t).sin()) as f32;
            original.process(v, -v * 0.5, true);
            copied.process(v, -v * 0.5, true);
        }
        let a = original.readings();
        let b = copied.readings();
        assert!((a.integrated - b.integrated).abs() < 1.0e-4, "integrated {} vs {}", a.integrated, b.integrated);
        assert!((a.true_peak - b.true_peak).abs() < 1.0e-4, "true peak {} vs {}", a.true_peak, b.true_peak);
    }
}
