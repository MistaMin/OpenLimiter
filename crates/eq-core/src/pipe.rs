//! Biquad stages of one or more bands in series, both lanes at once, as a wavefront.
//!
//! Each stage is the transposed direct form II of `EqBand` in double precision, written with the
//! same operations in the same order (`y = x*b0 + s1`, `s1 = x*b1 - y*a1 + s2`,
//! `s2 = x*b2 - y*a2`; no fused multiply-add). The two lanes (left and right, or mid and side)
//! run side by side in one two-lane register. Stage `j` works on sample `t - j` while stage
//! `j + 1` works on sample `t - j - 1`, so up to `KMAX` recursions are in flight at once instead
//! of one; each value is still computed from the same inputs as when the stages run one after
//! another over the whole block. Between bands the value is rounded to single precision and back,
//! and a mid/side band converts to and from mid/side in single precision, exactly as the
//! band-by-band loop does through its `f32` buffers.

/// Stages run as one wavefront.
pub(crate) const KMAX: usize = 4;

/// One stage of a band, with its two lanes of state.
#[derive(Clone, Copy, Default)]
pub(crate) struct Unit {
    /// `[b0, b1, b2, a1, a2]` in both lanes, splatted when the band installs a design.
    pub c: [F64x2; 5],
    pub s1: [f64; 2],
    pub s2: [f64; 2],
    /// First stage of its band: the input is the band's single-precision input.
    pub first: bool,
    /// Last stage of its band: the output is rounded to single precision.
    pub last: bool,
    /// The band works on mid and side.
    pub ms: bool,
}

#[cfg(target_arch = "aarch64")]
mod lanes {
    use core::arch::aarch64::*;

    #[derive(Clone, Copy)]
    pub(crate) struct F64x2(float64x2_t);

    impl F64x2 {
        #[inline(always)]
        pub fn new(a: f64, b: f64) -> Self {
            F64x2(unsafe { vsetq_lane_f64::<1>(b, vdupq_n_f64(a)) })
        }
        #[inline(always)]
        pub fn splat(a: f64) -> Self {
            F64x2(unsafe { vdupq_n_f64(a) })
        }
        #[inline(always)]
        pub fn add(self, o: Self) -> Self {
            F64x2(unsafe { vaddq_f64(self.0, o.0) })
        }
        #[inline(always)]
        pub fn sub(self, o: Self) -> Self {
            F64x2(unsafe { vsubq_f64(self.0, o.0) })
        }
        #[inline(always)]
        pub fn mul(self, o: Self) -> Self {
            F64x2(unsafe { vmulq_f64(self.0, o.0) })
        }
        #[inline(always)]
        pub fn lanes(self) -> [f64; 2] {
            unsafe { [vgetq_lane_f64::<0>(self.0), vgetq_lane_f64::<1>(self.0)] }
        }
        /// Each lane rounded to single precision.
        #[inline(always)]
        pub fn to_f32(self) -> [f32; 2] {
            unsafe {
                let v = vcvt_f32_f64(self.0);
                [vget_lane_f32::<0>(v), vget_lane_f32::<1>(v)]
            }
        }
        /// Each lane rounded to single precision and widened again.
        #[inline(always)]
        pub fn round_f32(self) -> Self {
            F64x2(unsafe { vcvt_f64_f32(vcvt_f32_f64(self.0)) })
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod lanes {
    use core::arch::x86_64::*;

    #[derive(Clone, Copy)]
    pub(crate) struct F64x2(__m128d);

    impl F64x2 {
        #[inline(always)]
        pub fn new(a: f64, b: f64) -> Self {
            F64x2(unsafe { _mm_set_pd(b, a) })
        }
        #[inline(always)]
        pub fn splat(a: f64) -> Self {
            F64x2(unsafe { _mm_set1_pd(a) })
        }
        #[inline(always)]
        pub fn add(self, o: Self) -> Self {
            F64x2(unsafe { _mm_add_pd(self.0, o.0) })
        }
        #[inline(always)]
        pub fn sub(self, o: Self) -> Self {
            F64x2(unsafe { _mm_sub_pd(self.0, o.0) })
        }
        #[inline(always)]
        pub fn mul(self, o: Self) -> Self {
            F64x2(unsafe { _mm_mul_pd(self.0, o.0) })
        }
        #[inline(always)]
        pub fn lanes(self) -> [f64; 2] {
            let mut out = [0.0f64; 2];
            unsafe { _mm_storeu_pd(out.as_mut_ptr(), self.0) };
            out
        }
        #[inline(always)]
        pub fn to_f32(self) -> [f32; 2] {
            let [a, b] = self.lanes();
            [a as f32, b as f32]
        }
        #[inline(always)]
        pub fn round_f32(self) -> Self {
            F64x2(unsafe { _mm_cvtps_pd(_mm_cvtpd_ps(self.0)) })
        }
    }
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
mod lanes {
    #[derive(Clone, Copy)]
    pub(crate) struct F64x2([f64; 2]);

    impl F64x2 {
        #[inline(always)]
        pub fn new(a: f64, b: f64) -> Self {
            F64x2([a, b])
        }
        #[inline(always)]
        pub fn splat(a: f64) -> Self {
            F64x2([a, a])
        }
        #[inline(always)]
        pub fn add(self, o: Self) -> Self {
            F64x2([self.0[0] + o.0[0], self.0[1] + o.0[1]])
        }
        #[inline(always)]
        pub fn sub(self, o: Self) -> Self {
            F64x2([self.0[0] - o.0[0], self.0[1] - o.0[1]])
        }
        #[inline(always)]
        pub fn mul(self, o: Self) -> Self {
            F64x2([self.0[0] * o.0[0], self.0[1] * o.0[1]])
        }
        #[inline(always)]
        pub fn lanes(self) -> [f64; 2] {
            self.0
        }
        #[inline(always)]
        pub fn to_f32(self) -> [f32; 2] {
            [self.0[0] as f32, self.0[1] as f32]
        }
        #[inline(always)]
        pub fn round_f32(self) -> Self {
            F64x2([self.0[0] as f32 as f64, self.0[1] as f32 as f64])
        }
    }
}

pub(crate) use lanes::F64x2;

impl Default for F64x2 {
    fn default() -> Self {
        F64x2::splat(0.0)
    }
}

/// A stage in registers.
#[derive(Clone, Copy)]
struct Reg {
    b0: F64x2,
    b1: F64x2,
    b2: F64x2,
    a1: F64x2,
    a2: F64x2,
    s1: F64x2,
    s2: F64x2,
}

impl Reg {
    #[inline(always)]
    fn of(u: &Unit) -> Self {
        Reg {
            // Re-broadcast lane 0 rather than copying the vector: the backend then keeps the
            // base build's by-element coefficient mul, which decides the surviving NaN.
            b0: F64x2::splat(u.c[0].lanes()[0]),
            b1: F64x2::splat(u.c[1].lanes()[0]),
            b2: F64x2::splat(u.c[2].lanes()[0]),
            a1: F64x2::splat(u.c[3].lanes()[0]),
            a2: F64x2::splat(u.c[4].lanes()[0]),
            s1: F64x2::new(u.s1[0], u.s1[1]),
            s2: F64x2::new(u.s2[0], u.s2[1]),
        }
    }
    #[inline(always)]
    fn tick(&mut self, x: F64x2) -> F64x2 {
        // The addends are in the base build's machine order (the state addend first): that
        // order decides which NaN survives where both lanes are NaN.
        let y = self.s1.add(x.mul(self.b0));
        self.s1 = self.s2.add(x.mul(self.b1).sub(y.mul(self.a1)));
        self.s2 = x.mul(self.b2).sub(y.mul(self.a2));
        y
    }
}

/// How the value passes from one stage to the next.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    /// Inside a band: double precision as it is.
    Pass,
    /// Between two left/right bands: single-precision rounding.
    Round,
    /// Between bands with a mid/side conversion on one side or both.
    Convert { from_ms: bool, to_ms: bool },
}

fn edge(prev: &Unit, next: &Unit) -> Edge {
    if !next.first {
        Edge::Pass
    } else if !prev.ms && !next.ms {
        Edge::Round
    } else {
        Edge::Convert { from_ms: prev.ms, to_ms: next.ms }
    }
}

/// Left/right in single precision to the band's lanes (mid/side when `ms`), widened.
#[inline(always)]
fn enter(l: f32, r: f32, ms: bool) -> F64x2 {
    if ms {
        F64x2::new((0.5 * (l + r)) as f64, (0.5 * (l - r)) as f64)
    } else {
        F64x2::new(l as f64, r as f64)
    }
}

/// The band's output rounded to single precision, back to left/right when `ms`.
#[inline(always)]
fn leave(y: F64x2, ms: bool) -> [f32; 2] {
    let [m, s] = y.to_f32();
    if ms {
        [m + s, m - s]
    } else {
        [m, s]
    }
}

#[inline(always)]
fn cross(e: Edge, y: F64x2) -> F64x2 {
    match e {
        Edge::Pass => y,
        Edge::Round => y.round_f32(),
        Edge::Convert { from_ms, to_ms } => {
            let [l, r] = leave(y, from_ms);
            enter(l, r, to_ms)
        }
    }
}

/// Runs `units` over the block, `KMAX` at a time. The input is `l`/`r` when the first unit of
/// a group starts a band and `wide` otherwise; the output goes to `l`/`r` when its last unit
/// ends a band and to `wide` otherwise (`wide` then holds at least as many values as `l`).
/// Without `r` the units run on `l` alone: the second lane mirrors the first and is dropped.
pub(crate) fn run(units: &mut [Unit], l: &mut [f32], mut r: Option<&mut [f32]>, wide: &mut [F64x2]) {
    for g in units.chunks_mut(KMAX) {
        let r = r.as_deref_mut();
        match g.len() {
            1 => run_k::<1>(g, l, r, wide),
            2 => run_k::<2>(g, l, r, wide),
            3 => run_k::<3>(g, l, r, wide),
            _ => run_k::<KMAX>(g, l, r, wide),
        }
    }
}

fn run_k<const K: usize>(units: &mut [Unit], l: &mut [f32], r: Option<&mut [f32]>, wide: &mut [F64x2]) {
    let mono = r.is_none();
    let mut none: [f32; 0] = [];
    let r = r.unwrap_or(&mut none);
    let n = if mono { l.len() } else { l.len().min(r.len()) };
    if n == 0 {
        return;
    }
    let from_lr = units[0].first;
    let to_lr = units[K - 1].last;
    let in_ms = units[0].ms;
    let out_ms = units[K - 1].ms;
    let wide = if from_lr && to_lr { &mut wide[..0] } else { &mut wide[..n] };
    let l = &mut l[..n];
    let r = if mono { r } else { &mut r[..n] };
    let mut reg: [Reg; K] = std::array::from_fn(|j| Reg::of(&units[j]));
    let edges: [Edge; K] = std::array::from_fn(|j| if j == 0 { Edge::Pass } else { edge(&units[j - 1], &units[j]) });
    // v[j]: the next input of stage j.
    let mut v = [F64x2::default(); K];
    let load = |t: usize, l: &[f32], r: &[f32], wide: &[F64x2]| {
        if !from_lr {
            wide[t]
        } else if mono {
            F64x2::splat(l[t] as f64)
        } else {
            enter(l[t], r[t], in_ms)
        }
    };
    for t in 0..n + K - 1 {
        if t < n {
            v[0] = load(t, l, r, wide);
        }
        let steady = t + 1 >= K && t < n;
        let mut out = F64x2::default();
        for j in (0..K).rev() {
            if steady || (t >= j && t - j < n) {
                let y = reg[j].tick(v[j]);
                if j + 1 < K {
                    v[j + 1] = cross(edges[j + 1], y);
                } else {
                    out = y;
                }
            }
        }
        if t + 1 >= K {
            let o = t + 1 - K;
            if to_lr && mono {
                l[o] = out.to_f32()[0];
            } else if to_lr {
                let [a, b] = leave(out, out_ms);
                l[o] = a;
                r[o] = b;
            } else {
                wide[o] = out;
            }
        }
    }
    for (u, g) in units.iter_mut().zip(reg.iter()) {
        u.s1 = g.s1.lanes();
        u.s2 = g.s2.lanes();
    }
}
