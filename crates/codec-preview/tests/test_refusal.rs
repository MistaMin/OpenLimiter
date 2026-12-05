//! The two shapes a codec can refuse a rate: a query says no at once (macOS AAC), or the open
//! itself says no after some delay (Windows Media Foundation). Both must pass the delayed input
//! from the first block on a cold offline render, with no late flag and no missed frame.
//!
//! The fake codec is behind the `test-codec` feature so the normal crate build is unchanged:
//!
//!     cargo test --release --features test-codec --test test_refusal

#![cfg(feature = "test-codec")]

use codec_preview::*;
use olm_api::Module;
use std::sync::Mutex;
use std::time::Instant;

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn render_refused(mode: u8, bitrate: usize) -> (f64, [f32; VIEW_LEN], Vec<f32>, Vec<f32>, [Vec<f32>; 2], u32) {
    test_windows_shape(true);
    test_refusal(mode);
    test_forget(3, BITRATES_KBPS[bitrate]);
    let mut module = CodecPreview::default();
    module.set_param(P_CODEC, 3.0);
    module.set_param(P_BITRATE, bitrate as f32);
    module.set_offline(true);
    module.prepare(48_000.0, 257);
    let latency = module.latency();
    let length = latency + 4096;
    let dry: [Vec<f32>; 2] = std::array::from_fn(|channel| {
        (0..length).map(|i| ((i as f32) * (0.011 + channel as f32 * 0.003)).sin() * 0.2).collect()
    });
    let (mut left, mut right) = (dry[0].clone(), dry[1].clone());
    let started = Instant::now();
    for (l, r) in left.chunks_mut(257).zip(right.chunks_mut(257)) {
        module.process(l, r);
    }
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let mut view = [0.0; VIEW_LEN];
    module.view(&mut view);
    let opens = test_opens();
    test_refusal(0);
    test_windows_shape(false);
    (elapsed, view, left, right, dry, opens)
}

#[test]
fn a_refused_cell_passes_delayed_input_at_once() {
    let _serial = TEST_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    // 1 = query says no at once, 2 = open says no after 100 ms.
    for (mode, bitrate) in [(1_u8, 0usize), (2, 1), (3, 0), (4, 1), (6, 0)] {
        let (elapsed, view, left, right, dry, opens) = render_refused(mode, bitrate);
        assert_eq!(view[VIEW_RATE_AVAILABILITY + bitrate], 0.0, "mode {mode}");
        assert_eq!(view[VIEW_RATE_KNOWN + bitrate], 1.0, "mode {mode}: known refused");
        assert_eq!(view[VIEW_WORKER_LATE], 0.0, "mode {mode}: known refusal is not late");
        assert_eq!(view[VIEW_OFFLINE_MISSED_FRAMES], 0.0, "mode {mode}: no bounce miss");
        assert!(elapsed < 1000.0, "mode {mode}: took {elapsed:.1} ms");
        assert!(opens >= 3 && opens % 3 == 0, "mode {mode}: only probe retry groups opened it, got {opens}");
        if mode == 6 {
            // The reviewer's shape: it needs 6,144 frames, while the module gives only 5,760.
            assert_eq!(view[VIEW_RATE_KNOWN], 1.0, "mode 6 known");
        }
        let latency = (48_000.0_f32 * 0.12).round() as usize;
        for i in latency..left.len() {
            assert_eq!(left[i], dry[0][i - latency], "mode {mode} left {i}");
            assert_eq!(right[i], dry[1][i - latency], "mode {mode} right {i}");
        }
    }
}

#[test]
fn a_bounce_gives_up_after_the_first_missed_deadline() {
    let _serial = TEST_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    test_windows_shape(true);
    test_refusal(7); // opens only after 6 s, longer than the 5 s bounce deadline
    test_forget(3, BITRATES_KBPS[0]);
    let mut module = CodecPreview::default();
    module.set_param(P_CODEC, 3.0);
    module.set_param(P_BITRATE, 0.0);
    module.set_offline(true);
    module.prepare(48_000.0, 257);
    let first_started = Instant::now();
    module.process(&mut [0.1; 257], &mut [0.1; 257]);
    let first = first_started.elapsed();
    let second_started = Instant::now();
    module.process(&mut [0.1; 257], &mut [0.1; 257]);
    let second = second_started.elapsed();
    let mut view = [0.0; VIEW_LEN];
    module.view(&mut view);
    assert!(first.as_secs_f32() >= 5.0, "the first deadline is the five seconds: {first:?}");
    assert!(second.as_secs_f32() < 0.5, "the second block must not wait again: {second:?}");
    assert_eq!(view[VIEW_OFFLINE_INEXACT], 1.0);
    assert_eq!(view[VIEW_OFFLINE_MISSED_FRAMES], 0.0);
    test_refusal(0);
    test_windows_shape(false);
}

#[test]
fn a_second_instance_cannot_lose_the_first_instances_request() {
    let _serial = TEST_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    test_windows_shape(true);
    test_refusal(2);
    test_forget(3, BITRATES_KBPS[0]);
    test_forget(3, BITRATES_KBPS[1]);
    let mut first = CodecPreview::default();
    first.set_param(P_CODEC, 3.0);
    first.set_param(P_BITRATE, 0.0);
    first.set_offline(true);
    first.prepare(48_000.0, 257);
    let mut second = CodecPreview::default();
    second.set_param(P_CODEC, 3.0);
    second.set_param(P_BITRATE, 1.0);
    second.set_offline(true);
    second.prepare(48_000.0, 257);
    let started = Instant::now();
    first.process(&mut [0.1; 257], &mut [0.1; 257]);
    second.process(&mut [0.1; 257], &mut [0.1; 257]);
    let elapsed = started.elapsed();
    let mut view = [0.0; VIEW_LEN];
    first.view(&mut view);
    assert_eq!(view[VIEW_RATE_KNOWN], 1.0, "the first instance's request must still be served");
    second.view(&mut view);
    assert_eq!(view[VIEW_RATE_KNOWN + 1], 1.0);
    assert!(elapsed.as_secs_f32() < 2.0, "both requests served once: {elapsed:?}");
    test_refusal(0);
    test_windows_shape(false);
}
