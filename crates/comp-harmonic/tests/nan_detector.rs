//! A NaN on one channel's detector input is ignored, as in the reference build: every NaN kind
//! (quiet and signalling, both signs) on either channel gives the other channel the same bits as a
//! zero in its place. (A signalling NaN once reached the detector as NaN on aarch64, where the
//! compiler had turned the NaN-dropping maximum into a hardware maximum, and stayed in the mode's
//! envelope until `reset`.)

use comp_harmonic::{idx, HarmonicCompressor};
use olm_api::Module;

const NANS: [u32; 6] = [0x7fc0_0000, 0xffc0_0000, 0x7fa0_1234, 0xff80_0001, 0x7f80_0001, 0xffbf_ffff];

fn run(left: &[f32], right: &[f32], block: usize, mode: f32) -> (Vec<f32>, Vec<f32>) {
    let mut m = HarmonicCompressor::default();
    for (i, v) in [(idx::MODE, mode), (idx::THRESHOLD, -30.0), (idx::RATIO, 8.0), (idx::SC_ENABLED, 0.0), (idx::OS_MODE, 0.0)] {
        m.set_param(i, v);
    }
    m.prepare(48_000.0, 512);
    let (mut l, mut r) = (left.to_vec(), right.to_vec());
    for (a, b) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
        m.process(a, b);
    }
    (l, r)
}

#[test]
fn a_nan_on_one_channel_does_not_reach_the_detector() {
    let n = 4096;
    let a: Vec<f32> = (0..n).map(|i| 0.3 * (i as f32 * 0.05).sin()).collect();
    let b: Vec<f32> = (0..n).map(|i| 0.9 * (i as f32 * 0.031).sin()).collect();
    let mut checked = 0;
    // Fast FET and Class-A; positions at several places of the 64-sample chunks; two block sizes
    for mode in [4.0, 0.0] {
        for pos in [1000usize, 1001, 1013, 1031, 1047, 1063] {
            for block in [512usize, 61] {
                for bits in NANS {
                    for nan_left in [true, false] {
                        let (mut l, mut r) = (a.clone(), b.clone());
                        let (mut l0, mut r0) = (a.clone(), b.clone());
                        let (x, x0) = if nan_left { (&mut l, &mut l0) } else { (&mut r, &mut r0) };
                        x[pos] = f32::from_bits(bits);
                        x0[pos] = 0.0;
                        let (ol, or) = run(&l, &r, block, mode);
                        let (zl, zr) = run(&l0, &r0, block, mode);
                        let (other, other0) = if nan_left { (&or, &zr) } else { (&ol, &zl) };
                        for i in 0..n {
                            assert_eq!(other[i].to_bits(), other0[i].to_bits(), "NaN {bits:08x} on the {} channel at {pos}, block {block}, mode {mode}: the other channel differs at {i}", if nan_left { "left" } else { "right" });
                        }
                        assert!(other.iter().all(|v| v.is_finite()));
                        checked += 1;
                    }
                }
            }
        }
    }
    assert_eq!(checked, 2 * 6 * 2 * NANS.len() * 2);
}
