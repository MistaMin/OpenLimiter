//! Speed table: microseconds per block, cycles and instructions per stereo sample of the idle
//! (default) and the heavy preset on the programme signal, at 48 kHz (blocks of 64 and 512) and
//! 96 kHz (512). Ignored by default; run with
//! `cargo test --release --test perf_bench -- --ignored --nocapture --test-threads=1`.

mod perf_common;
use comp_sone::*;
use perf_common::*;

#[test]
#[ignore]
fn speed_table() {
    perf_common::speed_table::<DualSone>("comp-sone", &[("idle", Vec::new(), 1.0), ("heavy", heavy(), 1.0), ("idle quiet", Vec::new(), 0.01), ("heavy quiet", heavy(), 0.01)]);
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
    let rows: Vec<(&str, Vec<(usize, f32)>)> = vec![
        ("module, defaults (per stereo sample)", Vec::new()),
        ("module, fast engine off", vec![(idx::FAST_ON, 0.0)]),
        ("module, slow engine off", vec![(idx::SLOW_ON, 0.0)]),
        ("module, both engines off", vec![(idx::SLOW_ON, 0.0), (idx::FAST_ON, 0.0)]),
        ("module, flat detector", vec![(idx::DETECTOR, 1.0)]),
        ("module, auto gain", vec![(idx::AUTO_GAIN, 1.0)]),
        ("module, delta", vec![(idx::DELTA, 1.0)]),
        ("module, Mix mode", vec![(idx::MODE, 3.0)]),
        ("module, heavy preset", heavy()),
        ("module, heavy preset without auto gain", join(&[&heavy(), &[(idx::AUTO_GAIN, 0.0)]])),
    ];
    for (name, sets) in rows {
        let c = measure::<DualSone>(&sets, 48_000.0, 512, 1.0, 1.0);
        let line = format!("{name} | {:.1} | {:.1}\n", c.cycles, c.instructions);
        print!("{line}");
        text.push_str(&line);
    }
    const N: usize = 1 << 16;
    let x = programme(48_000.0, N, 0x2545_f491, 1.0);
    let lev: Vec<f64> = x.iter().map(|v| (*v as f64) * (*v as f64) + 1.0e-20).collect();
    let db: Vec<f64> = x.iter().map(|v| -(v.abs() as f64) * 12.0).collect();
    stage(&mut text, "system log10, double precision (per call)", N as f64, || {
        let mut s = 0.0f64;
        for v in &lev {
            s += black_box(*v).log10();
        }
        black_box(s);
    });
    stage(&mut text, "system 10^x, double precision (per call)", N as f64, || {
        let mut s = 0.0f64;
        for v in &db {
            s += 10.0f64.powf(0.1 * black_box(*v));
        }
        black_box(s);
    });
    stage(&mut text, "system 10^x, single precision (per call)", N as f64, || {
        let mut s = 0.0f32;
        for v in &db {
            s += 10.0f32.powf(black_box(*v as f32) * 0.05);
        }
        black_box(s);
    });
    stage_done(&text);
}
