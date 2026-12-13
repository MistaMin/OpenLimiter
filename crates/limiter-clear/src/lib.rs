//! `limiter-clear`: the transparent look-ahead peak limiter of OpenLimiter.
//!
//! Built from measured behaviour only (clean room). Section numbers in comments refer to the
//! measurement side's documents `SPEC_LIMITERS.md` and `HANDOFF_NEXT_TOOL.md`.
//!
//! Signal path, per sample, stereo linked:
//!
//! ```text
//! in -> input gain -> delay (148 samples at 48 kHz) -> x gain -> lift / peak guard -> clip at full scale -> trim
//!            |                                           ^             ^
//!            +-> peak (or true peak) -> sliding max -> static curve -> release -> attack -> slow hold
//! ```
//!
//! * The detector looks 20 samples (at 48 kHz) ahead of the delayed audio. Its sliding maximum
//!   makes the reduction exact on steady tones (HANDOFF 3.2 "Ceiling").
//! * Release is a hold followed by two one-pole stages working on the reduction in dB. Their
//!   times come from a table fitted to the measured recovery times (SPEC_LIMITERS.md 59, 64).
//! * Attack is two parallel one-pole stages in dB (SPEC_LIMITERS.md 54.2).
//! * The slow hold is a second release stage: three cascaded one-pole stages (SPEC_LIMITERS.md 71.5).
//! * Lift and the peak guard are one gain law on the limited signal, driven by a smooth
//!   envelope, and an instantaneous fold above the threshold (SPEC_LIMITERS.md 54.2, 56.1, 56.2).

// Unsafe code is confined to the modules that carry their own allowance and say why.
#![deny(unsafe_code)]

/// `log10` and `exp` that give the same bits on every platform (a copy of the file the other
/// dynamics crates carry). The static curve and the gain use them; the parameter conversions
/// of `update` keep the system's functions, so the coefficients are what they were.
pub mod dmath;
#[doc(hidden)]
pub mod window;

use olm_api::{Kind, Meters, Module, ParamDesc};
use window::{BoxMean, SlidingMax};

pub const P_INPUT_GAIN: usize = 0;
pub const P_THRESHOLD: usize = 1;
pub const P_ATTACK: usize = 2;
pub const P_RELEASE: usize = 3;
pub const P_KNEE: usize = 4;
pub const P_LIFT: usize = 5;
pub const P_OUTPUT_TRIM: usize = 6;
pub const P_SLOW_HOLD: usize = 7;
pub const P_PEAK_GUARD: usize = 8;
pub const P_TRUE_PEAK: usize = 9;
const PARAM_COUNT: usize = 10;

// The displayed ends are 0.052 and 1.04 ms (attack) and 0.052 and 1038 ms (release). A
// geometric law from 0.0519 reproduces every displayed value in between (0.110, 0.232, 0.491;
// 0.179, 0.617, 2.13, 7.34, 25.3, 87.3, 301), which a law from 0.052 does not quite do.
const ATTACK_MIN_MS: f32 = 0.0519;
const ATTACK_MAX_MS: f32 = 1.038;
const RELEASE_MIN_MS: f32 = 0.0519;
const RELEASE_MAX_MS: f32 = 1038.0;

static PARAMS: [ParamDesc; PARAM_COUNT] = [
    ParamDesc::new("inputGain", "Input Gain", -18.0, 18.0, 0.0, Kind::Db),
    ParamDesc::new("threshold", "Threshold", -12.0, 0.0, 0.0, Kind::Db),
    ParamDesc::new("attack", "Attack", ATTACK_MIN_MS, ATTACK_MAX_MS, ATTACK_MIN_MS, Kind::Ms).log(),
    ParamDesc::new("release", "Release", RELEASE_MIN_MS, RELEASE_MAX_MS, 7.34, Kind::Ms).log(),
    ParamDesc::new("knee", "Knee", 0.0, 10.0, 0.0, Kind::Db),
    ParamDesc::new("lift", "Lift", 0.0, 125.0, 0.0, Kind::Percent),
    ParamDesc::new("outputTrim", "Output Trim", -18.0, 0.0, 0.0, Kind::Db),
    ParamDesc::toggle("slowHold", "Slow Hold", true),
    ParamDesc::toggle("peakGuard", "Peak Guard", true),
    ParamDesc::toggle("truePeak", "True Peak Hold", false),
];

/// Maps a control position 0..1 to the plain value, with the measured control laws
/// (HANDOFF 3.1; SPEC_LIMITERS.md 58, 59). The module itself only takes plain values; an
/// editor that wants the measured tapers uses this.
pub fn plain_from_position(index: usize, position: f32) -> f32 {
    let v = position.clamp(0.0, 1.0) as f64;
    let out = match index {
        P_INPUT_GAIN => -18.0 + 36.0 * v,
        P_THRESHOLD => -12.0 + 12.0 * v,
        P_ATTACK => ATTACK_MIN_MS as f64 * 20f64.powf(v),
        P_RELEASE => RELEASE_MIN_MS as f64 * 20000f64.powf(v),
        P_KNEE => 10.0 * v,
        P_LIFT => 125.0 * v,
        P_OUTPUT_TRIM => -18.0 * (1.0 - v) * (1.0 - v),
        P_SLOW_HOLD | P_PEAK_GUARD | P_TRUE_PEAK if v >= 0.5 => 1.0,
        _ => 0.0,
    };
    out as f32
}

// ---------------------------------------------------------------------------------------------
// Fitted tables. All times in milliseconds.

/// HANDOFF 3.1: reported latency, samples at 48 kHz.
const LATENCY_AT_48K: f64 = 148.0;
/// How far the detector runs ahead of the delayed audio, samples at 48 kHz (SPEC_LIMITERS.md 54.2).
const DET_LEAD_AT_48K: f64 = 20.0;
/// Length of the detector's sliding maximum, samples at 48 kHz.
const DET_WINDOW_AT_48K: f64 = 44.0;

/// Release settings at which recovery was measured (SPEC_LIMITERS.md 59).
const REL_SET_MS: [f64; 9] = [0.052, 0.179, 0.617, 2.13, 7.34, 25.3, 87.3, 301.0, 1038.0];
/// Hold after the detector window has passed, before the release stages start.
const REL_HOLD_MS: [f64; 9] = [0.0, 0.43, 1.53, 2.73, 5.44, 4.28, 3.88, 4.08, 4.08];
/// First release stage (the long one; equals the setting from 25 ms upward).
const REL_STAGE1_MS: [f64; 9] = [0.60, 1.24, 2.08, 3.58, 7.04, 25.3, 87.3, 301.0, 1038.0];
/// Second release stage (rounds the start of the recovery).
const REL_STAGE2_MS: [f64; 9] = [0.054, 0.25, 0.52, 1.78, 3.31, 4.2, 4.2, 4.2, 4.2];

/// Attack settings at which the overshoot was measured (SPEC_LIMITERS.md 54.2).
const ATT_SET_MS: [f64; 5] = [0.052, 0.110, 0.232, 0.491, 1.04];
/// Time constant of the faster attack stage; the slower stage is 2.5 times as long.
const ATT_STAGE_MS: [f64; 5] = [0.0796, 0.1974, 0.4072, 0.8397, 1.7054];
const ATT_SLOW_RATIO: f64 = 2.5;
const ATT_FAST_SHARE: f64 = 0.75;

/// Slow hold (SPEC_LIMITERS.md 71.4, 71.5): build-up and the three recovery stages.
const SLOW_CHARGE_MS: f64 = 25.6;
const SLOW_STAGE_MS: [f64; 3] = [1400.0, 525.0, 525.0];
/// The slow stage leaves this much reduction to the fast stage: 0.79 dB at release 7.34 ms,
/// 0.42 dB at 87.3 ms (SPEC_LIMITERS.md 71.2). Straight line in log time between and beyond.
const SLOW_MARGIN_AT_7MS: f64 = 0.79;
const SLOW_MARGIN_PER_LN: f64 = 0.1494;
const SLOW_MARGIN_MAX: f64 = 1.5;

/// True-peak hold sits this far above the threshold (SPEC_LIMITERS.md 71.3: 0.16 dB).
const TRUE_PEAK_ALLOWANCE: f32 = 0.981_748; // 10^(-0.16/20)

/// Peak envelope for the lift law: hold, then two running means.
const ENV_HOLD_MS: f64 = 8.0;
const ENV_MEAN1_MS: f64 = 16.0;
const ENV_MEAN2_MS: f64 = 76.0;
const ENV_ONE: f64 = (1u32 << 30) as f64;

/// Extra within-cycle shaping at 125 % lift (SPEC_LIMITERS.md 56.1, 56.2: only the distortion
/// changes, and only for envelopes in the upper part of the range while nothing is limited).
const OVER_LIFT_SHAPE: f64 = 1.0e-3;
const OVER_LIFT_ENV_FROM: f64 = 0.3;
const OVER_LIFT_ENV_SPAN: f64 = 0.4;
const OVER_LIFT_REDUCTION_DB: f64 = 0.5;

/// `process` works in chunks of this many samples, pass by pass (a multiple of four).
const CHUNK: usize = 64;

const FIR_HALF: usize = 8;
const FIR_TAPS: usize = 2 * FIR_HALF;
const DB_FLOOR: f64 = 1.0e-7;
const LN10_OVER_20: f64 = std::f64::consts::LN_10 / 20.0;

fn table(xs: &[f64], ys: &[f64], x: f64, log_y: bool) -> f64 {
    let n = xs.len().min(ys.len());
    if n == 0 {
        return 0.0;
    }
    if x <= xs[0] {
        return ys[0];
    }
    if x >= xs[n - 1] {
        return ys[n - 1];
    }
    for i in 1..n {
        if x <= xs[i] {
            let f = (x.ln() - xs[i - 1].ln()) / (xs[i].ln() - xs[i - 1].ln());
            return if log_y && ys[i - 1] > 0.0 && ys[i] > 0.0 {
                (ys[i - 1].ln() + f * (ys[i].ln() - ys[i - 1].ln())).exp()
            } else {
                ys[i - 1] + f * (ys[i] - ys[i - 1])
            };
        }
    }
    ys[n - 1]
}

fn one_pole(ms: f64, sr: f64) -> f64 {
    if ms <= 0.0 || sr <= 0.0 {
        1.0
    } else {
        1.0 - (-1000.0 / (ms * sr)).exp()
    }
}

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..40 {
        term *= q / (k * k) as f64;
        sum += term;
    }
    sum
}

/// Three quarter-sample interpolators (Kaiser-windowed sinc, 16 taps each) for the true-peak
/// detector. Row `r` gives the point `(r + 1) / 4` of the way from sample 7 to sample 8 of
/// the 16 it is given.
fn true_peak_taps() -> [[f32; FIR_TAPS]; 3] {
    let beta = 8.0;
    let mut out = [[0.0f32; FIR_TAPS]; 3];
    for (r, row) in out.iter_mut().enumerate() {
        let frac = (r + 1) as f64 / 4.0;
        let mut h = [0.0f64; FIR_TAPS];
        let mut sum = 0.0;
        for (j, hj) in h.iter_mut().enumerate() {
            let t = j as f64 - (FIR_HALF as f64 - 1.0) - frac;
            let sinc = if t.abs() < 1e-12 { 1.0 } else { (std::f64::consts::PI * t).sin() / (std::f64::consts::PI * t) };
            let w = 1.0 - (t / FIR_HALF as f64).powi(2);
            let win = if w > 0.0 { bessel_i0(beta * w.sqrt()) / bessel_i0(beta) } else { 0.0 };
            *hj = sinc * win;
            sum += *hj;
        }
        for (j, hj) in h.iter().enumerate() {
            row[j] = (hj / sum) as f32;
        }
    }
    out
}

/// The three interpolator rows of the true-peak detector over runs of samples.
///
/// For the gap after each of `count` samples and for both channels, the three sums of
/// `inter_sample_peak`: each is one chain over the 16 taps in tap order, product then
/// addition (never a fused multiply-add). Four neighbouring gaps are worked side by side as
/// lanes; a lane does to its sum exactly what the single sum did, so every sum is the same
/// bits. `sl` and `sr` hold the samples from 8 before the first gap's centre on.
#[allow(unsafe_code, clippy::needless_range_loop)]
mod rows {
    use super::{CHUNK, FIR_TAPS};

    /// Samples the caller hands over: a chunk, the taps of its last gap, and three more so a
    /// last group of four lanes reads inside the array.
    pub const SPAN: usize = CHUNK + FIR_TAPS + 3;
    /// Sums per row and channel, a whole number of lane groups.
    pub type Sums = [[f32; CHUNK]; 3];

    #[cfg(target_arch = "aarch64")]
    #[inline]
    pub fn run(fir: &[[f32; FIR_TAPS]; 3], sl: &[f32; SPAN], sr: &[f32; SPAN], count: usize, out_l: &mut Sums, out_r: &mut Sums) {
        use core::arch::aarch64::*;
        let mut i = 0;
        while i < count.min(CHUNK) {
            // SAFETY: NEON is part of every aarch64 target Rust builds for. `i` is a multiple
            // of 4 under CHUNK (itself one), so loads at `i + j`, `j` under 16, end at most
            // at `CHUNK - 4 + 15 + 4`, the length of the inputs, and the stores at `i` end at
            // most at CHUNK.
            unsafe {
                let mut al = [vdupq_n_f32(0.0); 3];
                let mut ar = [vdupq_n_f32(0.0); 3];
                for j in 0..FIR_TAPS {
                    let xl = vld1q_f32(sl.as_ptr().add(i + j));
                    let xr = vld1q_f32(sr.as_ptr().add(i + j));
                    for r in 0..3 {
                        let h = vdupq_n_f32(fir[r][j]);
                        al[r] = vaddq_f32(al[r], vmulq_f32(xl, h));
                        ar[r] = vaddq_f32(ar[r], vmulq_f32(xr, h));
                    }
                }
                for r in 0..3 {
                    vst1q_f32(out_l[r].as_mut_ptr().add(i), al[r]);
                    vst1q_f32(out_r[r].as_mut_ptr().add(i), ar[r]);
                }
            }
            i += 4;
        }
    }

    #[cfg(not(target_arch = "aarch64"))]
    #[inline]
    pub fn run(fir: &[[f32; FIR_TAPS]; 3], sl: &[f32; SPAN], sr: &[f32; SPAN], count: usize, out_l: &mut Sums, out_r: &mut Sums) {
        for i in 0..count.min(CHUNK) {
            let (mut al, mut ar) = ([0.0f32; 3], [0.0f32; 3]);
            for j in 0..FIR_TAPS {
                for r in 0..3 {
                    al[r] += sl[i + j] * fir[r][j];
                    ar[r] += sr[i + j] * fir[r][j];
                }
            }
            for r in 0..3 {
                out_l[r][i] = al[r];
                out_r[r][i] = ar[r];
            }
        }
    }
}

/// The transparent peak limiter. See the crate documentation for the signal path.
pub struct ClearLimiter {
    values: [f32; PARAM_COUNT],
    sr: f64,
    prepared: bool,
    fresh: bool,

    // Derived from parameters.
    gain_in_target: f64,
    trim_target: f64,
    gain_smooth: f64,
    thr_db: f64,
    thr_lin: f64,
    knee_db: f64,
    knee_floor_lin: f32,
    lift: f64,
    over_lift: f64,
    guard: bool,
    slow_on: bool,
    true_peak: bool,
    att_k: [f64; 2],
    rel_hold: u32,
    rel_k: [f64; 2],
    slow_charge_k: f64,
    slow_k: [f64; 3],
    slow_margin: f64,

    // Sizes for this sample rate.
    latency: usize,
    det_delay: usize,

    // State.
    ring_l: Vec<f32>,
    ring_r: Vec<f32>,
    ring_mask: usize,
    write: usize,
    gain_in: f64,
    trim: f64,
    fir: [[f32; FIR_TAPS]; 3],
    det_max: SlidingMax,
    rel_q: [f64; 2],
    rel_count: u32,
    att_a: [f64; 2],
    slow_in: f64,
    slow_s: [f64; 3],
    env_hold: SlidingMax,
    env_mean1: BoxMean,
    env_mean2: BoxMean,
    meter_db: f32,
    /// The last held peak the static curve was worked out for (its bits; `u32::MAX`, a
    /// NaN, when none is), and its reduction.
    curve_bits: u32,
    curve_red: f64,
    work: Work,
}

impl Default for ClearLimiter {
    fn default() -> Self {
        let mut values = [0.0f32; PARAM_COUNT];
        for (v, p) in values.iter_mut().zip(PARAMS.iter()) {
            *v = p.default;
        }
        let mut s = Self {
            values,
            sr: 48_000.0,
            prepared: false,
            fresh: true,
            gain_in_target: 1.0,
            trim_target: 1.0,
            gain_smooth: 1.0,
            thr_db: 0.0,
            thr_lin: 1.0,
            knee_db: 0.0,
            knee_floor_lin: 1.0,
            lift: 0.0,
            over_lift: 0.0,
            guard: true,
            slow_on: true,
            true_peak: false,
            att_k: [1.0; 2],
            rel_hold: 0,
            rel_k: [1.0; 2],
            slow_charge_k: 1.0,
            slow_k: [1.0; 3],
            slow_margin: SLOW_MARGIN_AT_7MS,
            latency: 148,
            det_delay: 128,
            ring_l: Vec::new(),
            ring_r: Vec::new(),
            ring_mask: 0,
            write: 0,
            gain_in: 1.0,
            trim: 1.0,
            fir: true_peak_taps(),
            det_max: SlidingMax::empty(),
            rel_q: [0.0; 2],
            rel_count: 0,
            att_a: [0.0; 2],
            slow_in: 0.0,
            slow_s: [0.0; 3],
            env_hold: SlidingMax::empty(),
            env_mean1: BoxMean::empty(),
            env_mean2: BoxMean::empty(),
            meter_db: 0.0,
            curve_bits: u32::MAX,
            curve_red: 0.0,
            work: Work::default(),
        };
        s.update();
        s
    }
}

impl ClearLimiter {
    /// Recomputes everything derived from the parameter values. No allocation.
    fn update(&mut self) {
        let v = self.values;
        let sr = self.sr;
        self.gain_in_target = (v[P_INPUT_GAIN] as f64 * LN10_OVER_20).exp();
        self.trim_target = (v[P_OUTPUT_TRIM] as f64 * LN10_OVER_20).exp();
        self.gain_smooth = one_pole(2.0, sr);
        self.thr_db = v[P_THRESHOLD] as f64;
        self.thr_lin = (self.thr_db * LN10_OVER_20).exp();
        self.knee_db = v[P_KNEE] as f64;
        // Below this level the static curve is unity and no logarithm is needed.
        self.knee_floor_lin = (((self.thr_db - self.knee_db) * LN10_OVER_20).exp() * (1.0 - 1e-6)) as f32;
        let lift = v[P_LIFT] as f64 / 100.0;
        self.lift = lift.clamp(0.0, 1.0);
        self.over_lift = ((lift - 1.0) / 0.25).clamp(0.0, 1.0) * OVER_LIFT_SHAPE;
        self.slow_on = v[P_SLOW_HOLD] >= 0.5;
        self.guard = v[P_PEAK_GUARD] >= 0.5;
        self.true_peak = v[P_TRUE_PEAK] >= 0.5;

        let att = table(&ATT_SET_MS, &ATT_STAGE_MS, v[P_ATTACK] as f64, true);
        self.att_k = [one_pole(att, sr), one_pole(ATT_SLOW_RATIO * att, sr)];

        let rel = v[P_RELEASE] as f64;
        let hold_ms = table(&REL_SET_MS, &REL_HOLD_MS, rel, false);
        self.rel_hold = (hold_ms * sr / 1000.0).round().max(0.0) as u32;
        self.rel_k = [
            one_pole(table(&REL_SET_MS, &REL_STAGE1_MS, rel, true), sr),
            one_pole(table(&REL_SET_MS, &REL_STAGE2_MS, rel, true), sr),
        ];

        self.slow_charge_k = one_pole(SLOW_CHARGE_MS, sr);
        for (k, ms) in self.slow_k.iter_mut().zip(SLOW_STAGE_MS.iter()) {
            *k = one_pole(*ms, sr);
        }
        self.slow_margin =
            (SLOW_MARGIN_AT_7MS - SLOW_MARGIN_PER_LN * (rel / 7.34).ln()).clamp(0.0, SLOW_MARGIN_MAX);

        self.curve_bits = u32::MAX;
        if self.fresh {
            self.gain_in = self.gain_in_target;
            self.trim = self.trim_target;
        }
    }

    /// Reduction in dB (positive) for a peak level, hard or soft knee (SPEC_LIMITERS.md 71.1).
    #[inline]
    fn static_reduction(&self, peak: f32) -> f64 {
        if peak <= self.knee_floor_lin {
            return 0.0;
        }
        let over = 20.0 * dmath::log10(peak as f64) - self.thr_db;
        let k = self.knee_db;
        if k < 1e-6 {
            over.max(0.0)
        } else if over <= -k {
            0.0
        } else if over >= k {
            over
        } else {
            (over + k) * (over + k) / (4.0 * k)
        }
    }

    /// Nothing is held: release, attack and slow-hold stages are all at (positive) zero.
    #[inline]
    fn at_rest(&self) -> bool {
        let zero = |v: &f64| v.to_bits() == 0;
        self.rel_q.iter().all(zero) && self.att_a.iter().all(zero) && (!self.slow_on || (zero(&self.slow_in) && self.slow_s.iter().all(zero)))
    }

    /// One chunk of at most CHUNK samples, pass by pass: input gain into the ring, the
    /// detector, the static curve, the release, attack and slow-hold stages, the gain and
    /// the envelope, the output. Each pass does for a sample exactly what the one loop over
    /// everything did, in the same order per sample; a later pass reads the ring as far
    /// back as the earlier passes ran on.
    #[allow(clippy::needless_range_loop)]
    fn chunk(&mut self, left: &mut [f32], right: &mut [f32], deepest: &mut f64) {
        let k = left.len().min(right.len()).min(CHUNK);
        let size = self.ring_mask.wrapping_add(1);
        if !size.is_power_of_two() || self.ring_l.len() != size || self.ring_r.len() != size || size < rows::SPAN {
            return;
        }
        let w0 = self.write;
        let thr = self.thr_lin;
        // A threshold of exactly 1 divides nothing: `x / 1.0` is `x` to the bit for every
        // value, a quiet NaN included (an operation hands a quiet NaN back as it is, and
        // every NaN here is quiet: it comes out of a conversion or a product).
        let unit = thr == 1.0;

        // Input gain and trim, smoothed against zipper noise. Once a step leaves both as
        // they are, every later step does (same values in, same values out).
        let step = |v: f64, target: f64, k: f64| v + (target - v) * k;
        let still = step(self.gain_in, self.gain_in_target, self.gain_smooth).to_bits() == self.gain_in.to_bits()
            && step(self.trim, self.trim_target, self.gain_smooth).to_bits() == self.trim.to_bits();
        {
            let w = &mut self.work;
            if still {
                let g = self.gain_in;
                for i in 0..k {
                    w.xl[i] = (left[i] as f64 * g) as f32;
                    w.xr[i] = (right[i] as f64 * g) as f32;
                }
                w.trim = [self.trim; CHUNK];
            } else {
                for i in 0..k {
                    self.gain_in += (self.gain_in_target - self.gain_in) * self.gain_smooth;
                    self.trim += (self.trim_target - self.trim) * self.gain_smooth;
                    w.trim[i] = self.trim;
                    w.xl[i] = (left[i] as f64 * self.gain_in) as f32;
                    w.xr[i] = (right[i] as f64 * self.gain_in) as f32;
                }
            }
            scatter(&mut self.ring_l, w0, &w.xl, k);
            scatter(&mut self.ring_r, w0, &w.xr, k);
        }

        // Detector: peak of both channels, `lead` samples ahead of the delayed audio; a peak
        // that is not finite counts as zero, and the peaks go on as bits (see `SlidingMax`:
        // never NaN, never -0.0). The samples from 8 before the first one on, so
        // the true-peak rows find their taps in the same row.
        {
            let w = &mut self.work;
            let c0 = w0.wrapping_sub(self.det_delay);
            gather(&self.ring_l, c0.wrapping_sub(FIR_HALF), &mut w.sl);
            gather(&self.ring_r, c0.wrapping_sub(FIR_HALF), &mut w.sr);
            if !self.true_peak {
                for i in 0..CHUNK {
                    let p = w.sl[i + FIR_HALF].abs().max(w.sr[i + FIR_HALF].abs());
                    w.pk[i] = if p.is_finite() { p.to_bits() } else { 0 };
                }
            } else {
                for i in 0..CHUNK {
                    w.peak[i] = w.sl[i + FIR_HALF].abs().max(w.sr[i + FIR_HALF].abs());
                }
                rows::run(&self.fir, &w.sl, &w.sr, k, &mut w.al, &mut w.ar);
                for i in 0..CHUNK {
                    let l = w.al[0][i].abs().max(w.al[1][i].abs()).max(w.al[2][i].abs());
                    let r = w.ar[0][i].abs().max(w.ar[1][i].abs()).max(w.ar[2][i].abs());
                    w.peak[i] = w.peak[i].max(l.max(r) * TRUE_PEAK_ALLOWANCE);
                }
                for i in 0..CHUNK {
                    w.pk[i] = if w.peak[i].is_finite() { w.peak[i].to_bits() } else { 0 };
                }
            }
            self.det_max.run(&w.pk[..k], &mut w.held[..k]);
        }

        // The static curve: the reduction each sample asks for. The held peak stays the same
        // for many samples in a row, and the curve gives the same reduction for the same
        // peak, so it is worked out again only when the peak moves.
        // A chunk whose held peaks are all at or under the knee floor asks for nothing (the
        // curve's first test); positive values order as their bits do.
        let top = self.work.held[..k].iter().fold(0u32, |m, &h| m.max(h));
        let mut asked = false;
        if top <= self.knee_floor_lin.to_bits() {
            self.work.red = [0.0; CHUNK];
        } else {
            let (mut last_bits, mut last_red) = (self.curve_bits, self.curve_red);
            for i in 0..k {
                let held = self.work.held[i];
                if held != last_bits {
                    last_bits = held;
                    last_red = self.static_reduction(f32::from_bits(held));
                }
                self.work.red[i] = last_red;
                asked |= last_red.to_bits() != 0;
            }
            self.curve_bits = last_bits;
            self.curve_red = last_red;
        }

        let moving = asked || !self.at_rest();
        if moving {
            self.stages(k, deepest);
        } else {
            // No sample asks for reduction and every stage is at zero: each stays there (a
            // zero need takes the first branch of every stage) and the reduction is the zero
            // the curve returned. Only the release hold is armed again, sample by sample.
            self.rel_count = self.rel_hold;
            if !self.slow_on {
                self.slow_in = 0.0;
                self.slow_s = [0.0; 3];
            }
        }

        // Gain, and the envelope of the limited signal for the lift law: instant up, smooth
        // and slow down. The exponentials two samples at a time; a reduction that is not
        // above zero is a gain of 1 (all of them are zero when the stages did not run).
        let w = &mut self.work;
        let mut i = if moving { 0 } else { k };
        if !moving {
            w.gains = [1.0; CHUNK];
        }
        while i + 1 < k {
            let (a, b) = (w.red[i], w.red[i + 1]);
            if a > 0.0 && b > 0.0 {
                [w.gains[i], w.gains[i + 1]] = dmath::expx2([-a * LN10_OVER_20, -b * LN10_OVER_20]);
            } else {
                w.gains[i] = if a > 0.0 { dmath::exp(-a * LN10_OVER_20) } else { 1.0 };
                w.gains[i + 1] = if b > 0.0 { dmath::exp(-b * LN10_OVER_20) } else { 1.0 };
            }
            i += 2;
        }
        if i < k {
            w.gains[i] = if w.red[i] > 0.0 { dmath::exp(-w.red[i] * LN10_OVER_20) } else { 1.0 };
        }
        // (the held peak and the gain are finite, so is their product)
        if unit && !moving {
            // (`x * 1.0` is `x` for a finite `x`)
            for i in 0..CHUNK {
                w.now[i] = (f32::from_bits(w.held[i]) as f64).min(1.0);
                w.quant[i] = (w.now[i] * ENV_ONE) as u32;
            }
        } else if unit {
            for i in 0..CHUNK {
                w.now[i] = (f32::from_bits(w.held[i]) as f64 * w.gains[i]).min(1.0);
                w.quant[i] = (w.now[i] * ENV_ONE) as u32;
            }
        } else {
            for i in 0..CHUNK {
                w.now[i] = (f32::from_bits(w.held[i]) as f64 * w.gains[i] / thr).min(1.0);
                w.quant[i] = (w.now[i] * ENV_ONE) as u32;
            }
        }
        window::envelope(&mut self.env_hold, &mut self.env_mean1, &mut self.env_mean2, &w.quant[..k], &mut w.h[..k]);

        // Output: the delayed audio times the gain, shaped, clipped at full scale, trimmed.
        gather(&self.ring_l, w0.wrapping_sub(self.latency), &mut w.sl);
        gather(&self.ring_r, w0.wrapping_sub(self.latency), &mut w.sr);
        let law = Law { thr, lift: self.lift, over_lift: self.over_lift };
        let out = (&mut left[..k], &mut right[..k]);
        match (self.over_lift > 0.0, unit, self.guard) {
            (false, false, false) => law.output::<false, false, false>(w, out),
            (false, false, true) => law.output::<false, false, true>(w, out),
            (false, true, false) => law.output::<false, true, false>(w, out),
            (false, true, true) => law.output::<false, true, true>(w, out),
            (true, false, false) => law.output::<true, false, false>(w, out),
            (true, false, true) => law.output::<true, false, true>(w, out),
            (true, true, false) => law.output::<true, true, false>(w, out),
            (true, true, true) => law.output::<true, true, true>(w, out),
        }
        self.write = w0.wrapping_add(k);
    }

    /// The release, attack and slow-hold stages over the first `k` needs of the chunk, in
    /// place: each `red[i]` goes in as the need and comes out as the reduction. The state is
    /// held in locals.
    fn stages(&mut self, k: usize, deepest: &mut f64) {
        let (mut q0, mut q1, mut count) = (self.rel_q[0], self.rel_q[1], self.rel_count);
        let (mut a0, mut a1) = (self.att_a[0], self.att_a[1]);
        let (mut s_in, [mut s0, mut s1, mut s2]) = (self.slow_in, self.slow_s);
        let (hold, rk0, rk1, ak0, ak1) = (self.rel_hold, self.rel_k[0], self.rel_k[1], self.att_k[0], self.att_k[1]);
        let (charge, [sk0, sk1, sk2], margin) = (self.slow_charge_k, self.slow_k, self.slow_margin);
        let slow_on = self.slow_on;
        let mut deep = *deepest;
        for r in self.work.red[..k.min(CHUNK)].iter_mut() {
            let need = *r;
            // Release: hold, then two one-pole stages on the reduction in dB.
            if need >= q0 {
                q0 = need;
                count = hold;
            } else if count > 0 {
                count -= 1;
            } else {
                q0 += (need - q0) * rk0;
                if q0 < DB_FLOOR {
                    q0 = 0.0;
                }
            }
            if q0 >= q1 {
                q1 = q0;
            } else {
                q1 += (q0 - q1) * rk1;
                if q1 < DB_FLOOR {
                    q1 = 0.0;
                }
            }
            let q = q1;

            // Attack: two parallel one-pole stages, instant on the way back.
            if q > a0 {
                a0 += (q - a0) * ak0;
            } else {
                a0 = q;
            }
            if q > a1 {
                a1 += (q - a1) * ak1;
            } else {
                a1 = q;
            }
            let fast = ATT_FAST_SHARE * a0 + (1.0 - ATT_FAST_SHARE) * a1;

            // Slow hold: a second, slow release that keeps the reduction less a margin.
            let mut reduction = fast;
            if slow_on {
                if fast > s_in {
                    s_in += (fast - s_in) * charge;
                } else {
                    s_in = fast;
                }
                let slow = |s: &mut f64, feed: f64, k: f64| {
                    if feed >= *s {
                        *s = feed;
                    } else {
                        *s += (feed - *s) * k;
                        if *s < DB_FLOOR {
                            *s = 0.0;
                        }
                    }
                };
                slow(&mut s0, s_in, sk0);
                slow(&mut s1, s0, sk1);
                slow(&mut s2, s1, sk2);
                reduction = reduction.max(s2 - margin);
            } else {
                s_in = 0.0;
                (s0, s1, s2) = (0.0, 0.0, 0.0);
            }
            if reduction > deep {
                deep = reduction;
            }
            *r = reduction;
        }
        (self.rel_q, self.rel_count, self.att_a) = ([q0, q1], count, [a0, a1]);
        (self.slow_in, self.slow_s) = (s_in, [s0, s1, s2]);
        *deepest = deep;
    }
}

/// The rows a chunk works on, kept with the limiter so that a chunk does not clear them
/// first. A pass writes a row before the next one reads it; entries past the chunk's length
/// are left from an earlier chunk and never reach the output or the state.
struct Work {
    trim: [f64; CHUNK],
    xl: [f32; CHUNK],
    xr: [f32; CHUNK],
    /// Ring samples: for the detector from 8 before its first sample on, then the delayed
    /// audio for the output.
    sl: [f32; rows::SPAN],
    sr: [f32; rows::SPAN],
    al: rows::Sums,
    ar: rows::Sums,
    peak: [f32; CHUNK],
    pk: [u32; CHUNK],
    held: [u32; CHUNK],
    red: [f64; CHUNK],
    gains: [f64; CHUNK],
    now: [f64; CHUNK],
    quant: [u32; CHUNK],
    h: [u32; CHUNK],
}

impl Work {
    /// The smooth envelope of sample `i`: the larger of its own level and the mean.
    #[inline]
    fn env(&self, i: usize) -> f64 {
        self.now[i].max(self.h[i] as f64 / ENV_ONE)
    }
}

impl Default for Work {
    fn default() -> Self {
        Self {
            trim: [1.0; CHUNK],
            xl: [0.0; CHUNK],
            xr: [0.0; CHUNK],
            sl: [0.0; rows::SPAN],
            sr: [0.0; rows::SPAN],
            al: [[0.0; CHUNK]; 3],
            ar: [[0.0; CHUNK]; 3],
            peak: [0.0; CHUNK],
            pk: [0; CHUNK],
            held: [0; CHUNK],
            red: [0.0; CHUNK],
            gains: [1.0; CHUNK],
            now: [0.0; CHUNK],
            quant: [0; CHUNK],
            h: [0; CHUNK],
        }
    }
}

/// Copies `N` samples of a ring (its length a power of two, at least `N`) from position
/// `start` (wrapped) on.
#[inline]
fn gather<const N: usize>(ring: &[f32], start: usize, out: &mut [f32; N]) {
    let s = start & ring.len().wrapping_sub(1);
    if s + N <= ring.len() {
        out.copy_from_slice(&ring[s..s + N]);
    } else {
        let first = ring.len() - s;
        let (a, b) = out.split_at_mut(first);
        a.copy_from_slice(&ring[s..]);
        b.copy_from_slice(&ring[..N - first]);
    }
}

/// Writes the first `k` of `src` into a ring (as for `gather`) from position `start`
/// (wrapped) on.
#[inline]
fn scatter(ring: &mut [f32], start: usize, src: &[f32; CHUNK], k: usize) {
    let s = start & ring.len().wrapping_sub(1);
    if k == CHUNK && s + CHUNK <= ring.len() {
        ring[s..s + CHUNK].copy_from_slice(src);
    } else {
        let k = k.min(CHUNK);
        let first = (ring.len() - s).min(k);
        ring[s..s + first].copy_from_slice(&src[..first]);
        ring[..k - first].copy_from_slice(&src[first..k]);
    }
}

/// The output law: threshold, lift and the amount of within-cycle shaping at 125 % lift.
/// SPEC_LIMITERS.md 54.2, 56.1, 56.2. The output pass takes as constants whether there is
/// within-cycle shaping (`OVER`), whether the threshold is exactly 1 (`UNIT`) and whether
/// the peak guard is on (`GUARD`), so the loop has no test of them.
#[derive(Clone, Copy)]
struct Law {
    thr: f64,
    lift: f64,
    over_lift: f64,
}

impl Law {
    /// The output pass: the delayed audio (`w.sl`, `w.sr`) times the gain, shaped, clipped at
    /// full scale, trimmed.
    #[cfg(not(target_arch = "aarch64"))]
    #[inline]
    fn output<const OVER: bool, const UNIT: bool, const GUARD: bool>(&self, w: &Work, out: (&mut [f32], &mut [f32])) {
        let (left, right) = out;
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate().take(CHUNK) {
            let (gain, env) = (w.gains[i], w.env(i));
            let over = if OVER { self.over(env, w.red[i]) } else { 0.0 };
            let y = |v: f64| (self.shape::<GUARD>(v, env, over).clamp(-1.0, 1.0) * w.trim[i]) as f32;
            (*l, *r) = (y(w.sl[i] as f64 * gain), y(w.sr[i] as f64 * gain));
        }
    }

    /// The amount of within-cycle shaping for an envelope and a reduction.
    #[inline]
    fn over(&self, env: f64, reduction: f64) -> f64 {
        let t = ((env - OVER_LIFT_ENV_FROM) / OVER_LIFT_ENV_SPAN).clamp(0.0, 1.0);
        self.over_lift * t * t * (3.0 - 2.0 * t) * (1.0 - (reduction / OVER_LIFT_REDUCTION_DB).min(1.0))
    }

    /// The output pass with two neighbouring samples of a channel as the two lanes of one
    /// register (a last odd sample by `shape`). Every lane does what `shape` does, operation
    /// by operation: the same products and sums in the same order (never fused), `max` and
    /// `min` as the same instructions `f64::max` and `f64::min` are on this target (`fmaxnm`,
    /// `fminnm`), the two branches both worked out and one picked by the same comparison (a
    /// NaN takes the fold, as `a <= 1.0` is false for it), `copysign` and `clamp` on the bits
    /// and by comparison as the library does them, so NaN, `-0.0` and infinities come out
    /// lane by lane as from the scalar code. Left out where they cannot change a bit: the
    /// division by a threshold of exactly 1 (`x / 1.0` is `x` to the bit for every value, a
    /// quiet NaN included, and every NaN here is quiet: it comes out of a conversion or a
    /// product); the term `over * (env - a)` when `over` is zero (`env - a` is finite there
    /// and `g` positive, and `g + 0` and `g - 0` are `g`); the fold when no lane takes it.
    #[cfg(target_arch = "aarch64")]
    #[allow(unsafe_code, clippy::needless_range_loop)]
    #[inline]
    fn output<const OVER: bool, const UNIT: bool, const GUARD: bool>(&self, w: &Work, out: (&mut [f32], &mut [f32])) {
        use core::arch::aarch64::*;
        let (left, right) = out;
        let k = left.len().min(right.len()).min(CHUNK);
        let mut overs = [0.0f64; CHUNK];
        if OVER {
            for i in 0..k {
                overs[i] = self.over(w.env(i), w.red[i]);
            }
        }
        let mut i = 0;
        // SAFETY: NEON is part of every aarch64 target Rust builds for. Every access is at
        // `i .. i + 2` with `i + 2 <= k`, and `k` is at most the length of every row read and
        // of both outputs.
        unsafe {
            let one = vdupq_n_f64(1.0);
            let e = vdupq_n_f64(self.lift);
            let thr = vdupq_n_f64(self.thr);
            let lane = |x: *const f32, at: usize, gain: float64x2_t, env: float64x2_t, over: float64x2_t, trim: float64x2_t, y: *mut f32| {
                let v = vmulq_f64(vcvt_f64_f32(vld1_f32(x.add(at))), gain);
                let a = if UNIT { vabsq_f64(v) } else { vdivq_f64(vabsq_f64(v), thr) };
                let inside = vcleq_f64(a, one);
                // a <= 1
                let env = vmaxnmq_f64(env, a);
                let mut g = if GUARD {
                    let p = vmulq_f64(vmulq_f64(vdupq_n_f64(0.5), env), vsubq_f64(one, env));
                    vaddq_f64(vmulq_f64(vsubq_f64(one, e), vaddq_f64(one, p)), vmulq_f64(e, vsubq_f64(vdupq_n_f64(2.0), env)))
                } else {
                    vaddq_f64(one, vmulq_f64(e, vsubq_f64(one, env)))
                };
                if OVER {
                    g = vaddq_f64(g, vmulq_f64(over, vsubq_f64(env, a)));
                }
                let mut s = vmulq_f64(v, g);
                if vminvq_u32(vreinterpretq_u32_u64(inside)) == 0 {
                    // a > 1, or NaN, in a lane
                    let d = vminnmq_f64(vsubq_f64(a, one), vdupq_n_f64(0.5));
                    let fold = vsubq_f64(one, vmulq_f64(d, d));
                    let yv = if GUARD { fold } else { vaddq_f64(vmulq_f64(vsubq_f64(one, e), a), vmulq_f64(e, fold)) };
                    let high = vbslq_f64(vdupq_n_u64(1 << 63), v, vmulq_f64(yv, thr));
                    s = vbslq_f64(inside, s, high);
                }
                // clamp(-1, 1): below the lower end, then above the upper end; NaN stays.
                let s = vbslq_f64(vcltq_f64(s, vnegq_f64(one)), vnegq_f64(one), s);
                let s = vbslq_f64(vcgtq_f64(s, one), one, s);
                vst1_f32(y.add(at), vcvt_f32_f64(vmulq_f64(s, trim)));
            };
            while i + 2 <= k {
                let gain = vld1q_f64(w.gains.as_ptr().add(i));
                // `env(i)` of two samples (`h / 2^30` and `h * 2^-30` are the same exact value)
                let h = vcvtq_f64_u64(vmovl_u32(vld1_u32(w.h.as_ptr().add(i))));
                let env = vmaxnmq_f64(vld1q_f64(w.now.as_ptr().add(i)), vmulq_f64(h, vdupq_n_f64(1.0 / ENV_ONE)));
                let over = vld1q_f64(overs.as_ptr().add(i));
                let trim = vld1q_f64(w.trim.as_ptr().add(i));
                lane(w.sl.as_ptr(), i, gain, env, over, trim, left.as_mut_ptr());
                lane(w.sr.as_ptr(), i, gain, env, over, trim, right.as_mut_ptr());
                i += 2;
            }
        }
        if i < k {
            let (gain, env) = (w.gains[i], w.env(i));
            let y = |v: f64| (self.shape::<GUARD>(v, env, overs[i]).clamp(-1.0, 1.0) * w.trim[i]) as f32;
            (left[i], right[i]) = (y(w.sl[i] as f64 * gain), y(w.sr[i] as f64 * gain));
        }
    }

    /// Output for one limited sample `v`, given the smooth envelope `env` (peak of the limited
    /// signal over the threshold, 0..1) and the amount of within-cycle shaping `over`.
    #[inline]
    fn shape<const GUARD: bool>(&self, v: f64, env: f64, over: f64) -> f64 {
        let a = v.abs() / self.thr;
        let e = self.lift;
        if a <= 1.0 {
            let env = env.max(a);
            let mut g = if GUARD {
                (1.0 - e) * (1.0 + 0.5 * env * (1.0 - env)) + e * (2.0 - env)
            } else {
                1.0 + e * (1.0 - env)
            };
            g += over * (env - a);
            v * g
        } else {
            // A peak the attack let through: fold it back instead of passing it.
            let d = (a - 1.0).min(0.5);
            let fold = 1.0 - d * d;
            let y = if GUARD { fold } else { (1.0 - e) * a + e * fold };
            (y * self.thr).copysign(v)
        }
    }
}

impl Module for ClearLimiter {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, _max_block: usize) {
        let sr = if sample_rate.is_finite() && sample_rate >= 1000.0 { sample_rate as f64 } else { 48_000.0 };
        self.sr = sr;
        let scale = sr / 48_000.0;
        // HANDOFF 3.1: 148 samples at 48 kHz. Kept constant in time at other rates.
        let latency = ((LATENCY_AT_48K * scale).round() as usize).max(FIR_HALF + 9);
        let lead = ((DET_LEAD_AT_48K * scale).round() as usize).clamp(1, latency - FIR_HALF);
        let window = ((DET_WINDOW_AT_48K * scale).round() as usize).max(lead + 1);
        self.latency = latency;
        self.det_delay = latency - lead;
        // (a pass reads up to a chunk behind the pass that wrote)
        let ring = (latency + FIR_TAPS + 2 + CHUNK).next_power_of_two();
        self.ring_l = vec![0.0; ring];
        self.ring_r = vec![0.0; ring];
        self.ring_mask = ring - 1;
        self.det_max = SlidingMax::with_window(window);
        self.env_hold = SlidingMax::with_window((ENV_HOLD_MS * sr / 1000.0).round() as usize);
        self.env_mean1 = BoxMean::with_len((ENV_MEAN1_MS * sr / 1000.0).round() as usize);
        self.env_mean2 = BoxMean::with_len((ENV_MEAN2_MS * sr / 1000.0).round() as usize);
        self.prepared = true;
        self.reset();
        self.update();
    }

    fn reset(&mut self) {
        for v in self.ring_l.iter_mut() {
            *v = 0.0;
        }
        for v in self.ring_r.iter_mut() {
            *v = 0.0;
        }
        self.write = 0;
        self.det_max.clear();
        self.rel_q = [0.0; 2];
        self.rel_count = 0;
        self.att_a = [0.0; 2];
        self.slow_in = 0.0;
        self.slow_s = [0.0; 3];
        self.env_hold.clear();
        self.env_mean1.clear();
        self.env_mean2.clear();
        self.meter_db = 0.0;
        self.fresh = true;
        self.gain_in = self.gain_in_target;
        self.trim = self.trim_target;
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if index >= PARAM_COUNT || !value.is_finite() {
            return;
        }
        let p = &PARAMS[index];
        self.values[index] = value.clamp(p.min, p.max);
        self.update();
    }

    fn latency(&self) -> usize {
        self.latency
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if !self.prepared || n == 0 {
            return;
        }
        self.fresh = false;
        let mut deepest = 0.0f64;
        for (l, r) in left[..n].chunks_mut(CHUNK).zip(right[..n].chunks_mut(CHUNK)) {
            self.chunk(l, r, &mut deepest);
        }

        // Meter: instant rise, linear fall of 20 dB per second (SPEC_LIMITERS.md 62, 62.1).
        let fall = 20.0 * n as f32 / self.sr as f32;
        self.meter_db = (self.meter_db - fall).max(deepest as f32).max(0.0);
    }

    fn meters(&self) -> Meters {
        Meters { reduction_db: self.meter_db, ..Meters::default() }
    }
}
