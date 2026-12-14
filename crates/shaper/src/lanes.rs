//! Two `f64` lanes for the filter kernels: NEON on aarch64, two plain `f64` elsewhere.
//! Every method is one IEEE-754 operation per lane in the order written. A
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
        /// `self + o` with `self` as the first operand of the machine add, whatever the
        /// compiler would prefer: where both are NaN the result is `self`'s NaN (quieted).
        #[inline(always)]
        pub fn add_first(self, o: Self) -> Self {
            #[cfg(target_arch = "x86_64")]
            {
                use core::arch::x86_64::{_mm_loadu_pd, _mm_storeu_pd};
                let mut r = [0.0f64; 2];
                // SAFETY: SSE2 is part of every x86_64 target; the loads and the store read and
                // write two f64 arrays of this function; the asm is one add on registers.
                unsafe {
                    let mut a = _mm_loadu_pd(self.0.as_ptr());
                    let b = _mm_loadu_pd(o.0.as_ptr());
                    core::arch::asm!("addpd {a}, {b}", a = inout(xmm_reg) a, b = in(xmm_reg) b, options(pure, nomem, nostack, preserves_flags));
                    _mm_storeu_pd(r.as_mut_ptr(), a);
                }
                Self(r)
            }
            #[cfg(not(target_arch = "x86_64"))]
            {
                self.add(o)
            }
        }
        #[inline(always)]
        pub fn div(self, o: Self) -> Self {
            Self([self.0[0] / o.0[0], self.0[1] / o.0[1]])
        }
        #[inline(always)]
        pub fn mul_s(self, s: f64) -> Self {
            Self([self.0[0] * s, self.0[1] * s])
        }
    }
}

pub use imp::F64x2;

impl F64x2 {
    #[inline(always)]
    pub fn zero() -> Self {
        Self::splat(0.0)
    }
    /// `self + a * s`: the product rounded, then the sum rounded (never fused). Where both are
    /// NaN, the sum's NaN wins, as in the reference build's interpolator.
    #[inline(always)]
    pub fn acc(self, a: Self, s: f64) -> Self {
        #[cfg(target_arch = "aarch64")]
        return self.add(a.mul_s(s));
        #[cfg(not(target_arch = "aarch64"))]
        return self.add_first(a.mul_s(s));
    }
    /// [`Self::acc`] for the decimator: the reference's optimised x86_64 build added its
    /// product first (its source order otherwise), so where both are NaN the product's wins there.
    #[inline(always)]
    pub fn acc_dec(self, a: Self, s: f64) -> Self {
        #[cfg(target_arch = "aarch64")]
        return self.add(a.mul_s(s));
        #[cfg(not(target_arch = "aarch64"))]
        return if cfg!(all(target_arch = "x86_64", not(debug_assertions))) { a.mul_s(s).add_first(self) } else { self.add_first(a.mul_s(s)) };
    }
}

/// The mix stage's `d + p` (dry plus the weighted difference). On x86_64 the product `p` is the
/// machine add's first operand in every profile, as the reference's optimised x86_64 build ordered
/// it: where both are NaN, `p`'s NaN survives. Elsewhere plain `d + p`, as written.
#[inline(always)]
pub fn mix_add(d: f64, p: f64) -> f64 {
    #[cfg(target_arch = "x86_64")]
    {
        let mut r = p;
        // SAFETY: one SSE2 scalar add on registers (SSE2 is part of every x86_64 target); no
        // memory, stack or flags touched.
        unsafe { core::arch::asm!("addsd {r}, {d}", r = inout(xmm_reg) r, d = in(xmm_reg) d, options(pure, nomem, nostack, preserves_flags)) };
        r
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        d + p
    }
}

/// Slots of the dry ring to write, and the slots `OS_LATENCY` older to read, for one idle run.
pub type RingRun<'a> = (&'a mut [[f64; 2]], &'a [[f64; 2]]);

/// The idle pass of `Shaper::process`, one frame at a time: out = in * dg, delayed through the
/// ring when `ring` gives (slots to write, slots to read). `pk` keeps the peak of the input, of
/// the driven input and of the output, per channel.
#[inline(always)]
pub fn idle1(left: &mut [f32], right: &mut [f32], dg: f64, ring: Option<RingRun>, pk: &mut [[f64; 2]; 3]) {
    let [mut p0, mut p1, mut p2] = *pk;
    let mut drive = |l: &f32, r: &f32| {
        let (l, r) = (*l as f64, *r as f64);
        p0 = [p0[0].max(l.abs()), p0[1].max(r.abs())];
        let x = [l * dg, r * dg];
        p1 = [p1[0].max(x[0].abs()), p1[1].max(x[1].abs())];
        x
    };
    let mut put = |l: &mut f32, r: &mut f32, o: [f64; 2]| {
        p2 = [p2[0].max(o[0].abs()), p2[1].max(o[1].abs())];
        *l = o[0] as f32;
        *r = o[1] as f32;
    };
    match ring {
        Some((w, rd)) => {
            for (((l, r), w), rd) in left.iter_mut().zip(right.iter_mut()).zip(w.iter_mut()).zip(rd) {
                let x = drive(l, r);
                *w = x;
                put(l, r, *rd);
            }
        }
        None => {
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                let x = drive(l, r);
                put(l, r, x);
            }
        }
    }
    *pk = [p0, p1, p2];
}

/// [`idle1`] on the frames of whole groups of four (the rest is the caller's), four frames per
/// pass in NEON lanes. Each value takes the operations of `idle1`: widen, multiply by the drive
/// (skipped at a drive of exactly 1, where it returns its operand, NaN included), the ring store,
/// the ring read, narrow. The meters are `max(peak, |v|)` per channel with `fmaxnm`, the
/// instruction of `f64::max`, on widened or computed values, which are never a signalling NaN; a
/// maximum of magnitudes does not depend on the order it is taken in, so the peaks of a group are
/// taken first and merged once.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub fn idle4(left: &mut [f32], right: &mut [f32], dg: f64, ring: Option<RingRun>, pk: &mut [[f64; 2]; 3]) {
    use std::arch::aarch64::*;
    let unit = dg.to_bits() == 1f64.to_bits();
    let (lc, rc) = (left.as_chunks_mut::<4>().0, right.as_chunks_mut::<4>().0);
    // SAFETY: NEON is part of every aarch64 target; every load and store goes through an array
    // reference of exactly the length it reads or writes.
    unsafe {
        let widen = |l: &[f32; 4], r: &[f32; 4]| {
            let (l4, r4) = (vld1q_f32(l.as_ptr()), vld1q_f32(r.as_ptr()));
            let (l01, l23) = (vcvt_f64_f32(vget_low_f32(l4)), vcvt_high_f64_f32(l4));
            let (r01, r23) = (vcvt_f64_f32(vget_low_f32(r4)), vcvt_high_f64_f32(r4));
            [vzip1q_f64(l01, r01), vzip2q_f64(l01, r01), vzip1q_f64(l23, r23), vzip2q_f64(l23, r23)]
        };
        let narrow = |o: [float64x2_t; 4], l: &mut [f32; 4], r: &mut [f32; 4]| {
            let a = vcvt_high_f32_f64(vcvt_f32_f64(o[0]), o[1]);
            let b = vcvt_high_f32_f64(vcvt_f32_f64(o[2]), o[3]);
            vst1q_f32(l.as_mut_ptr(), vuzp1q_f32(a, b));
            vst1q_f32(r.as_mut_ptr(), vuzp2q_f32(a, b));
        };
        let peak = |p: float64x2_t, v: &[float64x2_t; 4]| {
            let a = vmaxnmq_f64(vabsq_f64(v[0]), vabsq_f64(v[1]));
            let b = vmaxnmq_f64(vabsq_f64(v[2]), vabsq_f64(v[3]));
            vmaxnmq_f64(p, vmaxnmq_f64(a, b))
        };
        let g = vdupq_n_f64(dg);
        let zero = vdupq_n_f64(0.0);
        let (mut q0, mut q1, mut q2) = (zero, zero, zero);
        match ring {
            Some((w, rd)) => {
                let (wc, rdc) = (w.as_chunks_mut::<4>().0, rd.as_chunks::<4>().0);
                for (((l, r), w), rd) in lc.iter_mut().zip(rc.iter_mut()).zip(wc.iter_mut()).zip(rdc) {
                    let mut x = widen(l, r);
                    q0 = peak(q0, &x);
                    if !unit {
                        x = [vmulq_f64(x[0], g), vmulq_f64(x[1], g), vmulq_f64(x[2], g), vmulq_f64(x[3], g)];
                        q1 = peak(q1, &x);
                    }
                    for (s, v) in w.iter_mut().zip(x) {
                        vst1q_f64(s.as_mut_ptr(), v);
                    }
                    let o = [vld1q_f64(rd[0].as_ptr()), vld1q_f64(rd[1].as_ptr()), vld1q_f64(rd[2].as_ptr()), vld1q_f64(rd[3].as_ptr())];
                    q2 = peak(q2, &o);
                    narrow(o, l, r);
                }
            }
            None => {
                for (l, r) in lc.iter_mut().zip(rc.iter_mut()) {
                    let mut x = widen(l, r);
                    q0 = peak(q0, &x);
                    if !unit {
                        x = [vmulq_f64(x[0], g), vmulq_f64(x[1], g), vmulq_f64(x[2], g), vmulq_f64(x[3], g)];
                        q1 = peak(q1, &x);
                    }
                    narrow(x, l, r);
                }
                // the output is the driven input
                q2 = if unit { q0 } else { q1 };
            }
        }
        if unit {
            q1 = q0;
        }
        for (p, q) in pk.iter_mut().zip([q0, q1, q2]) {
            vst1q_f64(p.as_mut_ptr(), vmaxnmq_f64(vld1q_f64(p.as_ptr()), q));
        }
    }
}

/// [`idle1`] where there are no NEON lanes.
#[cfg(not(target_arch = "aarch64"))]
pub use self::idle1 as idle4;
