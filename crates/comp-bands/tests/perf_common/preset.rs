//! The presets both perf tests use.
use comp_bands::*;

/// Length of a digest case unless it says otherwise, seconds.
pub const SECS: f64 = 0.3;

/// One per-band parameter at the same value in all five bands.
pub fn all_bands(offset: usize, v: f32) -> Vec<(usize, f32)> {
    (0..BANDS).map(|b| (band_param(b, offset), v)).collect()
}

pub fn join(parts: &[&[(usize, f32)]]) -> Vec<(usize, f32)> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

/// The heavy mastering preset of the module baseline: all five bands threshold -20 dB, ratio 6,
/// lift 50 %; band limiter on, Parallel mode, a crest detector, look-ahead 15 ms.
pub fn heavy() -> Vec<(usize, f32)> {
    join(&[
        &all_bands(B_THRESHOLD, -20.0),
        &all_bands(B_RATIO, 6.0),
        &all_bands(B_LIFT, 50.0),
        &[(P_BAND_LIMITER, 1.0), (P_MODE, MODE_PARALLEL), (P_DETECTOR, 4.0), (P_LOOKAHEAD, 15.0)],
    ])
}
