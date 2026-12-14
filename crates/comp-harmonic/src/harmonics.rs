//! Harmonic stage: a polynomial shaper adding 2nd to 5th harmonics, a smooth rail limiter, both
//! with first-order antiderivative anti-aliasing (ADAA), and a 3.5 Hz DC blocker.
//!
//! A port of `DSP/Adaa.h` and `HarmonicsEngine` in `CompressorCore.h`. The ADAA works on the
//! residual r(x) = f(x) - slope * x only, so the linear part stays unaveraged: with all four
//! harmonics at 0 % the stage returns its input bit for bit.

use crate::lanes4::{add_first, add_first_f64};
#[cfg(target_arch = "aarch64")]
use crate::lanes4::add_first_into;
use std::sync::OnceLock;

/// The reference's optimised x86_64 build added the rail stage's `mean + lin` and the DC
/// blocker's `dc_r y1 + (ins - x1)`, against its source order (which the shaper stage, every
/// aarch64 build and every unoptimised build kept): where both are NaN, that picks the NaN.
const SWAPPED: bool = cfg!(all(target_arch = "x86_64", not(debug_assertions)));

const RAIL_SIZE: usize = 4096;
const RAIL_MAX: f64 = 8.0;
const RAIL_STEP: f64 = RAIL_MAX / RAIL_SIZE as f64;

/// The rail limiter f(v) = v / (1 + |v|^8)^(1/8) and a Simpson-integrated, cubic-Hermite
/// antiderivative table.
pub struct RailTable {
    g: [f64; RAIL_SIZE + 1],
    f: [f64; RAIL_SIZE + 1],
}

impl RailTable {
    fn build() -> Self {
        let mut t = RailTable { g: [0.0; RAIL_SIZE + 1], f: [0.0; RAIL_SIZE + 1] };
        for i in 0..=RAIL_SIZE {
            t.f[i] = Self::value(i as f64 * RAIL_STEP);
        }
        t.g[0] = 0.0;
        for i in 0..RAIL_SIZE {
            let mut acc = 0.0;
            let t0 = i as f64 * RAIL_STEP;
            let h = RAIL_STEP / 16.0;
            for k in 0..16 {
                let a = t0 + k as f64 * h;
                let m = a + 0.5 * h;
                let b = a + h;
                acc += (h / 6.0) * (Self::value(a) + 4.0 * Self::value(m) + Self::value(b));
            }
            t.g[i + 1] = t.g[i] + acc;
        }
        t
    }

    /// `t / (1 + t^8)^(1/8)` by three square roots (owner ruling of 2026-12-13, "ruling 1": an
    /// intentional change from the `powf` form, within -250 dB of it, see `tests/rail.rs`). Past
    /// 1e38 (where `t^8` would overflow) the value is the sign of `t`.
    #[inline]
    pub fn value(t: f64) -> f64 {
        if t.abs() > 1e38 {
            return t.signum();
        }
        let a2 = t * t;
        let a4 = a2 * a2;
        let a8 = a4 * a4;
        t / (1.0 + a8).sqrt().sqrt().sqrt()
    }

    /// The form [`Self::value`] replaces, for the accuracy test.
    pub fn value_powf(t: f64) -> f64 {
        t / (1.0 + t.abs().powf(8.0)).powf(0.125)
    }

    /// Integral of `value` over [0, t], t >= 0.
    #[inline]
    pub fn integral(&self, t: f64) -> f64 {
        if t >= RAIL_MAX {
            return self.g[RAIL_SIZE] + (t - RAIL_MAX);
        }
        let u = t / RAIL_STEP;
        // `as usize` saturates (NaN and negatives give 0), so the index cannot run off.
        let i = (u as usize).min(RAIL_SIZE - 1);
        let s = u - i as f64;
        let s2 = s * s;
        let s3 = s2 * s;
        let (g0, g1, f0, f1) = (self.g[i], self.g[i + 1], self.f[i], self.f[i + 1]);
        (2.0 * s3 - 3.0 * s2 + 1.0) * g0
            + (s3 - 2.0 * s2 + s) * RAIL_STEP * f0
            + (-2.0 * s3 + 3.0 * s2) * g1
            + (s3 - s2) * RAIL_STEP * f1
    }
}

/// The shared table, built once (on construction of the first module, never on the audio path).
pub fn rail_table() -> &'static RailTable {
    static T: OnceLock<Box<RailTable>> = OnceLock::new();
    T.get_or_init(|| Box::new(RailTable::build()))
}

#[inline]
pub fn rail_limit(v: f64) -> f64 {
    RailTable::value(v)
}

#[inline]
pub fn rail_limit_integral(table: &RailTable, v: f64) -> f64 {
    table.integral(v.abs())
}

/// Zero-delay residual ADAA: the linear term `slope * x` passes as is, the residual is averaged
/// over the segment between consecutive inputs.
#[derive(Clone, Copy, Debug, Default)]
pub struct ZeroDelayResidual {
    x1: f64,
    fr1: f64,
    r1: f64,
    primed: bool,
}

impl ZeroDelayResidual {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    #[inline]
    pub fn step<const MEAN_FIRST: bool>(&mut self, x: f64, f: f64, big_f: f64, slope: f64) -> f64 {
        let (lin, r, fr) = Self::parts(x, f, big_f, slope);
        if !self.primed {
            self.x1 = x;
            self.fr1 = fr;
            self.r1 = r;
            self.primed = true;
            return f;
        }
        let mean = Self::mean(self.x1, self.fr1, self.r1, x, fr, r);
        self.x1 = x;
        self.fr1 = fr;
        self.r1 = r;
        if MEAN_FIRST { add_first_f64(mean, lin) } else { add_first_f64(lin, mean) }
    }

    /// The linear part, the residual and the residual's antiderivative of a sample:
    /// `(slope x, f - slope x, F - slope x^2 / 2)`.
    #[inline(always)]
    fn parts(x: f64, f: f64, big_f: f64, slope: f64) -> (f64, f64, f64) {
        let lin = slope * x;
        (lin, f - lin, big_f - 0.5 * slope * x * x)
    }

    /// The averaged residual from the previous sample `(x1, fr1, r1)` to `(x, fr, r)`.
    /// Adds of two values that can both be NaN keep the reference build's operand order
    /// (`add_first*`), so the NaN that wins is the reference's.
    #[inline(always)]
    fn mean(x1: f64, fr1: f64, r1: f64, x: f64, fr: f64, r: f64) -> f64 {
        Self::mean_sum(x1, fr1, r1, x, fr, r, add_first_f64(r, r1))
    }

    /// [`Self::mean`] with its pinned add `sum = add_first_f64(r, r1)` done by the caller.
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn mean_sum(x1: f64, fr1: f64, r1: f64, x: f64, fr: f64, r: f64, sum: f64) -> f64 {
        let dx = x - x1;
        let mut mean = 0.5 * sum;
        let scale = max3(1.0, x.abs(), x1.abs());
        if dx.abs() > 1.0e-5 * scale {
            mean = (fr - fr1) / dx;
            let lo = if r1 < r { r1 } else { r };
            let hi = if r < r1 { r1 } else { r };
            let tol = (hi - lo) + 1.0e-6 * (1.0 + r.abs());
            if !(mean >= lo - tol && mean <= hi + tol) {
                mean = 0.5 * sum;
            }
        }
        mean
    }
}

/// Chunk length of [`Harmonics::run_block`].
pub const CHUNK: usize = 64;

#[inline]
fn max3(a: f64, b: f64, c: f64) -> f64 {
    let m = if a < b { b } else { a };
    if m < c {
        c
    } else {
        m
    }
}

/// Polynomial weights of the four harmonic controls (each 0..1).
#[inline]
pub fn harmonic_weights(h2: f32, h3: f32, h4: f32, h5: f32) -> [f64; 4] {
    [0.50 * h2 as f64, 0.50 * h3 as f64, 0.25 * h4 as f64, 0.20 * h5 as f64]
}

/// The shaper p(x) = x + g(x) without anti-aliasing (for measurements):
/// g(x) = c2 x^2 + c3 (x^3 - x) + c4 x^4 + c5 (x^5 - x) inside [-1, 1], held outside.
pub fn shaper_naive(x: f64, c: [f64; 4]) -> f64 {
    let [c2, c3, c4, c5] = c;
    if x > 1.0 || x < -1.0 {
        return x + c2 + c4;
    }
    let x2 = x * x;
    let x3 = x2 * x;
    x + c2 * x2 + c3 * (x3 - x) + c4 * (x2 * x2) + c5 * (x3 * x2 - x)
}

/// The shaper of one block: its polynomial weights and what follows from them.
#[derive(Clone, Copy, Debug)]
struct Weights {
    c: [f64; 4],
    active: bool,
    slope: f64,
    /// `c2 / 3` and `c4 / 5`.
    c2_3: f64,
    c4_5: f64,
    /// The antiderivative of the polynomial part at +1 and -1.
    g0_pos: f64,
    g0_neg: f64,
}

impl Weights {
    fn new(h2: f32, h3: f32, h4: f32, h5: f32) -> Self {
        let c = harmonic_weights(h2, h3, h4, h5);
        let [c2, c3, c4, c5] = c;
        let mut w = Self { c, active: (c2 + c3 + c4 + c5) > 1.0e-7, slope: 1.0 - c3 - c5, c2_3: c2 / 3.0, c4_5: c4 / 5.0, g0_pos: 0.0, g0_neg: 0.0 };
        w.g0_pos = w.g0_int(1.0);
        w.g0_neg = w.g0_int(-1.0);
        w
    }

    /// The harmonic part `g(x)` and its antiderivative (0 and 0 while inactive).
    #[inline(always)]
    fn g(&self, xd: f64) -> (f64, f64) {
        let [c2, c3, c4, c5] = self.c;
        let mut g_val = 0.0;
        let mut g_int = 0.0;
        if self.active {
            if xd > 1.0 {
                g_val = c2 + c4;
                g_int = self.g0_pos + (c2 + c4) * (xd - 1.0);
            } else if xd < -1.0 {
                g_val = c2 + c4;
                g_int = self.g0_neg + (c2 + c4) * (xd + 1.0);
            } else {
                let x2 = xd * xd;
                let x3 = x2 * xd;
                g_val = c2 * x2 + c3 * (x3 - xd) + c4 * (x2 * x2) + c5 * (x3 * x2 - xd);
                g_int = self.g0_int(xd);
            }
        }
        (g_val, g_int)
    }

    #[inline(always)]
    fn g0_int(&self, u: f64) -> f64 {
        let [_, c3, _, c5] = self.c;
        let u2 = u * u;
        let u4 = u2 * u2;
        self.c2_3 * (u2 * u) + c3 * (0.25 * u4 - 0.5 * u2) + self.c4_5 * (u4 * u) + c5 * ((u4 * u2) / 6.0 - 0.5 * u2)
    }
}

/// Stereo harmonic stage.
pub struct Harmonics {
    rail: &'static RailTable,
    dc_r: f32,
    shaper: [ZeroDelayResidual; 2],
    rail_adaa: [ZeroDelayResidual; 2],
    dc_x1: [f32; 2],
    dc_y1: [f32; 2],
    w: Weights,
    /// Bypassed while the harmonics are off (owner ruling of 2026-12-13, "ruling 1"): the last
    /// input of each channel, and whether the states still have to be set from it.
    idle_x: [f64; 2],
    idle: [bool; 2],
}

impl Default for Harmonics {
    fn default() -> Self {
        Self {
            rail: rail_table(),
            dc_r: 0.9995,
            shaper: [ZeroDelayResidual::default(); 2],
            rail_adaa: [ZeroDelayResidual::default(); 2],
            dc_x1: [0.0; 2],
            dc_y1: [0.0; 2],
            w: Weights::new(0.0, 0.0, 0.0, 0.0),
            idle_x: [0.0; 2],
            idle: [false; 2],
        }
    }
}

impl Harmonics {
    pub fn prepare(&mut self, sr: f64) {
        self.dc_r = (-2.0 * std::f64::consts::PI * 3.5 / sr).exp() as f32;
        self.reset();
    }

    pub fn reset(&mut self) {
        for s in &mut self.shaper {
            s.reset();
        }
        for s in &mut self.rail_adaa {
            s.reset();
        }
        self.dc_x1 = [0.0; 2];
        self.dc_y1 = [0.0; 2];
        self.idle = [false; 2];
    }

    /// The harmonic amounts of the next samples (0..1 each).
    pub fn set_amounts(&mut self, h2: f32, h3: f32, h4: f32, h5: f32) {
        self.w = Weights::new(h2, h3, h4, h5);
    }

    /// Whether the amounts set add anything; while not, [`Self::bypass`] stands for
    /// [`Self::process`].
    pub fn active(&self) -> bool {
        self.w.active
    }

    /// Notes that the samples up to `last` (the last input of each channel) passed the stage
    /// while it was off, without running it: with the amounts at zero it returns its input. The
    /// shaper and rail states are set from `last` when it is next used, as running the stage
    /// would have left them; the DC blocker's from the rail value of `last`, as if the signal
    /// carried no DC.
    pub fn bypass(&mut self, last: [f32; 2]) {
        self.idle_x = [last[0] as f64, last[1] as f64];
        self.idle = [true; 2];
    }

    /// Whether every state of channel `ch` is a finite number. Fed finite samples, the stage then
    /// makes no NaN before its DC blocker, whose steps are the same in [`Self::run`] and
    /// [`Self::run_block`].
    pub fn finite(&self, ch: usize) -> bool {
        let (s, r) = (&self.shaper[ch], &self.rail_adaa[ch]);
        (!self.idle[ch] || self.idle_x[ch].is_finite())
            && [s.x1, s.fr1, s.r1, r.x1, r.fr1, r.r1].iter().all(|v| v.is_finite())
            && self.dc_x1[ch].is_finite()
            && self.dc_y1[ch].is_finite()
    }

    /// Channel `ch` over a block, in place: the same as
    /// [`Self::run`] on each sample in turn. The shaper, the rail and the DC blocker run as
    /// separate passes (each sample's operations unchanged): the averaging of both stages reads
    /// the previous sample's input-side values only, never an output, so the samples of a pass
    /// are independent.
    pub fn run_block(&mut self, xs: &mut [f32], ch: usize) {
        let ch = ch & 1;
        if self.idle[ch] {
            self.prime(ch);
        }
        let mut i = 0;
        // the first sample after a reset primes the states, per sample
        while i < xs.len() && !(self.shaper[ch].primed && self.rail_adaa[ch].primed) {
            xs[i] = self.run(xs[i], ch);
            i += 1;
        }
        for c in xs[i..].chunks_mut(CHUNK) {
            self.chunk(c, ch);
        }
    }

    /// [`Self::run_block`] on at most [`CHUNK`] samples of a primed channel.
    #[inline(always)]
    fn chunk(&mut self, xs: &mut [f32], ch: usize) {
        let n = xs.len();
        let w = self.w;
        let mut x = [0.0f64; CHUNK];
        let mut lin = [0.0f64; CHUNK];
        let mut r = [0.0f64; CHUNK];
        let mut fr = [0.0f64; CHUNK];
        for s in 0..n {
            let xd = xs[s] as f64;
            let (g_val, g_int) = w.g(xd);
            let p_val = xd + g_val;
            let p_int = 0.5 * xd * xd + g_int;
            x[s] = xd;
            (lin[s], r[s], fr[s]) = ZeroDelayResidual::parts(xd, p_val, p_int, w.slope);
        }
        Self::means::<false>(&mut self.shaper[ch], &x[..n], &fr[..n], &r[..n], &mut lin[..n]);
        // lin now holds the shaper output
        for s in 0..n {
            let v = lin[s];
            x[s] = v;
            (lin[s], r[s], fr[s]) = ZeroDelayResidual::parts(v, rail_limit(v), rail_limit_integral(self.rail, v), 1.0);
        }
        Self::means::<SWAPPED>(&mut self.rail_adaa[ch], &x[..n], &fr[..n], &r[..n], &mut lin[..n]);
        let (mut x1, mut y1) = (self.dc_x1[ch], self.dc_y1[ch]);
        for s in 0..n {
            let ins = lin[s] as f32;
            let out = if SWAPPED { add_first(self.dc_r * y1, ins - x1) } else { add_first(ins - x1, self.dc_r * y1) };
            x1 = ins;
            y1 = out;
            if w.active {
                xs[s] = out;
            }
        }
        self.dc_x1[ch] = x1;
        self.dc_y1[ch] = y1;
    }

    /// Adds the averaged residuals of a primed stage to `lin`, sample by sample, and leaves the
    /// stage's state at the last sample. On aarch64 the two adds whose NaN must be the reference's
    /// run as separate ordered passes (`add_first_into`), so the mean loop vectorises; elsewhere the
    /// reference's single loop is kept.
    #[inline(always)]
    fn means<const MEAN_FIRST: bool>(st: &mut ZeroDelayResidual, x: &[f64], fr: &[f64], r: &[f64], lin: &mut [f64]) {
        let n = lin.len();
        #[cfg(not(target_arch = "aarch64"))]
        {
            let add = |l: f64, m: f64| if MEAN_FIRST { add_first_f64(m, l) } else { add_first_f64(l, m) };
            lin[0] = add(lin[0], ZeroDelayResidual::mean(st.x1, st.fr1, st.r1, x[0], fr[0], r[0]));
            for s in 1..n {
                lin[s] = add(lin[s], ZeroDelayResidual::mean(x[s - 1], fr[s - 1], r[s - 1], x[s], fr[s], r[s]));
            }
        }
        #[cfg(target_arch = "aarch64")]
        {
            // sum[s] = add_first_f64(r[s], r[s - 1]), with st.r1 before the first sample
            let mut sum = [0.0f64; CHUNK];
            let sum = &mut sum[..n];
            sum.copy_from_slice(&r[..n]);
            sum[0] = add_first_f64(r[0], st.r1);
            add_first_into::<true>(&mut sum[1..], &r[..n - 1]);
            let mut m = [0.0f64; CHUNK];
            let m = &mut m[..n];
            m[0] = ZeroDelayResidual::mean_sum(st.x1, st.fr1, st.r1, x[0], fr[0], r[0], sum[0]);
            for s in 1..n {
                m[s] = ZeroDelayResidual::mean_sum(x[s - 1], fr[s - 1], r[s - 1], x[s], fr[s], r[s], sum[s]);
            }
            if MEAN_FIRST {
                add_first_into::<false>(lin, m);
            } else {
                add_first_into::<true>(lin, m);
            }
        }
        st.x1 = x[n - 1];
        st.fr1 = fr[n - 1];
        st.r1 = r[n - 1];
    }

    /// Sets the states of channel `ch` after a bypass (see [`Self::bypass`]).
    #[cold]
    fn prime(&mut self, ch: usize) {
        self.idle[ch] = false;
        let x = self.idle_x[ch];
        // the shaper with the amounts at zero: slope 1, residual and its integral 0
        self.shaper[ch] = ZeroDelayResidual { x1: x, fr1: 0.0, r1: 0.0, primed: true };
        let f = rail_limit(x);
        let big_f = rail_limit_integral(self.rail, x);
        self.rail_adaa[ch] = ZeroDelayResidual { x1: x, fr1: big_f - 0.5 * 1.0 * x * x, r1: f - 1.0 * x, primed: true };
        let ins = f as f32;
        self.dc_x1[ch] = ins;
        self.dc_y1[ch] = ins;
    }

    /// One sample of channel `ch` (0 or 1). `h2..h5` are 0..1.
    pub fn process(&mut self, x: f32, h2: f32, h3: f32, h4: f32, h5: f32, ch: usize) -> f32 {
        self.set_amounts(h2, h3, h4, h5);
        self.run(x, ch)
    }

    /// One sample of channel `ch` (0 or 1), with the amounts of [`Self::set_amounts`].
    #[inline]
    pub fn run(&mut self, x: f32, ch: usize) -> f32 {
        let ch = ch & 1;
        if self.idle[ch] {
            self.prime(ch);
        }
        let xd = x as f64;
        let w = self.w;
        let active = w.active;
        let slope = w.slope;
        let (g_val, g_int) = w.g(xd);
        let p_val = xd + g_val;
        let p_int = 0.5 * xd * xd + g_int;
        let shaped = self.shaper[ch].step::<false>(xd, p_val, p_int, slope);
        // Kept primed while the harmonics are off so automation transitions are click-free.
        let limited =
            self.rail_adaa[ch].step::<SWAPPED>(shaped, rail_limit(shaped), rail_limit_integral(self.rail, shaped), 1.0);
        let ins = limited as f32;
        let (d, m) = (ins - self.dc_x1[ch], self.dc_r * self.dc_y1[ch]);
        let out = if SWAPPED { add_first(m, d) } else { add_first(d, m) };
        self.dc_x1[ch] = ins;
        self.dc_y1[ch] = out;
        if active {
            out
        } else {
            x
        }
    }
}
