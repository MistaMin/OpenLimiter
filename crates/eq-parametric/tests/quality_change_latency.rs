//! Review section: Reconstruction and reported latency.
//! Switch a flat PrecisionEQ from Medium to Maximum at 48 kHz with 64-frame blocks.
//! The old-delay pulse must stay aligned to the latency advertised for that block.

use eq_parametric::ParametricEq;
use olm_api::Module;

const BLOCK: usize = 64;

fn set(module: &mut ParametricEq, id: &str, value: f32) {
    let index = module.params().iter().position(|p| p.id == id).unwrap();
    module.set_param(index, value);
}

fn process(module: &mut ParametricEq, value: f32) -> [f32; BLOCK] {
    let mut left = [0.0; BLOCK];
    left[0] = value;
    module.process(&mut left, &mut [0.0; BLOCK]);
    left
}

#[test]
fn quality_change_keeps_old_latency_until_old_audio_is_gone() {
    let mut eq = ParametricEq::default();
    set(&mut eq, "processingMode", 1.0);
    set(&mut eq, "linearPhaseQuality", 1.0);
    eq.prepare(48_000.0, BLOCK);
    let old = eq.latency();
    assert_eq!(old, 2048);
    for _ in 0..750 {
        process(&mut eq, 0.0);
    }

    process(&mut eq, 0.25);
    for _ in 1..old / BLOCK {
        process(&mut eq, 0.0);
    }
    let control = process(&mut eq, 0.0);
    assert!(control[0].abs() > 0.2, "control pulse: {}", control[0]);

    process(&mut eq, 0.25);
    for _ in 1..old / BLOCK {
        process(&mut eq, 0.0);
    }
    set(&mut eq, "linearPhaseQuality", 3.0);
    let reported = eq.latency();
    let first = process(&mut eq, 0.0);
    assert!(
        reported == old || first[0].abs() < 1e-6,
        "reported {reported}, previous delay {old}, pulse at previous delay {}",
        first[0]
    );
}
