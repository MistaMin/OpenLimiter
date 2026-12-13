//! The presets both perf tests use.
use dyn_decompress::index as ix;

/// The heavy mastering preset of the module baseline: threshold -30 dB, ratio at its minimum,
/// range 12 dB, Transient detector, look-ahead 5 ms, key filters 100 Hz to 8 kHz, true-peak
/// ceiling on, Match on, mix 80 %.
pub fn heavy() -> Vec<(usize, f32)> {
    vec![
        (ix::THRESHOLD, -30.0),
        (ix::RATIO, 0.25),
        (ix::RANGE, 12.0),
        (ix::DETECTOR, 2.0),
        (ix::LOOKAHEAD, 5.0),
        (ix::KEY_HIGH_PASS, 100.0),
        (ix::KEY_LOW_PASS, 8000.0),
        (ix::CEILING_ON, 1.0),
        (ix::CEILING_TYPE, 1.0),
        (ix::MATCH, 1.0),
        (ix::MIX, 80.0),
    ]
}
