//! Mostly a report: what this machine's codecs do. For every codec and bitrate it prints whether
//! the codec is available here and, when it is, how far the decoded signal sits from where the
//! module says it is (0 is right) and how alike the two are.
//!
//!     cargo test --release --locked --test probe -- --nocapture
//!
//! It fails when a codec produces a non-finite sample or stops answering, and when a codec
//! that is NOT available here does anything but pass the delayed input in an offline render
//! (no silence, no missed frames). The alignment requirements of the available codecs are in
//! `contract.rs`; this is for reading what a new machine or a CI runner provides, in
//! particular the system and user-installed AAC codecs.

use codec_preview::*;
use olm_api::Module;
use std::time::Instant;

const RATE: f32 = 48_000.0;
/// How far on either side of the reported latency the decoded signal is looked for.
const SEARCH: usize = 2048;
const SKIP: usize = 4800;
const WINDOW: usize = 4800;

fn fixture(index: usize) -> f32 {
    let t = index as f32 / RATE;
    let mut noise = (index as u32).wrapping_mul(0x9e37_79b9).wrapping_add(1);
    noise ^= noise >> 16;
    noise = noise.wrapping_mul(0x85eb_ca6b);
    noise ^= noise >> 13;
    let broadband = ((noise >> 16) as f32 / 32_768.0 - 1.0) * 0.04;
    broadband
        + [251.0, 743.0, 1327.0, 3109.0, 5693.0]
            .into_iter()
            .zip([0.25, 0.21, 0.17, 0.12, 0.08])
            .map(|(f, a)| a * (t * f * std::f32::consts::TAU).sin())
            .sum::<f32>()
}

/// The lag, in samples against the reported latency, at which the output is most like the input.
fn best_lag(dry: &[f32], out: &[f32], latency: usize) -> (i64, f64) {
    let reference = &dry[SKIP..SKIP + WINDOW];
    let energy: f64 = reference.iter().map(|&d| f64::from(d) * f64::from(d)).sum();
    (-(SEARCH as i64)..=SEARCH as i64)
        .map(|lag| {
            let start = (latency as i64 + lag) as usize + SKIP;
            let (dot, wet) = reference.iter().zip(&out[start..start + WINDOW]).fold((0.0, 0.0), |(dot, wet), (&d, &w)| {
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
    for (codec, name) in CODECS.iter().enumerate() {
        for (bitrate, kbps) in BITRATES_KBPS.iter().enumerate() {
            let mut module = CodecPreview::default();
            module.set_param(P_CODEC, codec as f32);
            module.set_param(P_BITRATE, bitrate as f32);
            module.set_offline(true);
            module.prepare(RATE, 257);
            let latency = module.latency();
            assert!(latency >= SEARCH, "the search window needs a latency of at least {SEARCH}");
            let dry: Vec<f32> = (0..latency + SEARCH + SKIP + WINDOW + 512).map(fixture).collect();
            let (mut left, mut right) = (dry.clone(), dry.clone());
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
            assert!(!stalled, "{name} at {kbps} kb/s stopped answering");
            assert!(left.iter().chain(&right).all(|s| s.is_finite()), "{name} at {kbps} kb/s gave a non-finite sample");
            let available = view[VIEW_AVAILABILITY + codec] != 0.0;
            let (lag, likeness) = best_lag(&dry, &left, latency);
            println!(
                "codec-probe: {name:6} {kbps:3} kb/s  available={}  lag={lag:+5} samples  likeness={likeness:.3}  true-peak={:+.1} dBTP  late={}  missed-frames={}",
                u8::from(available),
                view[VIEW_TRUE_PEAK_DB],
                u8::from(late),
                view[VIEW_OFFLINE_MISSED_FRAMES],
            );
            if !available {
                // "Not available" must mean the delayed input, also in a bounce: never silence.
                assert!(
                    lag == 0 && likeness > 0.999 && view[VIEW_OFFLINE_MISSED_FRAMES] == 0.0,
                    "{name} at {kbps} kb/s is not available here, so the delayed input must pass"
                );
            }
        }
    }
}
