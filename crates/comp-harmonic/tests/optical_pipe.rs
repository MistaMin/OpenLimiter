//! Optical runs the chunk loop pipelined (the next chunk's mode steps beside the last chunk's gain
//! and harmonic stage); every other mode runs it as before. Both paths give the reference's bits
//! (the `optmoves-*` goldens in `perf_bit_exact.rs`), so the path taken is checked here.

use comp_harmonic::{idx, HarmonicCompressor};
use olm_api::Module;

fn block(m: &mut HarmonicCompressor) {
    let (mut l, mut r) = (vec![0.25f32; 300], vec![-0.125f32; 300]);
    m.process(&mut l, &mut r);
}

#[test]
fn only_optical_is_pipelined() {
    for mode in 0..7 {
        for (os, h3, listen) in [(0.0f32, 0.0f32, 0.0f32), (3.0, 30.0, 0.0), (1.0, 30.0, 1.0)] {
            let mut m = HarmonicCompressor::default();
            for (i, v) in [(idx::MODE, mode as f32), (idx::OS_MODE, os), (idx::H3, h3), (idx::SC_LISTEN, listen)] {
                m.set_param(i, v);
            }
            m.prepare(48_000.0, 512);
            block(&mut m);
            assert_eq!(m.last_block_pipelined(), mode == 5 && listen == 0.0, "mode {mode} os {os} h3 {h3} listen {listen}");
        }
    }
}

#[test]
fn the_path_follows_mode_changes() {
    let mut m = HarmonicCompressor::default();
    m.set_param(idx::OS_MODE, 3.0);
    for mode in [5, 4, 5, 0, 5, 6, 1, 2, 3, 5, 5] {
        m.set_param(idx::MODE, mode as f32);
        block(&mut m);
        assert_eq!(m.last_block_pipelined(), mode == 5, "mode {mode}");
        if mode == 0 {
            m.reset();
            m.prepare(96_000.0, 512);
        }
    }
}

/// A NaN on the main input leaves the harmonic stage's state non-finite, so Optical's passes fall
/// back to the other modes' code. Under Listen that fallback must not run the stage on the listened
/// key (the first form of the F23 fix did): at 1x nothing else holds the NaN, so Listen stays finite.
#[test]
fn listen_skips_the_stage_after_a_nan() {
    let mut m = HarmonicCompressor::default();
    for (i, v) in [(idx::MODE, 5.0), (idx::THRESHOLD, -30.0), (idx::RATIO, 8.0), (idx::OS_MODE, 0.0), (idx::H2, 50.0), (idx::H3, 50.0), (idx::MAKEUP, 6.0)] {
        m.set_param(i, v);
    }
    m.prepare(48_000.0, 256);
    let mut t = 0.0f32;
    let mut sig = || -> (Vec<f32>, Vec<f32>) {
        (0..256)
            .map(|_| {
                t += 0.05;
                (0.5 * t.sin(), 0.4 * (1.3 * t).sin())
            })
            .unzip()
    };
    let (mut l, mut r) = sig();
    (l[100], r[101]) = (f32::NAN, f32::NAN);
    m.process(&mut l, &mut r);
    for _ in 0..4 {
        let (mut l, mut r) = sig();
        m.process(&mut l, &mut r);
        assert!(!m.last_block_pipelined(), "a non-finite harmonic state runs the fallback");
    }
    m.set_param(idx::SC_LISTEN, 1.0);
    for blk in 0..20 {
        let (mut l, mut r) = sig();
        m.process(&mut l, &mut r);
        assert!(l.iter().chain(&r).all(|v| v.is_finite()), "block {blk} under Listen");
    }
}
