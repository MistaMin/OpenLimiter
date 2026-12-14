//! The presets both perf tests use.
use comp_sone::idx;

/// Length of a digest case unless it says otherwise, seconds: the slow engine needs its window
/// (0.2 to 3 s) before it knows the programme level.
pub const SECS: f64 = 1.2;

pub fn join(parts: &[&[(usize, f32)]]) -> Vec<(usize, f32)> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

/// The heavy mastering preset of the module baseline: threshold -30 dB, slow ratio 4, fast
/// ratio 8, auto gain on, Mix mode, mix 80 %.
pub fn heavy() -> Vec<(usize, f32)> {
    vec![(idx::THRESHOLD, -30.0), (idx::SLOW_RATIO, 4.0), (idx::FAST_RATIO, 8.0), (idx::AUTO_GAIN, 1.0), (idx::MODE, 3.0), (idx::MIX, 80.0)]
}
