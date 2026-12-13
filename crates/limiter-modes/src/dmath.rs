//! `log10` and `exp` that give the same bits on every platform.
//!
//! The level conversions of the detector and the gain computer used the system maths library,
//! whose last bit differs between systems. These two functions replace it there. They use only
//! IEEE-754 double addition, subtraction and multiplication (never a fused multiply-add: Rust
//! does not contract `a * b + c`), integer operations on the bit pattern and table look-ups, in
//! one fixed order, so every platform computes the same result. They are not the system
//! library's results: they differ from them in the last bit for some inputs.
//!
//! Accuracy: the error is under 0.53 units in the last place by analysis, and under 1 by the
//! vectors of `tests/dmath.rs` (table-interval edges, the neighbourhood of 1, range ends, random
//! inputs, each with its true value to 80 digits).
//!
//! Method (the tables and polynomials are made by `tests/tools/gen_dmath.py` of the
//! `dyn-decompress` crate; the other crates carry a copy of this file):
//!
//! * `exp(x)`: `k = round(x * 128 / ln 2)`, `r = x - k * ln 2 / 128` with `ln 2 / 128` in two
//!   parts (the first product is exact), `2^(k/128)` from a table of 128 doubles and their relative
//!   rounding errors, `e^r - 1` from a minimax polynomial; result `s + s * tail`.
//! * `log10(x)`: `x = 2^k * z` with `z` in 0.705 .. 1.41, cut into 128 intervals. Per interval
//!   a 20-bit `1/c`; `r = z / c - 1` is formed without error as a sum of two doubles (`z` is
//!   split so that both products are exact). `log10(1 + r) = r / ln 10 + r^2 q(r)` with a
//!   minimax `q`; the first term and `k log10 2 - log10(1/c)` are summed in two-part
//!   arithmetic, so one rounding is left at the end. The interval around 1 has `1/c = 1`:
//!   there `r = x - 1` exactly and the result keeps its relative accuracy down to `x = 1`.
//!
//! Pinned behaviour at the edges (decided on the bit pattern, never by a float comparison of a
//! subnormal). Flush-to-zero and denormals-are-zero modes change no `log10` result and no `exp`
//! result except for arguments between about -700 and -690: there an intermediate product of
//! `exp` underflows, and under flush-to-zero the result can differ (relative error up to about
//! 5e-5). No module calls `exp` with such arguments (its arguments are gains in dB times ln 10 / 20).
//!
//! | input | `log10` | `exp` |
//! |---|---|---|
//! | NaN, any sign and payload | `0x7ff8000000000000` | `0x7ff8000000000000` |
//! | `+inf` | `+inf` | `+inf` |
//! | `-inf` | NaN as above | `+0` |
//! | `+0`, `-0` | `-inf` | `1` |
//! | negative, subnormals included | NaN as above | as any value |
//! | positive subnormal | its logarithm (normalised in integers) | `1` |
//! | result under the smallest normal double | cannot happen | `+0`: no subnormal is made |
//! | result over the largest double | cannot happen | `+inf` |
//!
//! The results are those of round-to-nearest-even, the only rounding mode Rust code runs in.
//!
//! `log10x2` and `expx2` take two values at once (the two channels). The arithmetic is written
//! once, over a lane type that is one double or a pair worked lane by lane, so a lane of the
//! pair goes through the operations of a single value and gives its bits; the compiler turns
//! the pair into vector instructions where the target has them.

use std::ops::{Add, Mul, Sub};

/// One double, or two that are added, subtracted and multiplied lane by lane.
trait Lane: Copy + Add<Output = Self> + Sub<Output = Self> + Mul<Output = Self> {
    type Bits: Copy;
    type Int: Copy;
    fn splat(v: f64) -> Self;
    /// The lanes made from each lane's bits by `f`.
    fn from_bits_with(b: Self::Bits, f: impl Fn(u64) -> f64) -> Self;
    /// Each lane's bit pattern and `m`.
    fn mask(self, m: u64) -> Self;
    /// Each lane as an integer (the lanes hold whole numbers).
    fn ints(self) -> Self::Int;
    fn from_ints_with(k: Self::Int, f: impl Fn(i64) -> f64) -> Self;
}

impl Lane for f64 {
    type Bits = u64;
    type Int = i64;
    #[inline(always)]
    fn splat(v: f64) -> Self {
        v
    }
    #[inline(always)]
    fn from_bits_with(b: u64, f: impl Fn(u64) -> f64) -> Self {
        f(b)
    }
    #[inline(always)]
    fn mask(self, m: u64) -> Self {
        f64::from_bits(self.to_bits() & m)
    }
    #[inline(always)]
    fn ints(self) -> i64 {
        self as i64
    }
    #[inline(always)]
    fn from_ints_with(k: i64, f: impl Fn(i64) -> f64) -> Self {
        f(k)
    }
}

/// Two doubles side by side: one NEON register on aarch64, an array elsewhere. Lane by lane
/// both do the same IEEE operation, so they give the same bits (`tests/dmath.rs` holds the pair
/// against single values on every target).
#[cfg(target_arch = "aarch64")]
#[allow(unsafe_code)]
mod pair {
    use core::arch::aarch64::*;
    use std::ops::{Add, Mul, Sub};

    #[derive(Clone, Copy)]
    pub struct P2(float64x2_t);

    // SAFETY, for every block below: NEON is part of every aarch64 target Rust builds for, and
    // the two memory accesses are to a local array of exactly two doubles.
    impl P2 {
        #[inline(always)]
        pub fn new(v: [f64; 2]) -> Self {
            P2(unsafe { vld1q_f64(v.as_ptr()) })
        }
        #[inline(always)]
        pub fn get(self) -> [f64; 2] {
            let mut o = [0.0f64; 2];
            unsafe { vst1q_f64(o.as_mut_ptr(), self.0) };
            o
        }
        #[inline(always)]
        pub fn splat(v: f64) -> Self {
            P2(unsafe { vdupq_n_f64(v) })
        }
        /// Each lane's bit pattern and `m`.
        #[inline(always)]
        pub fn mask(self, m: u64) -> Self {
            P2(unsafe { vreinterpretq_f64_u64(vandq_u64(vreinterpretq_u64_f64(self.0), vdupq_n_u64(m))) })
        }
        /// Each lane as an integer, toward zero (the lanes hold whole numbers in range).
        #[inline(always)]
        pub fn ints(self) -> [i64; 2] {
            let k = unsafe { vcvtq_s64_f64(self.0) };
            unsafe { [vgetq_lane_s64::<0>(k), vgetq_lane_s64::<1>(k)] }
        }
    }

    impl Add for P2 {
        type Output = Self;
        #[inline(always)]
        fn add(self, o: Self) -> Self {
            P2(unsafe { vaddq_f64(self.0, o.0) })
        }
    }

    impl Sub for P2 {
        type Output = Self;
        #[inline(always)]
        fn sub(self, o: Self) -> Self {
            P2(unsafe { vsubq_f64(self.0, o.0) })
        }
    }

    impl Mul for P2 {
        type Output = Self;
        #[inline(always)]
        fn mul(self, o: Self) -> Self {
            P2(unsafe { vmulq_f64(self.0, o.0) })
        }
    }
}

#[cfg(not(target_arch = "aarch64"))]
mod pair {
    use std::ops::{Add, Mul, Sub};

    #[derive(Clone, Copy)]
    pub struct P2([f64; 2]);

    impl P2 {
        #[inline(always)]
        pub fn new(v: [f64; 2]) -> Self {
            P2(v)
        }
        #[inline(always)]
        pub fn get(self) -> [f64; 2] {
            self.0
        }
        #[inline(always)]
        pub fn splat(v: f64) -> Self {
            P2([v, v])
        }
        /// Each lane's bit pattern and `m`.
        #[inline(always)]
        pub fn mask(self, m: u64) -> Self {
            P2([f64::from_bits(self.0[0].to_bits() & m), f64::from_bits(self.0[1].to_bits() & m)])
        }
        /// Each lane as an integer, toward zero (the lanes hold whole numbers in range).
        #[inline(always)]
        pub fn ints(self) -> [i64; 2] {
            [self.0[0] as i64, self.0[1] as i64]
        }
    }

    impl Add for P2 {
        type Output = Self;
        #[inline(always)]
        fn add(self, o: Self) -> Self {
            P2([self.0[0] + o.0[0], self.0[1] + o.0[1]])
        }
    }

    impl Sub for P2 {
        type Output = Self;
        #[inline(always)]
        fn sub(self, o: Self) -> Self {
            P2([self.0[0] - o.0[0], self.0[1] - o.0[1]])
        }
    }

    impl Mul for P2 {
        type Output = Self;
        #[inline(always)]
        fn mul(self, o: Self) -> Self {
            P2([self.0[0] * o.0[0], self.0[1] * o.0[1]])
        }
    }
}

use pair::P2;

impl Lane for P2 {
    type Bits = [u64; 2];
    type Int = [i64; 2];
    #[inline(always)]
    fn splat(v: f64) -> Self {
        P2::splat(v)
    }
    #[inline(always)]
    fn from_bits_with(b: [u64; 2], f: impl Fn(u64) -> f64) -> Self {
        P2::new([f(b[0]), f(b[1])])
    }
    #[inline(always)]
    fn mask(self, m: u64) -> Self {
        P2::mask(self, m)
    }
    #[inline(always)]
    fn ints(self) -> [i64; 2] {
        P2::ints(self)
    }
    #[inline(always)]
    fn from_ints_with(k: [i64; 2], f: impl Fn(i64) -> f64) -> Self {
        P2::new([f(k[0]), f(k[1])])
    }
}

const NAN: f64 = f64::from_bits(0x7ff8_0000_0000_0000);
const SIGN: u64 = 1 << 63;
const INF_BITS: u64 = 0x7ff0_0000_0000_0000;
const MIN_NORMAL_BITS: u64 = 0x0010_0000_0000_0000;

// ---------------------------------------------------------------------------------------------
// log10
// ---------------------------------------------------------------------------------------------

#[inline(always)]
fn log_row(ix: u64) -> &'static [u64; 3] {
    &LOG_TAB[((ix.wrapping_sub(LOG_OFF) >> 45) & 127) as usize]
}

/// The mantissa moved into the table's range (0.705 .. 1.41), as bits.
#[inline(always)]
fn log_z(ix: u64) -> u64 {
    ix.wrapping_sub(ix.wrapping_sub(LOG_OFF) & 0xfff0_0000_0000_0000)
}

/// `log10` of positive normal doubles given as bit patterns. `kd` is each binary exponent
/// against the table's range, as a double.
#[inline(always)]
fn log10_core<T: Lane>(ix: T::Bits, kd: T) -> T {
    // z in two parts: 33 bits and the 20 below them
    let zh = T::from_bits_with(ix, |b| f64::from_bits(log_z(b) & !0xf_ffff));
    let zl = T::from_bits_with(ix, |b| f64::from_bits(log_z(b))) - zh;
    let invc = T::from_bits_with(ix, |b| f64::from_bits(log_row(b)[0]));
    let ch = T::from_bits_with(ix, |b| f64::from_bits(log_row(b)[1]));
    let cl = T::from_bits_with(ix, |b| f64::from_bits(log_row(b)[2]));
    // r = z / c - 1 = a + b, both exact; then r and what the sum lost
    let a = zh * invc - T::splat(1.0);
    let b = zl * invc;
    let r = a + b;
    let bb = r - a;
    let d = (a - (r - bb)) + (b - bb);
    // r / ln 10: the top 26 bits of r times the 26-bit part of 1 / ln 10 is exact
    let rh = r.mask(!0x7ff_ffff);
    let rl = r - rh;
    let (a1h, a1l) = (T::splat(LOG_A1H), T::splat(LOG_A1L));
    let ph = rh * a1h;
    let pl = (rl * a1h + r * a1l) + d * a1h;
    // k log10 2 - log10(1/c), exact, plus ph with its rounding error kept
    let t1 = kd * T::splat(LOG_L2H) + ch;
    let s = t1 + ph;
    let e = ph - (s - t1);
    let lo = ((kd * T::splat(LOG_L2L) + cl) + pl) + e;
    let q = |i: usize| T::splat(LOG_Q[i]);
    let poly = q(0) + r * (q(1) + r * (q(2) + r * (q(3) + r * (q(4) + r * q(5)))));
    s + (lo + (r * r) * poly)
}

/// The binary exponent of a normal double against the table's range.
#[inline(always)]
fn log_k(ix: u64) -> f64 {
    ((ix.wrapping_sub(LOG_OFF) as i64) >> 52) as f64
}

#[inline(always)]
fn log_plain(ix: u64) -> bool {
    ix.wrapping_sub(MIN_NORMAL_BITS) < INF_BITS - MIN_NORMAL_BITS
}

#[cold]
#[inline(never)]
fn log10_edge(ix: u64) -> f64 {
    if log_plain(ix) {
        return log10_core::<f64>(ix, log_k(ix));
    }
    if ix << 1 == 0 {
        return f64::NEG_INFINITY;
    }
    if ix == INF_BITS {
        return f64::INFINITY;
    }
    if ix >= INF_BITS {
        // negative (sign bit set) or NaN
        return NAN;
    }
    // positive subnormal: move its top bit to the place of a normal double's hidden bit
    let shift = ix.leading_zeros() as u64 - 11;
    let ix = ((ix << shift) & (MIN_NORMAL_BITS - 1)) | MIN_NORMAL_BITS;
    log10_core::<f64>(ix, log_k(ix) - shift as f64)
}

/// `log10(x)`; see the module documentation.
#[inline(always)]
pub fn log10(x: f64) -> f64 {
    let ix = x.to_bits();
    if log_plain(ix) {
        log10_core::<f64>(ix, log_k(ix))
    } else {
        log10_edge(ix)
    }
}

/// `log10` of two values at once; each lane is `log10` of it, to the bit.
#[inline(always)]
pub fn log10x2(x: [f64; 2]) -> [f64; 2] {
    let ix = [x[0].to_bits(), x[1].to_bits()];
    if log_plain(ix[0]) & log_plain(ix[1]) {
        log10_core::<P2>(ix, P2::new([log_k(ix[0]), log_k(ix[1])])).get()
    } else {
        [log10_edge(ix[0]), log10_edge(ix[1])]
    }
}

// ---------------------------------------------------------------------------------------------
// exp
// ---------------------------------------------------------------------------------------------

/// Adding and subtracting this rounds a double under 2^51 to the nearest integer.
const EXP_SHIFT: f64 = 6_755_399_441_055_744.0;
/// The plain path is taken for |x| under this (700): the results there are far from both ends.
const EXP_PLAIN_BITS: u64 = 0x4085_e000_0000_0000;

/// `2^(-down) * exp(x)` for |x| < 720 with a normal result.
#[inline(always)]
fn exp_core<T: Lane>(x: T, down: i64) -> T {
    let kd = (x * T::splat(EXP_INV) + T::splat(EXP_SHIFT)) - T::splat(EXP_SHIFT);
    let r = (x - kd * T::splat(EXP_C1)) - kd * T::splat(EXP_C2);
    let k = kd.ints();
    let s = T::from_ints_with(k, |ki| f64::from_bits(EXP_TAB[(ki & 127) as usize][0].wrapping_add(((ki - (down << 7)) as u64) << 45)));
    let tail = T::from_ints_with(k, |ki| f64::from_bits(EXP_TAB[(ki & 127) as usize][1]));
    let p = |i: usize| T::splat(EXP_P[i]);
    let r2 = r * r;
    let more = ((tail + r) + r2 * (p(0) + r * p(1))) + (r2 * r2) * (p(2) + r * p(3));
    s + s * more
}

#[inline(always)]
fn exp_plain(x: f64) -> bool {
    x.to_bits() & !SIGN < EXP_PLAIN_BITS
}

#[cold]
#[inline(never)]
fn exp_edge(x: f64) -> f64 {
    if exp_plain(x) {
        return exp_core::<f64>(x, 0);
    }
    let ax = x.to_bits() & !SIGN;
    if ax > INF_BITS {
        return NAN;
    }
    let negative = x.to_bits() & SIGN != 0;
    if ax >= 0x4086_8000_0000_0000 {
        // |x| >= 720
        return if negative { 0.0 } else { f64::INFINITY };
    }
    // 700 <= |x| < 720: worked out 64 binary orders away from the end, then moved there
    const TWO64: f64 = 18_446_744_073_709_551_616.0;
    if negative {
        let y = exp_core::<f64>(x, -64);
        if y < TWO64 * f64::MIN_POSITIVE {
            0.0
        } else {
            y * (1.0 / TWO64)
        }
    } else {
        exp_core::<f64>(x, 64) * TWO64
    }
}

/// `exp(x)`; see the module documentation.
#[inline(always)]
pub fn exp(x: f64) -> f64 {
    if exp_plain(x) {
        exp_core::<f64>(x, 0)
    } else {
        exp_edge(x)
    }
}

/// `exp` of two values at once; each lane is `exp` of it, to the bit.
#[inline(always)]
pub fn expx2(x: [f64; 2]) -> [f64; 2] {
    if exp_plain(x[0]) & exp_plain(x[1]) {
        exp_core::<P2>(P2::new(x), 0).get()
    } else {
        [exp_edge(x[0]), exp_edge(x[1])]
    }
}

// Generated by tests/tools/gen_dmath.py (crate dyn-decompress); do not edit by hand.

/// 128 / ln 2.
const EXP_INV: f64 = f64::from_bits(0x40671547652b82fe);
/// ln 2 / 128 in two parts: the first has 34 bits, so its product with the reduction's integer is exact.
const EXP_C1: f64 = f64::from_bits(0x3f762e42fef80000);
const EXP_C2: f64 = f64::from_bits(0x3d41cf79abc9e3b4);
/// (e^r - 1 - r) / r^2 on |r| <= 0.002709, minimax (Remez): largest error 9.350e-15.
const EXP_P: [f64; 4] = [f64::from_bits(0x3fdfffffffffff58), f64::from_bits(0x3fc5555555555495), f64::from_bits(0x3fa55555ace320d1), f64::from_bits(0x3f8111115c20feac)];
/// Per j: the bits of the double nearest 2^(j/128) less j * 2^45, and the bits of (2^(j/128) / that double - 1).
static EXP_TAB: [[u64; 2]; 128] = [
    [0x3ff0000000000000, 0x0000000000000000],
    [0x3feff63da9fb3335, 0x3c9b3b4f1a88bf6e],
    [0x3fefec9a3e778061, 0xbc7160139cd8dc5d],
    [0x3fefe315e86e7f85, 0xbc905e7a108766d1],
    [0x3fefd9b0d3158574, 0x3c8cd2523567f613],
    [0x3fefd06b29ddf6de, 0xbc8bce8023f98efa],
    [0x3fefc74518759bc8, 0x3c60f74e61e6c861],
    [0x3fefbe3ecac6f383, 0x3c90a3e45b33d399],
    [0x3fefb5586cf9890f, 0x3c979aa65d837b6d],
    [0x3fefac922b7247f7, 0x3c8eb51a92fdeffc],
    [0x3fefa3ec32d3d1a2, 0x3c3ebe3d702f9cd1],
    [0x3fef9b66affed31b, 0xbc6a033489906e0b],
    [0x3fef9301d0125b51, 0xbc9556522a2fbd0e],
    [0x3fef8abdc06c31cc, 0xbc5080ef8c4eea55],
    [0x3fef829aaea92de0, 0xbc91c923b9d5f416],
    [0x3fef7a98c8a58e51, 0x3c80d3e3e95c55af],
    [0x3fef72b83c7d517b, 0xbc801b15eaa59348],
    [0x3fef6af9388c8dea, 0xbc8f1ff055de323d],
    [0x3fef635beb6fcb75, 0x3c8b898c3f1353bf],
    [0x3fef5be084045cd4, 0xbc96d99c7611eb26],
    [0x3fef54873168b9aa, 0x3c9aecf73e3a2f60],
    [0x3fef4d5022fcd91d, 0xbc8fe782cb86389d],
    [0x3fef463b88628cd6, 0x3c8a6f4144a6c38d],
    [0x3fef3f49917ddc96, 0x3c807a05b0e4047d],
    [0x3fef387a6e756238, 0x3c968efde3a8a894],
    [0x3fef31ce4fb2a63f, 0x3c875e18f274487d],
    [0x3fef2b4565e27cdd, 0x3c80472b981fe7f2],
    [0x3fef24dfe1f56381, 0xbc96b87b3f71085e],
    [0x3fef1e9df51fdee1, 0x3c82f7e16d09ab31],
    [0x3fef187fd0dad990, 0xbc3d219b1a6fbffa],
    [0x3fef1285a6e4030b, 0x3c8b3782720c0ab4],
    [0x3fef0cafa93e2f56, 0x3c6e149289cecb8f],
    [0x3fef06fe0a31b715, 0x3c834d754db0abb6],
    [0x3fef0170fc4cd831, 0x3c864201e2ac744c],
    [0x3feefc08b26416ff, 0x3c8fdd395dd3f84a],
    [0x3feef6c55f929ff1, 0xbc86a3803b8e5b04],
    [0x3feef1a7373aa9cb, 0xbc924aedcc4b5068],
    [0x3feeecae6d05d866, 0xbc9907f81b512d8e],
    [0x3feee7db34e59ff7, 0xbc71d1e83e9436d2],
    [0x3feee32dc313a8e5, 0xbc991919b3ce1b15],
    [0x3feedea64c123422, 0x3c859f48a72a4c6d],
    [0x3feeda4504ac801c, 0xbc9312607a28698a],
    [0x3feed60a21f72e2a, 0xbc58a78f4817895b],
    [0x3feed1f5d950a897, 0xbc7c2c9b67499a1b],
    [0x3feece086061892d, 0x3c4363ed60c2ac11],
    [0x3feeca41ed1d0057, 0x3c9666093b0664ef],
    [0x3feec6a2b5c13cd0, 0x3c6ecce1daa10379],
    [0x3feec32af0d7d3de, 0x3c93ff8e3f0f1230],
    [0x3feebfdad5362a27, 0x3c7690cebb7aafb0],
    [0x3feebcb299fddd0d, 0x3c931dbdeb54e077],
    [0x3feeb9b2769d2ca7, 0xbc8f94340071a38e],
    [0x3feeb6daa2cf6642, 0xbc87deccdc93a349],
    [0x3feeb42b569d4f82, 0xbc78dec6bd0f385f],
    [0x3feeb1a4ca5d920f, 0xbc861246ec7b5cf6],
    [0x3feeaf4736b527da, 0x3c93350518fdd78e],
    [0x3feead12d497c7fd, 0x3c7b98b72f8a9b05],
    [0x3feeab07dd485429, 0x3c9063e1e21c5409],
    [0x3feea9268a5946b7, 0x3c34c7855019c6ea],
    [0x3feea76f15ad2148, 0x3c9432e62b64c035],
    [0x3feea5e1b976dc09, 0xbc8ce44a6199769f],
    [0x3feea47eb03a5585, 0xbc8c33c53bef4da8],
    [0x3feea34634ccc320, 0xbc845378892be9ae],
    [0x3feea23882552225, 0xbc93cedd78565858],
    [0x3feea155d44ca973, 0x3c5710aa807e1964],
    [0x3feea09e667f3bcd, 0xbc93b3efbf5e2228],
    [0x3feea012750bdabf, 0xbc6a12ad8734b982],
    [0x3fee9fb23c651a2f, 0xbc6367efb86da9ee],
    [0x3fee9f7df9519484, 0xbc80dc3d54e08851],
    [0x3fee9f75e8ec5f74, 0xbc781f647e5a3ecf],
    [0x3fee9f9a48a58174, 0xbc86ee4ac08b7db0],
    [0x3fee9feb564267c9, 0xbc8619321e55e68a],
    [0x3feea0694fde5d3f, 0x3c909ccb5e09d4d3],
    [0x3feea11473eb0187, 0xbc7b32dcb94da51d],
    [0x3feea1ed0130c132, 0x3c94ecfd5467c06b],
    [0x3feea2f336cf4e62, 0x3c65ebe1abd66c55],
    [0x3feea427543e1a12, 0xbc88a1c52fb3cf42],
    [0x3feea589994cce13, 0xbc9369b6f13b3734],
    [0x3feea71a4623c7ad, 0xbc805e843a19ff1e],
    [0x3feea8d99b4492ed, 0xbc94d450d872576e],
    [0x3feeaac7d98a6699, 0x3c90ad675b0e8a00],
    [0x3feeace5422aa0db, 0x3c8db72fc1f0eab4],
    [0x3feeaf3216b5448c, 0xbc65b6609cc5e7ff],
    [0x3feeb1ae99157736, 0x3c7bf68359f35f44],
    [0x3feeb45b0b91ffc6, 0xbc93091fa71e3d83],
    [0x3feeb737b0cdc5e5, 0xbc5da9b88b6c1e29],
    [0x3feeba44cbc8520f, 0xbc6c23f97c90b959],
    [0x3feebd829fde4e50, 0xbc92434322f4f9aa],
    [0x3feec0f170ca07ba, 0xbc85ca6cd7668e4b],
    [0x3feec49182a3f090, 0x3c71affc2b91ce27],
    [0x3feec86319e32323, 0x3c6dd235e10a73bb],
    [0x3feecc667b5de565, 0xbc87c50422622263],
    [0x3feed09bec4a2d33, 0x3c8b1c86e3e231d5],
    [0x3feed503b23e255d, 0xbc91bbd1d3bcbb15],
    [0x3feed99e1330b358, 0x3c90cc319cee31d2],
    [0x3feede6b5579fdbf, 0x3c8469846e735ab3],
    [0x3feee36bbfd3f37a, 0xbc82dfcd978e9db4],
    [0x3feee89f995ad3ad, 0x3c8c1a7792cb3387],
    [0x3feeee07298db666, 0xbc907b8f4ad1d9fa],
    [0x3feef3a2b84f15fb, 0xbc55c3d956dcaeba],
    [0x3feef9728de5593a, 0xbc90a40e3da6f640],
    [0x3feeff76f2fb5e47, 0xbc68d6f438ad9334],
    [0x3fef05b030a1064a, 0xbc91eee26b588a35],
    [0x3fef0c1e904bc1d2, 0x3c74ffd70a5fddcd],
    [0x3fef12c25bd71e09, 0xbc91bdfbfa9298ac],
    [0x3fef199bdd85529c, 0x3c736eae30af0cb3],
    [0x3fef20ab5fffd07a, 0x3c8ee3325c9ffd94],
    [0x3fef27f12e57d14b, 0x3c84e08fd10959ac],
    [0x3fef2f6d9406e7b5, 0x3c63cdaf384e1a67],
    [0x3fef3720dcef9069, 0x3c676b2c6c921968],
    [0x3fef3f0b555dc3fa, 0xbc808a1883ccb5d2],
    [0x3fef472d4a07897c, 0xbc8fad5d3ffffa6f],
    [0x3fef4f87080d89f2, 0xbc900dae3875a949],
    [0x3fef5818dcfba487, 0x3c74a385a63d07a7],
    [0x3fef60e316c98398, 0xbc82919e2040220f],
    [0x3fef69e603db3285, 0x3c8e5a50d5c192ac],
    [0x3fef7321f301b460, 0x3c843a59ac016b4b],
    [0x3fef7c97337b9b5f, 0xbc82d52107b43e1f],
    [0x3fef864614f5a129, 0xbc892ab93b470dc9],
    [0x3fef902ee78b3ff6, 0x3c74b604603a88d3],
    [0x3fef9a51fbc74c83, 0x3c83c5ec519d7271],
    [0x3fefa4afa2a490da, 0xbc8ff7128fd391f0],
    [0x3fefaf482d8e67f1, 0xbc8dae98e223747d],
    [0x3fefba1bee615a27, 0x3c8ec3bc41aa2008],
    [0x3fefc52b376bba97, 0x3c842b94c3a9eb32],
    [0x3fefd0765b6e4540, 0x3c8a64a931d185ee],
    [0x3fefdbfdad9cbe14, 0xbc8e37bae43be3ed],
    [0x3fefe7c1819e90d8, 0x3c77893b4d91cd9d],
    [0x3feff3c22b8f71f1, 0x3c5305c14160cc89],
];

/// The mantissa range of log10 starts at this pattern (0.705078125); interval 75 holds 1.
const LOG_OFF: u64 = 0x3fe6900000000000;
/// 1 / ln 10 in two parts, the first of 26 bits.
const LOG_A1H: f64 = f64::from_bits(0x3fdbcb7b18000000);
const LOG_A1L: f64 = f64::from_bits(0xbe26c8d78e6acaa4);
/// log10 2 in two parts, the first a multiple of 2^-42.
const LOG_L2H: f64 = f64::from_bits(0x3fd34413509f8000);
const LOG_L2L: f64 = f64::from_bits(0xbd380433b83b532a);
/// (log10(1 + r) - r / ln 10) / r^2 on |r| <= 0.00393, minimax (Remez): largest error 6.250e-18.
const LOG_Q: [f64; 6] = [f64::from_bits(0xbfcbcb7b1526e50e), f64::from_bits(0x3fc287a7636f4360), f64::from_bits(0xbfbbcb7b151ee2ac), f64::from_bits(0x3fb63c627743495f), f64::from_bits(0xbfb287bc7d36a9a0), f64::from_bits(0x3fafc42c654bf53c)];
/// Per interval: 1/c of at most 20 bits, and -log10 of it in two parts (the first a multiple of 2^-42).
static LOG_TAB: [[u64; 3]; 128] = [
    [0x3ff6a13c00000000, 0xbfc3459679ca8000, 0x3d1e06bacb6da14f],
    [0x3ff6816800000000, 0xbfc2f72fe55e0000, 0x3d3b966b7d6dc473],
    [0x3ff661ec00000000, 0xbfc2a934b2520000, 0xbcf79d70605f4bbf],
    [0x3ff642c800000000, 0xbfc25ba742ff2000, 0x3d134e73a95f2d52],
    [0x3ff623fa00000000, 0xbfc20e84f9382000, 0xbd0a63e8022cebba],
    [0x3ff6058200000000, 0xbfc1c1d02c5c4000, 0x3d3878fda5dc2a03],
    [0x3ff5e75c00000000, 0xbfc1758111c02000, 0xbd2a947470db6cd4],
    [0x3ff5c98800000000, 0xbfc12999e0860000, 0x3d337c7a38858409],
    [0x3ff5ac0600000000, 0xbfc0de1cd4634000, 0xbd122b80bedf3467],
    [0x3ff58ed200000000, 0xbfc09301dd05e000, 0xbd39ff651d95e59b],
    [0x3ff571ee00000000, 0xbfc0485044842000, 0xbd2deba5e72893e8],
    [0x3ff5555600000000, 0xbfbffbffa52bc000, 0xbd298529c99b9256],
    [0x3ff5390a00000000, 0xbfbf68252b88c000, 0xbd2ab1e61e16b6f6],
    [0x3ff51d0800000000, 0xbfbed50ab954c000, 0xbd3718fc49e8f925],
    [0x3ff5015000000000, 0xbfbe42b4523ec000, 0x3cf99aa90c180bf4],
    [0x3ff4e5e000000000, 0xbfbdb11b5df74000, 0x3d12599e68f12bcc],
    [0x3ff4cab800000000, 0xbfbd2043c620c000, 0x3d1a57dcaab0b919],
    [0x3ff4afd600000000, 0xbfbc9026bc424000, 0xbd3c76e26f2a8762],
    [0x3ff4953a00000000, 0xbfbc00c80f514000, 0xbd24aba01419a7e3],
    [0x3ff47ae200000000, 0xbfbb7220ba0e8000, 0xbd35454ab285d0e3],
    [0x3ff460cc00000000, 0xbfbae42986c7c000, 0xbd3d4f9dde02ae9b],
    [0x3ff446f800000000, 0xbfba56e60679c000, 0x3d1a376453e00ec5],
    [0x3ff42d6600000000, 0xbfb9ca59d0fc8000, 0xbd0b14a6d5c92f80],
    [0x3ff4141400000000, 0xbfb93e7d71ce4000, 0xbd31f359417187ee],
    [0x3ff3fb0200000000, 0xbfb8b35464664000, 0xbd30e7b8094b3aef],
    [0x3ff3e22c00000000, 0xbfb828cbccf54000, 0xbd22afe2f3b43ed6],
    [0x3ff3c99600000000, 0xbfb79efd59e54000, 0xbd38659603e01c94],
    [0x3ff3b13c00000000, 0xbfb715d6045d8000, 0x3d3051f0ebfea216],
    [0x3ff3991c00000000, 0xbfb68d4db4ff8000, 0xbd08b4467f0caeb6],
    [0x3ff3813800000000, 0xbfb60572efbb8000, 0xbd3964c13e6037b4],
    [0x3ff3698e00000000, 0xbfb57e3d8d408000, 0x3d3ce5dbdaf7330c],
    [0x3ff3521c00000000, 0xbfb4f7a53466c000, 0x3d394fbbf41881a8],
    [0x3ff33ae400000000, 0xbfb471b87a63c000, 0x3d13044ab4e0dda5],
    [0x3ff323e400000000, 0xbfb3ec6ef574c000, 0x3d360cc09a5b5061],
    [0x3ff30d1a00000000, 0xbfb367c009b04000, 0x3d356a4ef6481631],
    [0x3ff2f68400000000, 0xbfb2e3a2e8ec4000, 0x3d30f67840d1e8a8],
    [0x3ff2e02600000000, 0xbfb26031e9dd4000, 0xbd3aa68693e54a1a],
    [0x3ff2c9fc00000000, 0xbfb1dd5880fd0000, 0x3d3d06707d2d3b09],
    [0x3ff2b40400000000, 0xbfb15b0d9c2bc000, 0xbd141a850c439672],
    [0x3ff29e4200000000, 0xbfb0d96bcaf50000, 0xbd0077d81050f0b4],
    [0x3ff288b000000000, 0xbfb0585214484000, 0xbd34eb915cf19249],
    [0x3ff2735000000000, 0xbfafaf9e24018000, 0x3d3917816bc88e75],
    [0x3ff25e2200000000, 0xbfaeafcafe430000, 0xbd2de3bcb6c64871],
    [0x3ff2492400000000, 0xbfadb117e4880000, 0x3d3a9081085a58cd],
    [0x3ff2345600000000, 0xbfacb38a0bb80000, 0xbd38b550092b9233],
    [0x3ff21fb800000000, 0xbfabb726b1a10000, 0x3cfe0fa803697971],
    [0x3ff20b4800000000, 0xbfaabbda775c8000, 0xbd2a65c6f0c20a52],
    [0x3ff1f70400000000, 0xbfa9c191976d0000, 0xbd17dd35c8367f79],
    [0x3ff1e2f000000000, 0xbfa8c8827ca28000, 0x3d24d306471a0ddf],
    [0x3ff1cf0600000000, 0xbfa7d0679c5f8000, 0xbd330e3975559fd6],
    [0x3ff1bb4a00000000, 0xbfa6d9778dad8000, 0x3d290a307f861584],
    [0x3ff1a7ba00000000, 0xbfa5e39e3cb90000, 0xbd1ab50a642ebb93],
    [0x3ff1945400000000, 0xbfa4eec72e5f8000, 0x3d326c89f061e207],
    [0x3ff1811800000000, 0xbfa3faf6e8070000, 0xbd367a99d3a816f4],
    [0x3ff16e0600000000, 0xbfa30831f6af8000, 0xbd26d98c62041541],
    [0x3ff15b1e00000000, 0xbfa2167ceecf8000, 0xbd1a9af8394eb8d0],
    [0x3ff1486000000000, 0xbfa125dc6c340000, 0xbd3317cfc67d9795],
    [0x3ff135c800000000, 0xbfa03621638a8000, 0x3d301602d3ecb544],
    [0x3ff1235800000000, 0xbf9e8ed396420000, 0xbd3fa9387c475acf],
    [0x3ff1111200000000, 0xbf9cb3a81ee40000, 0x3d2bf06cea844944],
    [0x3ff0fef000000000, 0xbf9ada2cd1870000, 0x3d377060ec19b79a],
    [0x3ff0ecf600000000, 0xbf9902d250aa0000, 0x3d32aae6f222b429],
    [0x3ff0db2000000000, 0xbf972d37f79d0000, 0x3d21d6b3033bfece],
    [0x3ff0c97200000000, 0xbf9559cf618f0000, 0xbd24ec42b8ce9cea],
    [0x3ff0b7e600000000, 0xbf938801f1de0000, 0xbd2cd2fab83e7a7c],
    [0x3ff0a68200000000, 0xbf91b876ffda0000, 0x3d36f2c3529b33be],
    [0x3ff0954000000000, 0xbf8fd52d74c80000, 0x3cf69f2a01f5bc80],
    [0x3ff0842200000000, 0xbf8c3d3c54fe0000, 0x3d2cbcf656aa15c0],
    [0x3ff0732600000000, 0xbf88a8be3fcc0000, 0xbd1a4fa31b5d5940],
    [0x3ff0624e00000000, 0xbf85182e554a0000, 0xbd381a4102adbb91],
    [0x3ff0519800000000, 0xbf818b2f858a0000, 0xbd2b1d09267343de],
    [0x3ff0410400000000, 0xbf7c03a118080000, 0x3d2d0df4ba6c6131],
    [0x3ff0309200000000, 0xbf74f840757c0000, 0x3d2d360063742bde],
    [0x3ff0204000000000, 0xbf6be6fca9900000, 0x3d360c820b12b76e],
    [0x3ff0101000000000, 0xbf5bd94e52000000, 0xbd23cd7c317f1ce0],
    [0x3ff0000000000000, 0x0000000000000000, 0x0000000000000000],
    [0x3fefc08000000000, 0x3f6baf6544380000, 0xbd1557b0cd0ea5eb],
    [0x3fef81f800000000, 0x3f7b947d97dc0000, 0xbd198b7faf08d0d5],
    [0x3fef446400000000, 0x3f849b365a4a0000, 0xbd37af004e6dca56],
    [0x3fef07c000000000, 0x3f8b5ec825aa0000, 0xbd3c2d4c4e4685c9],
    [0x3feecc0800000000, 0x3f910a7f50790000, 0x3d2b4ba5a77410b4],
    [0x3fee913000000000, 0x3f945f67acd80000, 0xbd175f28133281e3],
    [0x3fee573c00000000, 0x3f97adb210e10000, 0xbd3794cffe6d1ecd],
    [0x3fee1e2000000000, 0x3f9af5dd5f870000, 0xbd342edbb2b114c7],
    [0x3fede5d800000000, 0x3f9e37f62bec0000, 0x3d2fb1ea555b5c55],
    [0x3fedae6000000000, 0x3fa0ba0521868000, 0xbd266818a2bfa5c2],
    [0x3fed77b800000000, 0x3fa254f628c90000, 0xbd3c7d55e377b050],
    [0x3fed41d400000000, 0x3fa3ed1278018000, 0x3d3e9eb4451c1358],
    [0x3fed0cb400000000, 0x3fa58244e0228000, 0x3d121a1f562a8487],
    [0x3fecd85800000000, 0x3fa71477f7d38000, 0xbd193360cfe308c7],
    [0x3feca4b400000000, 0x3fa8a3f345150000, 0xbd3f4a71db7b3daa],
    [0x3fec71c800000000, 0x3faa30a2e32b8000, 0xbd3cca3e20856760],
    [0x3fec3f9000000000, 0x3fabba9234538000, 0x3cf5f588fa64a993],
    [0x3fec0e0800000000, 0x3fad41cd45150000, 0x3d38f71b502241ff],
    [0x3febdd2c00000000, 0x3faec660cdaf0000, 0x3d3b88a5655a1b20],
    [0x3febacf800000000, 0x3fb0242d19bbc000, 0x3d311af6ef44d981],
    [0x3feb7d6c00000000, 0x3fb0e3d397a88000, 0xbd34c9d35d0dd302],
    [0x3feb4e8000000000, 0x3fb1a23b382f0000, 0x3d34f6728cb723f1],
    [0x3feb203800000000, 0x3fb25f4aeb75c000, 0x3d38f420dce6c2e0],
    [0x3feaf28800000000, 0x3fb31b2b1f9d8000, 0xbd0cd2fe07227689],
    [0x3feac57000000000, 0x3fb3d5d3a4f30000, 0x3d3e04fd82d6d9dd],
    [0x3fea98f000000000, 0x3fb48f3c36cbc000, 0x3d1b43cc36860923],
    [0x3fea6d0000000000, 0x3fb5477e24764000, 0xbd126b1ac1bd1474],
    [0x3fea41a400000000, 0x3fb5fe80b7b90000, 0xbd3e7724502bcbe9],
    [0x3fea16d400000000, 0x3fb6b45ddb288000, 0xbd384854679ecd40],
    [0x3fe9ec9000000000, 0x3fb7690df5a28000, 0xbd3b145a43014c89],
    [0x3fe9c2d000000000, 0x3fb81cabe25ac000, 0x3d22902570c1c6e5],
    [0x3fe9999800000000, 0x3fb8cf1f2b654000, 0x3d13b5339e05d5fa],
    [0x3fe970e400000000, 0x3fb98071d0148000, 0xbd22324388c1f4b0],
    [0x3fe948b000000000, 0x3fba30ae2dd54000, 0x3cedd9e0a3494e4d],
    [0x3fe920fc00000000, 0x3fbadfcd4e09c000, 0x3d380b8438339998],
    [0x3fe8f9c000000000, 0x3fbb8debc68a4000, 0xbd161d6192622703],
    [0x3fe8d30000000000, 0x3fbc3af13d3b8000, 0xbd3420b125948c4b],
    [0x3fe8acb800000000, 0x3fbce6e8e53f8000, 0xbcdc803fc481a395],
    [0x3fe886e400000000, 0x3fbd91de51cd0000, 0xbd274fc18cf22cc8],
    [0x3fe8618800000000, 0x3fbe3bb8fb780000, 0xbd1708388928390f],
    [0x3fe83c9800000000, 0x3fbee4a942948000, 0xbd3b3b5027027998],
    [0x3fe8181800000000, 0x3fbf8c96f2748000, 0xbd31e34895434364],
    [0x3fe7f40400000000, 0x3fc019c73dace000, 0xbd36def4f93e6490],
    [0x3fe7d06000000000, 0x3fc06cbbaaef2000, 0xbd2aa4ed5f8ebcdf],
    [0x3fe7ad2400000000, 0x3fc0bf386bf00000, 0x3d288182f55660ec],
    [0x3fe78a4c00000000, 0x3fc11144223f6000, 0x3cf10b7452fa8994],
    [0x3fe767dc00000000, 0x3fc162d2a0ac8000, 0x3d2df9122f64b6a7],
    [0x3fe745d000000000, 0x3fc1b3ea9838c000, 0x3d3bd6293535c543],
    [0x3fe7242800000000, 0x3fc204894face000, 0xbd36ae674a0b4c6a],
    [0x3fe702e000000000, 0x3fc254b5b1ba6000, 0xbd30bbe750822549],
    [0x3fe6e1f800000000, 0x3fc2a46d23528000, 0xbd0530f487e34806],
    [0x3fe6c16c00000000, 0x3fc2f3b6c95ca000, 0xbd3372510bf9c80f],
];
