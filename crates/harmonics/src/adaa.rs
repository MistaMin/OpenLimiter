//! Anti-aliasing kernels for the residual of a [`Curve`].
//!
//! Each engine takes the curve input `xs` (module units) and the drive `g`, forms `u = g xs`,
//! and returns the *added* signal `h` in module units, aligned so that the wet curve output is
//! `xs[n - D] + h[n]` with `D` the engine's integer delay. The dry signal is never touched:
//! the module adds `h` to its own delayed copy of the input.
//!
//! Every engine evaluates the antiderivatives at all its nodes with the curve of the current
//! sample, so the result is always the kernel applied to one fixed curve, even while drive,
//! bias or harmonic amounts move. That replaces the shipping `Hold` switch (see the report).

use crate::curve::{Curve, ShapeCurve};
use crate::lanes::F64x2;

/// Close-sample switch for the first-order mean, relative to `max(1, |u|)` (shipping value).
pub const CLOSE1: f64 = 1e-5;
/// Close-sample switch for the triangle kernel, relative to `max(1, |c|)` (plugin port value).
pub const CLOSE2: f64 = 1e-3;
/// Blend knee: compression at which the linear path is half way to the averaged path.
pub const KNEE: f64 = 0.3;
/// The timing all-pass coefficient `(a + z^-1) / (1 + a z^-1)`.
pub const AP_A: f64 = 1.0 / 3.0;

/// Mean of `r` over the straight line from `a` to `b`, with the close-sample fallback and the
/// safety check. Returns the mean in curve units.
#[inline]
pub fn mean1<C: Curve>(c: &C, a: f64, b: f64) -> f64 {
    let d = b - a;
    let m = 0.5 * (a + b);
    let scale = 1f64.max(a.abs()).max(b.abs());
    if d.abs() <= CLOSE1 * scale {
        return c.r(m);
    }
    let q = (c.r1(b) - c.r1(a)) / d;
    // |mean(r) - r(m)| <= lip |d| / 4 for any curve with |r'| <= lip; a value outside twice
    // that is rounding noise from two huge, nearly equal antiderivatives.
    let rm = c.r(m);
    if q.is_finite() && (q - rm).abs() <= 0.5 * c.lip() * d.abs() + 1e-12 * (1.0 + rm.abs()) {
        q
    } else {
        rm
    }
}

const GL_T: [f64; 5] = [-0.906_179_845_938_664, -0.538_469_310_105_683, 0.0, 0.538_469_310_105_683, 0.906_179_845_938_664];
const GL_W: [f64; 5] = [0.236_926_885_056_189, 0.478_628_670_499_366, 0.568_888_888_888_889, 0.478_628_670_499_366, 0.236_926_885_056_189];

/// `W(c, e) = integral over s in [0, 1] of (1 - s) r(c + (e - c) s)`, with `r(c)`, `R1(c)`,
/// `R2(c)` given. Quotient for spread above `CLOSE2 max(1, |c|)`, 5-point Gauss-Legendre below
/// it or when the quotient fails the safety check.
#[inline]
pub fn tri_half<C: Curve>(cv: &C, c: f64, rc: f64, r1c: f64, r2c: f64, e: f64) -> f64 {
    let d = e - c;
    if d.abs() > CLOSE2 * 1f64.max(c.abs()) {
        let q = (cv.r2(e) - r2c - d * r1c) / (d * d);
        // 2W is a weighted mean of r with weight 2(1 - s) (centroid s = 1/3):
        // |2W - r(c)| <= lip |d| / 3.
        if q.is_finite() && (2.0 * q - rc).abs() <= (2.0 / 3.0) * cv.lip() * d.abs() + 1e-12 * (1.0 + rc.abs()) {
            return q;
        }
    }
    let mut acc = 0.0;
    for i in 0..5 {
        let s = 0.5 * (1.0 + GL_T[i]);
        acc += 0.5 * GL_W[i] * (1.0 - s) * cv.r(c + d * s);
    }
    acc
}

/// The shipping blend weight `w = c^8 / (c^8 + 0.3^8)` with the compression `c` taken from the
/// odd part of the residual, `r_odd = (r(u) - r(-u)) / 2` (identical to the shipping `1 - f/x`
/// for symmetric curves). For a biased curve the full residual differs between half cycles, and
/// a weight that moves at the fundamental times the linear part would make DC and even harmonics.
#[inline]
fn blend_weight<C: Curve>(cv: &C, r: f64, u: f64) -> f64 {
    if u.abs() <= 1e-9 {
        return 0.0;
    }
    let c = -0.5 * (r - cv.r(-u)) / u;
    let c2 = c * c;
    let c4 = c2 * c2;
    let c8 = c4 * c4;
    let k2 = KNEE * KNEE;
    let k8 = k2 * k2 * k2 * k2;
    c8 / (c8 + k8)
}

/// First-order all-pass with the residual ADAA timing.
#[derive(Clone, Copy, Debug, Default)]
pub struct AllPass {
    x1: f64,
    y1: f64,
}

impl AllPass {
    #[inline]
    pub fn run(&mut self, x: f64) -> f64 {
        let y = AP_A * (x - self.y1) + self.x1;
        self.x1 = x;
        self.y1 = y;
        y
    }
    fn flush(&mut self) {
        if self.y1.abs() < 1e-30 {
            self.y1 = 0.0;
        }
        if self.x1.abs() < 1e-30 {
            self.x1 = 0.0;
        }
    }
}

/// Residual first-order ADAA, delay 1.
///
/// The shipping method computes `y = AP(slope x) + mean(r) + w (avg2(x) - AP(slope x))`. Here
/// the linear part is the module's dry signal delayed by one whole sample, and the all-pass
/// moves onto the residual: `h = AP(mean(r)) + w (AP(avg2(xs)) - xs[n-1])`. At low
/// frequencies the all-pass delays by half a sample, the mean is centred half a sample back,
/// so the residual lines up with the one-sample dry delay; in deep saturation (`w = 1`) the
/// wet output `xs[n-1] + h` is `AP(plain ADAA)`, as in the shipping method.
#[derive(Clone, Copy, Debug, Default)]
pub struct Adaa1 {
    x1: f64,
    w1: f64,
    ap_r: AllPass,
    ap_l: AllPass,
    /// Use the blend weight (shipping behaviour). Off only for measurements.
    pub no_blend: bool,
}

impl Adaa1 {
    pub const DELAY: usize = 1;

    pub fn reset(&mut self) {
        let nb = self.no_blend;
        *self = Self::default();
        self.no_blend = nb;
    }

    #[inline]
    pub fn step<C: Curve>(&mut self, c: &C, xs: f64, g: f64) -> f64 {
        let u0 = g * xs;
        let u1 = g * self.x1;
        let mean = mean1(c, u1, u0) / g;
        let ar = self.ap_r.run(mean);
        let al = self.ap_l.run(0.5 * (xs + self.x1));
        let w = if self.no_blend { 0.0 } else { self.w1 };
        let h = ar + w * (al - self.x1);
        // the weight for the next output, from the sample it will be centred on
        self.w1 = if self.no_blend { 0.0 } else { blend_weight(c, c.r(u0), u0) };
        self.x1 = xs;
        h
    }

    pub fn flush(&mut self) {
        self.ap_r.flush();
        self.ap_l.flush();
        if self.x1.abs() < 1e-30 {
            self.x1 = 0.0;
        }
    }
}

/// Residual triangle ADAA2, delay 1: the triangle kernel on the residual only, an integer
/// one-sample delay on the linear part, no all-pass and no inverse filter (the experiment the
/// November 2026 page lists as untested). With the same blend:
/// `h = W(u1, u0) + W(u1, u2) + w (tri(xs) - xs[n-1])`, `tri = (x0 + 4 x1 + x2) / 6`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Adaa2 {
    x1: f64,
    x2: f64,
    pub no_blend: bool,
}

impl Adaa2 {
    pub const DELAY: usize = 1;

    pub fn reset(&mut self) {
        let nb = self.no_blend;
        *self = Self::default();
        self.no_blend = nb;
    }

    #[inline]
    pub fn step<C: Curve>(&mut self, cv: &C, xs: f64, g: f64) -> f64 {
        let u0 = g * xs;
        let u1 = g * self.x1;
        let u2 = g * self.x2;
        let rc = cv.r(u1);
        let r1c = cv.r1(u1);
        let r2c = cv.r2(u1);
        let tri = (tri_half(cv, u1, rc, r1c, r2c, u0) + tri_half(cv, u1, rc, r1c, r2c, u2)) / g;
        let w = if self.no_blend { 0.0 } else { blend_weight(cv, rc, u1) };
        let lin_tri = (xs + 4.0 * self.x1 + self.x2) / 6.0;
        let h = tri + w * (lin_tri - self.x1);
        self.x2 = self.x1;
        self.x1 = xs;
        h
    }

    pub fn flush(&mut self) {
        if self.x1.abs() < 1e-30 {
            self.x1 = 0.0;
        }
        if self.x2.abs() < 1e-30 {
            self.x2 = 0.0;
        }
    }
}

/// No anti-aliasing: `h = r(g xs) / g`, delay 0.
#[inline]
pub fn naive<C: Curve>(c: &C, xs: f64, g: f64) -> f64 {
    c.r(g * xs) / g
}

/// The even part of a curve's residual, `(r(u) + r(-u)) / 2`, with its antiderivatives. The
/// module DC-blocks only this part: DC comes from the even part, while the odd part carries
/// the compression of the fundamental, which must stay in phase with the dry signal down to
/// the lowest frequencies.
pub struct EvenPart<'a, C: Curve>(pub &'a C);

impl<C: Curve> Curve for EvenPart<'_, C> {
    #[inline]
    fn r(&self, u: f64) -> f64 {
        0.5 * (self.0.r(u) + self.0.r(-u))
    }
    #[inline]
    fn r1(&self, u: f64) -> f64 {
        0.5 * (self.0.r1(u) - self.0.r1(-u))
    }
    #[inline]
    fn r2(&self, u: f64) -> f64 {
        0.5 * (self.0.r2(u) + self.0.r2(-u))
    }
    #[inline]
    fn lip(&self) -> f64 {
        self.0.lip()
    }
}

// ---------------------------------------------------------------- shared evaluations

/// [`mean1`] with the curve values given: `r1a = R1(a)`, `r1b = R1(b)`, `rm = r((a + b) / 2)`.
#[inline(always)]
fn mean1_from(a: f64, b: f64, r1a: f64, r1b: f64, rm: f64, lip: f64) -> f64 {
    let d = b - a;
    let scale = 1f64.max(a.abs()).max(b.abs());
    if d.abs() <= CLOSE1 * scale {
        return rm;
    }
    let q = (r1b - r1a) / d;
    if q.is_finite() && (q - rm).abs() <= 0.5 * lip * d.abs() + 1e-12 * (1.0 + rm.abs()) {
        q
    } else {
        rm
    }
}

/// [`blend_weight`] with `rn = r(-u)` given.
#[inline(always)]
fn blend_from(r: f64, rn: f64, u: f64) -> f64 {
    if u.abs() <= 1e-9 {
        return 0.0;
    }
    let c = -0.5 * (r - rn) / u;
    let c2 = c * c;
    let c4 = c2 * c2;
    let c8 = c4 * c4;
    let k2 = KNEE * KNEE;
    let k8 = k2 * k2 * k2 * k2;
    c8 / (c8 + k8)
}

impl Adaa1 {
    /// The end of [`Adaa1::step`] with its mean (curve units) and the next blend weight given.
    #[inline(always)]
    fn finish(&mut self, xs: f64, g: f64, mean_cu: f64, w_next: f64) -> f64 {
        let mean = mean_cu / g;
        let ar = self.ap_r.run(mean);
        let al = self.ap_l.run(0.5 * (xs + self.x1));
        let w = if self.no_blend { 0.0 } else { self.w1 };
        let h = ar + w * (al - self.x1);
        self.w1 = if self.no_blend { 0.0 } else { w_next };
        self.x1 = xs;
        h
    }
}

/// `(r, R1)` at one point.
type RR1 = (f64, f64);

/// A unit's two first-order kernels, on the residual (`a`) and on its even part (`e`), over a
/// run of samples (`g` the drive of each): the outputs of `a.step(c, ..)` and
/// `e.step(&EvenPart(c), ..)` sample by sample. Both kernels take the curve at the same points
/// (`+-u0`, `+-u1` and `+-m`), so each point is evaluated once, and `+-u1` is the `+-u0` of the
/// sample before while the drive stays. The values and every operation after them are those of
/// the two steps, so the outputs are bit-identical.
pub fn run_pair1<C: Curve>(a: &mut Adaa1, e: &mut Adaa1, c: &C, xs: &[f64], g: &[f64], out: &mut [(f64, f64)]) {
    let n = xs.len().min(g.len()).min(out.len());
    let lip = c.lip();
    // the last u0 (bits) with r, R1 at u0 and at -u0
    let mut prev: Option<(u64, RR1, RR1)> = None;
    for i in 0..n {
        let (x, gi) = (xs[i], g[i]);
        if a.x1.to_bits() != e.x1.to_bits() {
            out[i] = (a.step(c, x, gi), e.step(&EvenPart(c), x, gi));
            prev = None;
            continue;
        }
        let u0 = gi * x;
        let u1 = gi * a.x1;
        let (p1, n1) = match prev {
            Some((bits, p, q)) if bits == u1.to_bits() => (p, q),
            _ => (c.r01(u1), c.r01(-u1)),
        };
        let p0 = c.r01(u0);
        let n0 = c.r01(-u0);
        let m = 0.5 * (u1 + u0);
        let rm = c.r(m);
        let rnm = c.r(-m);
        let mean_a = mean1_from(u1, u0, p1.1, p0.1, rm, lip);
        let mean_e = mean1_from(u1, u0, 0.5 * (p1.1 - n1.1), 0.5 * (p0.1 - n0.1), 0.5 * (rm + rnm), lip);
        let w_a = if a.no_blend { 0.0 } else { blend_from(p0.0, n0.0, u0) };
        let w_e = if e.no_blend { 0.0 } else { blend_from(0.5 * (p0.0 + n0.0), 0.5 * (n0.0 + p0.0), u0) };
        out[i] = (a.finish(x, gi, mean_a, w_a), e.finish(x, gi, mean_e, w_e));
        prev = Some((u0.to_bits(), p0, n0));
    }
}

// ---------------------------------------------------------------- shared evaluations, second order

/// `(r, R1, R2)` at `u` and at `-u`: one node of a second-order step, for the residual and for
/// its even part.
type Node = [(f64, f64, f64); 2];

#[inline(always)]
fn node(cv: &ShapeCurve, u: f64) -> Node {
    [cv.all(u), cv.all(-u)]
}

/// [`tri_half`] on the residual (first) and on [`EvenPart`] (second) from `c` to `e`, with the
/// node at `c` and the one at `e` given. Each half keeps the operations and their order of its
/// own `tri_half` call, so the bits are the same.
#[inline(always)]
fn tri_pair(cv: &ShapeCurve, c: f64, e: f64, vc: &Node, ve: &Node) -> (f64, f64) {
    let (rc, r1c, r2c) = vc[0];
    let (rn, r1n, r2n) = vc[1];
    let (rc_e, r1c_e, r2c_e) = (0.5 * (rc + rn), 0.5 * (r1c - r1n), 0.5 * (r2c + r2n));
    let d = e - c;
    if d.abs() > CLOSE2 * 1f64.max(c.abs()) {
        let lim = (2.0 / 3.0) * cv.lip() * d.abs();
        let q = (ve[0].2 - r2c - d * r1c) / (d * d);
        let q_e = (0.5 * (ve[0].2 + ve[1].2) - r2c_e - d * r1c_e) / (d * d);
        let a = if q.is_finite() && (2.0 * q - rc).abs() <= lim + 1e-12 * (1.0 + rc.abs()) {
            q
        } else {
            tri_half(cv, c, rc, r1c, r2c, e)
        };
        let b = if q_e.is_finite() && (2.0 * q_e - rc_e).abs() <= lim + 1e-12 * (1.0 + rc_e.abs()) {
            q_e
        } else {
            tri_half(&EvenPart(cv), c, rc_e, r1c_e, r2c_e, e)
        };
        return (a, b);
    }
    let mut a = 0.0;
    let mut b = 0.0;
    for i in 0..5 {
        let s = 0.5 * (1.0 + GL_T[i]);
        let p = c + d * s;
        let r = cv.r(p);
        let w = 0.5 * GL_W[i] * (1.0 - s);
        a += w * r;
        b += w * (0.5 * (r + cv.r(-p)));
    }
    (a, b)
}

/// One step of both second-order kernels, `a` on the residual and `e` on its even part (same
/// history), from the nodes at `u0 = g x`, `u1 = g x1` and `u2 = g x2`.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn pair2_from(a: &mut Adaa2, e: &mut Adaa2, cv: &ShapeCurve, x: f64, g: f64, n0: &Node, n1: &Node, n2: &Node) -> (f64, f64) {
    let (x1, x2) = (a.x1, a.x2);
    let u1 = g * x1;
    let up = tri_pair(cv, u1, g * x, n1, n0);
    let lo = tri_pair(cv, u1, g * x2, n1, n2);
    let (rc, rn) = (n1[0].0, n1[1].0);
    let w_a = if a.no_blend { 0.0 } else { blend_from(rc, rn, u1) };
    let w_e = if e.no_blend { 0.0 } else { blend_from(0.5 * (rc + rn), 0.5 * (rn + rc), u1) };
    let lin_tri = (x + 4.0 * x1 + x2) / 6.0;
    let h_a = (up.0 + lo.0) / g + w_a * (lin_tri - x1);
    let h_e = (up.1 + lo.1) / g + w_e * (lin_tri - x1);
    (a.x2, a.x1, e.x2, e.x1) = (x1, x, x1, x);
    (h_a, h_e)
}

/// `(a.step(cv, x, g), e.step(&EvenPart(cv), x, g))` with each curve node evaluated once for
/// both kernels. Kernels with different histories take the two steps.
#[inline]
pub fn step_pair2(a: &mut Adaa2, e: &mut Adaa2, cv: &ShapeCurve, x: f64, g: f64) -> (f64, f64) {
    if a.x1.to_bits() != e.x1.to_bits() || a.x2.to_bits() != e.x2.to_bits() {
        return (a.step(cv, x, g), e.step(&EvenPart(cv), x, g));
    }
    let (n0, n1, n2) = (node(cv, g * x), node(cv, g * a.x1), node(cv, g * a.x2));
    pair2_from(a, e, cv, x, g, &n0, &n1, &n2)
}

/// [`step_pair2`] over a run of samples (`g` the drive of each), for one fixed curve. The node at
/// `u1` is the `u0` node of the sample before and the one at `u2` its `u1` node, each reused only
/// when its `u` has the same bits, so a drive change, a reset or a new curve (a new call) never
/// meets a stale node. The cache lives in this call only.
pub fn run_pair2(a: &mut Adaa2, e: &mut Adaa2, cv: &ShapeCurve, xs: &[f64], g: &[f64], out: &mut [(f64, f64)]) {
    let n = xs.len().min(g.len()).min(out.len());
    // (bits of u, node) of the sample before at its u0 and at its u1
    let mut c0: Option<(u64, Node)> = None;
    let mut c1: Option<(u64, Node)> = None;
    for i in 0..n {
        let (x, gi) = (xs[i], g[i]);
        if a.x1.to_bits() != e.x1.to_bits() || a.x2.to_bits() != e.x2.to_bits() {
            out[i] = (a.step(cv, x, gi), e.step(&EvenPart(cv), x, gi));
            (c0, c1) = (None, None);
            continue;
        }
        let (u0, u1, u2) = (gi * x, gi * a.x1, gi * a.x2);
        let look = |c: Option<(u64, Node)>, u: f64| match c {
            Some((bits, v)) if bits == u.to_bits() => v,
            _ => node(cv, u),
        };
        let n1 = look(c0, u1);
        let n2 = look(c1, u2);
        let n0 = node(cv, u0);
        out[i] = pair2_from(a, e, cv, x, gi, &n0, &n1, &n2);
        (c0, c1) = (Some((u0.to_bits(), n0)), Some((u1.to_bits(), n1)));
    }
}

// ---------------------------------------------------------------- two units in lanes

#[inline(always)]
fn v2(a: f64, b: f64) -> F64x2 {
    F64x2::from_array([a, b])
}

/// `(r, R1)` at both lanes of `u`: the lanes of [`ShapeCurve::all_lanes`], else the scalar call per lane.
#[inline(always)]
fn r01_l(cv: &ShapeCurve, u: F64x2) -> (F64x2, F64x2) {
    if let Some(v) = cv.all_lanes(u) {
        return (v.0, v.1);
    }
    let a = u.to_array();
    let (p, q) = (cv.r01(a[0]), cv.r01(a[1]));
    (v2(p.0, q.0), v2(p.1, q.1))
}

/// `r` at both lanes of `u`.
#[inline(always)]
fn r_l(cv: &ShapeCurve, u: F64x2) -> F64x2 {
    if let Some(v) = cv.all_lanes(u) {
        return v.0;
    }
    cv.r_pair(u)
}

/// [`mean1_from`] per lane. Where every lane passes the scalar tests (written with the same
/// operations), both take the quotient as the scalar code does; otherwise each lane runs the
/// scalar code.
#[inline(always)]
fn mean_l(a: F64x2, b: F64x2, r1a: F64x2, r1b: F64x2, rm: F64x2, lip: f64) -> F64x2 {
    let d = b.sub(a);
    let q = r1b.sub(r1a).div(d);
    let dmin = F64x2::splat(1.0).max(a.abs()).max(b.abs()).mul_s(CLOSE1);
    let lim = d.abs().mul_s(0.5 * lip).add(rm.abs().add(F64x2::splat(1.0)).mul_s(1e-12));
    if F64x2::quotient_ok(d, dmin, q, q.sub(rm), lim) {
        return q;
    }
    let (aa, ba, x, y, ra) = (a.to_array(), b.to_array(), r1a.to_array(), r1b.to_array(), rm.to_array());
    v2(mean1_from(aa[0], ba[0], x[0], y[0], ra[0], lip), mean1_from(aa[1], ba[1], x[1], y[1], ra[1], lip))
}

/// [`blend_from`] per lane: the lanes when both have `|u| > 1e-9`, else the scalar code per lane.
#[inline(always)]
fn blend_l(r: F64x2, rn: F64x2, u: F64x2) -> F64x2 {
    if !u.all_abs_gt(1e-9) {
        let (a, b, ua) = (r.to_array(), rn.to_array(), u.to_array());
        return v2(blend_from(a[0], b[0], ua[0]), blend_from(a[1], b[1], ua[1]));
    }
    let c = r.sub(rn).mul_s(-0.5).div(u);
    let c2 = c.mul(c);
    let c4 = c2.mul(c2);
    let c8 = c4.mul(c4);
    let k2 = KNEE * KNEE;
    let k8 = k2 * k2 * k2 * k2;
    c8.div(c8.add(F64x2::splat(k8)))
}

/// Two [`Adaa1`] (one per unit) in the lanes.
struct A1x2 {
    x1: F64x2,
    w1: F64x2,
    rx: F64x2,
    ry: F64x2,
    lx: F64x2,
    ly: F64x2,
    no_blend: bool,
}

impl A1x2 {
    fn load(p: &Adaa1, q: &Adaa1) -> Self {
        Self {
            x1: v2(p.x1, q.x1),
            w1: v2(p.w1, q.w1),
            rx: v2(p.ap_r.x1, q.ap_r.x1),
            ry: v2(p.ap_r.y1, q.ap_r.y1),
            lx: v2(p.ap_l.x1, q.ap_l.x1),
            ly: v2(p.ap_l.y1, q.ap_l.y1),
            no_blend: p.no_blend,
        }
    }

    fn store(&self, p: &mut Adaa1, q: &mut Adaa1) {
        [p.x1, q.x1] = self.x1.to_array();
        [p.w1, q.w1] = self.w1.to_array();
        [p.ap_r.x1, q.ap_r.x1] = self.rx.to_array();
        [p.ap_r.y1, q.ap_r.y1] = self.ry.to_array();
        [p.ap_l.x1, q.ap_l.x1] = self.lx.to_array();
        [p.ap_l.y1, q.ap_l.y1] = self.ly.to_array();
    }

    /// The linear path's timing all-pass of [`Adaa1::finish`].
    #[inline(always)]
    fn lin(&mut self, xs: F64x2) -> F64x2 {
        let lin = xs.add(self.x1).mul_s(0.5);
        let al = lin.sub(self.ly).mul_s(AP_A).add(self.lx);
        self.lx = lin;
        self.ly = al;
        al
    }

    /// The rest of [`Adaa1::finish`], with the linear all-pass output `al` given.
    #[inline(always)]
    fn finish(&mut self, xs: F64x2, g: f64, mean_cu: F64x2, w_next: F64x2, al: F64x2) -> F64x2 {
        let mean = mean_cu.div(F64x2::splat(g));
        let ar = mean.sub(self.ry).mul_s(AP_A).add(self.rx);
        self.rx = mean;
        self.ry = ar;
        let w = if self.no_blend { F64x2::zero() } else { self.w1 };
        let h = ar.add(w.mul(al.sub(self.x1)));
        self.w1 = if self.no_blend { F64x2::zero() } else { w_next };
        self.x1 = xs;
        h
    }
}

/// [`run_pair1`] for two units at once, unit `k` in lane `k`: `k0` and `k1` are each unit's
/// residual and even-part kernels, `xs` their inputs, `g` the shared drive, `out` their outputs.
/// Every operation is [`run_pair1`]'s, per lane and in its order; a test whose lanes do not all
/// take the same branch sends each lane through the scalar code. When the precondition of the
/// lanes does not hold (equal histories of each unit's two kernels, the same blend setting in
/// both units), each unit runs [`run_pair1`]. While the two kernels of a unit also hold the same
/// linear all-pass state, its output is the same for both and is computed once.
pub fn run_pair1x2(k0: (&mut Adaa1, &mut Adaa1), k1: (&mut Adaa1, &mut Adaa1), cv: &ShapeCurve, xs: [&[f64]; 2], g: &[f64], out: [&mut [(f64, f64)]; 2]) {
    let [o0, o1] = out;
    let same = |a: &Adaa1, e: &Adaa1| a.x1.to_bits() == e.x1.to_bits();
    if !(same(k0.0, k0.1) && same(k1.0, k1.1) && k0.0.no_blend == k1.0.no_blend && k0.1.no_blend == k1.1.no_blend) {
        run_pair1(k0.0, k0.1, cv, xs[0], g, o0);
        run_pair1(k1.0, k1.1, cv, xs[1], g, o1);
        return;
    }
    let n = xs[0].len().min(xs[1].len()).min(g.len()).min(o0.len()).min(o1.len());
    let lip = cv.lip();
    let mut a = A1x2::load(k0.0, k1.0);
    let mut e = A1x2::load(k0.1, k1.1);
    let shared = a.lx.same_bits(e.lx) && a.ly.same_bits(e.ly);
    let zero = F64x2::zero();
    // the last u0 with R1 at u0 and at -u0
    let mut prev: Option<(F64x2, F64x2, F64x2)> = None;
    for i in 0..n {
        let x = v2(xs[0][i], xs[1][i]);
        let gi = g[i];
        let u0 = x.mul_s(gi);
        let u1 = a.x1.mul_s(gi);
        let (p1, n1) = match prev {
            Some((u, p, q)) if u.same_bits(u1) => (p, q),
            _ => (r01_l(cv, u1).1, r01_l(cv, u1.neg()).1),
        };
        let p0 = r01_l(cv, u0);
        let n0 = r01_l(cv, u0.neg());
        let m = u1.add(u0).mul_s(0.5);
        let rm = r_l(cv, m);
        let rnm = r_l(cv, m.neg());
        let mean_a = mean_l(u1, u0, p1, p0.1, rm, lip);
        let mean_e = mean_l(u1, u0, p1.sub(n1).mul_s(0.5), p0.1.sub(n0.1).mul_s(0.5), rm.add(rnm).mul_s(0.5), lip);
        let w_a = if a.no_blend { zero } else { blend_l(p0.0, n0.0, u0) };
        let w_e = if e.no_blend { zero } else { blend_l(p0.0.add(n0.0).mul_s(0.5), n0.0.add(p0.0).mul_s(0.5), u0) };
        let al = a.lin(x);
        let ale = if shared { al } else { e.lin(x) };
        let ha = a.finish(x, gi, mean_a, w_a, al).to_array();
        let he = e.finish(x, gi, mean_e, w_e, ale).to_array();
        (o0[i], o1[i]) = ((ha[0], he[0]), (ha[1], he[1]));
        prev = Some((u0, p0.1, n0.1));
    }
    if shared {
        (e.lx, e.ly) = (a.lx, a.ly);
    }
    a.store(k0.0, k1.0);
    e.store(k0.1, k1.1);
}

/// A [`Node`] for both lanes.
type Node2 = [(F64x2, F64x2, F64x2); 2];

#[inline(always)]
fn node_l(cv: &ShapeCurve, u: F64x2) -> Node2 {
    let one = |u: F64x2| {
        if let Some(v) = cv.all_lanes(u) {
            return v;
        }
        let a = u.to_array();
        let (p, q) = (cv.all(a[0]), cv.all(a[1]));
        (v2(p.0, q.0), v2(p.1, q.1), v2(p.2, q.2))
    };
    [one(u), one(u.neg())]
}

/// The quotient branch of [`tri_pair`] in both lanes when each passes the scalar tests in the
/// same operations; `None` otherwise. With `MASKED`, only the lanes where `gap > 0` (the far
/// lanes) are tested: the other lanes hold no result and their tests are set to pass.
#[inline(always)]
fn tri_l<const MASKED: bool>(cv: &ShapeCurve, c: F64x2, e: F64x2, vc: &Node2, ve: &Node2, gap: F64x2) -> Option<(F64x2, F64x2)> {
    let (rc, r1c, r2c) = vc[0];
    let (rn, r1n, r2n) = vc[1];
    let rc_e = rc.add(rn).mul_s(0.5);
    let r1c_e = r1c.sub(r1n).mul_s(0.5);
    let r2c_e = r2c.add(r2n).mul_s(0.5);
    let d = e.sub(c);
    let dd = d.mul(d);
    let q = ve[0].2.sub(r2c).sub(d.mul(r1c)).div(dd);
    let q_e = ve[0].2.add(ve[1].2).mul_s(0.5).sub(r2c_e).sub(d.mul(r1c_e)).div(dd);
    let dmin = F64x2::splat(1.0).max(c.abs()).mul_s(CLOSE2);
    let lim = d.abs().mul_s((2.0 / 3.0) * cv.lip());
    let one = F64x2::splat(1.0);
    let far = |v: F64x2, pass: f64| if MASKED { gap.pick_gt(0.0, v, F64x2::splat(pass)) } else { v };
    let dm = far(d, f64::INFINITY);
    let ok_a = F64x2::quotient_ok(dm, dmin, far(q, 0.0), far(q.mul_s(2.0).sub(rc), 0.0), far(lim.add(rc.abs().add(one).mul_s(1e-12)), 1.0));
    let ok_e = F64x2::quotient_ok(dm, dmin, far(q_e, 0.0), far(q_e.mul_s(2.0).sub(rc_e), 0.0), far(lim.add(rc_e.abs().add(one).mul_s(1e-12)), 1.0));
    if ok_a && ok_e {
        Some((q, q_e))
    } else {
        None
    }
}

/// The 5-point rule of [`tri_pair`] (close samples) for both kernels in both lanes, from `c` over
/// `d = e - c`: the same operations in the same order per lane. `r` is the first part of
/// [`ShapeCurve::all_lanes`] (the bits of `all(p).0`, which is `r(p)`); `None` when a point is
/// outside its domain.
#[inline(always)]
fn quad_l(cv: &ShapeCurve, c: F64x2, d: F64x2) -> Option<(F64x2, F64x2)> {
    let mut a = F64x2::zero();
    let mut b = F64x2::zero();
    for i in 0..5 {
        let s = 0.5 * (1.0 + GL_T[i]);
        let p = c.add(d.mul_s(s));
        let r = cv.all_lanes(p)?.0;
        let rn = cv.all_lanes(p.neg())?.0;
        let w = 0.5 * GL_W[i] * (1.0 - s);
        a = a.add(r.mul_s(w));
        b = b.add(r.add(rn).mul_s(0.5).mul_s(w));
    }
    Some((a, b))
}

/// [`run_pair2`] for two units at once, laid out as [`run_pair1x2`]. Each triangle half takes
/// the branch of [`tri_pair`] lane by lane: the 5-point rule where the samples are close, the
/// quotient where they are far apart. A sample with a half that cannot stay in the lanes (a
/// quotient that fails its check, a point outside the generator's lanes) runs [`pair2_from`]
/// per unit with the lane's own nodes. When a unit's two kernels have
/// different histories or the units' blend settings differ, each unit runs [`run_pair2`].
pub fn run_pair2x2(k0: (&mut Adaa2, &mut Adaa2), k1: (&mut Adaa2, &mut Adaa2), cv: &ShapeCurve, xs: [&[f64]; 2], g: &[f64], out: [&mut [(f64, f64)]; 2]) {
    let [o0, o1] = out;
    let same = |a: &Adaa2, e: &Adaa2| a.x1.to_bits() == e.x1.to_bits() && a.x2.to_bits() == e.x2.to_bits();
    if !(same(k0.0, k0.1) && same(k1.0, k1.1) && k0.0.no_blend == k1.0.no_blend && k0.1.no_blend == k1.1.no_blend) {
        run_pair2(k0.0, k0.1, cv, xs[0], g, o0);
        run_pair2(k1.0, k1.1, cv, xs[1], g, o1);
        return;
    }
    let n = xs[0].len().min(xs[1].len()).min(g.len()).min(o0.len()).min(o1.len());
    let (nb_a, nb_e) = (k0.0.no_blend, k0.1.no_blend);
    let mut x1 = v2(k0.0.x1, k1.0.x1);
    let mut x2 = v2(k0.0.x2, k1.0.x2);
    let zero = F64x2::zero();
    // (u, node) of the sample before at its u0 and at its u1
    let mut c0: Option<(F64x2, Node2)> = None;
    let mut c1: Option<(F64x2, Node2)> = None;
    for i in 0..n {
        let x = v2(xs[0][i], xs[1][i]);
        let gi = g[i];
        let (u0, u1, u2) = (x.mul_s(gi), x1.mul_s(gi), x2.mul_s(gi));
        let look = |c: Option<(F64x2, Node2)>, u: F64x2| match c {
            Some((k, v)) if k.same_bits(u) => v,
            _ => node_l(cv, u),
        };
        let n1 = look(c0, u1);
        let n2 = look(c1, u2);
        let n0 = node_l(cv, u0);
        let dmin = F64x2::splat(1.0).max(u1.abs()).mul_s(CLOSE2);
        let half = |e: F64x2, ve: &Node2| {
            let d = e.sub(u1);
            // never NaN (`max` keeps the number): a lane is 0 exactly where the scalar
            // `|d| > dmin` of `tri_pair` is false (the 5-point rule), NaN and infinities included
            let gap = d.abs().sub(dmin).max(zero);
            if gap.all_abs_gt(0.0) {
                return tri_l::<false>(cv, u1, e, &n1, ve, gap);
            }
            let (a, b) = quad_l(cv, u1, d)?;
            if gap.all_abs_le(0.0) {
                return Some((a, b));
            }
            let (q, q_e) = tri_l::<true>(cv, u1, e, &n1, ve, gap)?;
            Some((gap.pick_gt(0.0, q, a), gap.pick_gt(0.0, q_e, b)))
        };
        if let Some((up, lo)) = half(u0, &n0).and_then(|up| Some((up, half(u2, &n2)?))) {
            let (rc, rn) = (n1[0].0, n1[1].0);
            let w_a = if nb_a { zero } else { blend_l(rc, rn, u1) };
            let w_e = if nb_e { zero } else { blend_l(rc.add(rn).mul_s(0.5), rn.add(rc).mul_s(0.5), u1) };
            let lin = x.add(x1.mul_s(4.0)).add(x2).div(F64x2::splat(6.0));
            let gv = F64x2::splat(gi);
            let h_a = up.0.add(lo.0).div(gv).add(w_a.mul(lin.sub(x1))).to_array();
            let h_e = up.1.add(lo.1).div(gv).add(w_e.mul(lin.sub(x1))).to_array();
            (o0[i], o1[i]) = ((h_a[0], h_e[0]), (h_a[1], h_e[1]));
        } else {
            let (xa, p1, p2) = (x.to_array(), x1.to_array(), x2.to_array());
            for (k, o) in [&mut *o0, &mut *o1].into_iter().enumerate() {
                let mut a = Adaa2 { x1: p1[k], x2: p2[k], no_blend: nb_a };
                let mut e = Adaa2 { x1: p1[k], x2: p2[k], no_blend: nb_e };
                // lane k of each node has the bits of `node(cv, u)` at lane k's `u`
                let one = |n: &Node2| -> Node { n.map(|(r, r1, r2)| (r.to_array()[k], r1.to_array()[k], r2.to_array()[k])) };
                o[i] = pair2_from(&mut a, &mut e, cv, xa[k], gi, &one(&n0), &one(&n1), &one(&n2));
            }
        }
        x2 = x1;
        x1 = x;
        (c0, c1) = (Some((u0, n0)), Some((u1, n1)));
    }
    for (a, e, k) in [(&mut *k0.0, &mut *k0.1, 0), (&mut *k1.0, &mut *k1.1, 1)] {
        (a.x1, a.x2) = (x1.to_array()[k], x2.to_array()[k]);
        (e.x1, e.x2) = (a.x1, a.x2);
    }
}
