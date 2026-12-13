//! The shared second-order kernels against the two plain steps they replace: `run_pair2` and
//! `step_pair2` must give the bits of `a.step(c, ..)` and `e.step(&EvenPart(c), ..)` for every
//! curve, drive (moving or not), run length and input, including values that are not finite.

use harmonics::adaa::{self, Adaa2, EvenPart};
use harmonics::curve::{ShapeCurve, FAMILY_POLY, FAMILY_SAT, FAMILY_TAPE};

fn same(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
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
    for cv in &curves {
        for hostile in [false, true] {
            for blend in [false, true] {
                let mut a = Adaa2::default();
                let mut e = Adaa2::default();
                e.no_blend = !blend;
                let (mut pa, mut pe) = (a, e);
                let (mut sa, mut se) = (a, e);
                let mut g = 4.0;
                for run in 0..400u32 {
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
