//! The owner's ruling of 2026-12-13 ("ruling 1") on the harmonic stage, checked: the rail limiter
//! by three square roots against the `powf` form it replaced, and the idle bypass with its
//! re-priming against the stage running on every sample while off (the behaviour before).

use comp_harmonic::harmonics::{RailTable, Harmonics, CHUNK};

/// Within -250 dB of the `powf` form, relative, on a dense grid from 1e-6 to 1e30 (and its
/// negative); exact (bit for bit) for small inputs and odd in `t`; the sign past 1e38.
#[test]
fn rail_matches_the_powf_form() {
    let mut worst = 0.0f64;
    let mut t = 1e-6f64;
    while t < 1e30 {
        for v in [t, -t] {
            let (a, b) = (RailTable::value(v), RailTable::value_powf(v));
            worst = worst.max(((a - b) / b).abs());
        }
        t *= 1.0001;
    }
    let db = 20.0 * worst.max(1e-300).log10();
    println!("rail: largest relative difference to the powf form {db:.1} dB");
    assert!(db < -250.0, "{db} dB");
    for v in [0.0f64, -0.0, 1e-300, 1e-6, 0.01, 0.1] {
        assert_eq!(RailTable::value(v).to_bits(), RailTable::value_powf(v).to_bits(), "{v}");
    }
    assert_eq!(RailTable::value(1e39), 1.0);
    assert_eq!(RailTable::value(-1e39), -1.0);
    assert_eq!(RailTable::value(f64::INFINITY), 1.0);
    assert!(RailTable::value(f64::NAN).is_nan());
}

/// A 100 Hz sine at -3 dBFS with 50 % of every harmonic, at 384 kHz.
fn signal(n: usize) -> Vec<f32> {
    (0..n).map(|i| (0.708 * (i as f64 * 100.0 / 384_000.0 * std::f64::consts::TAU).sin()) as f32).collect()
}

/// Off for `a` samples, on for `b`, off again for `a`, on for `b`: through the block path with the
/// bypass while off (as the module runs it), and through `run` on every sample (the stage running
/// while off, as before the ruling). Returns both outputs.
fn both(a: usize, b: usize) -> (Vec<f32>, Vec<f32>) {
    let x = signal(2 * (a + b));
    let spans = [(0, a, false), (a, a + b, true), (a + b, 2 * a + b, false), (2 * a + b, 2 * (a + b), true)];
    let mut h = Harmonics::default();
    h.prepare(384_000.0);
    let mut fast = x.clone();
    for &(s, e, on) in &spans {
        if on {
            h.set_amounts(0.5, 0.5, 0.5, 0.5);
            for c in fast[s..e].chunks_mut(CHUNK) {
                h.run_block(c, 0);
            }
        } else {
            h.set_amounts(0.0, 0.0, 0.0, 0.0);
            h.bypass([fast[e - 1], 0.0]);
        }
    }
    let mut r = Harmonics::default();
    r.prepare(384_000.0);
    let mut slow = x.clone();
    for &(s, e, on) in &spans {
        let v = if on { 0.5 } else { 0.0 };
        r.set_amounts(v, v, v, v);
        for y in &mut slow[s..e] {
            *y = r.run(*y, 0);
        }
    }
    (fast, slow)
}

/// While off both return the input bit for bit. On re-activation the shaper and rail states are
/// exact; the DC blocker's is primed from the last input as if the signal had no content below
/// the blocker (an intentional difference). The reference jumps at the switch by the blocker's
/// phase error on the low frequencies (about 3.5 % of a 100 Hz tone); the primed stage starts
/// from the input and settles to the filtered signal with the blocker's 3.5 Hz time constant, so
/// its largest step is the signal's own and the difference stays below that jump.
#[test]
fn bypass_is_click_free_and_reprimes() {
    let (a, b) = (96_000, 192_000);
    let (fast, slow) = both(a, b);
    let x = signal(2 * (a + b));
    for (s, e) in [(0, a), (a + b, 2 * a + b)] {
        assert!(fast[s..e].iter().zip(&x[s..e]).all(|(p, q)| p.to_bits() == q.to_bits()));
        assert!(slow[s..e].iter().zip(&x[s..e]).all(|(p, q)| p.to_bits() == q.to_bits()));
    }
    for on in [a, 2 * a + b] {
        let step = |y: &[f32]| (on - 1..on + 64).map(|i| (y[i + 1] - y[i]).abs()).fold(0.0f32, f32::max);
        let (sf, ss) = (step(&fast), step(&slow));
        let peak = (on..on + b).map(|i| (fast[i] - slow[i]).abs()).fold(0.0f32, f32::max);
        // the difference is the DC blocker's state term, r^n times its start
        let settle = (on..on + b).rev().find(|&i| (fast[i] - slow[i]).abs() > 1e-6).map_or(0, |i| i - on);
        println!("switch on at {on}: largest step {sf:e} (reference {ss:e}), peak difference {peak:e}, below 1e-6 after {:.1} ms", settle as f64 / 384.0);
        assert!(sf <= ss * 1.001 + 1e-6, "step {sf} vs {ss}");
        assert!(peak <= ss * 1.001, "{peak} vs {ss}");
        assert!(settle < 384 * 600, "{settle}");
    }
}

/// A switch on right after a reset (nothing bypassed yet) and a bypass of an empty history keep
/// the outputs finite and the stage exact while off.
#[test]
fn bypass_edges() {
    let mut h = Harmonics::default();
    h.prepare(48_000.0);
    h.bypass([0.0, 0.0]);
    h.set_amounts(1.0, 1.0, 1.0, 1.0);
    let mut x = vec![0.25f32; 3 * CHUNK + 5];
    h.run_block(&mut x, 1);
    assert!(x.iter().all(|v| v.is_finite()));
    h.reset();
    let mut y = vec![0.25f32; 7];
    h.run_block(&mut y, 0);
    assert!(y.iter().all(|v| v.is_finite()));
}
