//! Speed table: microseconds per block, cycles and instructions per stereo sample of the idle
//! (default) and the heavy preset on the programme signal, at 48 kHz (blocks of 64 and 512) and
//! 96 kHz (512). Ignored by default; run with
//! `cargo test --release --test perf_bench -- --ignored --nocapture --test-threads=1`.

mod perf_common;
use comp_bands::*;
use perf_common::*;

#[test]
#[ignore]
fn speed_table() {
    perf_common::speed_table::<BandCompressor>("comp-bands", &[("idle", Vec::new(), 1.0), ("heavy", heavy(), 1.0), ("idle quiet", Vec::new(), 0.1), ("heavy quiet", heavy(), 0.01)]);
}

/// Parameter automation: band thresholds written before every block (1 or 4 per block of 32,
/// 4 per block of 64 and of 512), idle preset, programme signal, 48 kHz.
/// `cargo test --release --test perf_bench -- --ignored --nocapture --test-threads=1 automation_table`.
#[test]
#[ignore]
fn automation_table() {
    let thr = |b: usize| band_param(b, B_THRESHOLD);
    let four = vec![thr(0), thr(1), thr(2), thr(3)];
    perf_common::automation_table::<BandCompressor>(
        "comp-bands",
        &[
            ("auto 1 threshold", vec![thr(2)], 48_000.0, 32),
            ("auto 4 thresholds", four.clone(), 48_000.0, 32),
            ("auto 4 thresholds", four.clone(), 48_000.0, 64),
            ("auto 4 thresholds", four, 48_000.0, 512),
        ],
    );
}

/// What the parts cost, read through the module itself: cycles and instructions per stereo
/// sample at 48 kHz / 512 of settings that switch one part on or off, and of the maths library
/// calls the audio path makes.
/// `cargo test --release --test perf_bench -- --ignored --nocapture --test-threads=1 stage_table`.
#[test]
#[ignore]
fn stage_table() {
    use std::hint::black_box;
    let mut text = String::from("stage | cycles | instructions\n");
    print!("{text}");
    let limiter = join(&[&[(P_BAND_LIMITER, 1.0)], &all_bands(B_CEILING, -18.0)]);
    let rows: Vec<(&str, Vec<(usize, f32)>)> = vec![
        ("module, defaults (per stereo sample)", Vec::new()),
        ("module, every band bypassed", all_bands(B_BYPASS, 1.0)),
        ("module, thresholds +20 dB (nothing reduces)", all_bands(B_THRESHOLD, 20.0)),
        ("module, peak detector", vec![(P_DETECTOR, 0.0)]),
        ("module, crest detector", vec![(P_DETECTOR, 4.0)]),
        ("module, Parallel", vec![(P_MODE, MODE_PARALLEL)]),
        ("module, Parallel Unlinked", vec![(P_MODE, MODE_PARALLEL_UNLINKED)]),
        ("module, Low-Level Lift", vec![(P_MODE, MODE_LIFT)]),
        ("module, Low-Level Lift with Floor Guard", vec![(P_MODE, MODE_LIFT), (P_FLOOR_GUARD_RATIO, 4.0)]),
        ("module, band limiter on", limiter.clone()),
        ("module, heavy preset", heavy()),
        ("module, heavy preset without the band limiter", join(&[&heavy(), &[(P_BAND_LIMITER, 0.0)]])),
    ];
    for (name, sets) in rows {
        let c = measure::<BandCompressor>(&sets, 48_000.0, 512, 1.0, 1.0);
        let line = format!("{name} | {:.1} | {:.1}\n", c.cycles, c.instructions);
        print!("{line}");
        text.push_str(&line);
    }
    const N: usize = 1 << 16;
    let x = programme(48_000.0, N, 0x2545_f491, 1.0);
    let lev: Vec<f32> = x.iter().map(|v| v * v + 1.0e-30).collect();
    stage(&mut text, "system ln, single precision (per call)", N as f64, || {
        let mut s = 0.0f32;
        for v in &lev {
            s += black_box(*v).ln();
        }
        black_box(s);
    });
    stage(&mut text, "system exp, single precision (per call)", N as f64, || {
        let mut s = 0.0f32;
        for v in &x {
            s += black_box(*v).exp();
        }
        black_box(s);
    });
    stage(&mut text, "system log10, single precision (per call)", N as f64, || {
        let mut s = 0.0f32;
        for v in &lev {
            s += black_box(*v).log10();
        }
        black_box(s);
    });
    stage_done(&text);
}
