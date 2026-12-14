//! The premise of `after_fast_ms`: 10 to the power of +0 and -0 is exactly 1 in this build
//! (a debug build calls `pow`, an optimised one `exp10`), and skipping it changes nothing.
use comp_sone::engine::after_fast_ms;
use std::hint::black_box;

#[test]
fn ten_to_zero_is_one() {
    for z in [0.0f32, -0.0] {
        assert_eq!(10.0f64.powf(0.1 * black_box(z) as f64).to_bits(), 1.0f64.to_bits());
        for ms in [0.0, -0.0, 1.0e-300, 0.3, 7.0e10, f64::INFINITY, f64::MIN_POSITIVE / 8.0] {
            let full = black_box(ms) * 10.0f64.powf(0.1 * black_box(z) as f64);
            assert_eq!(after_fast_ms(black_box(ms), black_box(z)).to_bits(), full.to_bits());
        }
    }
}

/// A non-zero gain still takes the power.
#[test]
fn non_zero_gain_takes_the_power() {
    let g = black_box(-3.5f32);
    assert_eq!(after_fast_ms(2.0, g).to_bits(), (2.0 * 10.0f64.powf(0.1 * g as f64)).to_bits());
}
