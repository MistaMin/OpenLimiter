//! `dmath::exp` and `dmath::log10` (owner's ruling 4; the file is the dynamics crates' one, byte
//! for byte): error in ulps against a double-double reference of this file's own, monotonicity
//! over runs of consecutive inputs (lever 4 takes the largest level's dB for the largest dB),
//! the edge cases the file pins, and fixed bits (the same on every platform, so a change of a
//! constant or of the order of operations shows here).
use multiband_dynamics::dmath::{exp, log10};

/// The f32 forms as the module takes them (`src/lib.rs`): through f64, rounded once at the end.
fn log10_f32(x: f32) -> f32 {
    log10(x as f64) as f32
}

fn exp_f32(x: f32) -> f32 {
    exp(x as f64) as f32
}

/// The NaN every NaN input gives.
const NAN_BITS: u64 = 0x7ff8_0000_0000_0000;

/// e^x is under the smallest normal double below this; `exp` gives +0 there (no subnormals).
const EXP_NORMAL_MIN: f64 = -708.396_418_532_264_1;

// ---- double-double reference (Dekker, no fused multiply-add) ---------------------------------

#[derive(Clone, Copy, Debug)]
struct Dd(f64, f64);

fn two_sum(a: f64, b: f64) -> Dd {
    let s = a + b;
    let bb = s - a;
    Dd(s, (a - (s - bb)) + (b - bb))
}

fn split(a: f64) -> (f64, f64) {
    let t = 134_217_729.0 * a;
    let hi = t - (t - a);
    (hi, a - hi)
}

fn two_prod(a: f64, b: f64) -> Dd {
    let p = a * b;
    let (ah, al) = split(a);
    let (bh, bl) = split(b);
    Dd(p, ((ah * bh - p) + ah * bl + al * bh) + al * bl)
}

fn add(a: Dd, b: Dd) -> Dd {
    let s = two_sum(a.0, b.0);
    let t = two_sum(a.1, b.1);
    let s = two_sum(s.0, s.1 + t.0);
    two_sum(s.0, s.1 + t.1)
}

fn mul(a: Dd, b: Dd) -> Dd {
    let p = two_prod(a.0, b.0);
    two_sum(p.0, p.1 + (a.0 * b.1 + a.1 * b.0))
}

fn div(a: Dd, b: Dd) -> Dd {
    let q1 = a.0 / b.0;
    let r = add(a, mul(Dd(-q1, 0.0), b));
    let q2 = r.0 / b.0;
    let r = add(r, mul(Dd(-q2, 0.0), b));
    let q3 = r.0 / b.0;
    add(two_sum(q1, q2), Dd(q3, 0.0))
}

/// e^x to about 2^-100 relative, for |x| <= 709: Taylor on x / 2^s, then s squarings.
fn exp_dd(x: f64) -> Dd {
    let s = if x.abs() > 1.0 { x.abs().log2().ceil() as i32 + 8 } else { 8 };
    let r = Dd(x / 2f64.powi(s), 0.0);
    let (mut sum, mut term) = (Dd(1.0, 0.0), Dd(1.0, 0.0));
    for n in 1..30 {
        term = div(mul(term, r), Dd(n as f64, 0.0));
        sum = add(sum, term);
    }
    for _ in 0..s {
        sum = mul(sum, sum);
    }
    sum
}

/// 2 atanh(t) = ln((1 + t) / (1 - t)) by its series, to about 2^-104 of itself for |t| <= 1/3.
fn two_atanh(t: Dd) -> Dd {
    let t2 = mul(t, t);
    let (mut sum, mut power) = (t, t);
    for k in 1..80 {
        power = mul(power, t2);
        sum = add(sum, div(power, Dd((2 * k + 1) as f64, 0.0)));
    }
    add(sum, sum)
}

fn ln2_dd() -> Dd {
    two_atanh(div(Dd(1.0, 0.0), Dd(3.0, 0.0)))
}

/// ln x for normal x > 0: x = 2^e m with m in [sqrt(1/2), sqrt(2)), ln m = 2 atanh((m - 1) / (m + 1)),
/// so that nothing cancels next to 1.
fn ln_dd(x: f64) -> Dd {
    let mut e = (((x.to_bits() >> 52) & 0x7ff) as i32 - 1023) as f64;
    let mut m = f64::from_bits((x.to_bits() & ((1u64 << 52) - 1)) | (1023u64 << 52));
    if m > std::f64::consts::SQRT_2 {
        m /= 2.0;
        e += 1.0;
    }
    let t = div(Dd(m - 1.0, 0.0), two_sum(m, 1.0));
    add(two_atanh(t), mul(Dd(e, 0.0), ln2_dd()))
}

fn log10_dd(x: f64) -> Dd {
    div(ln_dd(x), ln_dd(10.0))
}

fn ulp(v: f64) -> f64 {
    let a = v.abs();
    if a < f64::MIN_POSITIVE {
        return f64::from_bits(1);
    }
    f64::from_bits(a.to_bits() + 1) - a
}

/// |got - reference| in ulps of the reference.
fn err(got: f64, r: Dd) -> f64 {
    (((got - r.0) - r.1) / ulp(r.0)).abs()
}

/// `exp`'s error in ulps: below e^-600 on results scaled by 2^600 (exactly), where the
/// reference's low part is still a normal number. Results only down to the smallest normal.
fn exp_err(x: f64) -> f64 {
    if x >= -600.0 {
        return err(exp(x), exp_dd(x));
    }
    let k = 600.0;
    let arg = add(Dd(x, 0.0), mul(Dd(k, 0.0), ln2_dd()));
    let r = mul(exp_dd(arg.0), add(Dd(1.0, 0.0), Dd(arg.1, 0.0)));
    let got = exp(x);
    let scale = 2f64.powi(600);
    (((got * scale - r.0) - r.1) / ulp(r.0)).abs()
}

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 11
    }

    fn unit(&mut self) -> f64 {
        self.next() as f64 / (1u64 << 53) as f64
    }
}

/// Fewer points without optimisation: the reference is slow there.
fn points(release: usize) -> usize {
    if cfg!(debug_assertions) { release / 50 } else { release }
}

// ---- exp -------------------------------------------------------------------------------------

/// Inputs where the reduction changes: k steps at odd multiples of ln2 / 2, the |x| bounds of
/// the reduction's branches, and the over- and underflow edges.
fn exp_edges() -> Vec<f64> {
    let mut v = vec![0.5 * std::f64::consts::LN_2, 1.5 * std::f64::consts::LN_2, f64::from_bits(0x3e30_0000_0000_0000), -f64::from_bits(0x3e30_0000_0000_0000), 1.0, -1.0];
    v.extend(v.clone().iter().map(|x| -x));
    for k in -1021..=1023 {
        v.push((k as f64 + 0.5) * std::f64::consts::LN_2);
    }
    v.retain(|x| *x > EXP_NORMAL_MIN + 1e-9 && *x < 709.0);
    v
}

#[test]
fn exp_is_within_one_ulp() {
    let mut rng = Lcg(1);
    let mut worst = (0.0f64, 0.0f64);
    let mut check = |x: f64| {
        let e = exp_err(x);
        if e > worst.0 {
            worst = (e, x);
        }
    };
    for _ in 0..points(400_000) {
        check(EXP_NORMAL_MIN + 1e-9 + 1417.0 * rng.unit());
    }
    // Where the sections take it: gains in dB times ln10 / 20, and -1/n of a one-pole.
    for _ in 0..points(400_000) {
        check(-30.0 * rng.unit());
        check(0.5 * (rng.unit() - 0.5));
    }
    for x in exp_edges() {
        let mut b = x.to_bits().wrapping_sub(64);
        for _ in 0..points(128) {
            check(f64::from_bits(b));
            b = b.wrapping_add(1);
        }
    }
    println!("exp: worst error {:.4} ulp at {:e}", worst.0, worst.1);
    assert!(worst.0 <= 1.0, "exp: {} ulp at {:e}", worst.0, worst.1);
}

#[test]
fn exp_is_monotonic() {
    let mut rng = Lcg(2);
    let mut starts = exp_edges();
    for _ in 0..points(2_000) {
        starts.push(-745.0 + 1455.0 * rng.unit());
    }
    for x in starts {
        let mut b = x.to_bits().wrapping_sub(points(20_000) as u64 / 2);
        let mut last = exp(f64::from_bits(b));
        let up = x >= 0.0;
        for _ in 0..points(20_000) {
            b = b.wrapping_add(1);
            let now = exp(f64::from_bits(b));
            // Bits that rise go up for x > 0 and down (toward zero) for x < 0.
            assert!(if up { now >= last } else { now <= last }, "exp not monotonic at {:e}", f64::from_bits(b));
            last = now;
        }
    }
}

#[test]
fn exp_edge_cases() {
    for nan in [f64::NAN, -f64::NAN, f64::from_bits(0x7ff0_0000_0000_0001), f64::from_bits(0xfff4_0000_0000_1234)] {
        assert_eq!(exp(nan).to_bits(), NAN_BITS);
    }
    assert_eq!(exp(0.0).to_bits(), 1.0f64.to_bits());
    assert_eq!(exp(-0.0).to_bits(), 1.0f64.to_bits());
    assert_eq!(exp(f64::INFINITY), f64::INFINITY);
    assert_eq!(exp(f64::NEG_INFINITY).to_bits(), 0.0f64.to_bits());
    assert_eq!(exp(710.0), f64::INFINITY);
    assert_eq!(exp(-746.0).to_bits(), 0.0f64.to_bits());
    assert_eq!(exp(f64::MIN_POSITIVE).to_bits(), 1.0f64.to_bits());
    assert_eq!(exp(f64::from_bits(1)).to_bits(), 1.0f64.to_bits());
    // Results under the smallest normal: +0, no subnormal is made.
    for x in [-708.5, -720.0, -735.5, -744.0, -745.0] {
        assert_eq!(exp(x).to_bits(), 0.0f64.to_bits(), "{x}");
    }
    assert!(exp(EXP_NORMAL_MIN + 1e-9) >= f64::MIN_POSITIVE);
}

// ---- log10 -----------------------------------------------------------------------------------

fn log10_edges() -> Vec<f64> {
    let mut v = vec![1.0, 10.0, 0.1, 1e-10, std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::SQRT_2, f64::MIN_POSITIVE, f64::MAX];
    for e in -1022..=1023 {
        v.push(2f64.powi(e));
        v.push(2f64.powi(e) * std::f64::consts::SQRT_2);
    }
    for e in -300..=300 {
        v.push(10f64.powi(e));
    }
    v
}

#[test]
fn log10_is_within_one_ulp() {
    let mut rng = Lcg(3);
    let mut worst = (0.0f64, 0.0f64);
    let mut check = |x: f64| {
        let r = log10_dd(x);
        // Next to 1 the result is tiny: count from the reference's own ulp, as everywhere.
        let e = err(log10(x), r);
        if e > worst.0 {
            worst = (e, x);
        }
    };
    for _ in 0..points(300_000) {
        // Every binade, uniform mantissa.
        let x = f64::from_bits(((rng.next() % 2046 + 1) << 52) | (rng.next() & ((1 << 52) - 1)));
        check(x);
    }
    // Where the sections take it: levels from 1e-10 to 10.
    for _ in 0..points(300_000) {
        check(10f64.powf(-10.0 + 11.0 * rng.unit()));
    }
    for x in log10_edges() {
        let mut b = x.to_bits().wrapping_sub(32);
        for _ in 0..points(64) {
            let x = f64::from_bits(b);
            if x.is_finite() && x >= f64::MIN_POSITIVE && x != 1.0 {
                check(x);
            }
            b = b.wrapping_add(1);
        }
    }
    println!("log10: worst error {:.4} ulp at {:e}", worst.0, worst.1);
    assert!(worst.0 <= 1.0, "log10: {} ulp at {:e}", worst.0, worst.1);
}

#[test]
fn log10_is_monotonic() {
    let mut rng = Lcg(4);
    let mut starts = log10_edges();
    for _ in 0..points(2_000) {
        starts.push(f64::from_bits(((rng.next() % 2046 + 1) << 52) | (rng.next() & ((1 << 52) - 1))));
    }
    // The subnormals too, from the smallest.
    starts.push(f64::from_bits(1));
    for x in starts {
        let mut b = x.to_bits().saturating_sub(points(20_000) as u64 / 2);
        let mut last = log10(f64::from_bits(b));
        for _ in 0..points(20_000) {
            b += 1;
            if b >= 0x7ff0_0000_0000_0000 {
                break;
            }
            let now = log10(f64::from_bits(b));
            assert!(now >= last, "log10 not monotonic at {:e}", f64::from_bits(b));
            last = now;
        }
    }
    // The sections' floor: just over 1e-10 the level is not under -200 dB.
    let above = f64::from_bits(1e-10f64.to_bits() + 1);
    assert!(20.0 * log10(above) >= -200.0);
}

#[test]
fn log10_edge_cases() {
    for x in [f64::NAN, -f64::NAN, f64::from_bits(0x7ff0_0000_0000_0001), -1.0, f64::NEG_INFINITY, -f64::from_bits(1), -f64::MAX] {
        assert_eq!(log10(x).to_bits(), NAN_BITS, "{x:e}");
    }
    assert_eq!(log10(0.0), f64::NEG_INFINITY);
    assert_eq!(log10(-0.0), f64::NEG_INFINITY);
    assert_eq!(log10(f64::INFINITY), f64::INFINITY);
    assert_eq!(log10(1.0).to_bits(), 0.0f64.to_bits());
    for e in -300..=300 {
        let x = 10f64.powi(e);
        if x == format!("1e{e}").parse::<f64>().unwrap_or(f64::NAN) && (-22..=22).contains(&e) {
            // Exact powers of ten (representable up to 1e22) give their exponent exactly.
            assert_eq!(log10(x), e as f64, "1e{e}");
        }
    }
    // Subnormals: scaled up first, within one ulp of the reference.
    for b in [1u64, 2, 3, 1000, 1 << 40, (1 << 52) - 1] {
        let x = f64::from_bits(b);
        let want = log10_dd(x * 2f64.powi(600)).0 - 600.0 * std::f64::consts::LOG10_2;
        assert!((log10(x) - want).abs() <= 4.0 * ulp(want), "{x:e}");
    }
}

// ---- f32 -------------------------------------------------------------------------------------

/// |got - want| in ulps of f32 at `want` (the f64 value of the true result).
fn err32(got: f32, want: f64) -> f64 {
    let w = want as f32;
    let u = if w.abs() < f32::MIN_POSITIVE { f32::from_bits(1) as f64 } else { (f32::from_bits(w.abs().to_bits() + 1) - w.abs()) as f64 };
    ((got as f64 - want) / u).abs()
}

/// Every `step`-th positive f32 (every one with `step = 1`): error against the f64 value (under
/// 2^-28 ulp of f32 off the true one) and monotonicity.
fn f32_sweep(step: usize) {
    let (mut worst_log, mut worst_exp) = (0.0f64, 0.0f64);
    let mut last_log = f32::NEG_INFINITY;
    for b in (1u32..0x7f80_0000).step_by(step) {
        let x = f32::from_bits(b);
        let l = log10_f32(x);
        worst_log = worst_log.max(err32(l, (x as f64).log10()));
        assert!(l >= last_log, "log10_f32 not monotonic at {x:e}");
        last_log = l;
    }
    let mut last_exp = 0.0f32;
    for b in (0u32..0x42b2_0000).step_by(step).rev().map(|b| b | 0x8000_0000).chain((0u32..0x42b0_0000).step_by(step)) {
        let x = f32::from_bits(b);
        let e = exp_f32(x);
        if e >= f32::MIN_POSITIVE && e.is_finite() {
            worst_exp = worst_exp.max(err32(e, (x as f64).exp()));
        }
        assert!(e >= last_exp, "exp_f32 not monotonic at {x:e}");
        last_exp = e;
    }
    println!("f32 every {step}: log10 worst {worst_log:.4} ulp, exp worst {worst_exp:.4} ulp");
    assert!(worst_log <= 1.0 && worst_exp <= 1.0);
}

#[test]
fn f32_forms_within_one_ulp_and_monotonic() {
    f32_sweep(if cfg!(debug_assertions) { 99_991 } else { 997 });
}

/// Every f32 (about a minute with optimisation):
/// `cargo test --release --test dmath -- --ignored every_f32`.
#[test]
#[ignore = "every f32: long"]
fn every_f32() {
    f32_sweep(1);
}

// ---- fixed bits --------------------------------------------------------------------------------

/// The bits of a few results, written down once: the same on every platform by construction.
#[test]
fn bits_are_pinned() {
    let mut digest = 0xcbf2_9ce4_8422_2325u64;
    let mut rng = Lcg(5);
    for _ in 0..100_000 {
        let x = -40.0 + 80.0 * rng.unit();
        for v in [exp(x), log10(x.abs() + 1e-12), log10_f32(x.abs() as f32) as f64, exp_f32((x * 0.1) as f32) as f64] {
            for byte in v.to_bits().to_le_bytes() {
                digest ^= u64::from(byte);
                digest = digest.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    println!("PINNED {digest:016x}");
    assert_eq!(digest, PINNED, "the deterministic forms changed");
}

const PINNED: u64 = 0xa0f7_9029_feed_8c85;
