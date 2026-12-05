//! The gain-reduction meter: it must not count the anti-alias path's peak movement as clipping,
//! must use the input that produced the heard block (the clipper's latency), and must not show a
//! reduction for a signal that stays under every ceiling.

use clip_bands::*;
use olm_api::Module;

const SR: f32 = 48_000.0;
const BLOCK: usize = 512;
const QUIET: f32 = 0.031_622_8; // -30 dBFS

fn module(bands: usize, zero: bool) -> ClipBands {
    let mut m = ClipBands::default();
    m.set_param(P_BAND_COUNT, (bands - 1) as f32);
    m.set_param(P_OUT_CEILING_ON, 0.0);
    m.prepare(SR, BLOCK);
    m.set_zero_latency(zero);
    m
}

fn seed_noise(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    (*seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0
}

/// Continuous noise, block by block; returns the worst meter reading.
fn noise_blocks(m: &mut ClipBands, blocks: usize, amp: f32) -> f32 {
    let mut seed = 1u32;
    let mut worst = 0.0f32;
    for _ in 0..blocks {
        let mut l = vec![0.0f32; BLOCK];
        let mut r = vec![0.0f32; BLOCK];
        for (a, b) in l.iter_mut().zip(&mut r) {
            *a = seed_noise(&mut seed) * amp;
            *b = seed_noise(&mut seed) * amp;
        }
        m.process(&mut l, &mut r);
        worst = worst.max(m.meters().reduction_db);
    }
    worst
}

/// A 100-sample burst at sample 500, in the first block: the output starts in block 1 at the
/// default latency, so an unaligned meter would light in block 0.
fn onset_blocks(m: &mut ClipBands, blocks: usize, amp: f32) -> f32 {
    let mut worst = 0.0f32;
    for b in 0..blocks {
        let mut l = vec![0.0f32; BLOCK];
        let mut r = vec![0.0f32; BLOCK];
        if b <= 1 {
            // A 100-sample burst starting at sample 500, across the block boundary.
            for i in 0..BLOCK {
                let t = b * BLOCK + i;
                if (500..600).contains(&t) {
                    let x = amp * (std::f32::consts::TAU * 1_000.0 * t as f32 / SR).sin();
                    l[i] = x;
                    r[i] = x;
                }
            }
        }
        m.process(&mut l, &mut r);
        worst = worst.max(m.meters().reduction_db);
    }
    worst
}

#[test]
fn nothing_to_clip_reads_zero_for_every_algorithm_and_quality() {
    for algo in 0..clip::ENGINES.len() {
        for aa in 0..clip::AA_LABELS.len() {
            for os in 0..clip::OS_LABELS.len() {
                for zero in [false, true] {
                    let mut m = module(1, zero);
                    m.set_param(P_ALGORITHM, algo as f32);
                    m.set_param(P_AA, aa as f32);
                    m.set_param(P_OVERSAMPLING, os as f32);
                    m.prepare(SR, BLOCK);
                    m.set_zero_latency(zero);
                    let worst = noise_blocks(&mut m, 24, QUIET);
                    assert!(worst < 0.05, "algo {algo} aa {aa} os {os} zero {zero}: {worst:.3} dB");
                }
            }
        }
    }
}

#[test]
fn nothing_to_clip_reads_zero_at_onsets_for_one_to_six_bands() {
    for bands in 1..=6 {
        for zero in [false, true] {
            let mut m = module(bands, zero);
            let worst = onset_blocks(&mut m, 12, QUIET);
            assert!(worst < 0.05, "bands {bands} zero {zero}: {worst:.3} dB");
        }
    }
    // The output-ceiling engine has its own true-peak path and must also read zero.
    let mut m = module(1, false);
    m.set_param(P_OUT_CEILING_ON, 1.0);
    m.set_param(P_OUT_CEILING, 0.0);
    m.prepare(SR, BLOCK);
    assert!(noise_blocks(&mut m, 24, QUIET) < 0.05);
}

#[test]
fn six_db_over_the_ceiling_reads_about_six() {
    for bands in 1..=6 {
        for algo in 0..clip::ENGINES.len() {
            for zero in [false, true] {
                let mut m = module(bands, zero);
                m.set_param(P_ALGORITHM, algo as f32);
                m.prepare(SR, BLOCK);
                m.set_zero_latency(zero);
                let n = 48_000;
                let mut l: Vec<f32> = (0..n)
                    .map(|i| 2.0 * (std::f32::consts::TAU * 60.0 * i as f32 / SR).sin())
                    .collect();
                let mut r = l.clone();
                for (a, b) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)) {
                    m.process(a, b);
                }
                let gr = m.meters().band_reduction_db[0];
                assert!(
                    (5.4..=7.0).contains(&gr),
                    "bands {bands} algo {algo} zero {zero}: {gr:.2} dB"
                );
            }
        }
    }
}

#[test]
fn the_meter_lights_with_the_block_the_listener_hears() {
    for zero in [false, true] {
        let mut m = module(1, zero);
        m.set_param(P_ALGORITHM, 1.0); // hard clip: a clear 6 dB
        m.prepare(SR, BLOCK);
        m.set_zero_latency(zero);
        let (mut first_out, mut first_meter) = (None, None);
        for b in 0..6 {
            let mut l = vec![0.0f32; BLOCK];
            let mut r = vec![0.0f32; BLOCK];
            if b <= 1 {
                for i in 0..BLOCK {
                    let t = b * BLOCK + i;
                    if (500..600).contains(&t) {
                        let x = 2.0 * (std::f32::consts::TAU * 1_000.0 * t as f32 / SR).sin();
                        l[i] = x;
                        r[i] = x;
                    }
                }
            }
            m.process(&mut l, &mut r);
            if first_out.is_none() && l.iter().any(|v| v.abs() > 0.01) {
                first_out = Some(b);
            }
            if first_meter.is_none() && m.meters().reduction_db > 0.5 {
                first_meter = Some(b);
            }
        }
        assert!(first_out.is_some(), "no audio came out (zero {zero})");
        assert_eq!(first_out, first_meter, "output block {first_out:?}, meter block {first_meter:?} (zero {zero})");
    }
}

#[test]
fn live_quality_and_zero_latency_changes_do_not_fake_reduction() {
    let mut m = module(1, false);
    let mut worst = noise_blocks(&mut m, 8, QUIET);
    m.set_param(P_AA, 1.0);
    m.set_param(P_OVERSAMPLING, 2.0);
    worst = worst.max(noise_blocks(&mut m, 24, QUIET));
    m.set_zero_latency(true);
    worst = worst.max(noise_blocks(&mut m, 24, QUIET));
    assert!(worst < 0.05, "quality change: {worst:.3} dB");
}
