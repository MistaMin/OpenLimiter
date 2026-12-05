//! Through a `reset` the module keeps the filter it has when its settings did not change. Nothing
//! is designed again, so nothing is handed over at a moment the clock chooses: pass after pass
//! from a reset is the same to the last bit, and a pass starts with its filter in place, which
//! is what an offline bounce needs.

mod common;

use common::*;
use eq_parametric::ParametricEq;
use olm_api::Module;
use std::time::Duration;

/// A pass of noise from a `reset`, with a pause after every block: time for the filter thread to
/// deliver, inside the pass, whatever it was asked for at the reset.
fn pass(m: &mut ParametricEq, input: &[f32]) -> Vec<f32> {
    m.reset();
    let mut out = Vec::with_capacity(input.len());
    for block in input.chunks(256) {
        let (mut l, mut r) = (block.to_vec(), block.to_vec());
        m.process(&mut l, &mut r);
        out.extend_from_slice(&l);
        std::thread::sleep(Duration::from_micros(300));
    }
    out
}

#[test]
fn a_reset_keeps_the_filter_and_every_pass_is_the_same() {
    // A filter that is heard, a bell of 9 dB, in each mode that has its filter designed.
    for mode in [1.0, 2.0, 3.0] {
        let mut m = module_with(SR, &bell(1000.0, 9.0, 1.0, 0.0), &[("processingMode", mode)]);
        settle_kernel(&mut m);
        let designs = m.kernel_designs();
        let input = noise(1 << 15, 11, 0.25);
        let first = pass(&mut m, &input);
        for round in 1..=6 {
            let again = pass(&mut m, &input);
            let differ = first.iter().zip(&again).filter(|(a, b)| a != b).count();
            assert_eq!(differ, 0, "mode {mode}: pass {round} differs from the first in {differ} samples");
        }
        assert_eq!(m.kernel_designs(), designs, "mode {mode}: the same filter was designed again");
        // The filter is in the pass from its start: its first samples are the filtered noise, not
        // the plain delay that plays while a filter is waited for.
        let late = m.latency();
        let filtered = (late..late + 2048).filter(|i| (first[*i] - input[*i - late]).abs() > 1e-4).count();
        assert!(filtered > 1024, "mode {mode}: {filtered} of the first 2048 samples are filtered");
    }
}
