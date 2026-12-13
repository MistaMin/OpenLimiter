//! Switching the harmonic stage on after its bypass (owner's ruling 1), against the stage that ran
//! on every sample while off (the behaviour before the ruling, "continuous"):
//! * the shaper and rail limiter states the bypass primes are exactly those the continuous stage
//!   holds, so after the switch the two outputs differ only by the DC blocker's state: a
//!   difference that decays by the blocker's coefficient from one sample to the next, to the
//!   rounding of the output. A wrongly primed shaper or rail state adds its own term at the
//!   switch (a shaper input of 0 averages the residual from 0; a rail integral of 0 moves the
//!   averaged residual within the ADAA bracket, under 1e-6 but far above the rounding).
//! * the output steps at the switch by at most twice the larger of the continuous stage's step and
//!   the signal's own (measured: 1.34 times, a kick, where the bypassed output is the input and
//!   the first active one its rail value): a blocker output of 0 steps by the whole signal value
//!   (18 to 88 times).

use comp_harmonic::harmonics::{Harmonics, CHUNK};

const SR: f64 = 48_000.0;
const AMOUNT: f32 = 0.01;

fn tone(n: usize, f: f64, a: f64, dc: f64) -> Vec<f32> {
    (0..n).map(|i| (dc + a * (std::f64::consts::TAU * f * i as f64 / SR).sin()) as f32).collect()
}

/// A kick: a decaying sine sweep from about 105 Hz down to 45 Hz, twice a second.
fn kick(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let u = (i as f64 / SR * 2.0).fract() / 2.0;
            let ph = std::f64::consts::TAU * (45.0 * u + 60.0 * (1.0 - (-u * 40.0).exp()) / 40.0);
            ((-u * 6.0).exp() * ph.sin()) as f32
        })
        .collect()
}

/// The stage off until `on`, then on, in blocks of 64: bypassed while off (as the module runs it)
/// and continuous (`run` on every sample).
fn both(x: &[f32], on: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut fast, mut slow) = (x.to_vec(), x.to_vec());
    let (mut h, mut c) = (Harmonics::default(), Harmonics::default());
    h.prepare(SR);
    c.prepare(SR);
    let mut s = 0;
    while s < x.len() {
        let e = if s < on { (s + 64).min(on) } else { (s + 64).min(x.len()) };
        let a = if s < on { 0.0 } else { AMOUNT };
        h.set_amounts(a, a, a, a);
        c.set_amounts(a, a, a, a);
        if s < on {
            h.bypass([fast[e - 1], 0.0]);
        } else {
            for b in fast[s..e].chunks_mut(CHUNK) {
                h.run_block(b, 0);
            }
        }
        for y in &mut slow[s..e] {
            *y = c.run(*y, 0);
        }
        s = e;
    }
    (fast, slow)
}

fn largest_step(y: &[f32], from: usize, to: usize) -> f32 {
    (from..to).map(|i| (y[i + 1] - y[i]).abs()).fold(0.0, f32::max)
}

#[test]
fn switching_on_after_the_bypass() {
    let n = 30_000;
    let r = (-2.0 * std::f64::consts::PI * 3.5 / SR).exp() as f32;
    let signals = [
        ("DC 0.5 with a 100 Hz tone", tone(n, 100.0, 0.1, 0.5)),
        ("20 Hz at 0.95", tone(n, 20.0, 0.95, 0.0)),
        ("200 Hz at 0.2", tone(n, 200.0, 0.2, 0.0)),
        ("kick", kick(n)),
    ];
    let mut bad = Vec::new();
    for (name, x) in &signals {
        let (mut wr, mut ws) = (0.0f32, 0.0f32);
        // switch points over a 20 Hz period and the first 85 ms of a kick
        for k in 0..12 {
            let on = 24_000 + k * 200 + 64 * (k % 3);
            let (fast, slow) = both(x, on);
            // the difference decays by the blocker's coefficient (to a few roundings of the output)
            for i in on..on + 256 {
                let (d0, d1) = (fast[i] - slow[i], fast[i + 1] - slow[i + 1]);
                let ulp = f32::EPSILON * fast[i + 1].abs().max(slow[i + 1].abs()).max(f32::MIN_POSITIVE);
                let e = (d1 - r * d0).abs() / ulp;
                wr = wr.max(e);
                if e > 4.0 {
                    bad.push(format!("{name}, switch on at {on}: difference to the continuous stage at {i} does not decay ({e:.1} ulp off)"));
                    break;
                }
            }
            // no step beyond the continuous stage's or the signal's own
            let (sf, sc, own) = (largest_step(&fast, on - 1, on + 32), largest_step(&slow, on - 1, on + 32), largest_step(x, on - 512, on + 512));
            let ratio = sf / sc.max(own);
            ws = ws.max(ratio);
            if ratio > 2.0 {
                bad.push(format!("{name}, switch on at {on}: step {sf:e}, continuous stage {sc:e}, signal {own:e}"));
            }
        }
        println!("{name}: difference off its decay by at most {wr:.2} ulp; step at most {ws:.3} times the larger of the continuous stage's and the signal's");
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
