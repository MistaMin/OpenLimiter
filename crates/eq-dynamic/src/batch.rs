//! The detector followers of every dynamic band in one control slice, run side by side: four
//! bands to a register, two registers per pass, so eight recursions are in flight instead of one.
//!
//! Each lane does exactly what `Follow::step` does for its band, with the same single-precision
//! operations in the same order (no fused multiply-add); a lane whose band does not use a filter
//! or a level form computes it anyway and the result is not kept, the way `Bank::end` keeps only
//! the filters a mix ran. So every band ends with the bits of its own `Dynamics::advance`.

use crate::dynamics::{broadband_level, filter_inputs, Dynamics, Follow, Mix, Modes, Settings};
use eq_core::engine::{BANDS, CONTROL_INTERVAL};
use lanes::{M, V};

/// `$body` with `$k` bound to the value of `$mix`, one arm per mix, so that a `match` on
/// `$k` inside `$body` folds away.
macro_rules! with_mix {
    ($mix:expr, $k:ident => $body:expr) => {
        match $mix {
            Mix::Energy => {
                let $k = Mix::Energy;
                $body
            }
            Mix::Left => {
                let $k = Mix::Left;
                $body
            }
            Mix::Right => {
                let $k = Mix::Right;
                $body
            }
            Mix::Mid => {
                let $k = Mix::Mid;
                $body
            }
            Mix::Side => {
                let $k = Mix::Side;
                $body
            }
        }
    };
}

/// `x[t][k][lane], x[t][k + 1][lane] = f(t)` for every sample of `x`.
#[inline(always)]
fn put(x: &mut [[[f32; BANDS]; 4]], k: usize, lane: usize, f: impl Fn(usize) -> (f32, f32)) {
    for (t, row) in x.iter_mut().enumerate() {
        let (a, b) = f(t);
        row[k][lane] = a;
        row[k + 1][lane] = b;
    }
}

/// Bands per pass (two registers). `BANDS` is a multiple of it.
const GROUP: usize = 8;
const _: () = assert!(BANDS.is_multiple_of(GROUP));

/// The dynamic bands of one slice: their followers, and their detector inputs by sample.
pub(crate) struct Batch {
    count: usize,
    band: [usize; BANDS],
    modes: [Modes; BANDS],
    settings: [Settings; BANDS],
    follow: [Follow; BANDS],
    /// `x[t][k][lane]`: input `k` of `inputs` at sample `t`.
    x: [[[f32; BANDS]; 4]; CONTROL_INTERVAL],
}

impl Batch {
    pub(crate) fn new() -> Box<Self> {
        Box::new(Batch {
            count: 0,
            band: [0; BANDS],
            modes: [Modes::default(); BANDS],
            settings: [Settings::default(); BANDS],
            follow: [Follow::default(); BANDS],
            x: [[[0.0; BANDS]; 4]; CONTROL_INTERVAL],
        })
    }

    /// Adds band `band`, its follower as `Dynamics::start` gave it and its detector signals
    /// (`n` samples, at most `CONTROL_INTERVAL`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add(&mut self, band: usize, f: Follow, m: Modes, s: Settings, l: &[f32], r: &[f32], rl: &[f32], rr: &[f32], n: usize) {
        let lane = self.count;
        self.count += 1;
        self.band[lane] = band;
        self.follow[lane] = f;
        self.modes[lane] = m;
        self.settings[lane] = s;
        // `inputs`, one loop per mode: the mode is a constant inside each loop.
        let (l, r, rl, rr) = (&l[..n], &r[..n], &rl[..n], &rr[..n]);
        let x = &mut self.x[..n];
        with_mix!(m.mix, k => put(x, 0, lane, |t| filter_inputs(k, l[t], r[t])));
        if m.rel_free {
            with_mix!(m.rel_mix, k => put(x, 2, lane, |t| filter_inputs(k, rl[t], rr[t])));
        } else {
            with_mix!(m.rel_mix, k => put(x, 2, lane, |t| (broadband_level(k, rl[t], rr[t]), 0.0)));
        }
    }

    /// Runs every added band over `n` samples, then hands each to `done(band, gain)` after its
    /// `Dynamics::finish`; the batch is empty again afterwards.
    pub(crate) fn run(&mut self, n: usize, dynamics: &mut [Dynamics; BANDS], mut done: impl FnMut(usize, f32, &Dynamics)) {
        let used = self.count.div_ceil(GROUP) * GROUP;
        // Lanes past the last band compute on zeros and are never read.
        for lane in self.count..used {
            self.follow[lane] = Follow::default();
            for x in self.x[..n].iter_mut() {
                for k in x.iter_mut() {
                    k[lane] = 0.0;
                }
            }
        }
        for g in (0..used).step_by(GROUP) {
            if self.modes[g..g + GROUP].iter().take(self.count.saturating_sub(g)).any(|m| m.rel_free) {
                self.pass::<true>(g, n);
            } else {
                self.pass::<false>(g, n);
            }
        }
        for lane in 0..self.count {
            let i = self.band[lane];
            let g = dynamics[i].finish(&self.follow[lane], &self.modes[lane], &self.settings[lane]);
            done(i, g, &dynamics[i]);
        }
        self.count = 0;
    }

    #[inline(always)]
    fn pass<const REL: bool>(&mut self, g: usize, n: usize) {
        let mut a = Lanes::load(&self.follow[g..g + 4], &self.modes[g..g + 4]);
        let mut b = Lanes::load(&self.follow[g + 4..g + 8], &self.modes[g + 4..g + 8]);
        for x in self.x[..n].iter() {
            a.step::<REL>(x, g);
            b.step::<REL>(x, g + 4);
        }
        a.store(&mut self.follow[g..g + 4]);
        b.store(&mut self.follow[g + 4..g + 8]);
    }
}

/// Four bands' `Follow`, a field per register.
struct Lanes {
    /// Trigger then relative filters, two each: `[b0, b1, b2, a1, a2]` and `[s1, s2]`.
    c: [[V; 5]; 4],
    s: [[V; 2]; 4],
    env: V,
    fast: V,
    reference: V,
    ac: V,
    rc: V,
    fac: V,
    refc: V,
    energy: M,
    rel_energy: M,
    rel_free: M,
}

#[inline(always)]
fn tick(c: &[V; 5], s: &mut [V; 2], x: V) -> V {
    let o = x.mul(c[0]).add(s[0]);
    s[0] = x.mul(c[1]).sub(o.mul(c[3])).add(s[1]);
    s[1] = x.mul(c[2]).sub(o.mul(c[4]));
    o
}

/// `level_of`: the energy form or the magnitude, per lane.
#[inline(always)]
fn level(energy: M, a: V, b: V) -> V {
    energy.select(V::splat(0.5).mul(a.mul(a).add(b.mul(b))).sqrt(), a.abs())
}

impl Lanes {
    #[inline(always)]
    fn load(f: &[Follow], m: &[Modes]) -> Self {
        let v = |get: &dyn Fn(&Follow) -> f32| V::new([get(&f[0]), get(&f[1]), get(&f[2]), get(&f[3])]);
        let live = |fl: &Follow, k: usize| if k < 2 { fl.trig[k] } else { fl.rel[k - 2] };
        let c = std::array::from_fn(|k| std::array::from_fn(|j| v(&|fl| live(fl, k).c[j])));
        let s = std::array::from_fn(|k| [v(&|fl| live(fl, k).s1), v(&|fl| live(fl, k).s2)]);
        let mask = |p: &dyn Fn(&Modes) -> bool| M::new([p(&m[0]), p(&m[1]), p(&m[2]), p(&m[3])]);
        Lanes {
            c,
            s,
            env: v(&|fl| fl.env),
            fast: v(&|fl| fl.fast),
            reference: v(&|fl| fl.reference),
            ac: v(&|fl| fl.ac),
            rc: v(&|fl| fl.rc),
            fac: v(&|fl| fl.fac),
            refc: v(&|fl| fl.refc),
            energy: mask(&|m| m.energy()),
            rel_energy: mask(&|m| m.rel_energy()),
            rel_free: mask(&|m| m.rel_free),
        }
    }

    #[inline(always)]
    fn store(&self, f: &mut [Follow]) {
        let (env, fast, reference) = (self.env.to_array(), self.fast.to_array(), self.reference.to_array());
        let s: [[[f32; 4]; 2]; 4] = std::array::from_fn(|k| [self.s[k][0].to_array(), self.s[k][1].to_array()]);
        for (lane, fl) in f.iter_mut().enumerate() {
            fl.env = env[lane];
            fl.fast = fast[lane];
            fl.reference = reference[lane];
            for (k, sk) in s.iter().enumerate() {
                let live = if k < 2 { &mut fl.trig[k] } else { &mut fl.rel[k - 2] };
                live.s1 = sk[0][lane];
                live.s2 = sk[1][lane];
            }
        }
    }

    /// `Follow::step` on four lanes; `REL` when a lane has a free relative band.
    #[inline(always)]
    fn step<const REL: bool>(&mut self, x: &[[f32; BANDS]; 4], lane: usize) {
        let x0 = V::load(&x[0][lane..lane + 4]);
        let x1 = V::load(&x[1][lane..lane + 4]);
        let x2 = V::load(&x[2][lane..lane + 4]);
        let [c0, c1, c2, c3] = &self.c;
        let [s0, s1, s2, s3] = &mut self.s;
        let a = tick(c0, s0, x0);
        let b = tick(c1, s1, x1);
        let lv = level(self.energy, a, b);
        let follow = lv.gt(self.env).select(self.ac, self.rc);
        self.env = lv.add(follow.mul(self.env.sub(lv)));
        let ff = lv.gt(self.fast).select(self.fac, self.rc);
        self.fast = lv.add(ff.mul(self.fast.sub(lv)));
        let rlv = if REL {
            let x3 = V::load(&x[3][lane..lane + 4]);
            let ra = tick(c2, s2, x2);
            let rb = tick(c3, s3, x3);
            self.rel_free.select(level(self.rel_energy, ra, rb), x2)
        } else {
            x2
        };
        self.reference = rlv.add(self.refc.mul(self.reference.sub(rlv)));
    }
}

#[cfg(target_arch = "aarch64")]
mod lanes {
    use core::arch::aarch64::*;

    #[derive(Clone, Copy)]
    pub(super) struct V(float32x4_t);
    #[derive(Clone, Copy)]
    pub(super) struct M(uint32x4_t);

    // SAFETY (every block below): NEON is part of the aarch64 baseline; the loads read four
    // values from a slice of at least four.
    impl V {
        #[inline(always)]
        pub fn new(a: [f32; 4]) -> Self {
            V(unsafe { vld1q_f32(a.as_ptr()) })
        }
        #[inline(always)]
        pub fn load(a: &[f32]) -> Self {
            assert!(a.len() >= 4);
            V(unsafe { vld1q_f32(a.as_ptr()) })
        }
        #[inline(always)]
        pub fn to_array(self) -> [f32; 4] {
            let mut a = [0.0; 4];
            unsafe { vst1q_f32(a.as_mut_ptr(), self.0) };
            a
        }
        #[inline(always)]
        pub fn splat(a: f32) -> Self {
            V(unsafe { vdupq_n_f32(a) })
        }
        #[inline(always)]
        pub fn add(self, o: Self) -> Self {
            V(unsafe { vaddq_f32(self.0, o.0) })
        }
        #[inline(always)]
        pub fn sub(self, o: Self) -> Self {
            V(unsafe { vsubq_f32(self.0, o.0) })
        }
        #[inline(always)]
        pub fn mul(self, o: Self) -> Self {
            V(unsafe { vmulq_f32(self.0, o.0) })
        }
        #[inline(always)]
        pub fn sqrt(self) -> Self {
            V(unsafe { vsqrtq_f32(self.0) })
        }
        #[inline(always)]
        pub fn abs(self) -> Self {
            V(unsafe { vabsq_f32(self.0) })
        }
        /// `self > o` per lane (false with a NaN).
        #[inline(always)]
        pub fn gt(self, o: Self) -> M {
            M(unsafe { vcgtq_f32(self.0, o.0) })
        }
    }

    impl M {
        #[inline(always)]
        pub fn new(b: [bool; 4]) -> Self {
            let a = b.map(|x| if x { u32::MAX } else { 0 });
            M(unsafe { vld1q_u32(a.as_ptr()) })
        }
        /// `a` where the lane is set, else `b`.
        #[inline(always)]
        pub fn select(self, a: V, b: V) -> V {
            V(unsafe { vbslq_f32(self.0, a.0, b.0) })
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod lanes {
    use core::arch::x86_64::*;

    #[derive(Clone, Copy)]
    pub(super) struct V(__m128);
    #[derive(Clone, Copy)]
    pub(super) struct M(__m128);

    // SAFETY (every block below): SSE2 is part of the x86-64 baseline; the loads read four
    // values from a slice of at least four.
    impl V {
        #[inline(always)]
        pub fn new(a: [f32; 4]) -> Self {
            V(unsafe { _mm_loadu_ps(a.as_ptr()) })
        }
        #[inline(always)]
        pub fn load(a: &[f32]) -> Self {
            assert!(a.len() >= 4);
            V(unsafe { _mm_loadu_ps(a.as_ptr()) })
        }
        #[inline(always)]
        pub fn to_array(self) -> [f32; 4] {
            let mut a = [0.0; 4];
            unsafe { _mm_storeu_ps(a.as_mut_ptr(), self.0) };
            a
        }
        #[inline(always)]
        pub fn splat(a: f32) -> Self {
            V(unsafe { _mm_set1_ps(a) })
        }
        #[inline(always)]
        pub fn add(self, o: Self) -> Self {
            V(unsafe { _mm_add_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn sub(self, o: Self) -> Self {
            V(unsafe { _mm_sub_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn mul(self, o: Self) -> Self {
            V(unsafe { _mm_mul_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn sqrt(self) -> Self {
            V(unsafe { _mm_sqrt_ps(self.0) })
        }
        /// The sign bit cleared, as `f32::abs`.
        #[inline(always)]
        pub fn abs(self) -> Self {
            V(unsafe { _mm_andnot_ps(_mm_set1_ps(-0.0), self.0) })
        }
        /// `self > o` per lane (false with a NaN).
        #[inline(always)]
        pub fn gt(self, o: Self) -> M {
            M(unsafe { _mm_cmpgt_ps(self.0, o.0) })
        }
    }

    impl M {
        #[inline(always)]
        pub fn new(b: [bool; 4]) -> Self {
            let a = b.map(|x| f32::from_bits(if x { u32::MAX } else { 0 }));
            M(unsafe { _mm_loadu_ps(a.as_ptr()) })
        }
        /// `a` where the lane is set, else `b`.
        #[inline(always)]
        pub fn select(self, a: V, b: V) -> V {
            V(unsafe { _mm_or_ps(_mm_and_ps(self.0, a.0), _mm_andnot_ps(self.0, b.0)) })
        }
    }
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
mod lanes {
    #[derive(Clone, Copy)]
    pub(super) struct V([f32; 4]);
    #[derive(Clone, Copy)]
    pub(super) struct M([bool; 4]);

    impl V {
        #[inline(always)]
        pub fn new(a: [f32; 4]) -> Self {
            V(a)
        }
        #[inline(always)]
        pub fn load(a: &[f32]) -> Self {
            V([a[0], a[1], a[2], a[3]])
        }
        #[inline(always)]
        pub fn to_array(self) -> [f32; 4] {
            self.0
        }
        #[inline(always)]
        pub fn splat(a: f32) -> Self {
            V([a; 4])
        }
        #[inline(always)]
        fn zip(self, o: Self, f: impl Fn(f32, f32) -> f32) -> Self {
            V(std::array::from_fn(|i| f(self.0[i], o.0[i])))
        }
        #[inline(always)]
        pub fn add(self, o: Self) -> Self {
            self.zip(o, |a, b| a + b)
        }
        #[inline(always)]
        pub fn sub(self, o: Self) -> Self {
            self.zip(o, |a, b| a - b)
        }
        #[inline(always)]
        pub fn mul(self, o: Self) -> Self {
            self.zip(o, |a, b| a * b)
        }
        #[inline(always)]
        pub fn sqrt(self) -> Self {
            V(self.0.map(f32::sqrt))
        }
        #[inline(always)]
        pub fn abs(self) -> Self {
            V(self.0.map(f32::abs))
        }
        #[inline(always)]
        pub fn gt(self, o: Self) -> M {
            M(std::array::from_fn(|i| self.0[i] > o.0[i]))
        }
    }

    impl M {
        #[inline(always)]
        pub fn new(b: [bool; 4]) -> Self {
            M(b)
        }
        #[inline(always)]
        pub fn select(self, a: V, b: V) -> V {
            V(std::array::from_fn(|i| if self.0[i] { a.0[i] } else { b.0[i] }))
        }
    }
}
