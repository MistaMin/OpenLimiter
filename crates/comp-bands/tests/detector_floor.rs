//! The skipped detector logarithm (`level_floor` in the crate): its premise, that the detector's
//! dB reading is non-decreasing in the squared level on this platform, checked on every
//! single-precision value. The two deliberate faults of the skip are in the crate's unit tests
//! (`skip_fault_tests`), the one build with the fault switch.

use comp_bands::*;

/// Every pair of neighbouring non-negative single-precision values, 0 to infinity (in a debug
/// build every 4099th pair, the exhaustive run is the release one).
#[test]
fn detector_db_is_non_decreasing() {
    let step = if cfg!(debug_assertions) { 4099 } else { 1 };
    let mut prev = detector_db(0.0);
    let mut bits = 0u32;
    let mut bad = 0u64;
    while bits < f32::INFINITY.to_bits() {
        let next_bits = bits + 1;
        if step > 1 {
            prev = detector_db(f32::from_bits(bits));
        }
        let next = detector_db(f32::from_bits(next_bits));
        if next < prev {
            bad += 1;
        }
        prev = next;
        bits = if step > 1 { bits.saturating_add(step).min(f32::INFINITY.to_bits()) } else { next_bits };
    }
    assert_eq!(bad, 0, "the detector reading decreases {bad} times");
    assert!(detector_db(-0.0) == detector_db(0.0));
}

