//! A band's Phase turns that band, and no other. In the Linear Phase and Analog modes a band at
//! Phase 0 has linear phase, whatever the Phase of the band beside it; in the Mix mode it has its
//! natural phase in the part of the filter that is the natural one, as that mode is.

mod common;

use common::*;

/// What a bell at 1 kHz with `gain` dB and `phase` percent does at 700 Hz beside a +6 dB bell at
/// 8 kHz with `other` percent, in the processing mode `mode`: its gain in dB, and its phase
/// against a plain delay in degrees (left in, left out).
fn at_700(mode: f32, gain: f32, phase: f32, other: f32) -> (f64, f64) {
    let bands = [
        ("b1On", 1.0), ("b1Type", 0.0), ("b1Freq", 1000.0), ("b1Gain", gain), ("b1Q", 1.0), ("b1Phase", phase),
        ("b2On", 1.0), ("b2Type", 0.0), ("b2Freq", 8000.0), ("b2Gain", 6.0), ("b2Q", 1.0), ("b2Phase", other),
    ];
    let mut m = module_with(SR, &bands, &[("processingMode", mode)]);
    settle_kernel(&mut m);
    let late = olm_api::Module::latency(&m);
    let (mut l, mut r) = (vec![0.0f32; 16384], vec![0.0f32; 16384]);
    l[0] = 1.0;
    run(&mut m, &mut l, &mut r, 512);
    let w = std::f64::consts::TAU * 700.0 / SR;
    let (re, im) = l.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, v)| {
        let t = i as f64 - late as f64;
        (re + f64::from(*v) * (w * t).cos(), im - f64::from(*v) * (w * t).sin())
    });
    (db(re.hypot(im)), im.atan2(re).to_degrees())
}

/// The phase the bell itself adds at 700 Hz: what is measured with it, less what is measured
/// with the bell at 0 dB (the other band's own share).
fn of_the_bell(mode: f32, phase: f32, other: f32) -> f64 {
    at_700(mode, 12.0, phase, other).1 - at_700(mode, 0.0, phase, other).1
}

#[test]
fn a_band_at_phase_0_keeps_its_linear_phase_beside_a_band_with_a_phase() {
    for (name, mode) in [("Linear Phase", 1.0), ("Analog", 2.0)] {
        let (alone, beside) = (of_the_bell(mode, 0.0, 0.0), of_the_bell(mode, 0.0, 50.0));
        println!("{name}: a +12 dB bell at 1 kHz with Phase 0 turns the phase at 700 Hz by {alone:.1} degrees with every Phase at 0, and by {beside:.1} degrees beside a band at Phase 50");
        assert!(alone.abs() < 0.5 && beside.abs() < 0.5, "{name}: {alone:.2} and {beside:.2} degrees");
        // Its own Phase still turns it, and the level is the same either way.
        let (turned, gain_0, gain_100) = (of_the_bell(mode, 100.0, 50.0), at_700(mode, 12.0, 0.0, 50.0).0, at_700(mode, 12.0, 100.0, 50.0).0);
        println!("  with its own Phase at 100 it turns by {turned:.1} degrees; its gain at 700 Hz is {gain_0:.2} dB at Phase 0 and {gain_100:.2} dB at Phase 100");
        assert!(turned.abs() > 20.0 && (gain_0 - gain_100).abs() < 0.2, "{name}: {turned:.2} degrees, {gain_0:.2} and {gain_100:.2} dB");
    }
}

/// The Mix mode keeps what it does: below its crossover a band has its natural phase whatever
/// its own Phase control says at 0, and the band beside it changes nothing about that.
#[test]
fn the_mix_mode_keeps_the_natural_phase_of_a_band_at_phase_0() {
    let (alone, beside) = (of_the_bell(3.0, 0.0, 0.0), of_the_bell(3.0, 0.0, 50.0));
    println!("Mix: a +12 dB bell at 1 kHz with Phase 0 turns the phase at 700 Hz by {alone:.1} degrees with every Phase at 0, and by {beside:.1} degrees beside a band at Phase 50");
    assert!(alone.abs() > 5.0 && (alone - beside).abs() < 0.5, "{alone:.2} and {beside:.2} degrees");
}
