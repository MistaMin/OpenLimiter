//! 2x / 4x oversampling of the residual (no ADAA at the high rate, as in the shipping preamp).
//!
//! The band source is interpolated, the residual `r(g u) / g` is taken at the high rate and
//! decimated. Only the residual passes the filters; the dry signal is delayed by the same whole
//! number of samples, so mix and harmonics-only listen line up exactly.
//!
//! Filters: Kaiser-windowed sinc with `32 L + 1` taps at the `L`-times rate, cutoff 0.479 of the
//! base rate (23 kHz at 48 kHz), beta 8 (about 80 dB stop band, transition about 7.5 kHz at
//! 48 kHz). Interpolator plus decimator delay: `2 * 16 L` high-rate samples = 32 base samples.

use crate::curve::Curve;
use crate::lanes::F64x2;

pub const MAX_TAPS: usize = 129;
/// Base-rate delay of the interpolator plus the decimator, for both factors.
pub const OS_LATENCY: usize = 32;
const XH: usize = 64; // base-rate history ring (>= ceil(129 / 2))
const ZH: usize = 256; // high-rate history ring (>= 129)

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..80 {
        term *= q / (k as f64 * k as f64);
        sum += term;
        if term < 1e-17 * sum {
            break;
        }
    }
    sum
}

/// The low-pass for factor `l` (2 or 4) at the high rate, unity DC gain; returns the tap count.
pub fn design(l: usize, h: &mut [f64; MAX_TAPS]) -> usize {
    let n = 32 * l + 1;
    let fc = 0.479 / l as f64; // cycles per high-rate sample
    let beta = 8.0;
    let m = (n - 1) as f64;
    let i0b = bessel_i0(beta);
    let mut sum = 0.0;
    *h = [0.0; MAX_TAPS];
    for (i, v) in h.iter_mut().take(n).enumerate() {
        let k = i as f64 - m / 2.0;
        let sinc = if k == 0.0 { 2.0 * fc } else { (2.0 * std::f64::consts::PI * fc * k).sin() / (std::f64::consts::PI * k) };
        let r = 2.0 * i as f64 / m - 1.0;
        *v = sinc * bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / i0b;
        sum += *v;
    }
    for v in h.iter_mut().take(n) {
        *v /= sum;
    }
    n
}

#[derive(Clone, Copy)]
pub struct Oversampler {
    xh: [f64; XH],
    xpos: usize,
    zh: [f64; ZH],
    zpos: usize,
}

impl Default for Oversampler {
    fn default() -> Self {
        Self { xh: [0.0; XH], xpos: 0, zh: [0.0; ZH], zpos: 0 }
    }
}

impl Oversampler {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// One base-rate sample: returns the decimated residual, delayed by [`OS_LATENCY`].
    #[inline]
    pub fn step<C: Curve>(&mut self, c: &C, h: &[f64; MAX_TAPS], taps: usize, l: usize, xs: f64, g: f64) -> f64 {
        self.xpos = (self.xpos + 1) & (XH - 1);
        self.xh[self.xpos] = xs;
        let lf = l as f64;
        let inv_g = 1.0 / g;
        let mut out = 0.0;
        for p in 0..l {
            let mut acc = 0.0;
            let mut j = 0;
            loop {
                let i = l * j + p;
                if i >= taps {
                    break;
                }
                acc += h[i] * self.xh[self.xpos.wrapping_sub(j) & (XH - 1)];
                j += 1;
            }
            let z = c.r(g * lf * acc) * inv_g;
            self.zpos = (self.zpos + 1) & (ZH - 1);
            self.zh[self.zpos] = z;
            if p == 0 {
                let mut d = 0.0;
                for (i, hv) in h.iter().take(taps).enumerate() {
                    d += hv * self.zh[self.zpos.wrapping_sub(i) & (ZH - 1)];
                }
                out = d;
            }
        }
        out
    }

    pub fn flush(&mut self) {
        for v in self.xh.iter_mut().chain(self.zh.iter_mut()) {
            if v.abs() < 1e-30 {
                *v = 0.0;
            }
        }
    }
}

// ---------------------------------------------------------------- the pair the module runs

/// Base-rate history window of the pair (power of two >= the 33 taps of a phase).
const PXW: usize = 64;
/// High-rate history window of the pair (power of two >= MAX_TAPS).
const PZW: usize = 256;
/// Taps of every phase but the first (`32 L + 1` taps: phase 0 has one more).
const PHASE_TAPS: usize = 32;

/// A low-pass for factor `l` with its taps also laid out by phase pairs for the interpolator:
/// `ph[k][j] = [h[l j + 2 k], h[l j + 2 k + 1]]`.
#[derive(Clone, Copy)]
pub struct OsFilter {
    pub l: usize,
    pub taps: usize,
    pub h: [f64; MAX_TAPS],
    ph: [[[f64; 2]; PHASE_TAPS]; 2],
}

impl OsFilter {
    pub fn new(l: usize) -> Self {
        let mut h = [0.0; MAX_TAPS];
        let taps = design(l, &mut h);
        let mut ph = [[[0.0; 2]; PHASE_TAPS]; 2];
        for (k, row) in ph.iter_mut().enumerate().take(l / 2) {
            for (j, v) in row.iter_mut().enumerate() {
                *v = [h[l * j + 2 * k], h[l * j + 2 * k + 1]];
            }
        }
        Self { l, taps, h, ph }
    }
}

/// The two oversamplers of a unit, for the residual and for its even part, as one: both take the
/// same input, so they share the interpolated signal, and the two decimators run as the two
/// lanes of one sum. Every value is formed by the same operations, in the same order, as two
/// [`Oversampler`]s stepped side by side, so the outputs are bit-identical to theirs; the
/// histories are mirrored (each value stored twice, one window apart) so every filter reads one
/// contiguous run.
#[derive(Clone, Copy)]
pub struct OsPair {
    xh: [f64; 2 * PXW],
    xpos: usize,
    zh: [[f64; 2]; 2 * PZW],
    zpos: usize,
}

impl Default for OsPair {
    fn default() -> Self {
        Self { xh: [0.0; 2 * PXW], xpos: 0, zh: [[0.0; 2]; 2 * PZW], zpos: 0 }
    }
}

impl OsPair {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// One base-rate sample: the decimated residual of `c` and of its even part
    /// `(r(u) + r(-u)) / 2`, each delayed by [`OS_LATENCY`].
    #[inline]
    pub fn step<C: Curve>(&mut self, c: &C, f: &OsFilter, xs: f64, g: f64) -> (f64, f64) {
        let top = self.push(c, f, xs, g);
        let mut d = F64x2::zero();
        for (hv, z) in f.h[..f.taps].iter().zip(self.window(top, f.taps).iter().rev()) {
            d = d.acc(F64x2::from_array(*z), *hv);
        }
        let d = d.to_array();
        (d[0], d[1])
    }

    /// [`Self::step`] over a run of samples (`g` the drive of each), four decimator outputs at a
    /// time: the four sums are independent, each keeps its own order.
    pub fn run<C: Curve>(&mut self, c: &C, f: &OsFilter, xs: &[f64], g: &[f64], out: &mut [(f64, f64)]) {
        let n = xs.len().min(g.len()).min(out.len());
        let mut i = 0;
        while i + 4 <= n {
            let mut tx = [0usize; 4];
            for (q, t) in tx.iter_mut().enumerate() {
                *t = self.push_x(xs[i + q]);
            }
            let a = if f.l == 2 { self.interp::<4, 1>(f, tx) } else { self.interp::<4, 2>(f, tx) };
            let mut top = [0usize; 4];
            for (q, tq) in top.iter_mut().enumerate() {
                *tq = self.shape(c, f, &a[q], g[i + q]);
            }
            let mut d = [F64x2::zero(); 4];
            let w = [self.window(top[0], f.taps), self.window(top[1], f.taps), self.window(top[2], f.taps), self.window(top[3], f.taps)];
            let it = f.h[..f.taps].iter().zip(w[0].iter().rev()).zip(w[1].iter().rev()).zip(w[2].iter().rev()).zip(w[3].iter().rev());
            for ((((hv, z0), z1), z2), z3) in it {
                d[0] = d[0].acc(F64x2::from_array(*z0), *hv);
                d[1] = d[1].acc(F64x2::from_array(*z1), *hv);
                d[2] = d[2].acc(F64x2::from_array(*z2), *hv);
                d[3] = d[3].acc(F64x2::from_array(*z3), *hv);
            }
            for q in 0..4 {
                let a = d[q].to_array();
                out[i + q] = (a[0], a[1]);
            }
            i += 4;
        }
        while i < n {
            out[i] = self.step(c, f, xs[i], g[i]);
            i += 1;
        }
    }

    /// The `taps` high-rate values of both lanes ending at `top`, oldest first.
    #[inline(always)]
    fn window(&self, top: usize, taps: usize) -> &[[f64; 2]] {
        &self.zh[top + 1 - taps..=top]
    }

    /// The interpolator and the curve for one base-rate sample: pushes its `l` high-rate values
    /// of both lanes and returns where the decimator window of this sample ends (the phase-0
    /// value; the window runs `taps` values down from there).
    #[inline]
    fn push<C: Curve>(&mut self, c: &C, f: &OsFilter, xs: f64, g: f64) -> usize {
        let t = self.push_x(xs);
        let a = if f.l == 2 { self.interp::<1, 1>(f, [t]) } else { self.interp::<1, 2>(f, [t]) };
        self.shape(c, f, &a[0], g)
    }

    /// Stores one base-rate input; returns where its interpolator window ends.
    #[inline(always)]
    fn push_x(&mut self, xs: f64) -> usize {
        self.xpos = (self.xpos + 1) & (PXW - 1);
        self.xh[self.xpos] = xs;
        self.xh[self.xpos + PXW] = xs;
        self.xpos + PXW
    }

    /// The interpolated phases of `N` samples (windows ending at `tops`), `NP` phase pairs each:
    /// `acc = sum_j h[l j + p] x[m - j]`, j upwards, one sum per phase. The `N` samples run side
    /// by side so the sums overlap; each keeps its own order.
    #[inline(always)]
    fn interp<const N: usize, const NP: usize>(&self, f: &OsFilter, tops: [usize; N]) -> [[[f64; 2]; 2]; N] {
        let mut out = [[[0.0; 2]; 2]; N];
        // x[m - j] for j = 0..=32 is w[32 - j]
        let mut w = [&[0.0f64; PHASE_TAPS + 1]; N];
        for (wq, t) in w.iter_mut().zip(tops) {
            let Ok(a) = <&[f64; PHASE_TAPS + 1]>::try_from(&self.xh[t - PHASE_TAPS..=t]) else { return out };
            *wq = a;
        }
        let mut acc = [[F64x2::zero(); NP]; N];
        for j in 0..PHASE_TAPS {
            for q in 0..N {
                let x = F64x2::splat(w[q][PHASE_TAPS - j]);
                for (k, a) in acc[q].iter_mut().enumerate() {
                    *a = a.add(F64x2::from_array(f.ph[k][j]).mul(x));
                }
            }
        }
        for q in 0..N {
            for k in 0..NP {
                out[q][k] = acc[q][k].to_array();
            }
            // phase 0 has one more tap, the last one
            out[q][0][0] += f.h[f.l * PHASE_TAPS] * w[q][0];
        }
        out
    }

    /// The curve on the `l` interpolated phases `a` of one sample: pushes their high-rate values
    /// of both lanes and returns where the decimator window of this sample ends (the phase-0
    /// value; the window runs `taps` values down from there).
    #[inline(always)]
    fn shape<C: Curve>(&mut self, c: &C, f: &OsFilter, a: &[[f64; 2]; 2], g: f64) -> usize {
        let lf = f.l as f64;
        let inv_g = 1.0 / g;
        let mut top = PZW;
        for (k, pair) in a.iter().enumerate().take(f.l / 2) {
            for (q, acc) in pair.iter().enumerate() {
                let u = g * lf * acc;
                let [rp, rn] = c.r2l(F64x2::from_array([u, -u])).to_array();
                let z = [rp * inv_g, 0.5 * (rp + rn) * inv_g];
                self.zpos = (self.zpos + 1) & (PZW - 1);
                self.zh[self.zpos] = z;
                self.zh[self.zpos + PZW] = z;
                if k == 0 && q == 0 {
                    top = self.zpos + PZW;
                }
            }
        }
        top
    }

    /// Zeroes values under 1e-30, as [`Oversampler::flush`] does: on the first copy, which the
    /// mirror then repeats.
    pub fn flush(&mut self) {
        let (x, xm) = self.xh.split_at_mut(PXW);
        for v in x.iter_mut() {
            if v.abs() < 1e-30 {
                *v = 0.0;
            }
        }
        xm.copy_from_slice(x);
        let (z, zm) = self.zh.split_at_mut(PZW);
        for v in z.iter_mut().flatten() {
            if v.abs() < 1e-30 {
                *v = 0.0;
            }
        }
        zm.copy_from_slice(z);
    }
}
