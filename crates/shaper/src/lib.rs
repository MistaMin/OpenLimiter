//! Shaper: upward compression, transient shaping and a soft clipper with selectable curve
//! families (MASTER_BRIEF.md section 4.5, chain stages 7 and 8, build-order step 6).
//!
//! Signal flow, per stereo sample pair (dynamics are linked across the two channels):
//!
//! ```text
//! in -> upward compression (D, SPEC_LIMITERS.md 49 / 49.3)
//!    -> transient shaping (D, SPEC_LIMITERS.md 49 / 49.2 / 52)
//!    -> drive gain
//!    -> [optional 4x oversampling] curve(threshold) [decimate]   = wet
//!    -> out = (1 - mix) * dry + mix * wet, dry delayed to match the wet path
//! ```
//!
//! Curve families (all expressed in units of the threshold `t`, so `y = t * f(x / t)`):
//! * Dense light / medium / heavy: `f(u) = tanh(g u) / tanh(g)`. A peak at the threshold stays
//!   at the threshold and everything below it is lifted. `g` is calibrated so that a dense,
//!   peak-normalised programme proxy rises by 1.3, 1.9 and 2.2 dB at full mix
//!   (SPEC_LIMITERS.md 48.2). Own design; the spec gives only those level rises.
//! * Quadratic knees with a ceiling `L` dB above the threshold: identity up to the threshold, then
//!   `f(u) = u - (u - 1)^2 / (2 (U - 1))` with `U = 2 L - 1`, and `L` from `U` on. The slope is
//!   continuous at both joins. `L` = 6.02 dB (exactly 2x) reproduces the symmetrical soft
//!   saturation of `params/srcF.md` section 8; `L` = 9 dB and 2 dB reproduce the "9 dB knee" and
//!   "2 dB knee" types of `params/srcG.md` section 4.
//! * Continuous: `f(u) = tanh(k u) / k` with `k` = 0.2 (`params/srcG.md` section 4, the
//!   "continuous knee" type; fitted to all its gain, distortion and peak cells).
//!
//! The 4x oversampler is this module's own addition (not from any source); it adds
//! `OS_LATENCY` samples, reported by `latency()`.

pub mod lanes;

use lanes::F64x2;
use olm_api::{Kind, Meters, Module, ParamDesc};

// ---------------------------------------------------------------- parameters

pub const P_CURVE: usize = 0;
pub const P_THRESHOLD: usize = 1;
pub const P_DRIVE: usize = 2;
pub const P_MIX: usize = 3;
pub const P_OVERSAMPLE: usize = 4;
pub const P_UPWARD: usize = 5;
pub const P_UPWARD_THRESHOLD: usize = 6;
pub const P_TRANSIENT: usize = 7;

pub const CURVE_OFF: usize = 0;
pub const CURVE_DENSE_LIGHT: usize = 1;
pub const CURVE_DENSE_MEDIUM: usize = 2;
pub const CURVE_DENSE_HEAVY: usize = 3;
pub const CURVE_QUAD_6DB: usize = 4;
pub const CURVE_QUAD_9DB: usize = 5;
pub const CURVE_CONTINUOUS: usize = 6;
pub const CURVE_QUAD_2DB: usize = 7;

const CURVE_LABELS: &[&str] = &[
    "Off",
    "Dense light",
    "Dense medium",
    "Dense heavy",
    "Quadratic 6 dB",
    "Quadratic 9 dB",
    "Continuous",
    "Quadratic 2 dB",
];

static PARAMS: [ParamDesc; 8] = [
    ParamDesc::choice("curve", "Curve", CURVE_LABELS, CURVE_OFF),
    ParamDesc::new("threshold", "Threshold", -24.0, 6.0, 0.0, Kind::Db),
    ParamDesc::new("drive", "Drive", -12.0, 24.0, 0.0, Kind::Db),
    ParamDesc::new("mix", "Mix", 0.0, 100.0, 100.0, Kind::Percent),
    ParamDesc::toggle("oversample", "Oversample 4x", true),
    ParamDesc::new("upward", "Upward amount", 0.0, 10.0, 0.0, Kind::Db),
    ParamDesc::new("upwardThreshold", "Upward threshold", -60.0, 0.0, -16.0, Kind::Db),
    ParamDesc::new("transient", "Transient amount", 0.0, 200.0, 0.0, Kind::Percent),
];

// ---------------------------------------------------------------- curve constants

/// Dense family strengths `g` in `tanh(g u) / tanh(g)`. Calibrated on the programme proxy in
/// `tests/measured.rs` against the level rises of SPEC_LIMITERS.md 48.2 (1.3, 1.9, 2.2 dB).
const DENSE_G: [f64; 3] = [1.43334, 2.01739, 2.39374];
/// Continuous-knee constant (fit to `params/srcG.md` section 4, SMOOTH rows).
const CONT_K: f64 = 0.2;
/// Quadratic-knee ceilings above the threshold, as linear factors.
const QUAD_L_6: f64 = 2.0; // 6.02 dB, params/srcF.md section 8
const QUAD_L_9: f64 = 2.818_382_931_264_454; // 10^(9/20), params/srcG.md section 4
const QUAD_L_2: f64 = 1.258_925_411_794_167_2; // 10^(2/20), params/srcG.md section 4

#[inline]
fn quad_knee(u: f64, l: f64) -> f64 {
    let a = u.abs();
    let o = if a <= 1.0 {
        a
    } else {
        let top = 2.0 * l - 1.0;
        if a >= top {
            l
        } else {
            let e = a - 1.0;
            a - e * e / (2.0 * (top - 1.0))
        }
    };
    o.copysign(u)
}

/// The static curve of family `kind` (a `CURVE_*` index), `x` and the result in linear
/// amplitude, `threshold` linear (> 0). The editor draws the transfer plot with this; the
/// audio path runs the same formula through [`curve`].
pub fn transfer(kind: usize, x: f64, threshold: f64) -> f64 {
    let t = if threshold.is_finite() && threshold > 1e-12 { threshold } else { 1.0 };
    curve(kind, x, t, 1.0 / t, &dense_tg())
}

/// `tanh(g)` of the three dense curves: the denominator of `tanh(g u) / tanh(g)`, a constant per
/// curve, taken once instead of once per sample.
fn dense_tg() -> [f64; 3] {
    DENSE_G.map(f64::tanh)
}

/// The upward boost in dB for a detector `level_db`, as the audio path computes it.
pub fn upward_boost_db(amount_db: f64, threshold_db: f64, level_db: f64) -> f64 {
    amount_db * ((threshold_db - level_db) / UP_RANGE_DB).clamp(0.0, 1.0)
}

/// The editor read-out, one block at a time ([`Module::view`]). Levels are dBFS and boosts dB,
/// all floored at [`view::FLOOR_DB`]; every slot is a block maximum.
pub mod view {
    /// The deepest upward boost in the block, dB (0 when off).
    pub const UPWARD_DB: usize = 0;
    /// The largest transient boost in the block, dB (0 when off).
    pub const TRANSIENT_DB: usize = 1;
    /// The peak at the curve's input (after upward, transient and drive), dBFS.
    pub const DRIVE_PEAK_DB: usize = 2;
    /// The output peak, dBFS.
    pub const OUT_PEAK_DB: usize = 3;
    /// The module's input peak, before anything, dBFS.
    pub const IN_PEAK_DB: usize = 4;
    pub const LEN: usize = 5;
    pub const FLOOR_DB: f32 = -120.0;
}

/// The curve in units of the threshold, `f(u)`; `tg` from [`dense_tg`].
#[inline(always)]
fn shape(kind: usize, u: f64, tg: &[f64; 3]) -> f64 {
    match kind {
        CURVE_DENSE_LIGHT | CURVE_DENSE_MEDIUM | CURVE_DENSE_HEAVY => {
            let i = kind - CURVE_DENSE_LIGHT;
            (DENSE_G[i] * u).tanh() / tg[i]
        }
        CURVE_QUAD_6DB => quad_knee(u, QUAD_L_6),
        CURVE_QUAD_9DB => quad_knee(u, QUAD_L_9),
        CURVE_QUAD_2DB => quad_knee(u, QUAD_L_2),
        CURVE_CONTINUOUS => (CONT_K * u).tanh() / CONT_K,
        _ => u,
    }
}

/// The static curve, `x` and result in absolute units, `t` the threshold (linear, > 0).
#[inline]
fn curve(kind: usize, x: f64, t: f64, inv_t: f64, tg: &[f64; 3]) -> f64 {
    shape(kind, x * inv_t, tg) * t
}

/// [`curve`] on two lanes (left and right): the same operations, so the same bits.
#[inline(always)]
fn curve2(kind: usize, x: F64x2, t: f64, inv_t: f64, tg: &[f64; 3]) -> F64x2 {
    let u = x.mul_s(inv_t);
    let tanh2 = |v: F64x2| {
        let [a, b] = v.to_array();
        F64x2::from_array([a.tanh(), b.tanh()])
    };
    let f = match kind {
        CURVE_DENSE_LIGHT | CURVE_DENSE_MEDIUM | CURVE_DENSE_HEAVY => {
            let i = kind - CURVE_DENSE_LIGHT;
            tanh2(u.mul_s(DENSE_G[i])).div(F64x2::splat(tg[i]))
        }
        CURVE_CONTINUOUS => tanh2(u.mul_s(CONT_K)).div(F64x2::splat(CONT_K)),
        _ => {
            let [a, b] = u.to_array();
            F64x2::from_array([shape(kind, a, tg), shape(kind, b, tg)])
        }
    };
    f.mul_s(t)
}

// ---------------------------------------------------------------- oversampler (own design)

/// Linear-phase FIR length at the 4x rate. `(OS_TAPS - 1) / 4` base samples per filter.
const OS_TAPS: usize = 129;
/// Interpolator plus decimator group delay, in base-rate samples: `2 * 64 / 4`.
pub const OS_LATENCY: usize = 32;
const PHASE_LEN: usize = 33; // ceil(129 / 4)
const DRY_LEN: usize = 64; // dry delay ring, power of two > OS_LATENCY

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..60 {
        term *= q / (k as f64 * k as f64);
        sum += term;
        if term < 1e-17 * sum {
            break;
        }
    }
    sum
}

/// Kaiser-windowed sinc low-pass at the 4x rate: cutoff 0.12 cycles per 4x sample (23 kHz at a
/// 48 kHz base rate), beta 7.86 (about 80 dB stop band). Normalised to unity DC gain.
fn design_os_filter() -> [f64; OS_TAPS] {
    let mut h = [0.0; OS_TAPS];
    let fc = 0.12;
    let beta = 7.857;
    let m = (OS_TAPS - 1) as f64;
    let i0b = bessel_i0(beta);
    let mut sum = 0.0;
    for (i, v) in h.iter_mut().enumerate() {
        let n = i as f64 - m / 2.0;
        let sinc = if n == 0.0 { 2.0 * fc } else { (2.0 * std::f64::consts::PI * fc * n).sin() / (std::f64::consts::PI * n) };
        let r = 2.0 * i as f64 / m - 1.0;
        let w = bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / i0b;
        *v = sinc * w;
        sum += *v;
    }
    for v in h.iter_mut() {
        *v /= sum;
    }
    h
}

/// Base-rate samples per pass of the staged loop in `process`.
const CHUNK: usize = 64;
/// Base-rate history the interpolator reads before a chunk.
const XH0: usize = PHASE_LEN - 1;
/// 4x-rate history the decimator reads before a chunk.
const ZH0: usize = OS_TAPS - 1;

/// The 4x oversampler of both channels. Linear buffers (history, then the chunk) with left and
/// right side by side, so one vector lane per channel runs each filter sum: the taps and their
/// order are the ones of the one-sample-at-a-time ring it replaces, so the sums are bit-identical.
#[derive(Clone)]
#[repr(C, align(16))]
struct Os {
    /// Base-rate input: `XH0` samples of history, then the chunk.
    x: [[f64; 2]; XH0 + CHUNK],
    /// 4x-rate curve output: `ZH0` samples of history, then four per chunk sample.
    z: [[f64; 2]; ZH0 + 4 * CHUNK],
}

/// Outputs per pass of [`decimate8`], and the 4x-rate window it reads.
const DW: usize = 8;
const DWIN: usize = OS_TAPS + 4 * (DW - 1);

/// `t[j][q] = h[OS_TAPS - 1 + 4 q - j]` where that tap exists (else 0, never read).
fn decimator_table(h: &[f64; OS_TAPS]) -> [[f64; DW]; DWIN] {
    let mut t = [[0.0; DW]; DWIN];
    for (j, row) in t.iter_mut().enumerate() {
        for (q, v) in row.iter_mut().enumerate() {
            let k = OS_TAPS as isize - 1 + 4 * q as isize - j as isize;
            if (0..OS_TAPS as isize).contains(&k) {
                *v = h[k as usize];
            }
        }
    }
    t
}

/// Eight decimator outputs: output `q` is `sum_k h[k] w[OS_TAPS - 1 + 4 q - k]`, k upwards, as
/// the one-output loop sums it. In the body the window is walked once from its newest entry down,
/// each entry feeding all eight outputs; the few terms only some outputs have come before (head,
/// newest) and after (tail, oldest) it. Every output still receives its terms in the order of
/// rising `k`; outputs are independent, so their interleaving changes nothing.
#[inline(always)]
fn decimate8(w: &[[f64; 2]; DWIN], hd: &[[f64; DW]; DWIN]) -> [F64x2; DW] {
    let mut d = [F64x2::zero(); DW];
    // head: the newest entries reach only the later outputs (output q: its first 4 q terms)
    for (q, dq) in d.iter_mut().enumerate().skip(1) {
        for j in (OS_TAPS..OS_TAPS + 4 * q).rev() {
            *dq = dq.acc_dec(F64x2::from_array(w[j]), hd[j][q]);
        }
    }
    // body: every output
    for j in (4 * (DW - 1)..OS_TAPS).rev() {
        let v = F64x2::from_array(w[j]);
        let c = &hd[j];
        for q in 0..DW {
            d[q] = d[q].acc_dec(v, c[q]);
        }
    }
    // tail: the oldest entries reach only the earlier outputs (output q: its last 4 (DW-1-q) terms)
    for (q, dq) in d.iter_mut().enumerate().take(DW - 1) {
        for j in (4 * q..4 * (DW - 1)).rev() {
            *dq = dq.acc_dec(F64x2::from_array(w[j]), hd[j][q]);
        }
    }
    d
}

const _: () = assert!(DRY_LEN == 2 * OS_LATENCY);

/// The idle path of `process` on one run of samples (see [`lanes::idle1`]): whole groups of
/// four frames in lanes, the rest one frame at a time.
#[inline(always)]
fn idle_run(left: &mut [f32], right: &mut [f32], dg: f64, ring: Option<lanes::RingRun>, pk: &mut [[f64; 2]; 3]) {
    let n = left.len().min(right.len());
    let n4 = n - n % 4;
    let (l4, lt) = left[..n].split_at_mut(n4);
    let (r4, rt) = right[..n].split_at_mut(n4);
    match ring {
        Some((w, rd)) => {
            let (w4, wt) = w.split_at_mut(n4);
            let (rd4, rdt) = rd.split_at(n4);
            lanes::idle4(l4, r4, dg, Some((w4, rd4)), pk);
            lanes::idle1(lt, rt, dg, Some((wt, rdt)), pk);
        }
        None => {
            lanes::idle4(l4, r4, dg, None, pk);
            lanes::idle1(lt, rt, dg, None, pk);
        }
    }
}

/// Per-chunk values handed from one stage of `process` to the next (no state: every entry is
/// written before it is read in the same chunk).
#[derive(Clone)]
struct Scratch {
    /// Curve input (after dynamics and drive), left and right.
    x: [[f64; 2]; CHUNK],
    /// Dry signal, delayed to match the wet one.
    d: [[f64; 2]; CHUNK],
    /// Wet signal.
    w: [[f64; 2]; CHUNK],
    /// Threshold, its inverse and the mix, per sample.
    t: [f64; CHUNK],
    it: [f64; CHUNK],
    m: [f64; CHUNK],
    /// Transient detector ratio, then its gain.
    q: [f64; CHUNK],
}

impl Scratch {
    fn new() -> Self {
        Self { x: [[0.0; 2]; CHUNK], d: [[0.0; 2]; CHUNK], w: [[0.0; 2]; CHUNK], t: [0.0; CHUNK], it: [0.0; CHUNK], m: [0.0; CHUNK], q: [0.0; CHUNK] }
    }
}

impl Os {
    /// The four interpolated phases of one sample (the curve's input), into `z[zi..zi + 4]`.
    #[inline(always)]
    fn put_phases(&mut self, a: &[F64x2; 4], zi: usize) {
        for (p, ap) in a.iter().enumerate() {
            self.z[zi + p] = ap.mul_s(4.0).to_array();
        }
    }

    fn new() -> Self {
        Self { x: [[0.0; 2]; XH0 + CHUNK], z: [[0.0; 2]; ZH0 + 4 * CHUNK] }
    }

    fn clear(&mut self) {
        *self = Self::new();
    }

    /// Runs `xin.len()` (at most `CHUNK`) base-rate samples through interpolator, curve and
    /// decimator; `out[i]` is the wet sample, delayed by `OS_LATENCY`.
    #[allow(clippy::too_many_arguments)]
    fn run(&mut self, h: &[f64; OS_TAPS], hd: &[[f64; DW]; DWIN], kind: usize, tg: &[f64; 3], xin: &[[f64; 2]], t: &[f64], it: &[f64], out: &mut [[f64; 2]]) {
        let n = xin.len().min(CHUNK).min(t.len()).min(it.len()).min(out.len());
        self.x[XH0..XH0 + n].copy_from_slice(&xin[..n]);
        // interpolate the four phases: y[4m+p] = 4 * sum_j h[4j+p] x[m-j], j upwards; two
        // samples at a time (eight chains sharing the taps)
        let mut i = 0;
        while i + 2 <= n {
            let Ok(w) = <&[[f64; 2]; PHASE_LEN + 1]>::try_from(&self.x[i..i + PHASE_LEN + 1]) else { return };
            let mut a = [F64x2::zero(); 4];
            let mut b = [F64x2::zero(); 4];
            for j in 0..PHASE_LEN - 1 {
                let xa = F64x2::from_array(w[PHASE_LEN - 1 - j]);
                let xb = F64x2::from_array(w[PHASE_LEN - j]);
                let hj = [h[4 * j], h[4 * j + 1], h[4 * j + 2], h[4 * j + 3]];
                for p in 0..4 {
                    a[p] = a[p].acc(xa, hj[p]);
                    b[p] = b[p].acc(xb, hj[p]);
                }
            }
            a[0] = a[0].acc(F64x2::from_array(w[0]), h[OS_TAPS - 1]);
            b[0] = b[0].acc(F64x2::from_array(w[1]), h[OS_TAPS - 1]);
            self.put_phases(&a, ZH0 + 4 * i);
            self.put_phases(&b, ZH0 + 4 * i + 4);
            i += 2;
        }
        if i < n {
            let Ok(w) = <&[[f64; 2]; PHASE_LEN]>::try_from(&self.x[i..i + PHASE_LEN]) else { return };
            let mut a = [F64x2::zero(); 4];
            for j in 0..PHASE_LEN - 1 {
                let xj = F64x2::from_array(w[PHASE_LEN - 1 - j]);
                for (p, ap) in a.iter_mut().enumerate() {
                    *ap = ap.acc(xj, h[4 * j + p]);
                }
            }
            a[0] = a[0].acc(F64x2::from_array(w[0]), h[OS_TAPS - 1]);
            self.put_phases(&a, ZH0 + 4 * i);
        }
        // the curve on every phase of the chunk, in a loop of its own: the function calls of
        // the curve no longer sit between the filter sums, whose registers they would clobber
        for (i, zc) in self.z[ZH0..ZH0 + 4 * n].as_chunks_mut::<4>().0.iter_mut().enumerate() {
            for z in zc.iter_mut() {
                *z = curve2(kind, F64x2::from_array(*z), t[i], it[i], tg).to_array();
            }
        }
        // decimate at each phase-0 instant: sum_k h[k] z[4i - k], k upwards
        let mut i = 0;
        while i + DW <= n {
            let Ok(w) = <&[[f64; 2]; DWIN]>::try_from(&self.z[4 * i..4 * i + DWIN]) else { return };
            for (q, dq) in decimate8(w, hd).iter().enumerate() {
                out[i + q] = dq.to_array();
            }
            i += DW;
        }
        // four outputs at a time
        while i + 4 <= n {
            let Ok(w) = <&[[f64; 2]; OS_TAPS + 12]>::try_from(&self.z[4 * i..4 * i + OS_TAPS + 12]) else { return };
            let mut d = [F64x2::zero(); 4];
            for (k, &hk) in h.iter().enumerate() {
                for (q, dq) in d.iter_mut().enumerate() {
                    *dq = dq.acc_dec(F64x2::from_array(w[OS_TAPS - 1 - k + 4 * q]), hk);
                }
            }
            for (q, dq) in d.iter().enumerate() {
                out[i + q] = dq.to_array();
            }
            i += 4;
        }
        while i < n {
            let Ok(w) = <&[[f64; 2]; OS_TAPS]>::try_from(&self.z[4 * i..4 * i + OS_TAPS]) else { return };
            let mut d = F64x2::zero();
            for (k, &hk) in h.iter().enumerate() {
                d = d.acc_dec(F64x2::from_array(w[OS_TAPS - 1 - k]), hk);
            }
            out[i] = d.to_array();
            i += 1;
        }
        self.x.copy_within(n..n + XH0, 0);
        self.z.copy_within(4 * n..4 * n + ZH0, 0);
    }
}

// ---------------------------------------------------------------- dynamics constants (own design)

/// Upward compression: RMS detector times and fixed ratio (the source gives only an amount
/// in dB; SPEC_LIMITERS.md 49, 49.3). Below the upward threshold the boost is
/// `amount * clamp((threshold - level) / UP_RANGE_DB, 0, 1)` dB: it fades in over the first
/// `UP_RANGE_DB` below the threshold and holds the full amount further down.
const UP_ATTACK_S: f64 = 0.010;
const UP_RELEASE_S: f64 = 0.150;
pub const UP_RANGE_DB: f64 = 10.0;
/// Transient shaping: a fast and a slow peak follower; the boost is
/// `amount/100 * TR_SLOPE * (fast_dB - slow_dB)` dB, capped at `TR_MAX_DB` per 100 %.
const TR_FAST_ATTACK_S: f64 = 0.0002;
const TR_FAST_RELEASE_S: f64 = 0.010;
const TR_SLOW_ATTACK_S: f64 = 0.015;
const TR_SLOW_RELEASE_S: f64 = 0.150;
const TR_SLOPE: f64 = 0.052;
const TR_MAX_DB: f64 = 3.0;
/// Parameter smoothing time for drive, threshold and mix.
const SMOOTH_S: f64 = 0.005;

const LN10_20: f64 = std::f64::consts::LN_10 / 20.0;

#[inline]
fn coef(seconds: f64, sr: f64) -> f64 {
    (-1.0 / (seconds * sr)).exp()
}

#[inline]
fn db_to_lin(db: f64) -> f64 {
    (db * LN10_20).exp()
}

/// Soft clipper with selectable curve families plus upward compression and transient shaping.
pub struct Shaper {
    // parameter targets (plain values)
    curve: usize,
    threshold_db: f64,
    drive_db: f64,
    mix: f64, // 0..1
    oversample: bool,
    upward_db: f64,
    upward_thr_db: f64,
    transient: f64, // 0..2

    // smoothed values
    s_thr: f64, // linear
    s_drive: f64,
    s_mix: f64,
    k_smooth: f64,

    sr: f64,
    // upward detector
    up_env: f64,
    up_att: f64,
    up_rel: f64,
    // transient detectors
    tr_fast: f64,
    tr_slow: f64,
    tr_fa: f64,
    tr_fr: f64,
    tr_sa: f64,
    tr_sr: f64,

    h: [f64; OS_TAPS],
    /// The decimator taps rearranged for [`decimate8`].
    hd: [[f64; DW]; DWIN],
    tg: [f64; 3],
    os: Os,
    sc: Scratch,
    dry: [[f64; 2]; DRY_LEN],
    dry_pos: usize,

    meters: Meters,
    /// The last block's read-out, `view::LEN` values.
    shown: [f32; view::LEN],
}

impl Default for Shaper {
    fn default() -> Self {
        let mut s = Self {
            curve: CURVE_OFF,
            threshold_db: 0.0,
            drive_db: 0.0,
            mix: 1.0,
            oversample: true,
            upward_db: 0.0,
            upward_thr_db: -16.0,
            transient: 0.0,
            s_thr: 1.0,
            s_drive: 1.0,
            s_mix: 1.0,
            k_smooth: 0.0,
            sr: 48000.0,
            up_env: 0.0,
            up_att: 0.0,
            up_rel: 0.0,
            tr_fast: 0.0,
            tr_slow: 0.0,
            tr_fa: 0.0,
            tr_fr: 0.0,
            tr_sa: 0.0,
            tr_sr: 0.0,
            h: design_os_filter(),
            hd: decimator_table(&design_os_filter()),
            tg: dense_tg(),
            os: Os::new(),
            sc: Scratch::new(),
            dry: [[0.0; 2]; DRY_LEN],
            dry_pos: 0,
            meters: Meters::default(),
            shown: [view::FLOOR_DB; view::LEN],
        };
        s.prepare(48000.0, 0);
        s
    }
}

impl Shaper {
    fn snap(&mut self) {
        self.s_thr = db_to_lin(self.threshold_db);
        self.s_drive = db_to_lin(self.drive_db);
        self.s_mix = self.mix;
    }

    #[inline]
    fn smooth(cur: &mut f64, target: f64, k: f64) {
        let d = target - *cur;
        if d.abs() < 1e-9 * (1.0 + target.abs()) {
            *cur = target;
        } else {
            *cur = target - d * k;
        }
    }

}

impl Module for Shaper {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, _max_block: usize) {
        let sr = if sample_rate.is_finite() && sample_rate > 1000.0 { sample_rate as f64 } else { 48000.0 };
        self.sr = sr;
        self.k_smooth = coef(SMOOTH_S, sr);
        self.up_att = coef(UP_ATTACK_S, sr);
        self.up_rel = coef(UP_RELEASE_S, sr);
        self.tr_fa = coef(TR_FAST_ATTACK_S, sr);
        self.tr_fr = coef(TR_FAST_RELEASE_S, sr);
        self.tr_sa = coef(TR_SLOW_ATTACK_S, sr);
        self.tr_sr = coef(TR_SLOW_RELEASE_S, sr);
        self.reset();
    }

    fn reset(&mut self) {
        self.up_env = 0.0;
        self.tr_fast = 0.0;
        self.tr_slow = 0.0;
        self.os.clear();
        self.dry = [[0.0; 2]; DRY_LEN];
        self.dry_pos = 0;
        self.meters = Meters::default();
        self.shown = [view::FLOOR_DB; view::LEN];
        self.snap();
    }

    fn set_param(&mut self, index: usize, value: f32) {
        let Some(d) = PARAMS.get(index) else { return };
        if !value.is_finite() {
            return;
        }
        let v = value.clamp(d.min, d.max) as f64;
        match index {
            P_CURVE => self.curve = (v.round() as usize).min(CURVE_LABELS.len() - 1),
            P_THRESHOLD => self.threshold_db = v,
            P_DRIVE => self.drive_db = v,
            P_MIX => self.mix = v / 100.0,
            P_OVERSAMPLE => {
                let on = v >= 0.5;
                if on != self.oversample {
                    self.oversample = on;
                    self.os.clear();
                    self.dry = [[0.0; 2]; DRY_LEN];
                }
            }
            P_UPWARD => self.upward_db = v,
            P_UPWARD_THRESHOLD => self.upward_thr_db = v,
            P_TRANSIENT => self.transient = v / 100.0,
            _ => {}
        }
    }

    fn latency(&self) -> usize {
        if self.oversample {
            OS_LATENCY
        } else {
            0
        }
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        let thr_target = db_to_lin(self.threshold_db);
        let drive_target = db_to_lin(self.drive_db);
        let mix_target = self.mix;
        let k = self.k_smooth;
        let up_on = self.upward_db > 0.0;
        let tr_on = self.transient > 0.0;
        // Exact skips: where the clamp fixes the boost, `log10` and `exp` would only recompute a
        // known value. A detector clearly above the upward threshold gives boost 0 and gain 1;
        // clearly `UP_RANGE_DB` below it gives the full amount, whose gain is taken once here. The
        // 1e-9 margins are millions of times wider than the error of `log10`.
        let (up_hi, up_lo, up_full) = if up_on {
            (
                10f64.powf(self.upward_thr_db / 10.0) * (1.0 + 1e-9),
                10f64.powf((self.upward_thr_db - UP_RANGE_DB) / 10.0) * (1.0 - 1e-9),
                db_to_lin(self.upward_db),
            )
        } else {
            (0.0, 0.0, 1.0)
        };
        let mut pk_in: f64 = 0.0;
        let mut pk_out: f64 = 0.0;
        // Read-out only: nothing below depends on these.
        let mut pk_raw: f64 = 0.0;
        let mut up_max: f64 = 0.0;
        let mut tr_max: f64 = 0.0;

        let mut pos = 0;
        while pos < n {
            let len = (n - pos).min(CHUNK);
            // Smoothers resting on their targets (same bits) stay there for the whole chunk:
            // `smooth` would only store the target again.
            let settled = self.s_thr.to_bits() == thr_target.to_bits()
                && self.s_drive.to_bits() == drive_target.to_bits()
                && self.s_mix.to_bits() == mix_target.to_bits();
            let rest_it = 1.0 / self.s_thr;
            let curve_on = self.curve != CURVE_OFF;
            if settled && !curve_on && !up_on && !tr_on {
                // Idle: the output is the driven input, delayed while 4x is on. Same values as
                // the stages below; the peak meters keep one maximum per channel (a maximum of
                // magnitudes does not depend on the order it is taken in).
                self.up_env = 0.0;
                self.tr_fast = 0.0;
                self.tr_slow = 0.0;
                let dg = self.s_drive;
                let mut pk = [[0.0f64; 2]; 3];
                let (cl, cr) = (&mut left[pos..pos + len], &mut right[pos..pos + len]);
                if self.oversample {
                    // The ring is two halves of OS_LATENCY: the slot written and the slot read
                    // are the same place in opposite halves, so a run that stays in one half
                    // writes one half and reads the other.
                    let mut c = 0;
                    while c < len {
                        let s0 = (self.dry_pos + 1) & (DRY_LEN - 1);
                        let h0 = s0 & (OS_LATENCY - 1);
                        let h = (len - c).min(OS_LATENCY - h0);
                        let (lo, hi) = self.dry.split_at_mut(OS_LATENCY);
                        let (w, rd) = if s0 < OS_LATENCY { (lo, &*hi) } else { (hi, &*lo) };
                        idle_run(&mut cl[c..c + h], &mut cr[c..c + h], dg, Some((&mut w[h0..h0 + h], &rd[h0..h0 + h])), &mut pk);
                        self.dry_pos = (s0 + h - 1) & (DRY_LEN - 1);
                        c += h;
                    }
                } else {
                    idle_run(cl, cr, dg, None, &mut pk);
                }
                pk_raw = pk_raw.max(pk[0][0]).max(pk[0][1]);
                pk_in = pk_in.max(pk[1][0]).max(pk[1][1]);
                pk_out = pk_out.max(pk[2][0]).max(pk[2][1]);
                pos += len;
                continue;
            }
            // stage 1, one sample at a time: dynamics, smoothing, drive, dry delay
            for c in 0..len {
                let i = pos + c;
                let mut l = left[i] as f64;
                let mut r = right[i] as f64;
                pk_raw = pk_raw.max(l.abs()).max(r.abs());

                // stage 7a: upward compression (linked, mean-square detector)
                if up_on {
                    let p = 0.5 * (l * l + r * r);
                    let c = if p > self.up_env { self.up_att } else { self.up_rel };
                    self.up_env = p + c * (self.up_env - p);
                    let v = self.up_env + 1e-20;
                    let (boost, g) = if v >= up_hi {
                        (0.0, 1.0)
                    } else if v <= up_lo {
                        (self.upward_db, up_full)
                    } else {
                        let lvl_db = 10.0 * v.log10();
                        let boost = self.upward_db * ((self.upward_thr_db - lvl_db) / UP_RANGE_DB).clamp(0.0, 1.0);
                        (boost, db_to_lin(boost))
                    };
                    up_max = up_max.max(boost);
                    l *= g;
                    r *= g;
                } else {
                    self.up_env = 0.0;
                }

                // stage 7b: transient shaping (fast minus slow peak envelope)
                if tr_on {
                    let a = l.abs().max(r.abs());
                    let cf = if a > self.tr_fast { self.tr_fa } else { self.tr_fr };
                    self.tr_fast = a + cf * (self.tr_fast - a);
                    let cs = if a > self.tr_slow { self.tr_sa } else { self.tr_sr };
                    self.tr_slow = a + cs * (self.tr_slow - a);
                    self.sc.q[c] = (self.tr_fast + 1e-6) / (self.tr_slow + 1e-6);
                } else {
                    self.tr_fast = 0.0;
                    self.tr_slow = 0.0;
                }
                self.sc.x[c] = [l, r];
            }

            // stage 1b, two samples at a time: the transient gains (each sample on its own, so
            // the order does not matter; the max of the boosts neither)
            if tr_on {
                let skip = |v: f64| v <= 1.0;
                let mut c = 0;
                while c < len {
                    let c1 = (c + 1).min(len - 1);
                    let idx = [c, c1];
                    let q = [self.sc.q[c], self.sc.q[c1]];
                    // fast at or below slow: log10 <= 0, so the clamp gives boost 0 and gain 1
                    if skip(q[0]) && skip(q[1]) {
                        self.sc.q[c] = 1.0;
                        self.sc.q[c1] = 1.0;
                    } else {
                        let d = q.map(f64::log10);
                        let mut boost = [0.0; 2];
                        for k in 0..2 {
                            if !skip(q[k]) {
                                boost[k] = self.transient * (TR_SLOPE * (20.0 * d[k])).clamp(0.0, TR_MAX_DB);
                            }
                        }
                        let g = boost.map(db_to_lin);
                        for k in 0..2 {
                            tr_max = tr_max.max(boost[k]);
                            self.sc.q[idx[k]] = if skip(q[k]) { 1.0 } else { g[k] };
                        }
                    }
                    c += 2;
                }
            }

            // stage 1c, one sample at a time: drive, smoothing, dry delay
            for c in 0..len {
                let [mut l, mut r] = self.sc.x[c];
                if tr_on {
                    let g = self.sc.q[c];
                    l *= g;
                    r *= g;
                }

                // stage 8: drive and curve
                if !settled {
                    Self::smooth(&mut self.s_thr, thr_target, k);
                    Self::smooth(&mut self.s_drive, drive_target, k);
                    Self::smooth(&mut self.s_mix, mix_target, k);
                }
                let t = self.s_thr;
                let dg = self.s_drive;
                let xl = l * dg;
                let xr = r * dg;
                pk_in = pk_in.max(xl.abs()).max(xr.abs());
                if self.oversample {
                    self.dry_pos = (self.dry_pos + 1) & (DRY_LEN - 1);
                    self.dry[self.dry_pos] = [xl, xr];
                    let rp = self.dry_pos.wrapping_sub(OS_LATENCY) & (DRY_LEN - 1);
                    self.sc.d[c] = self.dry[rp];
                } else {
                    self.sc.d[c] = [xl, xr];
                }
                if curve_on {
                    self.sc.x[c] = [xl, xr];
                    self.sc.t[c] = t;
                    self.sc.it[c] = if settled { rest_it } else { 1.0 / t };
                    self.sc.m[c] = self.s_mix;
                }
            }

            // stage 2: the curve, at 4x or at the base rate (the 4x history moves only while a
            // curve is on, as before)
            let sc = &mut self.sc;
            if curve_on {
                if self.oversample {
                    self.os.run(&self.h, &self.hd, self.curve, &self.tg, &sc.x[..len], &sc.t[..len], &sc.it[..len], &mut sc.w[..len]);
                } else {
                    for c in 0..len {
                        sc.w[c] = curve2(self.curve, F64x2::from_array(sc.x[c]), sc.t[c], sc.it[c], &self.tg).to_array();
                    }
                }
            }

            // stage 3: mix
            for c in 0..len {
                let [dl, dr] = sc.d[c];
                let [wl, wr] = sc.w[c];
                let m = sc.m[c];
                let (ol, or) = if !curve_on || m == 0.0 {
                    (dl, dr)
                } else if m == 1.0 {
                    (wl, wr)
                } else {
                    (lanes::mix_add(dl, m * (wl - dl)), lanes::mix_add(dr, m * (wr - dr)))
                };
                pk_out = pk_out.max(ol.abs()).max(or.abs());
                left[pos + c] = ol as f32;
                right[pos + c] = or as f32;
            }
            pos += len;
        }

        let red = if pk_in > 1e-9 && pk_out > 1e-12 { 20.0 * (pk_in / pk_out).log10() } else { 0.0 };
        self.meters.reduction_db = red.max(0.0) as f32;
        let level = |x: f64| if x > 1e-6 { (20.0 * x.log10()) as f32 } else { view::FLOOR_DB };
        self.shown = [up_max as f32, tr_max as f32, level(pk_in), level(pk_out), level(pk_raw)];
    }

    fn meters(&self) -> Meters {
        self.meters
    }

    fn view(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(view::LEN);
        out[..n].copy_from_slice(&self.shown[..n]);
        n
    }
}
