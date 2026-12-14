//! Four `f32` lanes for the resampler kernels: NEON on aarch64, four plain `f32` elsewhere. Every
//! method is one IEEE-754 operation per lane in the order written. A multiply and an add stay two
//! roundings (no fused multiply-add), so a lane computes exactly the bits the scalar code
//! computes, on every target.
// The methods are named like the operators they stand for; operator traits would hide the order.
#![allow(clippy::should_implement_trait)]

#[cfg(target_arch = "aarch64")]
mod imp {
    use std::arch::aarch64::*;

    #[derive(Clone, Copy)]
    pub struct F32x4(float32x4_t);

    impl F32x4 {
        #[inline(always)]
        pub fn splat(v: f32) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { Self(vdupq_n_f32(v)) }
        }
        /// The four values from `s[0..4]`.
        #[inline(always)]
        pub fn load(s: &[f32]) -> Self {
            let s = &s[..4];
            // SAFETY: NEON is part of every aarch64 target; `s` holds four readable f32.
            unsafe { Self(vld1q_f32(s.as_ptr())) }
        }
        #[inline(always)]
        pub fn from_array(a: [f32; 4]) -> Self {
            Self::load(&a)
        }
        /// Writes the four values to `s[0..4]`.
        #[inline(always)]
        pub fn store(self, s: &mut [f32]) {
            let s = &mut s[..4];
            // SAFETY: NEON is part of every aarch64 target; `s` holds four writable f32.
            unsafe { vst1q_f32(s.as_mut_ptr(), self.0) }
        }
        #[inline(always)]
        pub fn to_array(self) -> [f32; 4] {
            let mut o = [0.0; 4];
            self.store(&mut o);
            o
        }
        #[inline(always)]
        pub fn add(self, o: Self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { Self(vaddq_f32(self.0, o.0)) }
        }
        /// `self + o` where a NaN in both lanes must come from `self` as in the scalar code this
        /// replaced. One NEON add in asm, so the compiler cannot swap the operands (in release it
        /// does when `self.add(o)` and `o.add(self)` meet); the hardware gives the scalar add's bits.
        #[inline(always)]
        pub fn add_first(self, o: Self) -> Self {
            let r: float32x4_t;
            // SAFETY: one NEON add on registers; no memory or stack touched by the asm.
            unsafe { core::arch::asm!("fadd {r:v}.4s, {a:v}.4s, {b:v}.4s", r = lateout(vreg) r, a = in(vreg) self.0, b = in(vreg) o.0, options(pure, nomem, nostack)) };
            Self(r)
        }
        #[inline(always)]
        pub fn sub(self, o: Self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { Self(vsubq_f32(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn mul(self, o: Self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { Self(vmulq_f32(self.0, o.0)) }
        }
        /// Per lane: `self` where `on` is set, else `other`.
        #[inline(always)]
        pub fn pick(self, on: Mask4, other: Self) -> Self {
            // SAFETY: NEON is part of every aarch64 target.
            unsafe { Self(vbslq_f32(on.0, self.0, other.0)) }
        }
    }

    /// Per-lane flags for [`F32x4::pick`].
    #[derive(Clone, Copy)]
    pub struct Mask4(uint32x4_t);

    impl Mask4 {
        pub fn new(on: [bool; 4]) -> Self {
            let m = on.map(|b| if b { u32::MAX } else { 0 });
            // SAFETY: NEON is part of every aarch64 target; `m` holds four readable u32.
            unsafe { Self(vld1q_u32(m.as_ptr())) }
        }
    }
}

#[cfg(not(target_arch = "aarch64"))]
mod imp {
    #[derive(Clone, Copy)]
    pub struct F32x4([f32; 4]);

    impl F32x4 {
        #[inline(always)]
        pub fn splat(v: f32) -> Self {
            Self([v; 4])
        }
        /// The four values from `s[0..4]`.
        #[inline(always)]
        pub fn load(s: &[f32]) -> Self {
            Self([s[0], s[1], s[2], s[3]])
        }
        #[inline(always)]
        pub fn from_array(a: [f32; 4]) -> Self {
            Self(a)
        }
        /// Writes the four values to `s[0..4]`.
        #[inline(always)]
        pub fn store(self, s: &mut [f32]) {
            s[..4].copy_from_slice(&self.0);
        }
        #[inline(always)]
        pub fn to_array(self) -> [f32; 4] {
            self.0
        }
        #[inline(always)]
        fn zip(self, o: Self, f: impl Fn(f32, f32) -> f32) -> Self {
            Self([f(self.0[0], o.0[0]), f(self.0[1], o.0[1]), f(self.0[2], o.0[2]), f(self.0[3], o.0[3])])
        }
        #[inline(always)]
        pub fn add(self, o: Self) -> Self {
            self.zip(o, |a, b| a + b)
        }
        /// `self + o` per lane with `self` first in each machine add (see [`super::add_first`]).
        #[inline(always)]
        pub fn add_first(self, o: Self) -> Self {
            #[cfg(target_arch = "x86_64")]
            {
                use core::arch::x86_64::{_mm_loadu_ps, _mm_storeu_ps};
                let mut r = [0.0f32; 4];
                // SAFETY: `self.0`, `o.0` and `r` each hold four f32, read and written unaligned; SSE is
                // part of every x86_64 target. One packed add on registers with `self` the first operand
                // in every lane; no memory or stack touched by the asm.
                unsafe {
                    let mut a = _mm_loadu_ps(self.0.as_ptr());
                    let b = _mm_loadu_ps(o.0.as_ptr());
                    core::arch::asm!("addps {a}, {b}", a = inout(xmm_reg) a, b = in(xmm_reg) b, options(pure, nomem, nostack));
                    _mm_storeu_ps(r.as_mut_ptr(), a);
                }
                Self(r)
            }
            #[cfg(not(target_arch = "x86_64"))]
            {
                self.zip(o, super::add_first)
            }
        }
        #[inline(always)]
        pub fn sub(self, o: Self) -> Self {
            self.zip(o, |a, b| a - b)
        }
        #[inline(always)]
        pub fn mul(self, o: Self) -> Self {
            self.zip(o, |a, b| a * b)
        }
        /// Per lane: `self` where `on` is set, else `other`.
        #[inline(always)]
        pub fn pick(self, on: Mask4, other: Self) -> Self {
            Self([0, 1, 2, 3].map(|i| if on.0[i] { self.0[i] } else { other.0[i] }))
        }
    }

    /// Per-lane flags for [`F32x4::pick`].
    #[derive(Clone, Copy)]
    pub struct Mask4([bool; 4]);

    impl Mask4 {
        pub fn new(on: [bool; 4]) -> Self {
            Self(on)
        }
    }
}

pub use imp::{F32x4, Mask4};

/// `a + b` with `a` as the first operand of the machine add, whatever the compiler would prefer:
/// where both are NaN the result is `a`'s NaN (quieted), except on aarch64 where `b` is a
/// signalling NaN and `a` a quiet one: `fadd` then returns `b`'s (quieted), as the reference's
/// adds, the same instruction, do. Plain `+` is commutative to the compiler, which then picks
/// either NaN. Equal to `a + b` in every other bit.
/// [`add_first`] for `f64`.
#[inline(always)]
pub fn add_first_f64(a: f64, b: f64) -> f64 {
    #[cfg(target_arch = "aarch64")]
    {
        let r: f64;
        // SAFETY: one scalar add on registers; no memory or stack touched.
        unsafe { core::arch::asm!("fadd {r:d}, {a:d}, {b:d}", r = lateout(vreg) r, a = in(vreg) a, b = in(vreg) b, options(pure, nomem, nostack)) };
        r
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut r = a;
        // SAFETY: one SSE2 scalar add on registers (SSE2 is part of every x86_64 target); no
        // memory or stack touched.
        unsafe { core::arch::asm!("addsd {r}, {b}", r = inout(xmm_reg) r, b = in(xmm_reg) b, options(pure, nomem, nostack)) };
        r
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        a + b
    }
}

/// `y[i] = add_first_f64(y[i], b[i])` (`Y_FIRST`) or `add_first_f64(b[i], y[i])` for every `i` of
/// `y`; `b` holds at least as many values. On aarch64 two lanes per `fadd`, which keeps each lane's
/// bits, NaN included, as the scalar `fadd` does; elsewhere the scalar loop.
#[inline(always)]
pub fn add_first_into<const Y_FIRST: bool>(y: &mut [f64], b: &[f64]) {
    let b = &b[..y.len()];
    #[cfg(target_arch = "aarch64")]
    let (y, b) = {
        use std::arch::aarch64::{float64x2_t, vld1q_f64, vst1q_f64};
        let ((yc, yt), (bc, bt)) = (y.as_chunks_mut::<2>(), b.as_chunks::<2>());
        for (y2, b2) in yc.iter_mut().zip(bc) {
            // SAFETY: NEON is part of every aarch64 target; each chunk holds two f64. One vector
            // add on registers; no memory or stack touched by the asm.
            unsafe {
                let (vy, vb) = (vld1q_f64(y2.as_ptr()), vld1q_f64(b2.as_ptr()));
                let (p, q) = if Y_FIRST { (vy, vb) } else { (vb, vy) };
                let v: float64x2_t;
                core::arch::asm!("fadd {v:v}.2d, {p:v}.2d, {q:v}.2d", v = lateout(vreg) v, p = in(vreg) p, q = in(vreg) q, options(pure, nomem, nostack));
                vst1q_f64(y2.as_mut_ptr(), v);
            }
        }
        (yt, bt)
    };
    for (y, &b) in y.iter_mut().zip(b) {
        *y = if Y_FIRST { add_first_f64(*y, b) } else { add_first_f64(b, *y) };
    }
}

#[inline(always)]
pub fn add_first(a: f32, b: f32) -> f32 {
    #[cfg(target_arch = "aarch64")]
    {
        let r: f32;
        // SAFETY: one scalar add on registers; no memory or stack touched.
        unsafe { core::arch::asm!("fadd {r:s}, {a:s}, {b:s}", r = lateout(vreg) r, a = in(vreg) a, b = in(vreg) b, options(pure, nomem, nostack)) };
        r
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut r = a;
        // SAFETY: one SSE scalar add on registers (SSE is part of every x86_64 target); no
        // memory or stack touched.
        unsafe { core::arch::asm!("addss {r}, {b}", r = inout(xmm_reg) r, b = in(xmm_reg) b, options(pure, nomem, nostack)) };
        r
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        a + b
    }
}
