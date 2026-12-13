//! The presets both perf tests use.
use dyn_deexpand::index as ix;

/// The heavy mastering preset of the module baseline: threshold -12 dB, ratio 4, range 24 dB,
/// look-ahead 10 ms, RMS detector, key filters 100 Hz to 8 kHz, mix 80 %.
pub fn heavy() -> Vec<(usize, f32)> {
    vec![
        (ix::THRESHOLD, -12.0),
        (ix::RATIO, 4.0),
        (ix::RANGE, 24.0),
        (ix::LOOKAHEAD, 10.0),
        (ix::DETECTOR, 1.0),
        (ix::KEY_HIGH_PASS, 100.0),
        (ix::KEY_LOW_PASS, 8000.0),
        (ix::MIX, 80.0),
    ]
}
