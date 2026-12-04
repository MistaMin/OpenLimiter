use multiband::{Multiband, P_BAND_COUNT};
use olm_api::Module;

/// Known defect, kept as a measurement: `apply_topology` clears every look-ahead and dry path
/// when the 5 ms dip reaches zero, while the dip fades back in over the same 5 ms. The output is
/// silent until `max_band_latency` samples have refilled: about 10.1 ms at 48 kHz with the default
/// 2 ms look-aheads, of which the last `max_band_latency - 5 ms` would otherwise be at full gain.
///
/// Ignored so it documents the behaviour without failing the suite. Run with `cargo test --
/// --ignored`. If the gap is ever fixed, update the bound and remove the `ignore`.
#[test]
#[ignore = "documents the inherited topology-switch silence; run with --ignored"]
fn live_band_count_switch_silence_length() {
    const SR: f32 = 48_000.0;
    const BLOCK: usize = 64;
    const SWITCH: usize = 40;
    const BLOCKS: usize = 120;

    let mut module = Multiband::default();
    module.prepare(SR, BLOCK);
    let mut out = Vec::with_capacity(BLOCKS * BLOCK);
    let mut phase = 0.0f32;
    for block in 0..BLOCKS {
        if block == SWITCH {
            module.set_param(P_BAND_COUNT, 5.0);
        }
        let mut left: Vec<f32> = (0..BLOCK)
            .map(|_| {
                phase += 0.02;
                0.4 * phase.sin()
            })
            .collect();
        let mut right = left.clone();
        module.process(&mut left, &mut right);
        out.extend_from_slice(&left);
    }

    let mut longest = 0usize;
    let mut run = 0usize;
    for &sample in &out[SWITCH * BLOCK..] {
        if sample == 0.0 {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let ms = longest as f32 * 1_000.0 / SR;
    println!("live band-count switch: {longest} samples ({ms:.2} ms) of exact silence");
    assert!((300..=800).contains(&longest), "measured {longest} samples ({ms:.2} ms)");
}
