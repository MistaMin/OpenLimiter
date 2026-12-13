//! The steady cascade with the two channels side by side.
//!
//! While nothing glides, fades or flushes, every sample runs the same sections in the same
//! order: optionally the M/S encode, the low cut, the bands' sections, the decode. Each
//! section is `df2t` of `lib.rs`, the two channels in the two lanes of one vector: per lane
//! the same multiplies, additions and subtractions in the same order, each its own rounding
//! (no fused multiply-add), so every lane gives the bits the scalar code gives that channel.
//! NEON on aarch64; elsewhere the same arithmetic one lane after the other.
#![allow(unsafe_code)]

/// One section's coefficients, channel 0 in lane 0 and channel 1 in lane 1.
#[derive(Clone, Copy, Default)]
pub struct Sec {
    pub b0: [f64; 2],
    pub b1: [f64; 2],
    pub b2: [f64; 2],
    pub a1: [f64; 2],
    pub a2: [f64; 2],
}

/// The most sections a steady chain runs: the low cut and two per band.
pub const MAX: usize = 1 + 2 * crate::BANDS;

/// Runs `left`/`right` through `secs` with states `z` (`z[s][0]` and `z[s][1]` are the
/// section's two state values, lane per channel). `mid_side` encodes before and decodes after
/// as `process` does.
pub fn run(secs: &[Sec], z: &mut [[[f64; 2]; 2]], left: &mut [f32], right: &mut [f32], mid_side: bool) {
    let n = secs.len().min(z.len());
    let (secs, z) = (&secs[..n], &mut z[..n]);
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: plain NEON arithmetic on values held in registers; every load and store goes
        // through `vld1q_f64`/`vst1q_f64` on a `[f64; 2]` borrowed for the call.
        unsafe { neon::run(secs, z, left, right, mid_side) };
    }
    #[cfg(not(target_arch = "aarch64"))]
    portable(secs, z, left, right, mid_side);
}

#[cfg_attr(target_arch = "aarch64", allow(dead_code))]
fn portable(secs: &[Sec], z: &mut [[[f64; 2]; 2]], left: &mut [f32], right: &mut [f32], mid_side: bool) {
    for (l, r) in left.iter_mut().zip(right.iter_mut()) {
        let (dl, dr) = (*l as f64, *r as f64);
        let mut v = if mid_side { [0.5 * (dl + dr), 0.5 * (dl - dr)] } else { [dl, dr] };
        for (s, zs) in secs.iter().zip(z.iter_mut()) {
            for c in 0..2 {
                let x = v[c];
                let y = s.b0[c] * x + zs[0][c];
                zs[0][c] = s.b1[c] * x - s.a1[c] * y + zs[1][c];
                zs[1][c] = s.b2[c] * x - s.a2[c] * y;
                v[c] = y;
            }
        }
        let (wl, wr) = if mid_side { (v[0] + v[1], v[0] - v[1]) } else { (v[0], v[1]) };
        *l = wl as f32;
        *r = wr as f32;
    }
}

#[cfg(target_arch = "aarch64")]
mod neon {
    use super::{Sec, MAX};
    use core::arch::aarch64::*;

    /// See `super::run`. Needs `secs.len() == z.len() <= MAX`.
    pub(super) unsafe fn run(secs: &[Sec], z: &mut [[[f64; 2]; 2]], left: &mut [f32], right: &mut [f32], mid_side: bool) {
        macro_rules! by_count {
            ($($s:literal)*) => {
                match secs.len().min(z.len()) {
                    $($s => skewed::<$s>(secs, z, left, right, mid_side),)*
                    _ => {}
                }
            };
        }
        by_count!(0 1 2 3 4 5 6 7 8 9 10 11 12 13);
        const _: () = assert!(MAX == 13);
    }

    struct Coef {
        b0: float64x2_t,
        b1: float64x2_t,
        b2: float64x2_t,
        a1: float64x2_t,
        a2: float64x2_t,
    }

    /// `df2t` of `lib.rs` in both lanes: y = b0 x + z0; z0 = (b1 x - a1 y) + z1; z1 = b2 x - a2 y.
    #[inline(always)]
    unsafe fn section(c: &Coef, z0: &mut float64x2_t, z1: &mut float64x2_t, x: float64x2_t) -> float64x2_t {
        let y = vaddq_f64(vmulq_f64(c.b0, x), *z0);
        *z0 = vaddq_f64(vsubq_f64(vmulq_f64(c.b1, x), vmulq_f64(c.a1, y)), *z1);
        *z1 = vsubq_f64(vmulq_f64(c.b2, x), vmulq_f64(c.a2, y));
        y
    }

    /// The input of sample `i`, M/S encoded as `process` does.
    #[inline(always)]
    unsafe fn input(left: &[f32], right: &[f32], i: usize, mid_side: bool) -> float64x2_t {
        let (dl, dr) = (left[i] as f64, right[i] as f64);
        let pair = if mid_side { [0.5 * (dl + dr), 0.5 * (dl - dr)] } else { [dl, dr] };
        vld1q_f64(pair.as_ptr())
    }

    /// Writes sample `i` from the last section's output, decoded as `process` does.
    #[inline(always)]
    unsafe fn output(left: &mut [f32], right: &mut [f32], i: usize, v: float64x2_t, mid_side: bool) {
        let (v0, v1) = (vgetq_lane_f64::<0>(v), vgetq_lane_f64::<1>(v));
        let (wl, wr) = if mid_side { (v0 + v1, v0 - v1) } else { (v0, v1) };
        left[i] = wl as f32;
        right[i] = wr as f32;
    }

    /// The `S` sections as a skewed pipeline: at step `t` section `k` works on sample `t - k`,
    /// its input being what section `k - 1` gave at step `t - 1`. The sections of one step are
    /// independent, so they overlap; each section still sees its samples in order, with the
    /// same operations, so every state and output has the bits of the sample-by-sample loop.
    unsafe fn skewed<const S: usize>(secs: &[Sec], z: &mut [[[f64; 2]; 2]], left: &mut [f32], right: &mut [f32], mid_side: bool) {
        let len = left.len().min(right.len());
        if S == 0 {
            for i in 0..len {
                let v = input(left, right, i, mid_side);
                output(left, right, i, v, mid_side);
            }
            return;
        }
        let ld = |p: &[f64; 2]| vld1q_f64(p.as_ptr());
        let c: [Coef; S] = core::array::from_fn(|k| {
            let s = &secs[k];
            Coef { b0: ld(&s.b0), b1: ld(&s.b1), b2: ld(&s.b2), a1: ld(&s.a1), a2: ld(&s.a2) }
        });
        let mut z0: [float64x2_t; S] = core::array::from_fn(|k| ld(&z[k][0]));
        let mut z1: [float64x2_t; S] = core::array::from_fn(|k| ld(&z[k][1]));
        // v[k]: the input waiting for section k
        let mut v = [vdupq_n_f64(0.0); S];
        // One step; sections lo..=hi run (the others have no sample this step).
        macro_rules! step {
            ($t:expr, $lo:expr, $hi:expr) => {{
                let t: usize = $t;
                if t < len {
                    v[0] = input(left, right, t, mid_side);
                }
                let (lo, hi): (usize, usize) = ($lo, $hi);
                for k in (0..S).rev() {
                    if k < lo || k > hi {
                        continue;
                    }
                    let y = section(&c[k], &mut z0[k], &mut z1[k], v[k]);
                    if k + 1 < S {
                        v[k + 1] = y;
                    } else {
                        output(left, right, t + 1 - S, y, mid_side);
                    }
                }
            }};
        }
        let total = len + S - 1;
        let full_from = S - 1;
        let full_to = len.max(S - 1);
        // fill: steps before every section has a sample
        for t in 0..full_from.min(total) {
            let lo = (t + 1).saturating_sub(len);
            step!(t, lo, t.min(S - 1));
        }
        // the body: every section runs
        for t in full_from..full_to {
            step!(t, 0, S - 1);
        }
        // drain
        for t in full_to.max(full_from)..total {
            let lo = t + 1 - len;
            step!(t, lo, S - 1);
        }
        for ((zk, a), b) in z.iter_mut().zip(&z0).zip(&z1) {
            vst1q_f64(zk[0].as_mut_ptr(), *a);
            vst1q_f64(zk[1].as_mut_ptr(), *b);
        }
    }
}

#[cfg(test)]
mod tests {
    /// The NEON form against the portable one, bit for bit, on coefficients and signals with
    /// signed zeros, subnormals, infinities and NaN.
    #[test]
    fn neon_and_portable_agree() {
        let mut seed = 0x1234_5678u64;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        for case in 0..120 {
            let n = case % (super::MAX + 1);
            let secs: Vec<super::Sec> = (0..n)
                .map(|_| super::Sec {
                    b0: [rnd(), rnd()],
                    b1: [rnd(), rnd()],
                    b2: [rnd() * 0.5, rnd() * 0.5],
                    a1: [rnd() * 0.5, rnd() * 0.5],
                    a2: [rnd() * 0.3, rnd() * 0.3],
                })
                .collect();
            let len = [0usize, 1, 5, 12, 14, 300, 77][case % 7];
            let special = [0.0f32, -0.0, 1.0e-40, -3.0e-39, f32::INFINITY, f32::NAN, 3.0e38];
            let input: Vec<f32> = (0..2 * len).map(|i| if case % 3 == 2 && i % 37 == 0 { special[i % special.len()] } else { rnd() as f32 }).collect();
            let (mut left_a, mut right_a) = (input[..len].to_vec(), input[len..].to_vec());
            let (mut left_b, mut right_b) = (left_a.clone(), right_a.clone());
            let z0: Vec<[[f64; 2]; 2]> = (0..n).map(|_| [[rnd() * 0.1, -0.0], [0.0, rnd() * 0.1]]).collect();
            let (mut za, mut zb) = (z0.clone(), z0.clone());
            let ms = case % 2 == 1;
            super::run(&secs, &mut za, &mut left_a, &mut right_a, ms);
            super::portable(&secs, &mut zb, &mut left_b, &mut right_b, ms);
            let bits = |v: &[f32]| v.iter().map(|x| if x.is_nan() { u32::MAX } else { x.to_bits() }).collect::<Vec<_>>();
            assert_eq!(bits(&left_a), bits(&left_b), "case {case}");
            assert_eq!(bits(&right_a), bits(&right_b), "case {case}");
            let zbits = |z: &[[[f64; 2]; 2]]| z.iter().flatten().flatten().map(|x| if x.is_nan() { u64::MAX } else { x.to_bits() }).collect::<Vec<_>>();
            assert_eq!(zbits(&za), zbits(&zb), "case {case}");
        }
    }
}
