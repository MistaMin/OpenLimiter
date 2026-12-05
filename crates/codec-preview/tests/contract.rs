use codec_preview::*;
use olm_api::Module;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
}

struct Counting;

fn note_allocation() {
    let _ = ALLOCATIONS.try_with(|count| {
        if let Some(value) = count.get() {
            count.set(Some(value + 1));
        }
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note_allocation();
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn realtime_calls_do_not_allocate_or_free() {
    let mut module = CodecPreview::default();
    module.prepare(48_000.0, 256);
    let mut left = [0.2; 256];
    let mut right = [0.1; 256];
    let mut view = [0.0; VIEW_LEN];
    ALLOCATIONS.with(|count| count.set(Some(0)));
    for _ in 0..40 {
        module.process(&mut left, &mut right);
        module.view(&mut view);
    }
    module.set_param(P_CODEC, 3.0);
    module.set_param(P_BITRATE, 5.0);
    module.set_param(P_MONITOR, 1.0);
    module.set_offline(true);
    module.set_zero_latency(true);
    module.reset();
    assert_eq!(ALLOCATIONS.with(|count| count.replace(None)), Some(0));
}

#[test]
fn parameters_and_lifecycle() {
    let mut module = CodecPreview::default();
    for (index, desc) in module.params().iter().enumerate() {
        assert_eq!(module.param(index), Some(desc.default));
    }
    module.set_param(P_BITRATE, 99.0);
    module.set_param(P_BITRATE, f32::NAN);
    module.set_param(usize::MAX, 1.0);
    assert_eq!(module.param(P_BITRATE), Some(7.0));
    module.process(&mut [f32::NAN], &mut []);
    let mut left = [f32::INFINITY];
    module.process(&mut left, &mut [0.0]);
    assert_eq!(left, [0.0]);
    for rate in [
        22_050.0_f32,
        44_100.0,
        48_000.0,
        96_000.0,
        192_000.0,
        384_000.0,
    ] {
        module.prepare(rate, 31);
        let latency = (rate * 0.120).round() as usize;
        assert_eq!(module.latency(), latency);
        for codec in 0..CODECS.len() {
            module.set_param(P_CODEC, codec as f32);
            assert_eq!(module.latency(), latency);
        }
        module.reset();
        module.set_zero_latency(true);
        assert_eq!(module.latency(), 0);
        module.set_zero_latency(false);
        assert_eq!(module.latency(), latency);
        assert_eq!(module.param(P_BITRATE), Some(7.0));
    }
}

pub fn render(module: &mut CodecPreview, left: &mut [f32], right: &mut [f32]) {
    let mut view = [0.0; VIEW_LEN];
    for (l, r) in left.chunks_mut(257).zip(right.chunks_mut(257)) {
        module.process(l, r);
        assert_eq!(module.view(&mut view), VIEW_LEN);
        assert_eq!(view[VIEW_WORKER_LATE], 0.0);
        assert_eq!(view[VIEW_OFFLINE_INEXACT], 0.0);
    }
}

fn fixture(index: usize, rate: f32, channel: usize) -> f32 {
    let t = index as f32 / rate;
    let frequencies = if channel == 0 {
        [251.0, 743.0, 1327.0, 3109.0, 5693.0]
    } else {
        [191.0, 599.0, 2003.0, 3907.0, 6121.0]
    };
    let mut noise = (index as u32)
        .wrapping_mul(0x9e37_79b9)
        .wrapping_add(1 + channel as u32);
    noise ^= noise >> 16;
    noise = noise.wrapping_mul(0x85eb_ca6b);
    noise ^= noise >> 13;
    let broadband = ((noise >> 16) as f32 / 32_768.0 - 1.0) * 0.04;
    broadband
        + frequencies
            .into_iter()
            .zip([0.25, 0.21, 0.17, 0.12, 0.08])
            .map(|(f, a)| a * (t * f * std::f32::consts::TAU).sin())
            .sum::<f32>()
}

/// A low-band stereo fixture for measuring priming delay. A waveform correlation on high-frequency
/// content can move by a sample when a low-rate codec changes phase; that is coding, not latency.
fn alignment_fixture(index: usize, rate: f32, channel: usize) -> f32 {
    let t = index as f32 / rate;
    let frequencies = if channel == 0 {
        [151.0, 293.0, 479.0, 937.0, 1409.0]
    } else {
        [211.0, 359.0, 631.0, 1097.0, 1637.0]
    };
    frequencies
        .into_iter()
        .zip([0.20, 0.17, 0.14, 0.11, 0.08])
        .map(|(f, a)| a * (t * f * std::f32::consts::TAU).sin())
        .sum::<f32>()
}

fn best_lag(dry: &[f32], decoded: &[f32], latency: usize, skip: usize) -> (i32, f64) {
    (-24..=24)
        .map(|lag| {
            let start = (latency as i32 + lag) as usize;
            let (dot, dry_energy, wet_energy) = dry[skip..dry.len() - 24]
                .iter()
                .zip(&decoded[start + skip..])
                .fold((0.0, 0.0, 0.0), |(dot, de, we), (&d, &w)| {
                    let (d, w) = (f64::from(d), f64::from(w));
                    (dot + d * w, de + d * d, we + w * w)
                });
            (lag, dot / (dry_energy * wet_energy).sqrt())
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap()
}

fn offline_codec(
    codec: usize,
    rate: f32,
    bitrate: usize,
    difference: bool,
) -> (Vec<f32>, Vec<f32>) {
    let mut module = CodecPreview::default();
    module.set_param(P_CODEC, codec as f32);
    module.set_param(P_BITRATE, bitrate as f32);
    module.set_param(P_MONITOR, usize::from(difference) as f32);
    module.set_offline(true);
    module.prepare(rate, 257);
    let latency = module.latency();
    let mut left: Vec<_> = (0..rate as usize / 5 + latency)
        .map(|i| fixture(i, rate, 0))
        .collect();
    let mut right: Vec<_> = (0..left.len()).map(|i| fixture(i, rate, 1)).collect();
    left[7] = f32::NAN;
    right[9] = f32::INFINITY;
    render(&mut module, &mut left, &mut right);
    let mut view = [0.0; VIEW_LEN];
    module.view(&mut view);
    assert_eq!(view[VIEW_AVAILABILITY + codec], 1.0);
    assert_eq!(view[VIEW_RATE_AVAILABILITY + bitrate], 1.0);
    assert!(view[VIEW_TRUE_PEAK_DB] > -12.0, "{view:?}");
    assert!(left.iter().chain(&right).all(|s| s.is_finite()));
    assert!(left[..latency]
        .iter()
        .chain(&right[..latency])
        .all(|&s| s == 0.0));
    (left, right)
}

fn offline_alignment(codec: usize, rate: f32, bitrate: usize) -> (Vec<f32>, Vec<f32>) {
    let mut module = CodecPreview::default();
    module.set_param(P_CODEC, codec as f32);
    module.set_param(P_BITRATE, bitrate as f32);
    module.set_offline(true);
    module.prepare(rate, 257);
    let latency = module.latency();
    let mut left: Vec<_> = (0..(rate * 0.32) as usize + latency)
        .map(|i| alignment_fixture(i, rate, 0))
        .collect();
    let mut right: Vec<_> = (0..left.len()).map(|i| alignment_fixture(i, rate, 1)).collect();
    render(&mut module, &mut left, &mut right);
    let mut view = [0.0; VIEW_LEN];
    module.view(&mut view);
    assert_eq!(view[VIEW_AVAILABILITY + codec], 1.0);
    assert_eq!(view[VIEW_RATE_AVAILABILITY + bitrate], 1.0);
    assert!(view[VIEW_TRUE_PEAK_DB] > -12.0, "{view:?}");
    assert!(left.iter().chain(&right).all(|s| s.is_finite()));
    (left, right)
}

fn assert_aligned(codec: usize, rate: f32, bitrate: usize) {
    let (left, right) = offline_codec(codec, rate, bitrate, false);
    let latency = (rate * 0.12).round() as usize;
    for (channel, decoded) in [left, right].into_iter().enumerate() {
        let dry: Vec<_> = (0..decoded.len() - latency)
            .map(|i| fixture(i, rate, channel))
            .collect();
        let (lag, corr) = best_lag(&dry, &decoded, latency, (0.03 * rate) as usize);
        assert!(
            corr > 0.9 && lag == 0,
            "codec={codec} rate={rate} bitrate={bitrate} channel={channel} lag={lag} corr={corr}"
        );
        assert!(dry[1000..]
            .iter()
            .zip(&decoded[latency + 1000..])
            .any(|(&d, &w)| (w - d).abs() > 0.002));
    }
}

#[test]
fn opus_is_aligned_to_the_sample_across_rates_and_bitrates() {
    for rate in [22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0] {
        assert_aligned(0, rate, 3);
    }
    for (bitrate, kbps) in BITRATES_KBPS.iter().enumerate() {
        let accepted = rate_accepts(0, bitrate);
        if [96, 128, 192, 256].contains(kbps) {
            assert!(accepted, "opus must accept the four legacy rates; {kbps} kb/s was refused");
        }
        if accepted {
            if *kbps == 48 {
                assert_aligned_low(0, 48_000.0, bitrate);
            } else {
                assert_aligned(0, 48_000.0, bitrate);
            }
        }
    }
}

#[test]
fn opus_48_alignment_is_stable_across_host_rates_channels_and_windows() {
    for rate in [22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0] {
        let (left, right) = offline_alignment(0, rate, 0);
        let latency = (rate * 0.12).round() as usize;
        for (channel, decoded) in [left, right].into_iter().enumerate() {
            let dry: Vec<_> = (0..decoded.len() - latency)
                .map(|i| alignment_fixture(i, rate, channel))
                .collect();
            for start in [0.04, 0.15, 0.23] {
                let skip = (rate * start) as usize;
                let (lag, corr) = best_lag(&dry, &decoded, latency, skip);
                assert!(corr > 0.85, "rate={rate} channel={channel} corr={corr}");
                // The 48 kHz path is exact; above it the resampler can move the measured
                // maximum by up to two samples even with the queried priming.
                let limit = if rate <= 48_000.0 { 0 } else { 2 };
                assert!(lag.abs() <= limit, "rate={rate} channel={channel} lag={lag}");
            }
        }
    }
}

fn assert_aligned_low(codec: usize, rate: f32, bitrate: usize) {
    let (left, right) = offline_alignment(codec, rate, bitrate);
    let latency = (rate * 0.12).round() as usize;
    for (channel, decoded) in [left, right].into_iter().enumerate() {
        let dry: Vec<_> = (0..decoded.len() - latency)
            .map(|i| alignment_fixture(i, rate, channel))
            .collect();
        let (lag, corr) = best_lag(&dry, &decoded, latency, (0.03 * rate) as usize);
        assert!(corr > 0.9 && lag == 0, "codec={codec} rate={rate} bitrate={bitrate} channel={channel} lag={lag} corr={corr}");
    }
}

#[test]
fn difference_is_decoded_minus_aligned_dry() {
    let rate = 48_000.0;
    let latency = 5760;
    let (codec, _) = offline_codec(0, rate, 3, false);
    let (difference, _) = offline_codec(0, rate, 3, true);
    for i in latency + 32..codec.len() {
        let dry = fixture(i - latency, rate, 0);
        assert!((difference[i] - (codec[i] - dry)).abs() < 1e-6);
    }
}

#[test]
fn vorbis_is_aligned_to_the_sample_across_rates_and_bitrates() {
    for rate in [22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0] {
        assert_aligned(1, rate, 3);
    }
    for (bitrate, kbps) in BITRATES_KBPS.iter().enumerate() {
        let accepted = rate_accepts(1, bitrate);
        if [96, 128, 192, 256].contains(kbps) {
            assert!(accepted, "vorbis must accept the four legacy rates; {kbps} kb/s was refused");
        }
        if accepted {
            assert_aligned(1, 48_000.0, bitrate);
        }
    }
}

/// Whether this machine's backend for `codec` accepts this bitrate choice. The shared list
/// includes rates a system encoder may refuse: the Windows AAC encoder takes only 96, 128, 160
/// and 192 kb/s, and the macOS one refuses 48 kb/s.
fn rate_accepts(codec: usize, bitrate: usize) -> bool {
    let mut module = CodecPreview::default();
    module.set_param(P_CODEC, codec as f32);
    module.set_param(P_BITRATE, bitrate as f32);
    module.set_offline(true);
    module.prepare(48_000.0, 257);
    let latency = module.latency();
    let mut left = vec![0.0; latency + 320];
    let mut right = left.clone();
    render(&mut module, &mut left, &mut right);
    let mut view = [0.0; VIEW_LEN];
    module.view(&mut view);
    view[VIEW_AVAILABILITY + codec] > 0.5 && view[VIEW_RATE_AVAILABILITY + bitrate] > 0.5
}

fn aac_accepts(bitrate: usize) -> bool {
    rate_accepts(3, bitrate)
}

/// Whether AAC is tested on this machine. macOS always has the system encoder, so a missing
/// AAC there is a fault and fails the test. Elsewhere it depends on what the system or user
/// provides; CI can require it explicitly after installing a known provider.
fn aac_here() -> bool {
    let here = aac_accepts(3);
    let required = cfg!(target_os = "macos")
        || std::env::var("CODEC_PREVIEW_EXPECT_AAC").is_ok_and(|value| value == "1");
    assert!(
        here || !required,
        "AAC must be available on macOS and when CODEC_PREVIEW_EXPECT_AAC=1"
    );
    here
}

/// An unavailable codec choice still yields the delayed dry signal: no late
/// flag, no decoded contribution, nothing but the input delayed by `latency()`.
fn assert_delayed_dry_when_unavailable(bitrate: usize) {
    let mut module = CodecPreview::default();
    module.set_param(P_CODEC, 3.0);
    module.set_param(P_BITRATE, bitrate as f32);
    module.set_param(P_MONITOR, 1.0);
    module.prepare(44_100.0, 257);
    let latency = module.latency();
    let mut left = vec![0.0; latency + 384];
    let mut right = left.clone();
    left[22] = 0.3;
    right[263] = -0.5;
    render(&mut module, &mut left, &mut right);
    let mut view = [0.0; VIEW_LEN];
    module.view(&mut view);
    assert_eq!(view[VIEW_RATE_AVAILABILITY + bitrate], 0.0);
    assert_eq!(left[latency + 22], 0.3);
    assert_eq!(right[latency + 263], -0.5);
    assert_eq!(view[VIEW_TRUE_PEAK_DB], -120.0);
}

#[test]
fn aac_is_aligned_to_the_sample_across_rates_and_bitrates() {
    if !aac_here() {
        // Nothing provides AAC here; the dry fallback is what gets tested.
        return;
    }
    for rate in [22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0] {
        assert_aligned(3, rate, 3);
    }
    for (bitrate, kbps) in BITRATES_KBPS.iter().enumerate() {
        let accepted = aac_accepts(bitrate);
        // macOS must keep the four legacy rates. Elsewhere the provider decides: a Windows
        // encoder may refuse 256 while accepting 128; that is exercised as delayed dry below.
        if [96, 128, 192, 256].contains(kbps) {
            assert!(accepted || !cfg!(target_os = "macos"), "AAC refused legacy {kbps} kb/s on macOS");
        }
        if accepted {
            assert_aligned(3, 48_000.0, bitrate);
        }
    }
}

#[test]
fn a_cold_offline_render_waits_for_the_probe() {
    // A fresh process has no capability table yet. The first bounce must wait for it before
    // deciding; a rate that will be unavailable must pass dry, not emit silence or a miss.
    for (codec, bitrate) in [(0, 3), (1, 0), (3, 0)] {
        let mut module = CodecPreview::default();
        module.set_param(P_CODEC, codec as f32);
        module.set_param(P_BITRATE, bitrate as f32);
        module.set_offline(true);
        module.prepare(48_000.0, 257);
        let latency = module.latency();
        let mut left: Vec<_> = (0..latency + 4096).map(|i| fixture(i, 48_000.0, 0)).collect();
        let mut right: Vec<_> = (0..left.len()).map(|i| fixture(i, 48_000.0, 1)).collect();
        render(&mut module, &mut left, &mut right);
        let mut view = [0.0; VIEW_LEN];
        module.view(&mut view);
        assert_eq!(view[VIEW_OFFLINE_MISSED_FRAMES], 0.0, "codec={codec} bitrate={bitrate}");
        let available = view[VIEW_AVAILABILITY + codec] != 0.0 && view[VIEW_RATE_AVAILABILITY + bitrate] != 0.0;
        if available {
            assert!(view[VIEW_TRUE_PEAK_DB] > -12.0, "codec={codec} bitrate={bitrate} {view:?}");
        } else {
            for i in latency..left.len() {
                assert_eq!(left[i], fixture(i - latency, 48_000.0, 0), "codec={codec} bitrate={bitrate} left {i}");
                assert_eq!(right[i], fixture(i - latency, 48_000.0, 1), "codec={codec} bitrate={bitrate} right {i}");
            }
        }
    }
}

#[test]
fn unavailable_codec_uses_delayed_dry_without_reporting_late() {
    if aac_here() {
        return;
    }
    assert_delayed_dry_when_unavailable(1);
}

/// The shared bitrate list includes 256 kb/s, which the Windows system encoder
/// refuses. That choice reports unavailable rather than panicking or pretending.
#[test]
fn aac_rejects_a_bitrate_the_encoder_refuses_without_panicking() {
    let bitrate = 6; // 256 kb/s, which the Windows encoder refuses.
    if aac_accepts(bitrate) {
        return;
    }
    assert_delayed_dry_when_unavailable(bitrate);
}

#[test]
fn offline_opus_is_independent_of_host_block_size() {
    let run = |block| {
        let rate = 44_100.0;
        let mut module = CodecPreview::default();
        module.prepare(rate, block);
        module.set_offline(true);
        let mut l: Vec<_> = (0..12_345).map(|i| fixture(i, rate, 0)).collect();
        let mut r: Vec<_> = (0..l.len()).map(|i| fixture(i, rate, 1)).collect();
        let mut view = [0.0; VIEW_LEN];
        for (l, r) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
            module.process(l, r);
            module.view(&mut view);
            assert_eq!(view[VIEW_WORKER_LATE], 0.0);
        }
        (l, r, view[VIEW_OVER_ZERO], view[VIEW_OVER_MINUS_ONE])
    };
    assert_eq!(run(31), run(1024));
}

#[test]
fn mp3_is_aligned_to_the_sample_across_rates_and_bitrates() {
    for rate in [22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0] {
        assert_aligned(2, rate, 3);
    }
    for (bitrate, kbps) in BITRATES_KBPS.iter().enumerate() {
        let accepted = rate_accepts(2, bitrate);
        if [96, 128, 192, 256].contains(kbps) {
            assert!(accepted, "mp3 must accept the four legacy rates; {kbps} kb/s was refused");
        }
        if accepted {
            assert_aligned(2, 48_000.0, bitrate);
        }
    }
}

#[test]
#[ignore = "renders three minutes per codec and sample rate"]
fn long_run_alignment() {
    const BLOCK: usize = 4096;
    const WINDOW: usize = 4096;
    const MARGIN: usize = 24;
    const PERIOD: usize = 65_536;
    const SECONDS: [usize; 4] = [2, 60, 120, 179];
    for (codec, name) in CODECS.iter().enumerate() {
        if codec == 3 && !aac_here() {
            continue;
        }
        for rate in [44_100, 384_000] {
            let stimulus: [Vec<f32>; 2] =
                std::array::from_fn(|c| (0..PERIOD).map(|i| fixture(i, rate as f32, c)).collect());
            let mut module = CodecPreview::default();
            module.set_param(P_CODEC, codec as f32);
            module.prepare(rate as f32, BLOCK);
            module.set_offline(true);
            let latency = module.latency();
            let mut windows = SECONDS.map(|seconds| {
                let dry_start = seconds * rate;
                let capture_start = dry_start + latency - MARGIN;
                (dry_start, capture_start, [Vec::new(), Vec::new()])
            });
            let mut absolute = 0;
            let mut view = [0.0; VIEW_LEN];
            let mut left = [0.0; BLOCK];
            let mut right = [0.0; BLOCK];
            while absolute < 180 * rate + latency {
                let n = BLOCK.min(180 * rate + latency - absolute);
                for i in 0..n {
                    let slot = (absolute + i) % PERIOD;
                    left[i] = stimulus[0][slot];
                    right[i] = stimulus[1][slot];
                }
                module.process(&mut left[..n], &mut right[..n]);
                module.view(&mut view);
                assert_eq!(
                    view[VIEW_OFFLINE_MISSED_FRAMES], 0.0,
                    "{name} @ {rate} Hz, frame {absolute}"
                );
                for (_, start, samples) in &mut windows {
                    let first = absolute.max(*start);
                    let end = (absolute + n).min(*start + WINDOW + 2 * MARGIN);
                    if first < end {
                        samples[0].extend_from_slice(&left[first - absolute..end - absolute]);
                        samples[1].extend_from_slice(&right[first - absolute..end - absolute]);
                    }
                }
                absolute += n;
            }
            assert_eq!(module.latency(), latency);
            for (dry_start, _, channels) in windows {
                for (c, decoded) in channels.into_iter().enumerate() {
                    assert_eq!(decoded.len(), WINDOW + 2 * MARGIN);
                    let dry: Vec<_> = (dry_start..dry_start + WINDOW + MARGIN)
                        .map(|i| stimulus[c][i % PERIOD])
                        .collect();
                    let (lag, correlation) = best_lag(&dry, &decoded, MARGIN, 0);
                    assert!(lag == 0 && correlation > 0.9, "{name} @ {rate} Hz, frame {dry_start}, channel {c}, lag {lag}, correlation {correlation}");
                }
            }
            eprintln!("{name} at {rate} Hz: 180 s, zero-sample best lag at all four checkpoints, zero missed frames");
        }
    }
}

#[test]
fn offline_latency_padding_drains_the_last_input_frame() {
    for (codec, name) in CODECS.iter().enumerate() {
        if codec == 3 && !aac_here() {
            continue;
        }
        for rate in [44_100, 48_000, 384_000] {
            let mut module = CodecPreview::default();
            module.set_param(P_CODEC, codec as f32);
            module.prepare(rate as f32, 257);
            module.set_offline(true);
            let input_frames = rate / 4;
            let latency = module.latency();
            let input: [Vec<f32>; 2] = std::array::from_fn(|c| {
                (0..input_frames)
                    .map(|i| fixture(i, rate as f32, c))
                    .collect()
            });
            let [mut left, mut right] = input.clone();
            left.resize(input_frames + latency, 0.0);
            right.resize(input_frames + latency, 0.0);
            render(&mut module, &mut left, &mut right);
            let tail_start = input_frames * 3 / 4;
            for (dry, wet) in input.iter().zip([left, right]) {
                let (lag, correlation) =
                    best_lag(&dry[tail_start..], &wet[tail_start..], latency, 0);
                assert!(
                    lag == 0 && correlation > 0.9,
                    "{name} @ {rate}: tail lag {lag}, correlation {correlation}"
                );
            }
        }
    }
}
