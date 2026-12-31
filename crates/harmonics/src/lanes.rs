//! Two `f64` lanes for the filter kernels and the deterministic functions: NEON on aarch64, two
//! plain `f64` elsewhere. Every method is one IEEE-754 operation per lane in the order written. A
//! multiply and an add stay two roundings (no fused multiply-add), so a lane computes exactly the
//! bits the scalar code computes, on every target.
// The methods are named like the operators they stand for; operator traits would hide the order.
#![allow(clippy::should_implement_trait)]

#[cfg(target_arch = "aarch64")]
mod imp {
    use std::arch::aarch64::*;

    #[derive(Clone, Copy)]
    pub struct F64x2(float64x2_t);

    impl F64x2 {
        #[inline(always)]
        pub fn splat(v: f64) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                Self(vdupq_n_f64(v))
            }
        }
        #[inline(always)]
        pub fn from_array(a: [f64; 2]) -> Self {
            // SAFETY: NEON is part of every aarch64 target; `a` is two readable f64.
            unsafe {
                Self(vld1q_f64(a.as_ptr()))
            }
        }
        #[inline(always)]
        pub fn to_array(self) -> [f64; 2] {
            let mut o = [0.0; 2];
            // SAFETY: NEON is part of every aarch64 target; `o` is two writable f64.
            unsafe {
                vst1q_f64(o.as_mut_ptr(), self.0);
            }
            o
        }
        #[inline(always)]
        pub fn add(self, o: Self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                Self(vaddq_f64(self.0, o.0))
            }
        }
        #[inline(always)]
        pub fn sub(self, o: Self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                Self(vsubq_f64(self.0, o.0))
            }
        }
        #[inline(always)]
        pub fn mul(self, o: Self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                Self(vmulq_f64(self.0, o.0))
            }
        }
        #[inline(always)]
        pub fn div(self, o: Self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                Self(vdivq_f64(self.0, o.0))
            }
        }
        /// `self * s`, one rounding per lane.
        #[inline(always)]
        pub fn mul_s(self, s: f64) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                Self(vmulq_n_f64(self.0, s))
            }
        }
        #[inline(always)]
        pub fn abs(self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                Self(vabsq_f64(self.0))
            }
        }
        /// Round half away from zero (`f64::round`).
        #[inline(always)]
        pub fn round(self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                Self(vrndaq_f64(self.0))
            }
        }
        /// `if self > hi { hi } else { self }`: NaN stays NaN.
        #[inline(always)]
        pub fn clamp_above(self, hi: f64) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                let h = vdupq_n_f64(hi);
                Self(vbslq_f64(vcgtq_f64(self.0, h), h, self.0))
            }
        }
        /// `if self < lo { lo } else { self }`: NaN stays NaN.
        #[inline(always)]
        pub fn clamp_below(self, lo: f64) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                let l = vdupq_n_f64(lo);
                Self(vbslq_f64(vcltq_f64(self.0, l), l, self.0))
            }
        }
        /// Per lane `if self > thr { a } else { b }` (NaN picks `b`).
        #[inline(always)]
        pub fn pick_gt(self, thr: f64, a: Self, b: Self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { Self(vbslq_f64(vcgtq_f64(self.0, vdupq_n_f64(thr)), a.0, b.0)) }
        }
        /// Per lane: `a` where `self >= thr`, else `b` (so `b` for NaN).
        #[inline(always)]
        pub fn pick_ge(self, thr: f64, a: Self, b: Self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { Self(vbslq_f64(vcgeq_f64(self.0, vdupq_n_f64(thr)), a.0, b.0)) }
        }
        /// IEEE-754 square root (correctly rounded) per lane.
        #[inline(always)]
        pub fn sqrt(self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { Self(vsqrtq_f64(self.0)) }
        }
        /// `2^k` for lanes holding whole numbers in -1022..=1023 (`k as i64`, so NaN gives 1).
        #[inline(always)]
        pub fn pow2(self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                let k = vcvtq_s64_f64(self.0);
                let e = vshlq_n_s64::<52>(vaddq_s64(k, vdupq_n_s64(1023)));
                Self(vreinterpretq_f64_s64(e))
            }
        }
        /// The magnitude of `self` with the sign of `sign`.
        #[inline(always)]
        pub fn copysign(self, sign: Self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                let m = vreinterpretq_u64_f64(vdupq_n_f64(-0.0));
                Self(vbslq_f64(m, sign.0, self.0))
            }
        }
        /// `-self`: the sign bit flipped in each lane, NaN included.
        #[inline(always)]
        pub fn neg(self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { Self(vnegq_f64(self.0)) }
        }
        /// `f64::max` per lane (the number where one side is NaN); not for two zeros.
        #[inline(always)]
        pub fn max(self, o: Self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { Self(vmaxnmq_f64(self.0, o.0)) }
        }
        /// Both lanes hold the bits of `o`'s.
        #[inline(always)]
        pub fn same_bits(self, o: Self) -> bool {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { vminvq_u32(vreinterpretq_u32_u64(vceqq_u64(vreinterpretq_u64_f64(self.0), vreinterpretq_u64_f64(o.0)))) == u32::MAX }
        }
        /// Every lane `|self| <= thr` (false for NaN).
        #[inline(always)]
        pub fn all_abs_le(self, thr: f64) -> bool {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { vminvq_u32(vreinterpretq_u32_u64(vcaleq_f64(self.0, vdupq_n_f64(thr)))) == u32::MAX }
        }
        /// Every lane `|self| > thr` (false for NaN).
        #[inline(always)]
        pub fn all_abs_gt(self, thr: f64) -> bool {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { vminvq_u32(vreinterpretq_u32_u64(vcagtq_f64(self.0, vdupq_n_f64(thr)))) == u32::MAX }
        }
        /// Every lane: `|d| > |dmin|`, `q` finite and `|qm| <= lim` (false where any is NaN).
        #[inline(always)]
        pub fn quotient_ok(d: Self, dmin: Self, q: Self, qm: Self, lim: Self) -> bool {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe {
                let c1 = vcagtq_f64(d.0, dmin.0);
                let c2 = vcaltq_f64(q.0, vdupq_n_f64(f64::INFINITY));
                let c3 = vcleq_f64(vabsq_f64(qm.0), lim.0);
                vminvq_u32(vreinterpretq_u32_u64(vandq_u64(vandq_u64(c1, c2), c3))) == u32::MAX
            }
        }
    }
}

#[cfg(not(target_arch = "aarch64"))]
mod imp {
    #[derive(Clone, Copy)]
    pub struct F64x2([f64; 2]);

    impl F64x2 {
        #[inline(always)]
        pub fn splat(v: f64) -> Self {
            Self([v, v])
        }
        #[inline(always)]
        pub fn from_array(a: [f64; 2]) -> Self {
            Self(a)
        }
        #[inline(always)]
        pub fn to_array(self) -> [f64; 2] {
            self.0
        }
        #[inline(always)]
        pub fn add(self, o: Self) -> Self {
            Self([self.0[0] + o.0[0], self.0[1] + o.0[1]])
        }
        #[inline(always)]
        pub fn sub(self, o: Self) -> Self {
            Self([self.0[0] - o.0[0], self.0[1] - o.0[1]])
        }
        #[inline(always)]
        pub fn mul(self, o: Self) -> Self {
            Self([self.0[0] * o.0[0], self.0[1] * o.0[1]])
        }
        #[inline(always)]
        pub fn div(self, o: Self) -> Self {
            Self([self.0[0] / o.0[0], self.0[1] / o.0[1]])
        }
        #[inline(always)]
        pub fn mul_s(self, s: f64) -> Self {
            Self([self.0[0] * s, self.0[1] * s])
        }
        #[inline(always)]
        pub fn abs(self) -> Self {
            Self([self.0[0].abs(), self.0[1].abs()])
        }
        #[inline(always)]
        pub fn round(self) -> Self {
            Self([self.0[0].round(), self.0[1].round()])
        }
        #[inline(always)]
        pub fn clamp_above(self, hi: f64) -> Self {
            let c = |v: f64| if v > hi { hi } else { v };
            Self([c(self.0[0]), c(self.0[1])])
        }
        #[inline(always)]
        pub fn clamp_below(self, lo: f64) -> Self {
            let c = |v: f64| if v < lo { lo } else { v };
            Self([c(self.0[0]), c(self.0[1])])
        }
        #[inline(always)]
        pub fn pick_gt(self, thr: f64, a: Self, b: Self) -> Self {
            let p = |v: f64, x: f64, y: f64| if v > thr { x } else { y };
            Self([p(self.0[0], a.0[0], b.0[0]), p(self.0[1], a.0[1], b.0[1])])
        }
        #[inline(always)]
        pub fn pick_ge(self, thr: f64, a: Self, b: Self) -> Self {
            let p = |v: f64, x: f64, y: f64| if v >= thr { x } else { y };
            Self([p(self.0[0], a.0[0], b.0[0]), p(self.0[1], a.0[1], b.0[1])])
        }
        #[inline(always)]
        pub fn sqrt(self) -> Self {
            Self([self.0[0].sqrt(), self.0[1].sqrt()])
        }
        #[inline(always)]
        pub fn pow2(self) -> Self {
            let p = |k: f64| f64::from_bits(((k as i64 + 1023) as u64) << 52);
            Self([p(self.0[0]), p(self.0[1])])
        }
        #[inline(always)]
        pub fn copysign(self, sign: Self) -> Self {
            Self([self.0[0].copysign(sign.0[0]), self.0[1].copysign(sign.0[1])])
        }
        #[inline(always)]
        pub fn neg(self) -> Self {
            Self([-self.0[0], -self.0[1]])
        }
        #[inline(always)]
        pub fn max(self, o: Self) -> Self {
            Self([self.0[0].max(o.0[0]), self.0[1].max(o.0[1])])
        }
        #[inline(always)]
        pub fn same_bits(self, o: Self) -> bool {
            self.0[0].to_bits() == o.0[0].to_bits() && self.0[1].to_bits() == o.0[1].to_bits()
        }
        #[inline(always)]
        pub fn all_abs_le(self, thr: f64) -> bool {
            self.0[0].abs() <= thr && self.0[1].abs() <= thr
        }
        #[inline(always)]
        pub fn all_abs_gt(self, thr: f64) -> bool {
            self.0[0].abs() > thr && self.0[1].abs() > thr
        }
        #[inline(always)]
        pub fn quotient_ok(d: Self, dmin: Self, q: Self, qm: Self, lim: Self) -> bool {
            (0..2).all(|k| d.0[k].abs() > dmin.0[k].abs() && q.0[k].is_finite() && qm.0[k].abs() <= lim.0[k])
        }
    }
}

pub use imp::F64x2;

impl F64x2 {
    #[inline(always)]
    pub fn zero() -> Self {
        Self::splat(0.0)
    }
    /// `self + a * s`: the product rounded, then the sum rounded (never fused).
    #[inline(always)]
    pub fn acc(self, a: Self, s: f64) -> Self {
        self.add(a.mul_s(s))
    }
}
