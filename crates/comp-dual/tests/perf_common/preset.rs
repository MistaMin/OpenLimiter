//! The presets both perf tests use.
use comp_dual::index as ix;

/// Index of a parameter of set 0 or 1.
pub fn sp(set: usize, off: usize) -> usize {
    ix::SET_BASE + set * ix::SET_LEN + off
}

/// The heavy mastering preset of the module baseline: both sets threshold -30 dB and ratio 4,
/// set 1 on a mid band and set 2 on a high band (the linear-phase band split), RMS detector,
/// key filter on, look-ahead 5 ms, true-peak limiter driven 6 dB, Blend at 70 %, Mid/Side, auto
/// release and auto make-up.
pub fn heavy() -> Vec<(usize, f32)> {
    vec![
        (sp(0, ix::THRESHOLD), -30.0),
        (sp(1, ix::THRESHOLD), -30.0),
        (sp(0, ix::RATIO), 4.0),
        (sp(1, ix::RATIO), 4.0),
        (sp(0, ix::FILTER_TYPE), 1.0),
        (sp(1, ix::FILTER_TYPE), 2.0),
        (ix::DETECTOR, 1.0),
        (ix::KEY_FILTER, 1.0),
        (ix::LOOKAHEAD, 5.0),
        (ix::LIMITER_ON, 1.0),
        (ix::LIMITER_TYPE, 2.0),
        (ix::LIMITER_GAIN, 6.0),
        (ix::PARALLEL_MODE, 2.0),
        (ix::PARALLEL_MIX, 70.0),
        (ix::CHANNEL_MODE, 2.0),
        (sp(0, ix::AUTO_RELEASE), 1.0),
        (sp(1, ix::AUTO_RELEASE), 1.0),
        (ix::AUTO_MAKEUP, 1.0),
    ]
}
