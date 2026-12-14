//! Lanes for the audio thread's meters: the editor's band filters (four signals per band side by
//! side), the K-weighting of the two channels side by side, and the four phases of the true-peak
//! interpolator of both channels at once.
//!
//! Every lane does the operations of the scalar code it replaces, in the same order, each its
//! own rounding (no fused multiply-add). NEON on aarch64; elsewhere the scalar code itself.
#![allow(unsafe_code)]

/// One band of `bands::Bank::push`: the band-pass and its power average for the four signals.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn band(b0: f32, a1: f32, a2: f32, average: f32, x: &[f32; 4], z1: &mut [f32; 4], z2: &mut [f32; 4], energy: &mut [f32; 4]) {
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON loads and stores of four `f32` from and to arrays of four borrowed for
        // the call.
        unsafe { neon::band(b0, a1, a2, average, x, z1, z2, energy) };
    }
    #[cfg(not(target_arch = "aarch64"))]
    band_scalar(b0, a1, a2, average, x, z1, z2, energy);
}

/// The scalar form, as `bands.rs` wrote it.
#[cfg_attr(target_arch = "aarch64", allow(dead_code))]
#[allow(clippy::too_many_arguments)]
pub fn band_scalar(b0: f32, a1: f32, a2: f32, average: f32, x: &[f32; 4], z1: &mut [f32; 4], z2: &mut [f32; 4], energy: &mut [f32; 4]) {
    for lane in 0..4 {
        let y = b0 * x[lane] + z1[lane];
        z1[lane] = z2[lane] - a1 * y;
        z2[lane] = -b0 * x[lane] - a2 * y;
        // The small constant keeps a decaying average out of the denormals.
        energy[lane] += average * (y * y + 1.0e-20 - energy[lane]);
    }
}

/// Coefficients and states of one biquad stage for two channels: lane `c` is channel `c`.
#[derive(Clone, Copy, Default)]
pub struct Pair {
    pub b0: [f64; 2],
    pub b1: [f64; 2],
    pub b2: [f64; 2],
    pub a1: [f64; 2],
    pub a2: [f64; 2],
    pub z1: [f64; 2],
    pub z2: [f64; 2],
}

impl Pair {
    /// The same coefficients in both lanes, states cleared.
    pub fn new(c: [f64; 5]) -> Self {
        Pair { b0: [c[0]; 2], b1: [c[1]; 2], b2: [c[2]; 2], a1: [c[3]; 2], a2: [c[4]; 2], z1: [0.0; 2], z2: [0.0; 2] }
    }

    /// The transposed direct form of channel `c` alone.
    #[inline]
    pub fn run(&mut self, c: usize, x: f64) -> f64 {
        let y = self.b0[c] * x + self.z1[c];
        self.z1[c] = self.b1[c] * x - self.a1[c] * y + self.z2[c];
        self.z2[c] = self.b2[c] * x - self.a2[c] * y;
        y
    }
}

/// `second.run(c, first.run(c, x[c]))` for both channels.
#[inline]
pub fn k_weight(first: &mut Pair, second: &mut Pair, x: [f64; 2]) -> [f64; 2] {
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON loads and stores of two `f64` from and to the arrays of two in `Pair`
        // and `x`, borrowed for the call.
        unsafe { neon::k_weight(first, second, x) }
    }
    #[cfg(not(target_arch = "aarch64"))]
    [second.run(0, first.run(0, x[0])), second.run(1, first.run(1, x[1]))]
}

/// The largest magnitude of the four interpolated phases of each of `channels` (one or two) tap
/// rows (`taps[c]`, twelve values each), each phase summed as `loudness.rs` sums it: from 0.0,
/// tap by tap. Taking the largest is the same whatever the order: every magnitude is +0 or more
/// or NaN and `max` returns the other operand for a NaN, so `tp_max.max(...)` of the result is
/// what the scalar loop leaves in `tp_max` (which is never below +0).
#[cfg(target_arch = "aarch64")]
#[inline]
pub fn true_peak(fir: &[[f64; 4]; 12], taps: [&[f64]; 2], channels: usize) -> f64 {
    // SAFETY: NEON loads of the table and of twelve taps per row, each row checked to hold them.
    unsafe { neon::true_peak(fir, taps, channels) }
}

#[cfg(target_arch = "aarch64")]
mod neon {
    use super::Pair;
    use core::arch::aarch64::*;

    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    pub(super) unsafe fn band(b0: f32, a1: f32, a2: f32, average: f32, x: &[f32; 4], z1: &mut [f32; 4], z2: &mut [f32; 4], energy: &mut [f32; 4]) {
        let xv = vld1q_f32(x.as_ptr());
        let (zv1, zv2, ev) = (vld1q_f32(z1.as_ptr()), vld1q_f32(z2.as_ptr()), vld1q_f32(energy.as_ptr()));
        let (vb0, va1, va2, vavg) = (vdupq_n_f32(b0), vdupq_n_f32(a1), vdupq_n_f32(a2), vdupq_n_f32(average));
        // y = b0 x + z1; z1 = z2 - a1 y; z2 = (-b0) x - a2 y; e += avg ((y y + 1e-20) - e)
        let y = vaddq_f32(vmulq_f32(vb0, xv), zv1);
        let n1 = vsubq_f32(zv2, vmulq_f32(va1, y));
        let n2 = vsubq_f32(vmulq_f32(vdupq_n_f32(-b0), xv), vmulq_f32(va2, y));
        let inner = vsubq_f32(vaddq_f32(vmulq_f32(y, y), vdupq_n_f32(1.0e-20)), ev);
        let ne = vaddq_f32(ev, vmulq_f32(vavg, inner));
        vst1q_f32(z1.as_mut_ptr(), n1);
        vst1q_f32(z2.as_mut_ptr(), n2);
        vst1q_f32(energy.as_mut_ptr(), ne);
    }

    /// One `Pair` stage in both lanes.
    #[inline(always)]
    unsafe fn stage(p: &mut Pair, x: float64x2_t) -> float64x2_t {
        let ld = |a: &[f64; 2]| vld1q_f64(a.as_ptr());
        let y = vaddq_f64(vmulq_f64(ld(&p.b0), x), ld(&p.z1));
        let z1 = vaddq_f64(vsubq_f64(vmulq_f64(ld(&p.b1), x), vmulq_f64(ld(&p.a1), y)), ld(&p.z2));
        let z2 = vsubq_f64(vmulq_f64(ld(&p.b2), x), vmulq_f64(ld(&p.a2), y));
        vst1q_f64(p.z1.as_mut_ptr(), z1);
        vst1q_f64(p.z2.as_mut_ptr(), z2);
        y
    }

    #[inline(always)]
    pub(super) unsafe fn k_weight(first: &mut Pair, second: &mut Pair, x: [f64; 2]) -> [f64; 2] {
        let y = stage(second, stage(first, vld1q_f64(x.as_ptr())));
        let mut out = [0.0; 2];
        vst1q_f64(out.as_mut_ptr(), y);
        out
    }

    #[inline(always)]
    pub(super) unsafe fn true_peak(fir: &[[f64; 4]; 12], taps: [&[f64]; 2], channels: usize) -> f64 {
        let zero = vdupq_n_f64(0.0);
        let mut best = zero;
        for t in taps.iter().take(channels.min(2)) {
            let t = &t[..12];
            // phases 0 and 1, phases 2 and 3: each a sum from 0.0 over the twelve taps in order
            let (mut lo, mut hi) = (zero, zero);
            for (row, &tap) in fir.iter().zip(t) {
                let v = vdupq_n_f64(tap);
                lo = vaddq_f64(lo, vmulq_f64(vld1q_f64(row.as_ptr()), v));
                hi = vaddq_f64(hi, vmulq_f64(vld1q_f64(row.as_ptr().add(2)), v));
            }
            let m = vmaxnmq_f64(vabsq_f64(lo), vabsq_f64(hi));
            best = vmaxnmq_f64(best, m);
        }
        // `best` started at +0, which every magnitude is at least: it is the largest number met,
        // or +0 when none was a number, which `tp_max` (never below +0) then keeps, as the
        // scalar loop keeps it for a NaN.
        vmaxnmvq_f64(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng(seed: &mut u64) -> f64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }

    const SPECIAL: [f64; 8] = [0.0, -0.0, 1.0e-310, -1.0e300, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, 3.0];

    /// The band step against the scalar code, bit for bit, on noise and special values.
    #[test]
    fn band_matches_the_scalar_code() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        for case in 0..2000 {
            let v = |s: &mut u64| if case % 5 == 4 { SPECIAL[(rng(s).abs() * 8.0) as usize % 8] as f32 } else { rng(s) as f32 };
            let (b0, a1, a2, avg) = (v(&mut seed) * 0.2, v(&mut seed) * 1.9, v(&mut seed) * 0.9, (v(&mut seed) * 0.001).abs());
            let x = [v(&mut seed), v(&mut seed), v(&mut seed), v(&mut seed)];
            let (z1, z2, e) = ([v(&mut seed); 4], [v(&mut seed), -0.0, 0.0, v(&mut seed)], [v(&mut seed).abs(); 4]);
            let (mut p, mut q) = ((z1, z2, e), (z1, z2, e));
            band(b0, a1, a2, avg, &x, &mut p.0, &mut p.1, &mut p.2);
            band_scalar(b0, a1, a2, avg, &x, &mut q.0, &mut q.1, &mut q.2);
            let bits = |a: [f32; 4]| a.map(|f| if f.is_nan() { u32::MAX } else { f.to_bits() });
            assert_eq!((bits(p.0), bits(p.1), bits(p.2)), (bits(q.0), bits(q.1), bits(q.2)), "case {case}");
        }
    }

    /// Both channels' K-weighting against `Pair::run`, bit for bit, over a run of samples.
    #[test]
    fn k_weight_matches_the_scalar_code() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        for case in 0..200 {
            let c1 = [rng(&mut seed), rng(&mut seed), rng(&mut seed), rng(&mut seed) * 1.9, rng(&mut seed) * 0.9];
            let c2 = [rng(&mut seed), rng(&mut seed), rng(&mut seed), rng(&mut seed) * 1.9, rng(&mut seed) * 0.9];
            let (mut f1, mut s1) = (Pair::new(c1), Pair::new(c2));
            let (mut f2, mut s2) = (f1, s1);
            for i in 0..200 {
                let x = if case % 4 == 3 && i % 17 == 0 { [SPECIAL[i % 8], SPECIAL[(i + 3) % 8]] } else { [rng(&mut seed), rng(&mut seed)] };
                let a = k_weight(&mut f1, &mut s1, x);
                let b = [s2.run(0, f2.run(0, x[0])), s2.run(1, f2.run(1, x[1]))];
                let bits = |v: [f64; 2]| v.map(|f| if f.is_nan() { u64::MAX } else { f.to_bits() });
                assert_eq!(bits(a), bits(b), "case {case} sample {i}");
            }
        }
    }

    /// The true-peak maximum against the scalar loop of `loudness.rs`, as `tp_max` sees it.
    #[cfg(target_arch = "aarch64")]
    #[test]
    fn true_peak_matches_the_scalar_loop() {
        let fir = crate::loudness::tp_fir();
        let mut seed = 0x0123_4567_89ab_cdefu64;
        for case in 0..5000 {
            let rows: Vec<Vec<f64>> = (0..2)
                .map(|_| (0..12).map(|i| if case % 3 == 2 && i % 5 == 0 { SPECIAL[(case + i) % 8] } else { rng(&mut seed) }).collect())
                .collect();
            for channels in 1..=2 {
                let start = [0.0, 0.5, f64::INFINITY][case % 3];
                let mut scalar = start;
                for row in rows.iter().take(channels) {
                    for p in 0..4 {
                        let mut acc = 0.0;
                        for (f, tap) in fir.iter().zip(row) {
                            acc += f[p] * tap;
                        }
                        scalar = scalar.max(acc.abs());
                    }
                }
                let lanes = start.max(true_peak(fir, [&rows[0], &rows[1]], channels));
                assert_eq!(lanes.to_bits(), scalar.to_bits(), "case {case} channels {channels}");
            }
        }
    }

    /// A phase that comes out NaN must not hide the phase beside it.
    #[cfg(target_arch = "aarch64")]
    #[test]
    fn true_peak_passes_over_a_nan_phase() {
        // one tap at +inf: phase 0 is +inf, the other three are 0 * inf = NaN
        let mut fir = [[0.0f64; 4]; 12];
        fir[0] = [1.0, 0.0, 0.0, 0.0];
        let mut row = [0.0f64; 12];
        row[0] = f64::INFINITY;
        assert_eq!(true_peak(&fir, [&row, &row], 1), f64::INFINITY);
    }
}
