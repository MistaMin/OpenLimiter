//! The module and its rewritten building blocks against the sources of the reference build
//! (commit 5334247), which are kept under `tests/ref_5334247/` (two lines changed: the crate
//! attribute is gone and `parts` is public).
//!
//! * The building blocks that only add, multiply and compare (sliding maximum, key filters)
//!   must give the reference's bits on every sample.
//! * The whole module is compared on long streams. Its level conversions now use the
//!   deterministic `log10` and `exp` (`src/dmath.rs`) where the reference used the system
//!   maths library, so equality is not demanded there: the test prints how many output
//!   samples and read-out values differ and by how many units in the last place, and fails
//!   above one unit.

mod perf_common;
#[allow(dead_code, unused_imports, clippy::all)]
#[path = "ref_5334247/lib.rs"]
mod reference;

use dyn_deexpand::parts as new;
use dyn_deexpand::{index as ix, DeExpander};
use olm_api::Module;
use perf_common::*;
use reference::parts as old;

const N: usize = 60_000;

fn streams() -> Vec<(Vec<f32>, Vec<f32>)> {
    [Sig::Program, Sig::Hot, Sig::Quiet, Sig::NotFinite, Sig::Settle, Sig::Subnormal].into_iter().map(|s| signal(s, N, 48_000.0, 77)).collect()
}

#[test]
fn sliding_maximum_is_bit_exact() {
    let (l, _) = signal(Sig::Hot, N, 48_000.0, 3);
    let (mut a, mut b) = (old::SlideMax::default(), new::SlideMax::default());
    a.alloc(484);
    b.alloc(484);
    let mut rng = Rng(9);
    let mut window = 97;
    for (i, v) in l.iter().enumerate() {
        if rng.bits().is_multiple_of(500) {
            window = [0, 1, 2, 3, 49, 97, 240, 481, 5000][rng.bits() as usize % 9];
        }
        if i == 30_000 {
            a.clear();
            b.clear();
        }
        // magnitudes, as the detector pushes them, and negated gains, as the limiter does
        let v = if i / 5000 % 2 == 0 { v.abs() as f64 } else { -(v.abs().min(1.0) as f64) - 1.0e-9 };
        assert_eq!(b.push(v, window).to_bits(), a.push(v, window).to_bits(), "push {i}, window {window}");
    }
}

#[test]
fn key_filters_are_bit_exact() {
    for (l, r) in streams() {
        for (high, f) in [(true, 100.0), (false, 8000.0), (true, 2000.0), (false, 500.0)] {
            let mut a = [old::Biquad::default(); 2];
            let mut b = new::Biquad::default();
            a[0].design(high, f, 48_000.0, true);
            a[1].design(high, f, 48_000.0, true);
            b.design(high, f, 48_000.0, true);
            for i in 0..l.len() {
                let x = [if l[i].is_finite() { l[i] as f64 } else { 0.0 }, if r[i].is_finite() { r[i] as f64 } else { 0.0 }];
                let y = b.run(x);
                assert_eq!([y[0].to_bits(), y[1].to_bits()], [a[0].run(x[0]).to_bits(), a[1].run(x[1]).to_bits()], "sample {i}");
            }
        }
    }
}

/// Units in the last place between two floats of one sign (a large number otherwise).
fn units(a: f32, b: f32) -> u64 {
    if a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()) {
        0
    } else if a.is_sign_negative() != b.is_sign_negative() || a.is_nan() || b.is_nan() {
        u64::MAX
    } else {
        (a.to_bits() as i64 - b.to_bits() as i64).unsigned_abs()
    }
}

#[test]
fn whole_module_against_the_reference_on_long_streams() {
    let lively = [(ix::THRESHOLD, -10.0), (ix::RATIO, 3.0), (ix::RANGE, 18.0), (ix::STEREO_LINK, 40.0)];
    let presets: [(&str, Vec<(usize, f32)>); 3] = [("idle", Vec::new()), ("heavy", heavy()), ("lively", lively.to_vec())];
    let (mut samples, mut differ, mut worst) = (0u64, 0u64, 0u64);
    let (mut values, mut values_differ, mut values_worst) = (0u64, 0u64, 0u64);
    for (_, sets) in &presets {
        for (k, sig) in [Sig::Program, Sig::Hot, Sig::Quiet, Sig::NotFinite, Sig::Settle].into_iter().enumerate() {
            let rate = RATES[k % 3];
            let n = (rate * 4.0) as usize;
            let (l, r) = signal(sig, n, rate as f64, 0xabc ^ k as u64);
            let (mut a, mut b) = (reference::DeExpander::default(), DeExpander::default());
            for (i, v) in sets {
                a.set_param(*i, *v);
                b.set_param(*i, *v);
            }
            a.prepare(rate, 512);
            b.prepare(rate, 512);
            let (mut al, mut ar, mut bl, mut br) = (l.clone(), r.clone(), l.clone(), r.clone());
            let (mut va, mut vb) = ([0.0f32; 32], [0.0f32; 32]);
            for at in (0..n).step_by(512) {
                let e = (at + 512).min(n);
                a.process(&mut al[at..e], &mut ar[at..e]);
                b.process(&mut bl[at..e], &mut br[at..e]);
                let k = a.view(&mut va);
                assert_eq!(k, b.view(&mut vb));
                va[k] = a.lift_db();
                vb[k] = b.lift_db();
                for (x, y) in va[..=k].iter().zip(&vb[..=k]) {
                    let u = units(*x, *y);
                    values += 1;
                    values_differ += u64::from(u != 0);
                    values_worst = values_worst.max(u);
                }
            }
            for (x, y) in al.iter().zip(&bl).chain(ar.iter().zip(&br)) {
                let u = units(*x, *y);
                samples += 1;
                differ += u64::from(u != 0);
                worst = worst.max(u);
            }
            assert_eq!(a.latency(), b.latency());
        }
    }
    println!("output samples: {samples}, different from the reference: {differ}, largest difference {worst} units in the last place");
    println!("read-out values: {values}, different: {values_differ}, largest difference {values_worst} units");
    assert!(worst <= 1 && values_worst <= 1, "more than one unit in the last place from the reference");
}
