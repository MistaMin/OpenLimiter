//! In the linear-phase modes a band's Placement and Pan say which part of the stereo signal the
//! band works on. They must say so whatever the Phase of any band is: the filter is designed by
//! another path as soon as one band has a Phase other than 0, and that path has to route a band
//! as the first one does.

mod common;

use common::*;

/// What a +12 dB bell at 1 kHz with this placement and pan does at 1 kHz to the left channel
/// alone, the right alone, the mid and the side, in dB, while band 2 (a bell at 8 kHz) has
/// `phase` percent, and the phase of the left-to-left path there against a plain delay, in degrees.
fn gains(placement: f32, pan: f32, phase: f32) -> ([f64; 4], f64) {
    let bands = [
        ("b1On", 1.0), ("b1Type", 0.0), ("b1Freq", 1000.0), ("b1Gain", 12.0), ("b1Q", 1.0), ("b1Placement", placement), ("b1Pan", pan),
        ("b2On", 1.0), ("b2Type", 0.0), ("b2Freq", 8000.0), ("b2Gain", 6.0), ("b2Q", 1.0), ("b2Phase", phase),
    ];
    let mut m = module_with(SR, &bands, &[("processingMode", 1.0)]);
    settle_kernel(&mut m);
    let late = olm_api::Module::latency(&m);
    const N: usize = 8192;
    let mut respond = |left: f32, right: f32| {
        let (mut l, mut r) = (vec![0.0f32; N], vec![0.0f32; N]);
        (l[0], r[0]) = (left, right);
        run(&mut m, &mut l, &mut r, 512);
        (l, r)
    };
    // The four paths: an impulse on the left gives left-to-left and left-to-right, and so on.
    let ((ll, rl), (lr, rr)) = (respond(1.0, 0.0), respond(0.0, 1.0));
    let mix = |a: &[f32], b: &[f32], c: &[f32], d: &[f32], sign: f32| -> Vec<f32> { (0..N).map(|i| 0.5 * ((a[i] + sign * b[i]) + sign * (c[i] + sign * d[i]))).collect() };
    // Mid in, mid out: (L + R) / 2 of the answer to L = R = 1. Side: L = 1, R = -1, (L - R) / 2.
    let (mid, side) = (mix(&ll, &lr, &rl, &rr, 1.0), mix(&ll, &lr, &rl, &rr, -1.0));
    let at = |h: &[f32]| db(impulse_mag(h, 1000.0, SR));
    // The phase of left-to-left at 1 kHz once the latency is taken out.
    let w = std::f64::consts::TAU * 1000.0 / SR;
    let (re, im) = ll.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, v)| {
        let t = i as f64 - late as f64;
        (re + f64::from(*v) * (w * t).cos(), im - f64::from(*v) * (w * t).sin())
    });
    ([at(&ll), at(&rr), at(&mid), at(&side)], im.atan2(re).to_degrees())
}

/// Stereo 0, Mid 1, Side 2, Left 3, Right 4, Mid/Side 5; the pan in percent.
const CASES: [(&str, f32, f32); 9] = [
    ("Stereo", 0.0, 0.0),
    ("Stereo, pan -100", 0.0, -100.0),
    ("Stereo, pan +100", 0.0, 100.0),
    ("Mid", 1.0, 0.0),
    ("Side", 2.0, 0.0),
    ("Left", 3.0, 0.0),
    ("Right", 4.0, 0.0),
    ("Mid/Side, pan -100", 5.0, -100.0),
    ("Mid/Side, pan +100", 5.0, 100.0),
];

#[test]
fn placement_and_pan_route_a_band_whatever_the_phase_of_any_band() {
    for (name, placement, pan) in CASES {
        let (plain, _) = gains(placement, pan, 0.0);
        let (turned, _) = gains(placement, pan, 50.0);
        println!("{name}: left, right, mid, side at 1 kHz with every Phase at 0 {plain:.1?} dB, with band 2 at Phase 50 {turned:.1?} dB");
        for (a, b) in plain.iter().zip(turned) {
            assert!((a - b).abs() < 0.3, "{name}: {plain:.2?} dB with every Phase at 0, {turned:.2?} dB with band 2 at Phase 50");
        }
    }
    // And the placements are what they say, with a Phase in play: the bell is on the left alone,
    // on the mid alone.
    let (left, _) = gains(3.0, 0.0, 50.0);
    assert!(left[0] > 11.0 && left[1].abs() < 0.5, "Left: {left:.2?}");
    let (mid, _) = gains(1.0, 0.0, 50.0);
    assert!(mid[2] > 11.0 && mid[3].abs() < 0.5, "Mid: {mid:.2?}");
}
