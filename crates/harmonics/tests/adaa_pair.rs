//! The shared kernels against the plain steps they replace: `run_pair2` and
//! `step_pair2` must give the bits of `a.step(c, ..)` and `e.step(&EvenPart(c), ..)` for every
//! curve, drive (moving or not), run length and input, including values that are not finite.
//! The curve changes between runs while the kernels keep their histories (a node cached across
//! calls without the curve in its key would be stale), and single steps of the residual kernel
//! alone make the two histories differ (the pair must fall back to the two plain steps).

use harmonics::adaa::{self, Adaa1, Adaa2, EvenPart};
use harmonics::curve::{ShapeCurve, FAMILY_POLY, FAMILY_SAT, FAMILY_TAPE};

fn same(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits()
}

/// A small deterministic generator (xorshift).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn input(rng: &mut Rng, hostile: bool) -> f64 {
    let x = 2.4 * rng.unit() - 1.2;
    if !hostile {
        return x;
    }
    match rng.next() % 16 {
        0 => f64::NAN,
        1 => f64::INFINITY,
        2 => -0.0,
        3 => 1e-310,
        4 => 1e30,
        // a repeated sample (the close-sample branch)
        5 | 6 => 0.25,
        _ => x,
    }
}

#[test]
fn shared_second_order_kernels_are_the_plain_steps() {
    let curves = [
        ShapeCurve::new(FAMILY_POLY, [0.25; 4], 0.0),
        ShapeCurve::new(FAMILY_SAT, [0.03, 0.0, 0.01, 0.0], 0.3),
        ShapeCurve::new(FAMILY_TAPE, [0.0, 0.05, 0.0, 0.02], -0.4),
    ];
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut checked = 0usize;
    for ci in 0..curves.len() {
        for hostile in [false, true] {
            for blend in [false, true] {
                let mut a = Adaa2::default();
                let mut e = Adaa2::default();
                e.no_blend = !blend;
                let (mut pa, mut pe) = (a, e);
                let (mut sa, mut se) = (a, e);
                let mut g = 4.0;
                for run in 0..400u32 {
                    // every fifth run on another curve, the histories kept
                    let cv = if run % 5 == 4 { &curves[(ci + 1 + (run as usize / 5) % 2) % 3] } else { &curves[ci] };
                    if run % 89 == 45 {
                        // the residual kernel alone: its history runs one sample ahead of the even part's
                        let x = input(&mut rng, hostile);
                        let want = a.step(cv, x, g);
                        for k in [&mut pa, &mut sa] {
                            let got = k.step(cv, x, g);
                            assert!(same(got, want), "single step, run {run}: {got:?} against {want:?}");
                        }
                    }
                    let len = 1 + (rng.next() % 40) as usize;
                    let mut xs = [0.0; 40];
                    let mut gs = [0.0; 40];
                    for i in 0..len {
                        // the drive holds for a while, then moves every sample for a while
                        if run % 3 == 1 || rng.next().is_multiple_of(50) {
                            g = 0.5 + 15.0 * rng.unit();
                        }
                        xs[i] = input(&mut rng, hostile);
                        gs[i] = g;
                    }
                    let mut out = [(0.0, 0.0); 40];
                    adaa::run_pair2(&mut pa, &mut pe, cv, &xs[..len], &gs[..len], &mut out[..len]);
                    for i in 0..len {
                        let want = (a.step(cv, xs[i], gs[i]), e.step(&EvenPart(cv), xs[i], gs[i]));
                        let one = adaa::step_pair2(&mut sa, &mut se, cv, xs[i], gs[i]);
                        for (got, what) in [(out[i], "run_pair2"), (one, "step_pair2")] {
                            assert!(same(got.0, want.0) && same(got.1, want.1), "{what}: run {run} sample {i}: {got:?} against {want:?}");
                        }
                        checked += 1;
                    }
                    if run.is_multiple_of(97) {
                        for k in [&mut a, &mut e, &mut pa, &mut pe, &mut sa, &mut se] {
                            k.reset();
                        }
                    }
                }
            }
        }
    }
    assert!(checked > 40_000);
}

/// `run_pair1x2` and `run_pair2x2` (two units in the lanes) against each unit's plain steps:
/// the generator with its full Horner chains (h4 and h5 on, or one of them), with the chains
/// started at k = 3 (h4, h5 off) and with a `-0.0` coefficient at k = 3 (no skip); no generator; the other families.
/// Small drives keep `|u| <= 1` (the generator's lanes), large ones leave it. The units get
/// different or equal inputs, single steps of one kernel (unequal histories), a reset of one
/// unit, different blend settings, and a curve change between runs. Quiet runs (silence, input
/// scaled down) take the close-sample branch in both lanes, or in one beside the quotient.
#[test]
fn two_units_in_lanes_are_the_plain_steps() {
    let curves = [
        ShapeCurve::new(FAMILY_POLY, [0.25; 4], 0.0),
        ShapeCurve::new(FAMILY_POLY, [0.03, 0.01, 0.0, 0.0], 0.0),
        ShapeCurve::new(FAMILY_POLY, [0.03, 0.01, 0.02, 0.0], 0.0),
        ShapeCurve::new(FAMILY_POLY, [0.03, 0.01, 0.0, 0.02], 0.0),
        ShapeCurve::new(FAMILY_POLY, [0.03, 0.0, 0.0, 0.0], 0.0),
        ShapeCurve::new(FAMILY_POLY, [0.0; 4], 0.0),
        ShapeCurve::new(FAMILY_SAT, [0.03, 0.0, 0.01, 0.0], 0.3),
        ShapeCurve::new(FAMILY_TAPE, [0.0, 0.05, 0.0, 0.02], -0.4),
    ];
    // The module turns non-finite input into 0 and its filters keep it finite, so no NaN reaches
    // these kernels. Fed one directly, x86_64 release keeps other NaN bits.
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let mut checked = 0usize;
    for ci in 0..curves.len() {
        for hostile in [false, true] {
            for blend in [false, true] {
                let mut e1 = Adaa1::default();
                e1.no_blend = !blend;
                let mut e2 = Adaa2::default();
                e2.no_blend = !blend;
                // plain steps (r*) and lanes (l*): first order a/e, second order b/f
                let (mut ra, mut re, mut rb, mut rf) = ([Adaa1::default(); 2], [e1; 2], [Adaa2::default(); 2], [e2; 2]);
                let (mut la, mut le, mut lb, mut lf) = (ra, re, rb, rf);
                let mut g = 0.5;
                for run in 0..300u32 {
                    let cv = if run % 5 == 4 { &curves[(ci + 1 + run as usize / 5) % curves.len()] } else { &curves[ci] };
                    let len = 1 + (rng.next() % 40) as usize;
                    let small = run % 4 < 2;
                    let mut xs = [[0.0; 40]; 2];
                    let mut gs = [0.0; 40];
                    for i in 0..len {
                        if i == 0 || run % 3 == 1 {
                            g = if small { 0.1 + 0.8 * rng.unit() } else { 0.5 + 15.0 * rng.unit() };
                        }
                        gs[i] = g;
                        xs[0][i] = { let x = input(&mut rng, hostile); if x.is_nan() { 0.0 } else { x } };
                        xs[1][i] = if run % 7 == 3 { xs[0][i] } else { { let x = input(&mut rng, hostile); if x.is_nan() { 0.0 } else { x } } };
                        if run % 6 == 5 {
                            let s = [0.0, 1e-3, 2e-4][(run / 6) as usize % 3];
                            (xs[0][i], xs[1][i]) = (s * xs[0][i], s * xs[1][i]);
                        }
                    }
                    if run % 37 == 20 {
                        // one kernel of one unit alone: that unit's histories differ
                        let k = (run / 37) as usize % 2;
                        let x = { let x = input(&mut rng, hostile); if x.is_nan() { 0.0 } else { x } };
                        let want = (ra[k].step(cv, x, g), rb[k].step(cv, x, g));
                        let got = (la[k].step(cv, x, g), lb[k].step(cv, x, g));
                        assert!(same(got.0, want.0) && same(got.1, want.1));
                    }
                    let odd = run % 50 == 25;
                    for k in [&mut ra[1], &mut la[1]] {
                        k.no_blend = odd;
                    }
                    for k in [&mut rb[1], &mut lb[1]] {
                        k.no_blend = odd;
                    }
                    let mut o1 = [[(0.0, 0.0); 40]; 2];
                    let mut o2 = [[(0.0, 0.0); 40]; 2];
                    {
                        let ([la0, la1], [le0, le1], [lb0, lb1], [lf0, lf1]) = (&mut la, &mut le, &mut lb, &mut lf);
                        let [p, q] = &mut o1;
                        adaa::run_pair1x2((la0, le0), (la1, le1), cv, [&xs[0][..len], &xs[1][..len]], &gs[..len], [&mut p[..len], &mut q[..len]]);
                        let [p, q] = &mut o2;
                        adaa::run_pair2x2((lb0, lf0), (lb1, lf1), cv, [&xs[0][..len], &xs[1][..len]], &gs[..len], [&mut p[..len], &mut q[..len]]);
                    }
                    for i in 0..len {
                        for k in 0..2 {
                            let (x, gi) = (xs[k][i], gs[i]);
                            let w1 = (ra[k].step(cv, x, gi), re[k].step(&EvenPart(cv), x, gi));
                            let w2 = (rb[k].step(cv, x, gi), rf[k].step(&EvenPart(cv), x, gi));
                            for (got, want, what) in [(o1[k][i], w1, "run_pair1x2"), (o2[k][i], w2, "run_pair2x2")] {
                                assert!(same(got.0, want.0) && same(got.1, want.1), "{what}: curve {ci} run {run} sample {i} unit {k}: {got:?} against {want:?}");
                            }
                            checked += 1;
                        }
                    }
                    if run % 97 == 96 {
                        let k = (run / 97) as usize % 2;
                        for a in [&mut ra[k], &mut re[k], &mut la[k], &mut le[k]] {
                            a.reset();
                        }
                        for b in [&mut rb[k], &mut rf[k], &mut lb[k], &mut lf[k]] {
                            b.reset();
                        }
                    }
                }
            }
        }
    }
    assert!(checked > 100_000);
}
