//! A NaN sample rate is outside the contract (22.05 to 384 kHz), and the module has always
//! answered it the same way: a band that acts below its threshold makes the output silent, a
//! band that acts above it leaves the input alone. This keeps that answer as it was.

use eq_dynamic::DynamicEq;
use olm_api::Module;

fn render(fields: &[(&str, f32)], rate: f32) -> (Vec<f32>, Vec<f32>) {
    let mut m = DynamicEq::default();
    for &(id, v) in fields {
        m.set_param(DynamicEq::param_index(id).unwrap_or_else(|| panic!("unknown {id}")), v);
    }
    m.prepare(rate, 512);
    let x: Vec<f32> = (0..3000).map(|i| 0.25 * ((i * 37 % 101) as f32 / 50.0 - 1.0)).collect();
    let mut out = x.clone();
    let mut other = x.clone();
    for (l, r) in out.chunks_mut(300).zip(other.chunks_mut(300)) {
        m.process(l, r);
    }
    (x, out)
}

#[test]
fn nan_rate_with_a_band_acting_below_its_threshold_is_silent() {
    for fields in [&[("b1Dyn", 1.0), ("b1Thresh", -40.0), ("b1Action", 1.0)][..], &[("b1Dyn", 1.0), ("b1Thresh", -40.0), ("b1BelowOn", 1.0)][..]] {
        let (_, out) = render(fields, f32::NAN);
        assert!(out.iter().all(|v| v.to_bits() == 0), "{fields:?}: not silent");
    }
}

#[test]
fn nan_rate_with_a_band_acting_above_its_threshold_passes_the_input() {
    let (x, out) = render(&[("b1Dyn", 1.0), ("b1Thresh", -40.0)], f32::NAN);
    assert!(out.iter().zip(x.iter()).all(|(a, b)| a.to_bits() == b.to_bits()), "the input was changed");
}
