use clip_bands::*;
use olm_api::Module;

fn make(algo: f32, aa: f32, mix: f32, bands: f32, bypass: bool) -> ClipBands {
    let mut m = ClipBands::default();
    m.set_param(P_ALGORITHM, algo);
    m.set_param(P_BAND_COUNT, bands);
    m.set_param(P_AA, aa);
    m.set_param(P_MIX, mix);
    m.set_param(P_OUT_CEILING_ON, 0.0);
    m.set_param(BANDS[0].bypass, u8::from(bypass) as f32);
    m.prepare(48_000.0, 64);
    m
}

#[test]
fn review_reported_latency_during_transition() {
    for (id, value, expected) in [
        (P_OVERSAMPLING, 1.0, 151),
        (P_AA, 0.0, 126),
        (P_ZERO_LATENCY, 1.0, 0),
    ] {
        for block in [64, 512] {
            let mut m = make(1.0, 2.0, 0.0, 0.0, false);
            m.process(&mut [0.0; 64], &mut [0.0; 64]);
            assert_eq!(m.latency(), 125);
            m.set_param(id, value);
            assert_eq!(m.latency(), 125);

            let mut old = [0.0; 512];
            old[0] = 0.01;
            let mut right = old;
            // The dip reaches zero 5 ms (241 samples at 48 kHz) after the write; the call that
            // holds that sample is the one in which the switch lands.
            const DIP: usize = 241;
            let mut at = 0;
            for (l, r) in old
                .chunks_mut(block)
                .zip(right.chunks_mut(block))
                .take(256_usize.div_ceil(block))
            {
                m.process(l, r);
                assert_eq!(
                    m.latency(),
                    if at + l.len() >= DIP { expected } else { 125 },
                    "parameter {id}, block {block}, fading out"
                );
                at += l.len();
            }
            let peak = |signal: &[f32]| {
                signal
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                    .unwrap()
                    .0
            };
            assert_eq!(peak(&old), 125);

            let mut new = [0.0; 512];
            new[0] = 0.01;
            let mut right = new;
            for (l, r) in new.chunks_mut(block).zip(right.chunks_mut(block)) {
                m.process(l, r);
                assert_eq!(
                    m.latency(),
                    expected,
                    "parameter {id}, block {block}, committed"
                );
            }
            if expected == 0 {
                // The causal adaptive path starts at zero and peaks one sample later.
                assert!(new[0] > 0.0);
            } else {
                assert_eq!(peak(&new), expected);
            }
        }
        println!("parameter {id}: old delay and arrival 125, committed delay {expected}");
    }
}

/// A fully bypassed Multi path nulls against Dry: every bypassed band runs the clipper's linear
/// twin (Adaptive ADAA's all-pass, the oversampling filters, the algorithm's own filters), as the
/// Dry path does. Bypass from the start and switched on live, for every algorithm, every
/// anti-aliasing method, 1x and 4x, Zero Latency, and 1, 3 and 6 bands.
/// Switched on live, the twin starts warm on the band's last few milliseconds; a filter with a
/// longer memory (Ember's 5 Hz DC blocker, 32 ms) settles after that, so the live null is held to
/// a looser limit for the first 250 ms.
/// Before the fix: 0.008005 peak residual (1 band, Adaptive 1x, 12 kHz at 0.01).
#[test]
fn bypassed_bands_null_against_dry() {
    const LIMIT: f32 = 1e-6;
    const LIMIT_SETTLING: f32 = 2e-4;
    let n = 2048 + 18_000;
    let src: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / 48_000.0;
            0.01 * ((std::f32::consts::TAU * 12_000.0 * t).sin() + 0.7 * (std::f32::consts::TAU * 90.0 * t).sin() + 0.5 * (std::f32::consts::TAU * 2_300.0 * t).sin()) / 2.2
        })
        .collect();
    let (mut worst, mut worst_early) = (0.0f32, 0.0f32);
    for algo in 0..clip::ENGINES.len() {
        for (aa, os, zero) in [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (2.0, 0.0, 0.0), (0.0, 1.0, 0.0), (1.0, 1.0, 0.0), (2.0, 1.0, 0.0), (0.0, 0.0, 1.0)] {
            for bands in [1usize, 3, 6] {
                for live in [false, true] {
                    let render = |mix: f32| {
                        let mut m = ClipBands::default();
                        m.set_param(P_ALGORITHM, algo as f32);
                        m.set_param(P_BAND_COUNT, (bands - 1) as f32);
                        m.set_param(P_AA, aa);
                        m.set_param(P_OVERSAMPLING, os);
                        m.set_param(P_ZERO_LATENCY, zero);
                        m.set_param(P_MIX, mix);
                        m.set_param(P_OUT_CEILING_ON, 0.0);
                        let bypass = |m: &mut ClipBands| (0..bands).for_each(|b| m.set_param(BANDS[b].bypass, 1.0));
                        if !live {
                            bypass(&mut m);
                        }
                        m.prepare(48_000.0, 64);
                        let (mut l, mut r) = (src.clone(), src.clone());
                        for (k, (l, r)) in l.chunks_mut(64).zip(r.chunks_mut(64)).enumerate() {
                            if live && k * 64 == 2048 {
                                bypass(&mut m);
                            }
                            m.process(l, r);
                        }
                        l
                    };
                    let (dry, multi) = (render(0.0), render(100.0));
                    let res = |from: usize| dry[from..].iter().zip(&multi[from..]).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
                    let name = clip::ENGINES[algo].0;
                    // Live: 20 ms after the switch (past the 10 ms bypass fade), then settled 250 ms after it.
                    let (settled, early) = if live { (res(2048 + 12_000), res(2048 + 960)) } else { (res(2048), 0.0) };
                    assert!(settled <= LIMIT, "{name} aa {aa} os {os} zero {zero} bands {bands} live {live}: residual {settled:e}");
                    assert!(early <= LIMIT_SETTLING, "{name} aa {aa} os {os} zero {zero} bands {bands} live: residual {early:e} while settling");
                    worst = worst.max(settled);
                    worst_early = worst_early.max(early);
                }
            }
        }
    }
    println!("bypassed Multi against Dry: worst residual {worst:e} (limit {LIMIT:e}); live, 20 ms after the switch: {worst_early:e} (limit {LIMIT_SETTLING:e})");
}

/// The same Shape or Character automation event gives the same output at every host block size:
/// the settings glide steps every 32 samples on a grid kept across calls, not once per call.
/// Every algorithm and anti-aliasing method, blocks of 16 and odd mixed sizes against blocks of 64,
/// the event on the same sample. Before the fix: 0.026507 (Magnet, Shape 100 -> 0 at sample 512,
/// 16- against 64-frame blocks).
#[test]
fn automation_does_not_depend_on_block_size() {
    const LIMIT: f32 = 1e-6;
    let mut worst = 0.0f32;
    for algo in 0..clip::ENGINES.len() {
        for aa in [0.0, 1.0, 2.0] {
            for (param, from, to) in [(P_SHAPE, 100.0, 0.0), (P_CHARACTER, 0.0, 100.0)] {
                let render = |blocks: &[usize]| {
                    let mut m = make(algo as f32, aa, 100.0, 0.0, false);
                    m.set_param(param, from);
                    m.set_param(P_ALL_DRIVE, 14.0);
                    m.reset();
                    let mut l: Vec<_> = (0..4096).map(|i| (i as f32 * 0.04).sin() * 0.5).collect();
                    let mut r = l.clone();
                    let (mut at, mut k) = (0, 0);
                    while at < l.len() {
                        if at == 512 {
                            m.set_param(param, to);
                        }
                        // Split a block at the event so it lands on the same sample.
                        let end = (at + blocks[k % blocks.len()]).min(if at < 512 { 512 } else { l.len() });
                        m.process(&mut l[at..end], &mut r[at..end]);
                        at = end;
                        k += 1;
                    }
                    l
                };
                let reference = render(&[64]);
                for blocks in [&[16][..], &[7, 33, 1, 100, 13, 250]] {
                    let res = render(blocks).iter().zip(&reference).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
                    assert!(res <= LIMIT, "{} aa {aa} param {param} blocks {blocks:?}: difference {res:e}", clip::ENGINES[algo].0);
                    worst = worst.max(res);
                }
            }
        }
    }
    println!("automation across block sizes: worst difference {worst:e} (limit {LIMIT:e})");
}
