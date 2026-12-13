//! Look-ahead wall limiter with manual and programme-dependent release.
//!
//! One module, two measured behaviours selected by the `style` parameter:
//!
//! * **Contour** follows source G of `spec/MASTER_BRIEF.md` (`spec/params/` table for G,
//!   sections 1, 3, 4, 5, 6): 36 samples of delay at 48 kHz, no knee, two-pole release in the
//!   linear gain domain, four programme-dependent automatic release profiles, a 0.06 dB
//!   margin on the reconstructed peak, an input soft clipper with three curves.
//! * **Leveller** follows source H (`spec/params/` table for H, sections 2 to 5): 64 samples
//!   of delay, gain below the limit exactly ceiling minus threshold, sample-peak limiting at
//!   exactly the ceiling, one-pole release, one automatic release.
//!
//! Own addition, not measured from any source: `strictTruePeak`, a second look-ahead stage
//! that holds the reconstructed (inter-sample) peak under the ceiling.
//!
//! Signal flow (G section 1 for the order of clipper and gain):
//! soft clip -> gain -> limiter -> [strict true-peak stage] -> output.
//!
//! Everything is allocated in `prepare`. `process`, `set_param` and `reset` do not allocate,
//! lock or panic: every buffer is a power of two indexed through a mask.

#![deny(unsafe_code)]

use olm_api::{Kind, Meters, Module, ParamDesc};

pub const P_STYLE: usize = 0;
pub const P_DRIVE: usize = 1;
pub const P_THRESHOLD: usize = 2;
pub const P_CEILING: usize = 3;
pub const P_AUTO_RELEASE: usize = 4;
pub const P_RELEASE: usize = 5;
pub const P_PROFILE: usize = 6;
pub const P_SOFT_CLIP: usize = 7;
pub const P_SOFT_CLIP_THRESHOLD: usize = 8;
pub const P_SOFT_CLIP_CURVE: usize = 9;
pub const P_STRICT_TRUE_PEAK: usize = 10;
const N_PARAMS: usize = 11;

pub const STYLE_CONTOUR: f32 = 0.0;
pub const STYLE_LEVELLER: f32 = 1.0;

static STYLE_LABELS: [&str; 2] = ["Contour", "Leveller"];
static PROFILE_LABELS: [&str; 4] = ["Universal", "Dense", "Natural", "Voice"];
static CURVE_LABELS: [&str; 3] = ["Wide knee", "Continuous", "Narrow knee"];

static PARAMS: [ParamDesc; N_PARAMS] = [
    ParamDesc::choice("style", "Style", &STYLE_LABELS, 0),
    ParamDesc::new("drive", "Drive", 0.0, 18.0, 0.0, Kind::Db),
    ParamDesc::new("threshold", "Threshold", -30.0, 0.0, 0.0, Kind::Db),
    ParamDesc::new("ceiling", "Ceiling", -30.0, 0.0, -0.2, Kind::Db),
    ParamDesc::toggle("autoRelease", "Auto Release", true),
    ParamDesc::new("release", "Release", 0.01, 3000.0, 200.0, Kind::Ms).log(),
    ParamDesc::choice("profile", "Auto Profile", &PROFILE_LABELS, 0),
    ParamDesc::toggle("softClip", "Soft Clip", false),
    ParamDesc::new("softClipThreshold", "Soft Clip Threshold", -20.0, 0.0, 0.0, Kind::Db),
    ParamDesc::choice("softClipCurve", "Soft Clip Curve", &CURVE_LABELS, 0),
    ParamDesc::toggle("strictTruePeak", "Strict True Peak", false),
];

// ---------------------------------------------------------------------------------------
// Model constants. Each one names the measurement it was fitted to.
// ---------------------------------------------------------------------------------------

/// The numbers that shape the release. Public only so the fitting test (feature `tuning`)
/// can move them; the plugin never touches them.
#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    /// Contour, manual: time constant of each of the two cascaded poles as a share of the
    /// release setting. Fitted to G section 5 (63 % at 0.39 x, 90 % at 0.75 x the setting).
    pub contour_manual_ratio: f64,
    /// Contour: how long the gain is held after the last peak before the release starts, ms.
    /// Fitted to the depth 3 ms after the bursts of the burst-length table (G section 5).
    pub contour_hold_ms: f64,
    /// Contour, auto: pole time constant in ms of the slow stage, per profile. G section 5:
    /// "the shape of a manual release of about 2000 ms", the fourth profile exactly half.
    pub contour_slow_ms: [f64; 4],
    /// Contour, auto: pole time constant in ms of the fast stage (short peaks), per profile.
    pub contour_fast_ms: [f64; 4],
    /// Contour, auto: how long limiting must last before the slow stage starts to charge, ms.
    pub contour_qualify_ms: [f64; 4],
    /// Contour, auto: charge time constant of the slow stage's output pole, ms.
    pub contour_charge_out_ms: [f64; 4],
    /// Contour, auto: charge time constant of the slow stage's inner pole, ms.
    pub contour_charge_in_ms: [f64; 4],
    /// Leveller, manual: pole time constant as a share of the setting. H section 4
    /// (50 % at 0.19 x, 90 % at 0.79 x, 99 % at about 1.7 x).
    pub leveller_manual_ratio: f64,
    /// Leveller, auto: fast stage pole, ms.
    pub leveller_fast_ms: f64,
    /// Leveller, auto: qualification time, ms.
    pub leveller_qualify_ms: f64,
    /// Leveller, auto: charge time constant of the slow stage's inner pole, ms (a pole in dB).
    pub leveller_charge_ms: f64,
    /// Leveller, auto: charge time constant of the slow stage's output pole, ms (a pole in dB).
    pub leveller_charge_out_ms: f64,
    /// Leveller, auto: release time constant of the slow stage's output pole, ms.
    pub leveller_smooth_ms: f64,
    /// Leveller, auto: slow stage release time constant, ms.
    pub leveller_slow_ms: f64,
    /// Leveller, auto: the slow stage works on gain raised to this power.
    pub leveller_power: f64,
    /// Strict stage: pole time constant of its two-pole release, ms.
    pub strict_release_ms: f64,
    /// Strict stage: safety margin under the ceiling, dB (positive).
    pub strict_margin_db: f64,
}

impl Tuning {
    pub const DEFAULT: Tuning = Tuning {
        contour_manual_ratio: 0.2165,
        contour_hold_ms: 0.85,
        contour_slow_ms: [433.0, 433.0, 433.0, 216.5],
        contour_fast_ms: [0.8, 0.5, 3.8, 0.3],
        contour_qualify_ms: [5.0, 8.0, 7.0, 12.0],
        contour_charge_out_ms: [8.0, 4.0, 3.0, 3.0],
        contour_charge_in_ms: [26.0, 10.0, 12.0, 8.0],
        leveller_manual_ratio: 0.435,
        leveller_fast_ms: 0.2,
        leveller_qualify_ms: 14.0,
        leveller_charge_ms: 130.0,
        leveller_charge_out_ms: 40.0,
        leveller_smooth_ms: 15.0,
        leveller_slow_ms: 192.0,
        leveller_power: 0.55,
        strict_release_ms: 30.0,
        strict_margin_db: 0.02,
    };
}

/// Contour: delay in samples at 48 kHz (G section 1: 36 measured, 35 reported by the original).
const CONTOUR_DELAY_48K: f64 = 36.0;
/// Leveller: delay in samples at 48 kHz (H section 1 and 2).
const LEVELLER_DELAY_48K: f64 = 64.0;
/// Contour: margin of the reconstructed-peak path under the ceiling, dB (G section 3: a
/// steady sine is held at ceiling - 0.06 dB in every case).
const CONTOUR_TP_MARGIN_DB: f64 = 0.06;
/// Contour: droop of the reconstructed-peak detector at 12 kHz, dB (G section 6: the
/// inter-sample tone comes out 0.07 dB over the ceiling while the 1 kHz sine is 0.06 under).
const CONTOUR_TP_DROOP_12K_DB: f64 = 0.13;
/// Continuous soft-clip curve: scale of the error-function shaper relative to the threshold
/// (G section 4: -0.09 dB and -50 dB third harmonic for a sine at the threshold).
const CONTINUOUS_SCALE: f64 = 5.05;

/// Contour detector: 3 fractional phases (4x), 16-tap interpolator widened to 18 by the droop.
const DET_PHASES: usize = 3;
const DET_TAPS: usize = 18;
const DET_HALF: usize = 9;
/// Strict stage detector: 7 fractional phases (8x), 128 taps per phase.
const GRD_PHASES: usize = 7;
const GRD_TAPS: usize = 128;
const GRD_HALF: usize = 64;
/// Strict stage detector: Kaiser beta of the interpolator.
const GRD_BETA: f64 = 4.0;
/// Strict stage: the interpolator cannot reconstruct the top of the band (above about 0.49 x
/// the sample rate). A low-pass with its half-amplitude point here splits that part off; its
/// envelope is added to the peak estimate.
const GRD_TOP_EDGE: f64 = 0.488;
/// Strict stage: samples either side over which the top-of-band envelope is held.
const GRD_TOP_SPAN: usize = 32;
/// Strict stage: weight of the top-of-band envelope in the peak estimate.
const GRD_TOP_WEIGHT: f64 = 1.0;
/// Strict stage: samples on each side of a peak over which its gain is held flat.
const GRD_FLAT: usize = 16;
/// Strict stage: length of its gain ramp in samples at 48 kHz.
const GRD_RAMP_48K: f64 = 48.0;
/// Strict stage: how many of the newest samples bear on one estimate. `shape` compares, for
/// the sample `sense` saw last, its reconstructed peak (kernel window: the samples 33 to 160
/// back) plus the largest top-of-band value of the last `2 * TOP_SPAN + 2` senses, each of
/// which reads the 129 samples back from its own: 65 + 128 + 1 samples in all.
const GRD_HOT: usize = 2 * GRD_TOP_SPAN + 2 * GRD_HALF + 2;
/// `process` works in chunks of this many samples: the input stage for all of them, then
/// either the constant gain of a chunk in which nothing moves or sample by sample.
const CHUNK: usize = 32;

// ---------------------------------------------------------------------------------------
// Small building blocks
// ---------------------------------------------------------------------------------------

#[inline]
fn db_to_lin(db: f64) -> f64 {
    (db * (core::f64::consts::LN_10 / 20.0)).exp()
}

#[inline]
fn pole(ms: f64, sr: f64) -> f64 {
    let samples = ms * 0.001 * sr;
    if samples <= 1.0e-6 {
        1.0
    } else {
        1.0 - (-1.0 / samples).exp()
    }
}

fn pow2_at_least(n: usize) -> usize {
    let mut p = 2;
    while p < n {
        p <<= 1;
    }
    p
}

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    let mut k = 1.0;
    while k < 60.0 {
        term *= q / (k * k);
        sum += term;
        if term < 1e-18 * sum {
            break;
        }
        k += 1.0;
    }
    sum
}

/// Kaiser-windowed sinc sampled at `j - frac`, j = -(taps/2 - 1) ..= taps/2, unit DC gain.
fn interp_kernel(out: &mut [f64], frac: f64, beta: f64) {
    let taps = out.len();
    let half = (taps / 2) as f64;
    let norm = bessel_i0(beta);
    let mut sum = 0.0;
    for (i, o) in out.iter_mut().enumerate() {
        let j = i as f64 - (half - 1.0);
        let t = j - frac;
        let s = if t.abs() < 1e-12 { 1.0 } else { (core::f64::consts::PI * t).sin() / (core::f64::consts::PI * t) };
        let r = t / half;
        let w = if r.abs() >= 1.0 { 0.0 } else { bessel_i0(beta * (1.0 - r * r).sqrt()) / norm };
        *o = s * w;
        sum += *o;
    }
    if sum.abs() > 1e-12 {
        for o in out.iter_mut() {
            *o /= sum;
        }
    }
}

/// erf by its power series (|z| < 3) and the asymptotic series beyond. Smooth and odd.
fn erf(z: f64) -> f64 {
    let a = z.abs();
    if a < 3.0 {
        let z2 = z * z;
        let mut term = z;
        let mut sum = z;
        let mut n = 0.0;
        while n < 80.0 {
            n += 1.0;
            term *= -z2 / n;
            let add = term / (2.0 * n + 1.0);
            sum += add;
            if add.abs() < 1e-13 {
                break;
            }
        }
        sum * core::f64::consts::FRAC_2_SQRT_PI
    } else {
        let z2 = a * a;
        let c = (-z2).exp() / (a * core::f64::consts::PI.sqrt()) * (1.0 - 0.5 / z2 + 0.75 / (z2 * z2));
        let v = 1.0 - c;
        if z < 0.0 {
            -v
        } else {
            v
        }
    }
}

/// erf of two values at once (the two channels), each to the bit what `erf` gives: the power
/// series of both run side by side as two lanes, and a lane keeps its sum from the term at
/// which `erf` would have stopped.
#[cfg(target_arch = "aarch64")]
#[allow(unsafe_code)]
#[inline]
fn erf_pair(z: [f64; 2]) -> [f64; 2] {
    use core::arch::aarch64::*;
    if !(z[0].abs() < 3.0 && z[1].abs() < 3.0) {
        return [erf(z[0]), erf(z[1])];
    }
    let mut out = [0.0f64; 2];
    // SAFETY: NEON is part of every aarch64 target Rust builds for; the two memory accesses
    // are to local arrays of exactly two doubles.
    unsafe {
        let zv = vld1q_f64(z.as_ptr());
        let minus_z2 = vnegq_f64(vmulq_f64(zv, zv));
        let tiny = vdupq_n_f64(1e-13);
        let mut term = zv;
        let mut sum = zv;
        let mut live = vdupq_n_u64(u64::MAX);
        let mut n = 0.0f64;
        // Four terms between two looks at the stop: a lane that has stopped keeps its sum
        // whatever is worked after it, and 80 is a multiple of four.
        while n < 80.0 {
            for _ in 0..4 {
                n += 1.0;
                term = vmulq_f64(term, vdivq_f64(minus_z2, vdupq_n_f64(n)));
                let add = vdivq_f64(term, vdupq_n_f64(2.0 * n + 1.0));
                sum = vbslq_f64(live, vaddq_f64(sum, add), sum);
                live = vbicq_u64(live, vcltq_f64(vabsq_f64(add), tiny));
            }
            if vgetq_lane_u64::<0>(live) | vgetq_lane_u64::<1>(live) == 0 {
                break;
            }
        }
        vst1q_f64(out.as_mut_ptr(), vmulq_f64(sum, vdupq_n_f64(core::f64::consts::FRAC_2_SQRT_PI)));
    }
    out
}

#[cfg(not(target_arch = "aarch64"))]
#[inline]
fn erf_pair(z: [f64; 2]) -> [f64; 2] {
    [erf(z[0]), erf(z[1])]
}

/// Audio delay line with history. Every sample is written twice, one buffer length apart, so
/// the most recent samples are always available as one contiguous slice.
struct Ring {
    /// Two halves of `mask + 1` samples each, from construction on.
    buf: Vec<f32>,
    mask: usize,
    pos: usize,
}

impl Default for Ring {
    fn default() -> Self {
        Ring { buf: vec![0.0; 4], mask: 1, pos: 0 }
    }
}

// Unchecked accesses, each index in range by the mask its buffer was made for (the checked forms
// cost 5 to 15 % of the whole module).
impl Ring {
    fn alloc(&mut self, min_len: usize) {
        let n = pow2_at_least(min_len);
        self.buf = vec![0.0; 2 * n];
        self.mask = n - 1;
        self.pos = 0;
    }
    fn clear(&mut self) {
        for v in self.buf.iter_mut() {
            *v = 0.0;
        }
        self.pos = 0;
    }
    #[inline(always)]
    #[allow(unsafe_code)]
    fn push(&mut self, v: f32) {
        self.pos = (self.pos + 1) & self.mask;
        // SAFETY: `buf` holds 2 * (mask + 1) samples and `pos <= mask`.
        unsafe {
            *self.buf.get_unchecked_mut(self.pos) = v;
            *self.buf.get_unchecked_mut(self.pos + self.mask + 1) = v;
        }
    }
    /// `back` = 0 is the sample just pushed.
    #[inline(always)]
    #[allow(unsafe_code)]
    fn at(&self, back: usize) -> f32 {
        // SAFETY: `buf` holds more than `mask` samples and the index is taken `& mask`.
        unsafe { *self.buf.get_unchecked(self.pos.wrapping_sub(back) & self.mask) }
    }
    /// `len` samples, oldest first, the last of them `back` samples before the newest.
    /// Empty when the request is longer than the history.
    #[inline(always)]
    #[allow(unsafe_code)]
    fn window(&self, len: usize, back: usize) -> &[f32] {
        let end = self.pos + self.mask + 2;
        if back + len > self.mask + 1 {
            return &[];
        }
        // SAFETY: `end <= 2 * (mask + 1)`, the length of `buf`, and `back + len < end`.
        unsafe { self.buf.get_unchecked(end - back - len..end - back) }
    }
}

/// `P` kernel rows, laid out so that the sums of all of them over two windows (the two
/// channels) are worked side by side. Every sum is the one the former one-row routine gave,
/// to the bit: four partial sums over the taps 0, 4, 8 ..., 1, 5, 9 ... and so on, each in
/// tap order, one more over the taps past the last whole four, then
/// `p0 + p1 + p2 + p3 + rest`. A product and its addition stay two operations (never a fused
/// multiply-add), and a lane does to its partial sum exactly what the scalar code did.
#[derive(Default)]
struct Bank<const P: usize> {
    /// Per four taps, the rows.
    quads: Vec<[[f32; 4]; P]>,
    /// The taps past the last whole four, per tap the rows.
    tail: Vec<[f32; P]>,
}

impl<const P: usize> Bank<P> {
    /// Takes the rows (all of one length). Allocates: for `prepare` only.
    #[allow(clippy::needless_range_loop)]
    fn set(&mut self, rows: [&[f32]; P]) {
        let taps = rows.iter().map(|r| r.len()).min().unwrap_or(0);
        self.quads = vec![[[0.0; 4]; P]; taps / 4];
        self.tail = vec![[0.0; P]; taps % 4];
        for (p, row) in rows.iter().enumerate() {
            for (i, v) in row.iter().take(taps).enumerate() {
                if i / 4 < self.quads.len() {
                    self.quads[i / 4][p][i % 4] = *v;
                } else {
                    self.tail[i % 4][p] = *v;
                }
            }
        }
    }

    /// The sums of every row over `wl` and over `wr`. A window of another length than the
    /// rows (the empty one of a ring without history) gives zeros, as the sum over nothing.
    #[allow(clippy::needless_range_loop)]
    #[allow(unsafe_code)]
    #[inline(always)]
    fn run(&self, wl: &[f32], wr: &[f32]) -> ([f32; P], [f32; P]) {
        let whole = 4 * self.quads.len();
        let mut out = ([0.0f32; P], [0.0f32; P]);
        if wl.len() != whole + self.tail.len() || wr.len() != wl.len() {
            return out;
        }
        let mut sl = [[0.0f32; 4]; P];
        let mut sr = [[0.0f32; 4]; P];
        #[cfg(target_arch = "aarch64")]
        // SAFETY: NEON is part of every aarch64 target Rust builds for. Both windows hold
        // `whole` samples or more (checked above), every row of `quads` holds four, and the
        // stores go to local arrays of four.
        unsafe {
            use core::arch::aarch64::*;
            let mut al = [vdupq_n_f32(0.0); P];
            let mut ar = [vdupq_n_f32(0.0); P];
            for (i, q) in self.quads.iter().enumerate() {
                let xl = vld1q_f32(wl.as_ptr().add(4 * i));
                let xr = vld1q_f32(wr.as_ptr().add(4 * i));
                for p in 0..P {
                    let h = vld1q_f32(q[p].as_ptr());
                    al[p] = vaddq_f32(al[p], vmulq_f32(h, xl));
                    ar[p] = vaddq_f32(ar[p], vmulq_f32(h, xr));
                }
            }
            for p in 0..P {
                vst1q_f32(sl[p].as_mut_ptr(), al[p]);
                vst1q_f32(sr[p].as_mut_ptr(), ar[p]);
            }
        }
        #[cfg(not(target_arch = "aarch64"))]
        for (q, (xl, xr)) in self.quads.iter().zip(wl.as_chunks::<4>().0.iter().zip(wr.as_chunks::<4>().0.iter())) {
            for p in 0..P {
                for j in 0..4 {
                    sl[p][j] += q[p][j] * xl[j];
                    sr[p][j] += q[p][j] * xr[j];
                }
            }
        }
        let mut rest_l = [0.0f32; P];
        let mut rest_r = [0.0f32; P];
        for (t, (xl, xr)) in self.tail.iter().zip(wl[whole..].iter().zip(wr[whole..].iter())) {
            for p in 0..P {
                rest_l[p] += t[p] * xl;
                rest_r[p] += t[p] * xr;
            }
        }
        for p in 0..P {
            out.0[p] = sl[p][0] + sl[p][1] + sl[p][2] + sl[p][3] + rest_l[p];
            out.1[p] = sr[p][0] + sr[p][1] + sr[p][2] + sr[p][3] + rest_r[p];
        }
        out
    }
}

/// Sliding minimum or maximum over the last `window` values (monotonic queue).
struct Wedge {
    /// `val` and `idx` hold `mask + 1` entries each, from construction on.
    val: Vec<f64>,
    idx: Vec<usize>,
    mask: usize,
    head: usize,
    tail: usize,
    n: usize,
    is_max: bool,
}

impl Default for Wedge {
    fn default() -> Self {
        Wedge { val: vec![1.0; 2], idx: vec![0; 2], mask: 1, head: 0, tail: 0, n: 0, is_max: false }
    }
}

impl Wedge {
    fn alloc(&mut self, max_window: usize, is_max: bool) {
        let n = pow2_at_least(max_window + 2);
        self.val = vec![1.0; n];
        self.idx = vec![0; n];
        self.mask = n - 1;
        self.is_max = is_max;
        self.clear();
    }
    fn clear(&mut self) {
        self.head = 0;
        self.tail = 0;
        self.n = 0;
    }
    #[inline(always)]
    #[allow(unsafe_code)]
    fn push(&mut self, v: f64, window: usize) -> f64 {
        let m = self.mask;
        let window = window.clamp(1, m);
        self.n = self.n.wrapping_add(1);
        while self.tail != self.head {
            // SAFETY: `val` holds `mask + 1` entries and the index is taken `& mask`.
            let last = unsafe { *self.val.get_unchecked(self.tail.wrapping_sub(1) & m) };
            let drop = if self.is_max { last <= v } else { last >= v };
            if drop {
                self.tail = self.tail.wrapping_sub(1);
            } else {
                break;
            }
        }
        let t = self.tail & m;
        // SAFETY: `val` and `idx` hold `mask + 1` entries each and `t` is taken `& mask`.
        unsafe {
            *self.val.get_unchecked_mut(t) = v;
            *self.idx.get_unchecked_mut(t) = self.n;
        }
        self.tail = self.tail.wrapping_add(1);
        while self.tail.wrapping_sub(self.head) > 1 {
            // SAFETY: `idx` holds `mask + 1` entries and the index is taken `& mask`.
            let first = unsafe { *self.idx.get_unchecked(self.head & m) };
            if self.n.wrapping_sub(first) >= window {
                self.head = self.head.wrapping_add(1);
            } else {
                break;
            }
        }
        // SAFETY: `val` holds `mask + 1` entries and the index is taken `& mask`.
        unsafe { *self.val.get_unchecked(self.head & m) }
    }
    /// Holds nothing, or one value that is 1: a push of 1 then returns 1 and leaves it so.
    #[inline]
    #[allow(unsafe_code)]
    fn resting(&self) -> bool {
        match self.tail.wrapping_sub(self.head) {
            0 => true,
            // SAFETY: `val` holds `mask + 1` entries and the index is taken `& mask`.
            1 => unsafe { *self.val.get_unchecked(self.head & self.mask) == 1.0 },
            _ => false,
        }
    }
    /// What `k` pushes of 1 do to a resting queue (`k` at least 1): the one entry is the
    /// newest value.
    #[inline]
    #[allow(unsafe_code)]
    fn coast(&mut self, k: usize) {
        self.n = self.n.wrapping_add(k);
        let t = self.head & self.mask;
        // SAFETY: `val` and `idx` hold `mask + 1` entries each and `t` is taken `& mask`.
        unsafe {
            *self.val.get_unchecked_mut(t) = 1.0;
            *self.idx.get_unchecked_mut(t) = self.n;
        }
        self.tail = self.head.wrapping_add(1);
    }
}

/// Moving average with an exact running sum (the sum is rebuilt every `len` samples).
struct BoxAvg {
    /// `mask + 1` values, from construction on.
    buf: Vec<f64>,
    mask: usize,
    pos: usize,
    len: usize,
    run: f64,
    fresh: f64,
    count: usize,
    /// How many of the newest pushes in a row had the newest value (to the bit).
    same: usize,
}

/// `BoxAvg::same` of a cleared average: as if 1 had been pushed for ever.
const STEADY: usize = usize::MAX / 2;

impl Default for BoxAvg {
    fn default() -> Self {
        BoxAvg { buf: vec![1.0; 2], mask: 1, pos: 0, len: 1, run: 1.0, fresh: 0.0, count: 0, same: STEADY }
    }
}

impl BoxAvg {
    fn alloc(&mut self, max_len: usize) {
        let n = pow2_at_least(max_len + 2);
        self.buf = vec![1.0; n];
        self.mask = n - 1;
        self.len = 1;
        self.clear();
    }
    fn set_len(&mut self, len: usize) {
        self.len = len.clamp(1, self.mask);
        self.clear();
    }
    fn clear(&mut self) {
        for v in self.buf.iter_mut() {
            *v = 1.0;
        }
        self.pos = 0;
        self.run = self.len as f64;
        self.fresh = 0.0;
        self.count = 0;
        self.same = STEADY;
    }
    #[inline(always)]
    #[allow(unsafe_code)]
    fn push(&mut self, v: f64) -> f64 {
        // SAFETY: `buf` holds `mask + 1` values and the index is taken `& mask`.
        let newest = unsafe { *self.buf.get_unchecked(self.pos & self.mask) };
        self.same = if v.to_bits() == newest.to_bits() { self.same.saturating_add(1) } else { 1 };
        self.pos = (self.pos + 1) & self.mask;
        // SAFETY: `buf` holds `mask + 1` values; one index is taken `& mask`, `pos` just was.
        let old = unsafe {
            let old = *self.buf.get_unchecked(self.pos.wrapping_sub(self.len) & self.mask);
            *self.buf.get_unchecked_mut(self.pos) = v;
            old
        };
        self.run += v - old;
        self.fresh += v;
        self.count += 1;
        if self.count >= self.len {
            self.run = self.fresh;
            self.fresh = 0.0;
            self.count = 0;
        }
        self.run / self.len as f64
    }
    /// The mean no longer moves while `v` keeps coming: the newest `2 * len` pushes were all
    /// `v`. Then every value a push reads is `v`, the running sum takes `v - v` (it keeps its
    /// value: it is not zero), and each rebuild adds `len` times `v` to 0 in the same order
    /// as the one before, which already was made of `v` alone.
    #[inline]
    #[allow(unsafe_code)]
    fn frozen_at(&self, v: f64) -> bool {
        // SAFETY: `buf` holds `mask + 1` values and the index is taken `& mask`.
        let newest = unsafe { *self.buf.get_unchecked(self.pos & self.mask) };
        self.same >= 2 * self.len && newest.to_bits() == v.to_bits()
    }
    /// What `push` returns while the average is frozen.
    #[inline]
    fn mean(&self) -> f64 {
        self.run / self.len as f64
    }
    /// What `k` pushes of the newest value do to a frozen average.
    #[inline]
    #[allow(unsafe_code)]
    fn coast(&mut self, k: usize) {
        // SAFETY: `buf` holds `mask + 1` values and the index is taken `& mask`.
        let v = unsafe { *self.buf.get_unchecked(self.pos & self.mask) };
        if self.same <= self.mask {
            // not every slot of the ring holds `v` yet
            for _ in 0..k {
                self.pos = (self.pos + 1) & self.mask;
                // SAFETY: `buf` holds `mask + 1` values and `pos` was just taken `& mask`.
                unsafe { *self.buf.get_unchecked_mut(self.pos) = v };
            }
        } else {
            self.pos = (self.pos + k) & self.mask;
        }
        // `fresh` is the sum of the pushes since the last rebuild, added one at a time to 0
        let total = self.count + k;
        let after = total % self.len;
        if v == 1.0 {
            self.fresh = after as f64;
        } else {
            let (mut fresh, adds) = if total < self.len { (self.fresh, k) } else { (0.0, after) };
            for _ in 0..adds {
                fresh += v;
            }
            self.fresh = fresh;
        }
        self.count = after;
        self.same = self.same.saturating_add(k);
    }
}

// ---------------------------------------------------------------------------------------
// Release envelope
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
struct EnvCfg {
    auto: bool,
    two_pole: bool,
    k_manual: f64,
    k_fast: f64,
    k_slow: f64,
    k_follow: f64,
    geometric: bool,
    k_charge_in: f64,
    k_charge_out: f64,
    use_power: bool,
    power: f64,
    inv_power: f64,
    qualify: usize,
}

#[derive(Clone, Copy)]
struct EnvState {
    y1: f64,
    y2: f64,
    s1: f64,
    s2: f64,
    /// The last argument and result of each of the two powers of the slow stage. Not state of
    /// the envelope: a power of the same bits is the same bits, so it is not taken again while
    /// its argument repeats (the look-ahead holds `qualified` for many samples).
    raised: [f64; 2],
    rooted: [f64; 2],
}

impl EnvState {
    /// 1 to any power is 1, so the kept powers of the rest state hold for every exponent.
    const REST: EnvState = EnvState { y1: 1.0, y2: 1.0, s1: 1.0, s2: 1.0, raised: [1.0; 2], rooted: [1.0; 2] };

    /// Drops the kept powers (the exponent changed). The arguments are gains, never NaN.
    fn forget(&mut self) {
        self.raised = [f64::NAN; 2];
        self.rooted = [f64::NAN; 2];
    }

    /// The four values of the envelope are the same bits.
    fn same_as(&self, o: &EnvState) -> bool {
        self.y1.to_bits() == o.y1.to_bits()
            && self.y2.to_bits() == o.y2.to_bits()
            && self.s1.to_bits() == o.s1.to_bits()
            && self.s2.to_bits() == o.s2.to_bits()
    }

    /// `held` is the look-ahead minimum of the required gain (<= 1); `qualified` is the
    /// largest `held` of the last `qualify` samples (only used in auto). Returns a gain that
    /// is never above `held`.
    #[inline]
    fn step(&mut self, c: &EnvCfg, held: f64, qualified: f64) -> f64 {
        let k = if c.auto { c.k_fast } else { c.k_manual };
        // Fast / manual stage: down at once, up through one or two poles (linear gain).
        self.y1 = held.min(self.y1 + k * (1.0 - self.y1));
        let fast = if c.two_pole {
            self.y2 = self.y1.min(self.y2 + k * (self.y1 - self.y2));
            self.y2
        } else {
            self.y1
        };
        if !c.auto {
            return fast;
        }
        // Slow stage: two cascaded poles on gain^power. Both charge only towards reduction
        // that has lasted; the output pole charges faster than the inner one, so a
        // medium-length peak leaves the pair already "in motion" when the release starts.
        // Contour: power 1, equal poles (critically damped), linear charge.
        // Leveller: power below 1, a long inner and a short output pole, charge as a pole in
        // dB (a geometric step is a pole in dB whatever the power).
        let q = if c.use_power {
            if qualified.to_bits() != self.raised[0].to_bits() {
                self.raised = [qualified, qualified.powf(c.power)];
            }
            self.raised[1]
        } else {
            qualified
        };
        if q < self.s1 {
            self.s1 = charge(self.s1, q, c.k_charge_in, c.geometric);
        } else {
            self.s1 += c.k_slow * (1.0 - self.s1);
        }
        self.s2 += c.k_follow * (self.s1 - self.s2);
        if q < self.s2 {
            self.s2 = charge(self.s2, q, c.k_charge_out, c.geometric);
        }
        let slow = self.s2;
        let slow = if c.use_power {
            let s = slow.max(0.0);
            if s.to_bits() != self.rooted[0].to_bits() {
                self.rooted = [s, s.powf(c.inv_power)];
            }
            self.rooted[1]
        } else {
            slow
        };
        fast.min(slow)
    }
}

#[inline]
fn charge(state: f64, target: f64, k: f64, geometric: bool) -> f64 {
    if geometric {
        state * (k * (target / state).ln()).exp()
    } else {
        state + k * (target - state)
    }
}

// ---------------------------------------------------------------------------------------
// Strict true-peak stage (own addition)
// ---------------------------------------------------------------------------------------

#[derive(Default)]
struct Guard {
    l: Ring,
    r: Ring,
    hold: Wedge,
    top_hold: Wedge,
    ramp: BoxAvg,
    kernel: Bank<GRD_PHASES>,
    low_pass: Bank<1>,
    /// While no sample of the last `GRD_HOT` is over this, the estimate `shape` compares with
    /// the limit cannot pass it, so its kernel sums are not worked (see `prepare`).
    quiet: f64,
    /// The limit over `quiet` (see `prepare`).
    reach: f64,
    /// How many more samples the last `GRD_HOT` hold one over `quiet`.
    hot: usize,
    y1: f64,
    y2: f64,
    k_release: f64,
    window: usize,
    delay: usize,
}

impl Guard {
    fn prepare(&mut self, sr: f64) {
        let ramp = ((GRD_RAMP_48K * sr / 48000.0).round() as usize).max(2);
        // Index algebra (r[i] is the required gain for the interval between samples i and
        // i+1): the output sample j must carry a gain <= r[i] for every i in
        // [j-1-FLAT, j+FLAT]. With a minimum over `window` values followed by a mean over
        // `ramp` values this holds when delay >= ramp + FLAT - 1 and
        // window >= delay + FLAT + 2.
        self.delay = ramp + GRD_FLAT - 1;
        self.window = self.delay + GRD_FLAT + 2;
        // (the last term also covers the chunk of samples `shape` runs behind `sense`)
        let history = GRD_HALF + GRD_TOP_SPAN + 1 + self.delay + GRD_TAPS + 4;
        self.l.alloc(history);
        self.r.alloc(history);
        self.hold.alloc(self.window, false);
        self.top_hold.alloc(2 * GRD_TOP_SPAN + 4, true);
        self.ramp.alloc(ramp);
        self.ramp.set_len(ramp);
        let mut kernel = vec![[0.0f32; GRD_TAPS]; GRD_PHASES];
        let mut k = [0.0f64; GRD_TAPS];
        for (p, row) in kernel.iter_mut().enumerate() {
            interp_kernel(&mut k, (p + 1) as f64 / (GRD_PHASES + 1) as f64, GRD_BETA);
            for (a, b) in row.iter_mut().zip(k.iter()) {
                *a = *b as f32;
            }
        }
        // Linear-phase low-pass, 2*HALF+1 taps, half amplitude at GRD_TOP_EDGE x the sample
        // rate. What it removes (the top of the band) is what the interpolator cannot see.
        let norm = bessel_i0(GRD_BETA);
        let mut rows: [&[f32]; GRD_PHASES] = [&[]; GRD_PHASES];
        for (r, row) in rows.iter_mut().zip(kernel.iter()) {
            *r = &row[..];
        }
        self.kernel.set(rows);
        let mut low_pass = vec![0.0f32; 2 * GRD_HALF + 1];
        let mut sum = 0.0;
        for (i, c) in low_pass.iter_mut().enumerate() {
            let t = i as f64 - GRD_HALF as f64;
            let x = 2.0 * GRD_TOP_EDGE * t;
            let sinc = if t == 0.0 { 1.0 } else { (core::f64::consts::PI * x).sin() / (core::f64::consts::PI * x) };
            let r = t / (GRD_HALF as f64 + 1.0);
            let w = bessel_i0(GRD_BETA * (1.0 - r * r).max(0.0).sqrt()) / norm;
            let v = 2.0 * GRD_TOP_EDGE * sinc * w;
            sum += v;
            *c = v as f32;
        }
        for c in low_pass.iter_mut() {
            *c = (*c as f64 / sum) as f32;
        }
        self.low_pass.set([low_pass.as_slice()]);
        // The bound under which `sense` leaves out the kernel sums. With every sample of the
        // last GRD_HOT at most q in magnitude:
        // - a kernel sum is at most q * K, K the largest sum of magnitudes of a row: the exact
        //   sum is at most q * K, and 128 single-precision products and at most 36 additions
        //   deep (four partial sums of 32, then five terms) round it up by under 37 * 2^-24 of
        //   q * K < 2^-18 of it, plus at most 128 * 2^-150 from products that underflow;
        // - a sample of the window (the two in the peak) is at most q <= q * W, W = max(K, 1);
        // - a top-of-band value is |x_c - low-pass|: exactly x_c (1 - c) less the other taps'
        //   products, c the middle tap, so at most q * T, T = |1 - c| + L - |c|, L the sum of
        //   magnitudes of the low-pass; its sum rounds by under 2^-18 of q * L and the
        //   difference by 2^-24;
        // so the estimate (peak as f64 + top, one more rounding of 2^-53) is under
        // q * ((W + T) (1 + 2^-17) + (W + L) 2^-17) as long as q * W * 2^-18 > 2^-142, true
        // for every limit the ceiling allows. With reach = (W + T) (1 + 2^-14) + (W + L) 2^-14,
        // q = limit / reach (each sum and product here rounds by 2^-53) leaves the estimate
        // under the limit by more than 2^-17 of it: `peak > limit` is false, and the need is
        // exactly 1, whatever the kernel sums are. `sense` then returns 0 for the peak, which
        // gives that same need. Held by the unit tests below at every rate.
        let widest = kernel.iter().map(|row| row.iter().map(|v| v.abs() as f64).sum::<f64>()).fold(1.0, f64::max);
        let low = low_pass.iter().map(|v| v.abs() as f64).sum::<f64>();
        let mid = low_pass[GRD_HALF].abs() as f64;
        let top = (1.0 - low_pass[GRD_HALF] as f64).abs() + (low - mid);
        self.reach = (widest + top) * (1.0 + 1.0 / 16384.0) + (widest + low) / 16384.0;
        self.clear();
    }
    fn clear(&mut self) {
        self.l.clear();
        self.r.clear();
        self.hold.clear();
        self.top_hold.clear();
        self.ramp.clear();
        self.hot = 0;
        self.y1 = 1.0;
        self.y2 = 1.0;
    }
    fn latency(&self) -> usize {
        GRD_HALF + GRD_TOP_SPAN + 1 + self.delay
    }
    /// First half of a sample: into the delay lines, and what the detectors see of it, the
    /// top-of-band magnitude and the reconstructed peak (0 where it cannot matter). Nothing
    /// here branches on the audio but the bound, which holds for long runs, so the sums of
    /// one sample run beside those of the next.
    #[inline(always)]
    fn sense(&mut self, l: f32, r: f32) -> (f64, f32) {
        self.l.push(l);
        self.r.push(r);
        // (the input is finite: the limiter's output, clamped to the ceiling)
        self.hot = if l.abs().max(r.abs()) as f64 <= self.quiet { self.hot.saturating_sub(1) } else { GRD_HOT };
        // Top-of-band part of the sample HALF back: x - lowpass(x).
        let (ll, lr) = self.low_pass.run(self.l.window(2 * GRD_HALF + 1, 0), self.r.window(2 * GRD_HALF + 1, 0));
        let top = (self.l.at(GRD_HALF) - ll[0]).abs().max((self.r.at(GRD_HALF) - lr[0]).abs()) as f64;
        if self.hot == 0 {
            return (top, 0.0);
        }
        // Interval between samples m and m+1, m = now - HALF - TOP_SPAN - 1.
        let shift = GRD_TOP_SPAN + 1;
        let mut peak = self.l.at(GRD_HALF + shift).abs().max(self.r.at(GRD_HALF + shift).abs());
        peak = peak.max(self.l.at(GRD_HALF + shift - 1).abs()).max(self.r.at(GRD_HALF + shift - 1).abs());
        // tap i multiplies x[m + i - (HALF-1)]: the TAPS samples ending `shift` back, oldest first
        let (dl, dr) = self.kernel.run(self.l.window(GRD_TAPS, shift), self.r.window(GRD_TAPS, shift));
        for (a, b) in dl.iter().zip(dr.iter()) {
            peak = peak.max(a.abs()).max(b.abs());
        }
        (top, peak)
    }
    /// Second half, for the sample that went in `ahead` samples before the newest one: the
    /// gain from what `sense` returned for it, and the delayed audio under that gain.
    #[inline(always)]
    fn shape(&mut self, top: f64, peak: f32, limit: f64, ahead: usize) -> (f32, f32, f64) {
        // Largest top-of-band sample within TOP_SPAN samples either side of the interval.
        let top = self.top_hold.push(top, 2 * GRD_TOP_SPAN + 2);
        // Upper estimate of the reconstructed peak: what the interpolator sees plus the
        // envelope of what it cannot see.
        let peak = peak as f64 + GRD_TOP_WEIGHT * top;
        let need = if peak > limit { (limit / peak).max(1.0e-9) } else { 1.0 };
        let held = self.hold.push(need, self.window);
        self.y1 = held.min(self.y1 + self.k_release * (1.0 - self.y1));
        self.y2 = self.y1.min(self.y2 + self.k_release * (self.y1 - self.y2));
        let g = self.ramp.push(self.y2);
        let back = GRD_HALF + GRD_TOP_SPAN + 1 + self.delay + ahead;
        ((self.l.at(back) as f64 * g) as f32, (self.r.at(back) as f64 * g) as f32, g)
    }
    /// `shape` for `k` samples each of which `sense` saw under the bound (so each needs a gain
    /// of exactly 1, see `prepare`), if the gain path rests: the hold queue holds nothing or
    /// 1, so it returns 1; one step of the envelope with that 1 leaves `y1` and `y2` as they
    /// are, so every later step does too (at 1, or where the release stalls just under 1
    /// after a reduction, its step rounding back to the same value); and the average has been
    /// fed `y2` for twice its length. Then the queue and the average move by `k` pushes of 1
    /// and of `y2`, and the gain is what the average returned last. The top-of-band queue is
    /// fed as `shape` feeds it.
    #[inline]
    fn coast(&mut self, top: &[f64]) -> Option<f64> {
        if !self.hold.resting() {
            return None;
        }
        // the step of `shape` with `held` = 1
        let y1 = 1.0f64.min(self.y1 + self.k_release * (1.0 - self.y1));
        let y2 = y1.min(self.y2 + self.k_release * (y1 - self.y2));
        if y1.to_bits() != self.y1.to_bits() || y2.to_bits() != self.y2.to_bits() || !self.ramp.frozen_at(y2) {
            return None;
        }
        for t in top {
            self.top_hold.push(*t, 2 * GRD_TOP_SPAN + 2);
        }
        self.hold.coast(top.len());
        self.ramp.coast(top.len());
        Some(self.ramp.mean())
    }
}

// ---------------------------------------------------------------------------------------
// The module
// ---------------------------------------------------------------------------------------

/// The limiter. See the crate documentation and `REPORT.md`.
pub struct WallLimiter {
    params: [f32; N_PARAMS],
    tuning: Tuning,
    sr: f64,
    ready: bool,

    // derived from parameters
    leveller: bool,
    strict: bool,
    pre_gain: f64,
    ceiling: f64,
    tp_limit: f64,
    guard_limit: f64,
    clip_on: bool,
    clip_curve: usize,
    clip_threshold: f64,
    clip_max: f64,
    clip_end: f64,
    env_cfg: EnvCfg,
    delay: usize,
    window: usize,
    hold_window: usize,
    det_half: usize,

    // sizes fixed by the sample rate
    contour_delay: usize,
    leveller_delay: usize,

    // state
    in_l: Ring,
    in_r: Ring,
    hold: Wedge,
    qual: Wedge,
    ramp: BoxAvg,
    ramp_b: BoxAvg,
    env: EnvState,
    det_kernel: Bank<DET_PHASES>,
    /// The detector's sums cannot pass their limit, and no sample passes the ceiling, while
    /// every sample of the detector's window is at most this.
    quiet: f64,
    /// Upper bound of a detector sum for samples of magnitude 1 (see `prepare`).
    det_reach: f64,
    /// How many more samples the detector's window holds a sample over `quiet`.
    det_hot: usize,
    prev_tp_need: f64,
    guard: Guard,
    meter_min_gain: f64,
    meters: Meters,
}

impl Default for WallLimiter {
    fn default() -> Self {
        let mut params = [0.0; N_PARAMS];
        for (p, d) in params.iter_mut().zip(PARAMS.iter()) {
            *p = d.default;
        }
        Self {
            params,
            tuning: Tuning::DEFAULT,
            sr: 48000.0,
            ready: false,
            leveller: false,
            strict: false,
            pre_gain: 1.0,
            ceiling: 1.0,
            tp_limit: 1.0,
            guard_limit: 1.0,
            clip_on: false,
            clip_curve: 0,
            clip_threshold: 1.0,
            clip_max: 1.0,
            clip_end: 1.0,
            env_cfg: EnvCfg::default(),
            delay: 36,
            window: 28,
            hold_window: 28,
            det_half: DET_HALF,
            contour_delay: 36,
            leveller_delay: 64,
            in_l: Ring::default(),
            in_r: Ring::default(),
            hold: Wedge::default(),
            qual: Wedge::default(),
            ramp: BoxAvg::default(),
            ramp_b: BoxAvg::default(),
            env: EnvState::REST,
            det_kernel: Bank::default(),
            quiet: 0.0,
            det_reach: 4.0,
            det_hot: DET_TAPS,
            prev_tp_need: 1.0,
            guard: Guard::default(),
            meter_min_gain: 1.0,
            meters: Meters::default(),
        }
    }
}

impl WallLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Model constants, for the fitting test only.
    #[cfg(feature = "tuning")]
    pub fn tuning(&self) -> Tuning {
        self.tuning
    }

    /// Replaces the model constants, for the fitting test only.
    #[cfg(feature = "tuning")]
    pub fn set_tuning(&mut self, t: Tuning) {
        self.tuning = t;
        self.update(true);
    }

    fn max_qualify_samples(&self) -> usize {
        // Room for qualification times up to 60 ms.
        (0.060 * self.sr).ceil() as usize + 2
    }

    /// Recomputes everything derived from the parameters. `structural` clears the state
    /// (style or strict switch: the delay changes).
    fn update(&mut self, structural: bool) {
        let p = &self.params;
        let t = &self.tuning;
        let sr = self.sr;
        self.leveller = p[P_STYLE] >= 0.5;
        self.strict = p[P_STRICT_TRUE_PEAK] >= 0.5;
        let ceiling_db = p[P_CEILING] as f64;
        self.ceiling = db_to_lin(ceiling_db);
        // Contour: gain = drive (G section 3; threshold, a Leveller control, also acts so that
        // no control is dead). Leveller: gain below the limit = ceiling - threshold (H section 2).
        let mut gain_db = p[P_DRIVE] as f64 - p[P_THRESHOLD] as f64;
        if self.leveller {
            gain_db += ceiling_db;
        }
        self.pre_gain = db_to_lin(gain_db);
        self.tp_limit = self.ceiling * db_to_lin(-CONTOUR_TP_MARGIN_DB);
        // Samples already in the detector's window were held against the former level.
        self.quiet = if p[P_STYLE] >= 0.5 { self.ceiling } else { self.ceiling.min(self.tp_limit / self.det_reach) };
        self.det_hot = DET_TAPS;
        self.env.forget();

        self.clip_on = p[P_SOFT_CLIP] >= 0.5;
        self.clip_curve = (p[P_SOFT_CLIP_CURVE].round() as usize).min(2);
        self.clip_threshold = db_to_lin(p[P_SOFT_CLIP_THRESHOLD] as f64);
        // G section 4: knee starts at the threshold, output tops out 9 dB (wide) or 2 dB
        // (narrow) above it; quadratic in the linear domain.
        let knee_db = if self.clip_curve == 2 { 2.0 } else { 9.0 };
        self.clip_max = self.clip_threshold * db_to_lin(knee_db);
        self.clip_end = 2.0 * self.clip_max - self.clip_threshold;

        let auto = p[P_AUTO_RELEASE] >= 0.5;
        let release_ms = (p[P_RELEASE] as f64).clamp(0.01, 3000.0);
        let prof = (p[P_PROFILE].round() as usize).min(3);
        let mut c = EnvCfg { auto, ..EnvCfg::default() };
        if self.leveller {
            c.two_pole = false;
            c.k_manual = pole(release_ms * t.leveller_manual_ratio, sr);
            c.k_fast = pole(t.leveller_fast_ms, sr);
            c.k_slow = pole(t.leveller_slow_ms, sr);
            c.k_follow = pole(t.leveller_smooth_ms, sr);
            c.geometric = true;
            c.k_charge_in = pole(t.leveller_charge_ms, sr);
            c.k_charge_out = pole(t.leveller_charge_out_ms, sr);
            c.power = t.leveller_power.clamp(0.05, 4.0);
            c.inv_power = 1.0 / c.power;
            c.use_power = (c.power - 1.0).abs() > 1e-9;
            c.qualify = (t.leveller_qualify_ms * 0.001 * sr).round() as usize;
            self.delay = self.leveller_delay;
            self.det_half = 0;
        } else {
            c.two_pole = true;
            c.k_manual = pole(release_ms * t.contour_manual_ratio, sr);
            c.k_fast = pole(t.contour_fast_ms[prof], sr);
            c.k_slow = pole(t.contour_slow_ms[prof], sr);
            c.k_follow = c.k_slow;
            c.geometric = false;
            c.k_charge_in = pole(t.contour_charge_in_ms[prof], sr);
            c.k_charge_out = pole(t.contour_charge_out_ms[prof], sr);
            c.power = 1.0;
            c.inv_power = 1.0;
            c.use_power = false;
            c.qualify = (t.contour_qualify_ms[prof] * 0.001 * sr).round() as usize;
            self.delay = self.contour_delay;
            self.det_half = DET_HALF;
        }
        c.qualify = c.qualify.clamp(1, self.max_qualify_samples());
        self.env_cfg = c;
        // Minimum window = ramp length = delay - detector look-ahead + 1, so the smoothed gain
        // is never above the gain the delayed sample needs.
        let window = (self.delay + 1).saturating_sub(self.det_half).max(1);
        if window != self.window || structural {
            self.window = window;
            // Contour: one moving average (linear ramp). Leveller: two in series whose
            // lengths add up to window + 1 (triangular weights over the same span), which
            // starts the ramp more gently (H section 3: gain 1 ms before a burst).
            let first = if self.leveller { window.div_ceil(2) } else { window };
            self.ramp.set_len(first);
            self.ramp_b.set_len(window + 1 - first);
        }
        let extra = if self.leveller { 0 } else { (t.contour_hold_ms.clamp(0.0, 5.0) * 0.001 * sr).round() as usize };
        self.hold_window = self.window + extra;
        self.guard.k_release = pole(t.strict_release_ms, sr);
        self.guard_limit = self.ceiling * db_to_lin(-t.strict_margin_db);
        // Samples already in the strict stage's window were held against the former limit.
        // The bound's proof (`Guard::prepare`) needs q * W * 2^-18 > 2^-142, a limit of about
        // 2.2e-37 and up (3.6e-30 with flush-to-zero). The ceiling gives 0.0316 at least; only the
        // fitting margin goes lower, and under 1e-20 every sum is worked (no magnitude is at most -1).
        self.guard.quiet = if self.guard_limit >= 1.0e-20 { self.guard_limit / self.guard.reach } else { -1.0 };
        self.guard.hot = GRD_HOT;
        if structural {
            self.clear_state();
        }
    }

    fn clear_state(&mut self) {
        self.in_l.clear();
        self.in_r.clear();
        self.hold.clear();
        self.qual.clear();
        self.ramp.clear();
        self.ramp_b.clear();
        self.env = EnvState::REST;
        self.det_hot = 0;
        self.prev_tp_need = 1.0;
        self.guard.clear();
        self.meter_min_gain = 1.0;
        self.meters = Meters::default();
    }

    /// The input soft clipper (G section 4). Instant, no memory.
    #[inline]
    fn soft_clip(&self, x: f64) -> f64 {
        let t = self.clip_threshold;
        if self.clip_curve == 1 {
            // Continuous: acts from far below the threshold, one shape that moves with it.
            let s = t * CONTINUOUS_SCALE;
            return s * 0.886_226_925_452_758 * erf(x / s);
        }
        let a = x.abs();
        if a <= t {
            return x;
        }
        let y = if a < self.clip_end {
            let d = a - t;
            a - d * d / (2.0 * (self.clip_end - t))
        } else {
            self.clip_max
        };
        if x < 0.0 {
            -y
        } else {
            y
        }
    }

    /// The soft clipper on both channels.
    #[inline]
    fn soft_clip_pair(&self, l: f64, r: f64) -> (f64, f64) {
        if self.clip_curve == 1 {
            let s = self.clip_threshold * CONTINUOUS_SCALE;
            let e = erf_pair([l / s, r / s]);
            return (s * 0.886_226_925_452_758 * e[0], s * 0.886_226_925_452_758 * e[1]);
        }
        (self.soft_clip(l), self.soft_clip(r))
    }

    /// Soft clip, gain and the safety clamp of one chunk: what goes into the delay lines.
    /// Returns the largest magnitude.
    #[inline]
    fn condition(&self, l: &[f32], r: &[f32], xl: &mut [f32; CHUNK], xr: &mut [f32; CHUNK]) -> f32 {
        let mut top = 0.0f32;
        for ((l, r), (a, b)) in l.iter().zip(r.iter()).zip(xl.iter_mut().zip(xr.iter_mut())) {
            let mut vl = if l.is_finite() { *l as f64 } else { 0.0 };
            let mut vr = if r.is_finite() { *r as f64 } else { 0.0 };
            if self.clip_on {
                (vl, vr) = self.soft_clip_pair(vl, vr);
            }
            *a = (vl * self.pre_gain).clamp(-1.0e6, 1.0e6) as f32;
            *b = (vr * self.pre_gain).clamp(-1.0e6, 1.0e6) as f32;
            top = top.max(a.abs()).max(b.abs());
        }
        top
    }

    /// The gain of a chunk in which nothing moves, if this is one. The caller has seen that
    /// no sample of the chunk is over `quiet`. Then, with no sample of the detector's window
    /// over it either, every sample needs a gain of exactly 1; the look-ahead queues return
    /// 1 for it (they hold nothing else); the envelope is a fixed point for that input (one
    /// trial step leaves its four values as they are); and both averages have been fed their
    /// present input for twice their length, so they return what they returned last. The
    /// strict stage is not part of this: it runs on the chunk's output either way.
    #[inline]
    fn calm_gain(&mut self) -> Option<f64> {
        if self.det_hot != 0 || self.prev_tp_need != 1.0 || !self.hold.resting() {
            return None;
        }
        if self.env_cfg.auto && !self.qual.resting() {
            return None;
        }
        let mut env = self.env;
        let e = env.step(&self.env_cfg, 1.0, 1.0);
        if !env.same_as(&self.env) || !self.ramp.frozen_at(e) {
            return None;
        }
        let first = self.ramp.mean();
        if !self.ramp_b.frozen_at(first) {
            return None;
        }
        self.env = env;
        Some(self.ramp_b.mean())
    }

    /// A chunk of `calm_gain`: the audio goes through the delay line and the constant gain
    /// into `l`, `r`, and every counter moves as the sample-by-sample path would have moved it.
    #[inline]
    fn coast(&mut self, g: f64, l: &mut [f32], r: &mut [f32], xl: &[f32; CHUNK], xr: &[f32; CHUNK]) {
        let k = l.len();
        self.hold.coast(k);
        if self.env_cfg.auto {
            self.qual.coast(k);
        }
        self.ramp.coast(k);
        self.ramp_b.coast(k);
        let c = self.ceiling;
        for ((l, r), (a, b)) in l.iter_mut().zip(r.iter_mut()).zip(xl.iter().zip(xr.iter())) {
            self.in_l.push(*a);
            self.in_r.push(*b);
            *l = (self.in_l.at(self.delay) as f64 * g).clamp(-c, c) as f32;
            *r = (self.in_r.at(self.delay) as f64 * g).clamp(-c, c) as f32;
        }
    }

    /// The detectors of one sample from `condition`: into the delay lines, then the sample
    /// peak and the reconstructed peak (0 where it cannot matter). Nothing here branches on
    /// what the envelope does, so the sums of one sample run beside those of the next.
    #[inline(always)]
    fn detect(&mut self, xl: f32, xr: f32) -> (f32, f32) {
        self.in_l.push(xl);
        self.in_r.push(xr);
        self.det_hot = if xl.abs().max(xr.abs()) as f64 > self.quiet { DET_TAPS } else { self.det_hot.saturating_sub(1) };
        // The sample `det_half` back (linked: the larger channel decides).
        let half = self.det_half;
        let sp = self.in_l.at(half).abs().max(self.in_r.at(half).abs());
        // Reconstructed peak between this sample and the next, through the drooping
        // interpolator (G sections 3 and 6). With every sample of its window at most `quiet`
        // it cannot pass its limit, and 0 stands for it.
        let mut tp = 0.0f32;
        if !self.leveller && self.det_hot != 0 {
            let (dl, dr) = self.det_kernel.run(self.in_l.window(DET_TAPS, 0), self.in_r.window(DET_TAPS, 0));
            for (a, b) in dl.iter().zip(dr.iter()) {
                tp = tp.max(a.abs()).max(b.abs());
            }
        }
        (sp, tp)
    }

    /// The gain of one sample from what `detect` returned for it.
    #[inline(always)]
    fn gain(&mut self, sp: f32, tp: f32) -> f64 {
        // Required gain for the sample `det_half` back.
        let sp = sp as f64;
        let mut need = if sp > self.ceiling { (self.ceiling / sp).max(1.0e-9) } else { 1.0 };
        if !self.leveller {
            // The reconstructed peak is held 0.06 dB under the ceiling.
            let tp = tp as f64;
            let tp_need = if tp > self.tp_limit { (self.tp_limit / tp).max(1.0e-9) } else { 1.0 };
            // The interval before this sample also touches it.
            need = need.min(tp_need).min(self.prev_tp_need);
            self.prev_tp_need = tp_need;
        }

        let held = self.hold.push(need, self.hold_window);
        let qualified = if self.env_cfg.auto { self.qual.push(held, self.env_cfg.qualify) } else { 1.0 };
        let e = self.env.step(&self.env_cfg, held, qualified);
        self.ramp_b.push(self.ramp.push(e))
    }

    /// The first `k` samples of a chunk sample by sample, in passes: the detectors of every
    /// sample, then the gains, then the delayed audio under them (into `xl`, `xr`, the gains
    /// into `g`). Each pass does for a sample exactly what one pass over everything did, in
    /// the same order per sample; a later pass reads the delay lines as far back as the
    /// earlier one ran on.
    #[inline]
    #[allow(clippy::needless_range_loop)]
    fn run(&mut self, k: usize, xl: &mut [f32; CHUNK], xr: &mut [f32; CHUNK], g: &mut [f64; CHUNK]) {
        let (mut sp, mut tp) = ([0.0f32; CHUNK], [0.0f32; CHUNK]);
        for i in 0..k {
            (sp[i], tp[i]) = self.detect(xl[i], xr[i]);
        }
        for i in 0..k {
            g[i] = self.gain(sp[i], tp[i]);
        }
        let c = self.ceiling;
        for i in 0..k {
            let back = self.delay + (k - 1 - i);
            xl[i] = (self.in_l.at(back) as f64 * g[i]).clamp(-c, c) as f32;
            xr[i] = (self.in_r.at(back) as f64 * g[i]).clamp(-c, c) as f32;
        }
    }

    /// The two halves of the strict stage on the first `k` samples of the limiter's output,
    /// in place; its gains multiply `g`.
    #[inline]
    #[allow(clippy::needless_range_loop)]
    fn strict_pass(&mut self, k: usize, xl: &mut [f32; CHUNK], xr: &mut [f32; CHUNK], g: &mut [f64; CHUNK]) {
        let (mut top, mut peak) = ([0.0f64; CHUNK], [0.0f32; CHUNK]);
        let mut under = 0;
        for i in 0..k {
            (top[i], peak[i]) = self.guard.sense(xl[i], xr[i]);
            under += (self.guard.hot == 0) as usize;
        }
        if under == k {
            if let Some(gg) = self.guard.coast(&top[..k]) {
                let base = GRD_HALF + GRD_TOP_SPAN + 1 + self.guard.delay;
                for i in 0..k {
                    let back = base + (k - 1 - i);
                    xl[i] = (self.guard.l.at(back) as f64 * gg) as f32;
                    xr[i] = (self.guard.r.at(back) as f64 * gg) as f32;
                    g[i] *= gg;
                }
                return;
            }
        }
        for i in 0..k {
            let (a, b, gg) = self.guard.shape(top[i], peak[i], self.guard_limit, k - 1 - i);
            xl[i] = a;
            xr[i] = b;
            g[i] *= gg;
        }
    }
}

impl Module for WallLimiter {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, _max_block: usize) {
        let sr = if sample_rate.is_finite() && sample_rate >= 8000.0 { sample_rate as f64 } else { 48000.0 };
        self.sr = sr;
        // Free choice: the look-ahead is kept constant in time, so the delay scales with the rate.
        self.contour_delay = ((CONTOUR_DELAY_48K * sr / 48000.0).round() as usize).max(DET_HALF + 1);
        self.leveller_delay = ((LEVELLER_DELAY_48K * sr / 48000.0).round() as usize).max(1);
        let max_delay = self.contour_delay.max(self.leveller_delay);
        self.in_l.alloc(max_delay + DET_TAPS + 4 + CHUNK);
        self.in_r.alloc(max_delay + DET_TAPS + 4 + CHUNK);
        self.hold.alloc(max_delay + (0.005 * sr) as usize + 4, false);
        self.qual.alloc(self.max_qualify_samples() + 2, true);
        self.ramp.alloc(max_delay + 2);
        self.ramp_b.alloc(max_delay + 2);

        // Contour detector: 4x Kaiser-windowed sinc (16 taps) convolved with a three-tap droop
        // [a, 1-2a, a] that is 0.13 dB down at 12 kHz.
        let w = 2.0 * core::f64::consts::PI * 12000.0 / sr;
        let a = if w < core::f64::consts::PI {
            ((1.0 - db_to_lin(-CONTOUR_TP_DROOP_12K_DB)) / (2.0 * (1.0 - w.cos()))).min(0.02)
        } else {
            0.0
        };
        let mut base = [0.0f64; DET_TAPS - 2];
        let mut det = [[0.0f32; DET_TAPS]; DET_PHASES];
        for (p, row) in det.iter_mut().enumerate() {
            interp_kernel(&mut base, (p + 1) as f64 / (DET_PHASES + 1) as f64, 7.0);
            let mut wide = [0.0f64; DET_TAPS];
            for (i, b) in base.iter().enumerate() {
                wide[i] += a * b;
                wide[i + 1] += (1.0 - 2.0 * a) * b;
                wide[i + 2] += a * b;
            }
            for (o, v) in row.iter_mut().zip(wide.iter()) {
                *o = *v as f32;
            }
        }
        self.det_kernel.set([&det[0][..], &det[1][..], &det[2][..]]);
        // A sum of the detector is at most the largest sample of its window times the sum of
        // the magnitudes of its row, plus what 18 single-precision products and additions
        // can round up: under 2^-19 of it (and under 2^-140 from products that underflow).
        // 2^-16 covers both and the rounding of this bound itself.
        let widest = det.iter().map(|row| row.iter().map(|v| v.abs() as f64).sum::<f64>()).fold(0.0, f64::max);
        self.det_reach = widest * (1.0 + 1.0 / 65536.0);
        self.guard.prepare(sr);
        self.ready = true;
        self.update(true);
    }

    fn reset(&mut self) {
        self.clear_state();
    }

    fn set_param(&mut self, index: usize, value: f32) {
        let Some(d) = PARAMS.get(index) else { return };
        let mut v = if value.is_finite() { value.clamp(d.min, d.max) } else { d.default };
        if d.steps > 0 {
            v = v.round();
        }
        let Some(slot) = self.params.get_mut(index) else { return };
        if *slot == v {
            return;
        }
        *slot = v;
        if self.ready {
            self.update(index == P_STYLE || index == P_STRICT_TRUE_PEAK);
        }
    }

    fn latency(&self) -> usize {
        let base = if self.params[P_STYLE] >= 0.5 { self.leveller_delay } else { self.contour_delay };
        if self.params[P_STRICT_TRUE_PEAK] >= 0.5 {
            base + self.guard.latency()
        } else {
            base
        }
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if !self.ready {
            return;
        }
        self.meter_min_gain = 1.0;
        let n = left.len().min(right.len());
        let (mut xl, mut xr) = ([0.0f32; CHUNK], [0.0f32; CHUNK]);
        let mut g = [0.0f64; CHUNK];
        for (l, r) in left[..n].chunks_mut(CHUNK).zip(right[..n].chunks_mut(CHUNK)) {
            let k = l.len();
            let top = self.condition(l, r, &mut xl, &mut xr);
            let calm = if top as f64 <= self.quiet { self.calm_gain() } else { None };
            if let Some(c) = calm {
                self.coast(c, l, r, &xl, &xr);
                if !self.strict {
                    if c < self.meter_min_gain {
                        self.meter_min_gain = c;
                    }
                    continue;
                }
                xl[..k].copy_from_slice(l);
                xr[..k].copy_from_slice(r);
                g[..k].fill(c);
            } else {
                self.run(k, &mut xl, &mut xr, &mut g);
            }
            if self.strict {
                self.strict_pass(k, &mut xl, &mut xr, &mut g);
            }
            l.copy_from_slice(&xl[..k]);
            r.copy_from_slice(&xr[..k]);
            for total in &g[..k] {
                if *total < self.meter_min_gain {
                    self.meter_min_gain = *total;
                }
            }
        }
        let g = self.meter_min_gain.max(1e-10);
        self.meters.reduction_db = if g < 1.0 { (-20.0 * g.log10()) as f32 } else { 0.0 };
    }

    fn meters(&self) -> Meters {
        self.meters
    }
}

#[cfg(test)]
mod strict_bound {
    //! The bound under which the strict stage leaves out its kernel sums (`Guard::prepare`).
    use super::*;

    const RATES: [f32; 9] = [22_050.0, 44_100.0, 48_000.0, 88_200.0, 96_000.0, 176_400.0, 192_000.0, 352_800.0, 384_000.0];

    fn strict(rate: f32, ceiling: f32) -> WallLimiter {
        let mut w = WallLimiter::new();
        w.set_param(P_STRICT_TRUE_PEAK, 1.0);
        w.set_param(P_CEILING, ceiling);
        w.prepare(rate, 512);
        w
    }

    /// Tap `i` of row `p`.
    fn tap<const P: usize>(b: &Bank<P>, p: usize, i: usize) -> f32 {
        let whole = 4 * b.quads.len();
        if i < whole {
            b.quads[i / 4][p][i % 4]
        } else {
            b.tail[i - whole][p]
        }
    }

    /// The largest single at most `q`.
    fn under(q: f64) -> f32 {
        let f = q as f32;
        if f as f64 > q {
            f32::from_bits(f.to_bits() - 1)
        } else {
            f
        }
    }

    fn sign(v: f32) -> f32 {
        if v < 0.0 {
            -1.0
        } else {
            1.0
        }
    }

    /// At the edge of the bound, both signs, every rate and row of the stage's 8x interpolator,
    /// three ceilings: the largest kernel sum and the largest top-of-band value the window
    /// can give (every tap adding with one sign) stay under the limit together.
    #[test]
    fn estimate_stays_under_the_limit_at_the_edge_of_the_bound() {
        for rate in RATES {
            for ceiling in [0.0, -0.2, -30.0] {
                let w = strict(rate, ceiling);
                let g = &w.guard;
                let (limit, q) = (w.guard_limit, g.quiet);
                assert!(q > 0.0 && q < limit, "{rate} {ceiling}: bound {q} limit {limit}");
                let qf = under(q);
                let mut biggest = 0.0f32;
                let mut widest = 0.0f64;
                for p in 0..GRD_PHASES {
                    widest = widest.max((0..GRD_TAPS).map(|i| tap(&g.kernel, p, i).abs() as f64).sum());
                    for s in [1.0f32, -1.0] {
                        let mut wl = [0.0f32; GRD_TAPS];
                        let mut wr = [0.0f32; GRD_TAPS];
                        for i in 0..GRD_TAPS {
                            wl[i] = s * qf * sign(tap(&g.kernel, p, i));
                            wr[i] = -wl[i];
                        }
                        let (dl, dr) = g.kernel.run(&wl, &wr);
                        assert!(dl[p].abs() > 0.99 * qf, "{rate}: the pattern does not reach row {p}");
                        for k in 0..GRD_PHASES {
                            biggest = biggest.max(dl[k].abs()).max(dr[k].abs());
                        }
                    }
                }
                let n = 2 * GRD_HALF + 1;
                let mut top = 0.0f32;
                for s in [1.0f32, -1.0] {
                    let mut wl = [0.0f32; 2 * GRD_HALF + 1];
                    let mut wr = [0.0f32; 2 * GRD_HALF + 1];
                    for i in 0..n {
                        // the sample in the middle against the rest: x - low-pass(x) at its largest
                        wl[i] = if i == GRD_HALF { s * qf } else { -s * qf * sign(tap(&g.low_pass, 0, i)) };
                        wr[i] = -wl[i];
                    }
                    let (ll, lr) = g.low_pass.run(&wl, &wr);
                    top = top.max((wl[GRD_HALF] - ll[0]).abs()).max((wr[GRD_HALF] - lr[0]).abs());
                }
                // the parts of the proof, then the whole
                assert!((biggest as f64) <= q * widest * (1.0 + 1.0 / 65536.0), "{rate}: kernel sum {biggest} over its part");
                let low: f64 = (0..n).map(|i| tap(&g.low_pass, 0, i).abs() as f64).sum();
                let mid = tap(&g.low_pass, 0, GRD_HALF) as f64;
                let reach = (1.0 - mid).abs() + low - mid.abs();
                assert!((top as f64) <= q * (reach + low / 65536.0), "{rate}: top {top} over its part");
                let estimate = biggest as f64 + top as f64;
                assert!(estimate <= limit, "{rate} {ceiling}: estimate {estimate} over the limit {limit}");
                // and not far under it: the bound leaves out no more than it must
                assert!(estimate > 0.9 * limit, "{rate} {ceiling}: estimate {estimate} far under the limit {limit}");
            }
        }
    }

    /// One sample bears on the estimates of exactly the `GRD_HOT` senses from its own on
    /// (through the kernel sums, the peak, the low-pass and the top-of-band queue), so the
    /// bound's count of samples over it covers every sample an estimate reads.
    #[test]
    fn one_sample_reaches_as_far_as_the_count() {
        for rate in [22_050.0, 48_000.0, 384_000.0] {
            let mut w = strict(rate, -0.2);
            w.guard.quiet = -1.0;
            let mut last = 0;
            for n in 0..2 * GRD_HOT {
                let x = if n == 0 { 1.0 } else { 0.0 };
                let (top, peak) = w.guard.sense(x, -x);
                let held = w.guard.top_hold.push(top, 2 * GRD_TOP_SPAN + 2);
                if peak as f64 + held != 0.0 {
                    last = n;
                }
            }
            assert_eq!(last + 1, GRD_HOT, "{rate}");
        }
    }

    /// The stage with the bound against the stage that always works its sums, sample by
    /// sample, on the worst-case pattern at the bound with louder band-edge bursts at every
    /// distance from it: the same output and gain to the bit, and both paths taken.
    #[test]
    fn leaving_out_the_sums_changes_nothing() {
        for rate in [22_050.0, 48_000.0, 384_000.0] {
            let (mut a, mut b) = (strict(rate, -0.2), strict(rate, -0.2));
            b.guard.quiet = -1.0;
            let (limit, qf) = (a.guard_limit, under(a.guard.quiet));
            let (mut skipped, mut reduced) = (0, 0);
            let mut burst = 0usize;
            for i in 0..6000usize {
                let flip = i / 160;
                let mut v = if (i + flip) % 2 == 0 { qf } else { -qf };
                // a burst of 6 band-edge samples every 230, at a distance from the flips that
                // moves by 7 each time, its level stepping from half the limit to the limit
                if i % 230 < 6 {
                    if i % 230 == 0 {
                        burst += 1;
                    }
                    let amp = limit * (0.5 + 0.125 * (burst % 5) as f64);
                    v = if i % 2 == 0 { amp as f32 } else { -amp as f32 };
                }
                let x = if i % 230 == 200 + burst % 29 { qf } else { v };
                let (ta, pa) = a.guard.sense(x, -x);
                let (tb, pb) = b.guard.sense(x, -x);
                if a.guard.hot == 0 {
                    skipped += 1;
                }
                let ya = a.guard.shape(ta, pa, limit, 0);
                let yb = b.guard.shape(tb, pb, limit, 0);
                assert_eq!((ya.0.to_bits(), ya.1.to_bits(), ya.2.to_bits()), (yb.0.to_bits(), yb.1.to_bits(), yb.2.to_bits()), "{rate}: sample {i}");
                if yb.2 < 1.0 {
                    reduced += 1;
                }
            }
            assert!(skipped > 500 && reduced > 500, "{rate}: {skipped} samples without the sums, {reduced} reduced");
        }
    }
}

#[cfg(test)]
mod strict_bound_through_process {
    use super::*;

    fn unit() -> WallLimiter {
        let mut w = WallLimiter::new();
        w.set_param(P_STRICT_TRUE_PEAK, 1.0);
        w.set_param(P_CEILING, 0.0);
        w.prepare(48_000.0, 64);
        w
    }

    /// Against the stage that always works its sums, through `process`: channels of different
    /// level, a lower ceiling as the material turns quiet, and quiet bright material before a
    /// loud dull one.
    #[test]
    fn one_sided_moved_and_coasted_material_changes_nothing() {
        let (mut a, mut b) = (unit(), unit());
        b.guard.quiet = -1.0;
        // (seconds, bright or steady, level left, level right, ceiling in dB)
        let script: [(f64, bool, f32, f32, f32); 8] = [
            // quiet bright material from a fresh state: whole chunks coast
            (0.2, true, 0.15, 0.15, 0.0),
            (0.3, true, 0.0, 0.99, 0.0),
            (0.3, true, 0.99, 0.0, 0.0),
            (0.2, true, 0.2, 0.2, 0.0),
            // one block of quiet: the limiter delay then holds nothing loud when the ceiling moves
            (0.0014, true, 0.01, 0.01, 0.0),
            (0.2, true, 0.01, 0.01, -12.0),
            (2.0, true, 0.15, 0.15, 0.0),
            (0.3, false, 0.99, 0.99, 0.0),
        ];
        let mut n = 0usize;
        for (part, (secs, bright, left, right, ceiling)) in script.into_iter().enumerate() {
            a.set_param(P_CEILING, ceiling);
            b.set_param(P_CEILING, ceiling);
            b.guard.quiet = -1.0;
            for _ in 0..(secs * 750.0) as usize {
                let mut l = [0.0f32; 64];
                let mut r = [0.0f32; 64];
                for i in 0..64 {
                    let wave = if bright {
                        if (n + n / 160).is_multiple_of(2) { 1.0 } else { -1.0 }
                    } else {
                        1.0
                    };
                    l[i] = left * wave;
                    r[i] = -right * wave;
                    n += 1;
                }
                let (mut m, mut s) = (l, r);
                a.process(&mut l, &mut r);
                b.process(&mut m, &mut s);
                assert_eq!(l.map(f32::to_bits), m.map(f32::to_bits), "part {part}");
                assert_eq!(r.map(f32::to_bits), s.map(f32::to_bits), "part {part}");
                assert_eq!(a.meters().reduction_db.to_bits(), b.meters().reduction_db.to_bits(), "part {part}");
            }
            if part == 0 {
                // the coasted chunks fed the top-of-band queue as the others do
                let held = 2 * GRD_TOP_SPAN + 2;
                assert_eq!(a.guard.top_hold.push(0.0, held).to_bits(), b.guard.top_hold.push(0.0, held).to_bits(), "queue");
            }
        }
    }

    /// After a reduction the stage's release stalls just under 1 (its step rounds back to the
    /// same value). Quiet chunks coast there too, and give what the stage that always works its
    /// sums gives, through the quiet and the next reduction.
    #[test]
    fn coasts_where_the_release_stalls_after_a_reduction() {
        for rate in [48_000.0f32, 384_000.0] {
            let mut a = WallLimiter::new();
            a.set_param(P_STRICT_TRUE_PEAK, 1.0);
            a.set_param(P_CEILING, 0.0);
            a.prepare(rate, 64);
            let mut b = WallLimiter::new();
            b.set_param(P_STRICT_TRUE_PEAK, 1.0);
            b.set_param(P_CEILING, 0.0);
            b.prepare(rate, 64);
            b.guard.quiet = -1.0;
            let per_second = rate as usize / 64;
            let (mut n, mut reduced) = (0usize, 0.0f32);
            for (blocks, amp) in [(per_second / 10, 0.99f32), (per_second, 0.01), (per_second / 10, 0.99), (3 * per_second / 2, 0.01)] {
                for _ in 0..blocks {
                    let mut l = [0.0f32; 64];
                    for v in l.iter_mut() {
                        *v = if (n + n / 160).is_multiple_of(2) { amp } else { -amp };
                        n += 1;
                    }
                    let mut r = l.map(|v| -v);
                    let (mut m, mut s) = (l, r);
                    a.process(&mut l, &mut r);
                    b.process(&mut m, &mut s);
                    assert_eq!(l.map(f32::to_bits), m.map(f32::to_bits), "{rate}");
                    assert_eq!(r.map(f32::to_bits), s.map(f32::to_bits), "{rate}");
                    assert_eq!(a.meters().reduction_db.to_bits(), b.meters().reduction_db.to_bits(), "{rate}");
                    reduced = reduced.max(a.meters().reduction_db);
                }
            }
            // the stage reduced, its release stalled under 1, and the quiet chunks coast there
            let stalled = a.guard.y1 < 1.0 && a.guard.coast(&[]).is_some();
            assert!(reduced > 0.0 && stalled, "{rate}: {reduced} dB, 1 - y1 = {:e}", 1.0 - a.guard.y1);
        }
    }
}
