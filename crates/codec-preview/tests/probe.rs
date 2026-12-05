//! Mostly a report: what this machine's codecs do. For every codec and bitrate it prints whether
//! the codec is available here and, when it is, how far the decoded signal sits from where the
//! module says it is (0 is right) and how alike the two are.
//!
//!     cargo test --release --locked --test probe -- --nocapture
//!
//! It fails when a codec produces a non-finite sample or stops answering, when an available cell
//! does not sit at lag 0, and when a codec that is NOT available here does anything but pass the
//! exact delayed input on both channels (no silence, no missed frames). The alignment requirements
//! of the available codecs are in `contract.rs`; this is for reading what a new machine or a CI
//! runner provides, in particular the system and user-installed AAC codecs.
//!
//! The alignment fixture is deliberately low-band and stereo. A low bit rate changes the phase of
//! high-frequency content enough to move a waveform correlation maximum by a sample or two; that is
//! the codec, not the priming delay. The low-band fixture gives the queried delay a clean edge, and
//! the contract's envelope/spectrum sweep covers the content dependence separately.

use codec_preview::*;
use olm_api::Module;
use std::time::Instant;

const RATE: f32 = 48_000.0;
/// How far on either side of the reported latency the decoded signal is looked for.
const SEARCH: usize = 2048;
const SKIP: usize = 4800;
const WINDOW: usize = 4800;

fn fixture(index: usize, channel: usize) -> f32 {
    let t = index as f32 / RATE;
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

/// The lag, in samples against the reported latency, at which the output is most like the input in
/// one window.
fn best_lag(dry: &[f32], out: &[f32], latency: usize, skip: usize, window: usize) -> (i64, f64) {
    let reference = &dry[skip..skip + window];
    let energy: f64 = reference.iter().map(|&d| f64::from(d) * f64::from(d)).sum();
    (-(SEARCH as i64)..=SEARCH as i64)
        .map(|lag| {
            let start = (latency as i64 + lag) as usize + skip;
            let (dot, wet) = reference.iter().zip(&out[start..start + window]).fold((0.0, 0.0), |(dot, wet), (&d, &w)| {
                let (d, w) = (f64::from(d), f64::from(w));
                (dot + d * w, wet + w * w)
            });
            (lag, if wet > 0.0 { dot / (energy * wet).sqrt() } else { 0.0 })
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((0, 0.0))
}

#[test]
fn report_what_this_machine_provides() {
    println!("codec-probe: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    // Print every row first; judge only after the table, so a failing cell still shows the rest.
    let mut errors = Vec::new();
    let mut startup_printed = false;
    for (codec, name) in CODECS.iter().enumerate() {
        for (bitrate, kbps) in BITRATES_KBPS.iter().enumerate() {
            let mut module = CodecPreview::default();
            module.set_param(P_CODEC, codec as f32);
            module.set_param(P_BITRATE, bitrate as f32);
            module.set_offline(true);
            module.prepare(RATE, 257);
            let latency = module.latency();
            assert!(latency >= SEARCH, "the search window needs a latency of at least {SEARCH}");
            let length = latency + SEARCH + SKIP + WINDOW + 512;
            let dry: [Vec<f32>; 2] = std::array::from_fn(|channel| (0..length).map(|i| fixture(i, channel)).collect());
            let (mut left, mut right) = (dry[0].clone(), dry[1].clone());
            let mut view = [0.0; VIEW_LEN];
            let (mut late, mut stalled) = (false, false);
            for (l, r) in left.chunks_mut(257).zip(right.chunks_mut(257)) {
                let started = Instant::now();
                module.process(l, r);
                module.view(&mut view);
                late |= view[VIEW_WORKER_LATE] != 0.0;
                // Offline rendering waits for the codec; a block that takes seconds means it stopped answering.
                if started.elapsed().as_secs_f32() > 2.0 {
                    stalled = true;
                    break;
                }
            }
            let available = view[VIEW_AVAILABILITY + codec] != 0.0 && view[VIEW_RATE_AVAILABILITY + bitrate] != 0.0;
            let report = probe_report();
            if !startup_printed {
                if let Some(r) = &report {
                    if let Some(ms) = r.startup_ms {
                        println!("codec-probe: start-up: first selected cell known in {ms:.1} ms, stage={:?}", r.stage);
                        startup_printed = true;
                    }
                }
            }
            let timing = if *name == "AAC" {
                report.map_or_else(String::new, |r| format!(
                    "  known_in={:.1}ms stage={:?} decoded={} frames in {:.1}ms",
                    r.elapsed_ms, r.stage, r.decoded_frames, r.decode_ms
                ))
            } else {
                String::new()
            };
            let mut measured = Vec::new();
            if !stalled && available {
                for (channel, out) in [&left, &right].into_iter().enumerate() {
                    for (skip, window) in [(SKIP, WINDOW), (SKIP + WINDOW / 2, WINDOW / 2)] {
                        let (lag, likeness) = best_lag(&dry[channel], out, latency, skip, window);
                        measured.push((channel, skip, lag, likeness));
                    }
                }
            }
            let (lag, likeness) = measured.first().map_or((0, 0.0), |m| (m.2, m.3));
            if stalled {
                let readback = if *name == "AAC" { format!("  readback={}", aac_rate_readback()) } else { String::new() };
                println!(
                    "codec-probe: {name:6} {kbps:3} kb/s  available=?  STALLED{readback}{timing}  codec_avail={} rate_known={} rate_avail={}",
                    view[VIEW_AVAILABILITY + codec],
                    view[VIEW_RATE_KNOWN + bitrate],
                    view[VIEW_RATE_AVAILABILITY + bitrate],
                );
            } else {
                let readback = if *name == "AAC" { format!("  readback={}", aac_rate_readback()) } else { String::new() };
                println!(
                    "codec-probe: {name:6} {kbps:3} kb/s  available={}  lag={lag:+5} samples  likeness={likeness:.3}  true-peak={:+.1} dBTP  late={}  missed-frames={}{readback}{timing}",
                    u8::from(available),
                    view[VIEW_TRUE_PEAK_DB],
                    u8::from(late),
                    view[VIEW_OFFLINE_MISSED_FRAMES],
                );
            }
            if stalled {
                errors.push(format!("{name} at {kbps} kb/s stopped answering"));
                continue;
            }
            if !left.iter().chain(&right).all(|s| s.is_finite()) {
                errors.push(format!("{name} at {kbps} kb/s gave a non-finite sample"));
                continue;
            }
            if view[VIEW_OFFLINE_MISSED_FRAMES] != 0.0 {
                errors.push(format!("{name} at {kbps} kb/s missed {} frames", view[VIEW_OFFLINE_MISSED_FRAMES]));
            }
            if available {
                for (channel, _, lag, likeness) in measured {
                    if lag != 0 {
                        errors.push(format!("{name} at {kbps} kb/s channel {channel}: lag {lag} ({likeness:.3})"));
                    }
                }
                if late {
                    errors.push(format!("{name} at {kbps} kb/s reported a late worker"));
                }
            } else {
                // "Not available" must mean the exact delayed input, also in a bounce: never silence.
                if !left[..latency].iter().chain(&right[..latency]).all(|&s| s == 0.0) {
                    errors.push(format!("{name} at {kbps} kb/s starts with audio"));
                }
                for i in latency..left.len() {
                    if left[i] != dry[0][i - latency] {
                        errors.push(format!("{name} at {kbps} kb/s left is not delayed dry at {i}"));
                        break;
                    }
                    if right[i] != dry[1][i - latency] {
                        errors.push(format!("{name} at {kbps} kb/s right is not delayed dry at {i}"));
                        break;
                    }
                }
            }
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}
