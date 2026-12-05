//! After `reset` the module asks its filter thread for its filter again. The audio that passes
//! until that filter comes must still come out when it has come: taking the filter must not
//! drop what the engine was given before.

mod common;

use common::*;
use eq_parametric::ParametricEq;
use olm_api::Module;
use std::time::{Duration, Instant};

/// Plays noise through a flat linear-phase EQ from its `reset` on, past the moment at which the
/// filter that was asked for after the reset is taken, and returns how many samples of the
/// output are not the input, later by the latency, and the first of them.
fn lost_after_reset(m: &mut ParametricEq) -> (usize, Option<usize>) {
    let late = m.latency();
    let designs = m.kernel_designs();
    let input = noise(1 << 17, 5, 0.25);
    let mut out = Vec::with_capacity(input.len());
    let deadline = Instant::now() + Duration::from_secs(5);
    for block in input.chunks(64) {
        let (mut l, mut r) = (block.to_vec(), block.to_vec());
        m.process(&mut l, &mut r);
        out.extend_from_slice(&l);
        // The filter thread needs the clock, so the first stretch waits for it; audio has
        // passed by the time the filter comes, which is the case in question.
        if m.kernel_designs() == designs && out.len() < 1 << 15 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert!(m.kernel_designs() > designs, "the filter was not designed again after the reset");
    let bad: Vec<usize> = (late..out.len()).filter(|i| (out[*i] - input[*i - late]).abs() > 1e-4).collect();
    (bad.len(), bad.first().copied())
}

/// The same filter again: it is handed over like any later one.
#[test]
fn nothing_is_lost_when_the_filter_comes_after_a_reset() {
    let mut m = module_with(SR, &[], &[("processingMode", 1.0)]);
    settle_kernel(&mut m);
    m.reset();
    let (lost, first) = lost_after_reset(&mut m);
    assert_eq!(lost, 0, "{lost} samples are not the delayed input, from sample {first:?}; the latency is {}", m.latency());
}

/// A filter of another length (the quality was changed while the module did not run): the plain
/// delay plays until it comes, and it is blended in from that.
#[test]
fn nothing_is_lost_when_a_filter_of_another_length_comes_after_a_reset() {
    let mut m = module_with(SR, &[], &[("processingMode", 1.0)]);
    settle_kernel(&mut m);
    set(&mut m, "linearPhaseQuality", 3.0);
    m.reset();
    assert_eq!(m.latency(), 8192);
    let (lost, first) = lost_after_reset(&mut m);
    assert_eq!(lost, 0, "{lost} samples are not the delayed input, from sample {first:?}; the latency is {}", m.latency());
}
