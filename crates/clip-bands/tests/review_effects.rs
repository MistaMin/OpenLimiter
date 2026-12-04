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
            for (l, r) in old
                .chunks_mut(block)
                .zip(right.chunks_mut(block))
                .take(256_usize.div_ceil(block))
            {
                m.process(l, r);
                assert_eq!(
                    m.latency(),
                    125,
                    "parameter {id}, block {block}, fading out"
                );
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

#[test]
#[ignore = "records inherited behavior for an owner decision"]
fn review_bypassed_band_phase() {
    let render = |mix| {
        let mut m = make(1.0, 1.0, mix, 0.0, true);
        let mut left: Vec<_> = (0..4096)
            .map(|i| (i as f32 * std::f32::consts::TAU * 12_000.0 / 48_000.0).sin() * 0.01)
            .collect();
        let mut right = left.clone();
        m.process(&mut left, &mut right);
        left
    };
    let dry = render(0.0);
    let multi = render(100.0);
    println!(
        "bypassed multi vs dry residual {} at 12 kHz",
        dry[2048..]
            .iter()
            .zip(&multi[2048..])
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max)
    );
}

#[test]
#[ignore = "records inherited behavior for an owner decision"]
fn review_automation_block_size() {
    let render = |block| {
        let mut m = make(4.0, 2.0, 100.0, 0.0, false);
        m.set_param(P_SHAPE, 100.0);
        m.set_param(P_ALL_DRIVE, 14.0);
        m.reset();
        let mut l: Vec<_> = (0..2048).map(|i| (i as f32 * 0.04).sin() * 0.5).collect();
        let mut r = l.clone();
        for (i, (l, r)) in l.chunks_mut(block).zip(r.chunks_mut(block)).enumerate() {
            if i * block == 512 {
                m.set_param(P_SHAPE, 0.0);
            }
            m.process(l, r);
        }
        l
    };
    let a = render(16);
    let b = render(64);
    println!(
        "automation max difference {}",
        a.iter()
            .zip(b)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max)
    );
}
