//! Speed table: microseconds per block, instructions and cycles per sample, at 48 kHz (blocks of
//! 64 and 512) and 96 kHz (512), for the idle and heavy presets of the baseline profile. Ignored by
//! default; run with `cargo test --release --test perf_bench -- --ignored --nocapture`.
//! `PERF_ONLY=<text>` keeps the rows whose name contains it, `PERF_SECS` sets the audio length per
//! measurement (default 2 s, best of 3), `PERF_OUT=<file>` also writes the table there.

use olm_api::Module;
use comp_harmonic::*;
use std::time::Instant;

/// Instructions retired and cycles of this process so far (macOS `proc_pid_rusage`, flavor
/// `RUSAGE_INFO_V4`); zeros elsewhere. Stable on a loaded machine, where wall time is not.
#[cfg(target_os = "macos")]
fn counters() -> (u64, u64) {
    extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    }
    // 16 bytes of UUID, then 64-bit fields; ri_instructions and ri_cycles are fields 29 and 30
    let mut buf = [0u64; 64];
    // SAFETY: the buffer is larger than `rusage_info_v4`.
    let ok = unsafe { proc_pid_rusage(std::process::id() as i32, 4, buf.as_mut_ptr()) } == 0;
    if ok {
        (buf[2 + 29], buf[2 + 30])
    } else {
        (0, 0)
    }
}
#[cfg(not(target_os = "macos"))]
fn counters() -> (u64, u64) {
    (0, 0)
}

/// The programme-like signal of the baseline profile (the plug-in's own `dsp_cost` test): a bass
/// tone, a mid tone and noise, with a burst twice a second; the channels differ in their noise.
fn programme(sr: f32, n: usize, mut seed: u32) -> Vec<f32> {
    (0..n)
        .map(|i| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let t = i as f32 / sr;
            let env = if (t * 2.0).fract() < 0.1 { 1.0 } else { 0.35 };
            env * (0.5 * (t * 55.0 * std::f32::consts::TAU).sin() + 0.25 * (t * 1234.0 * std::f32::consts::TAU).sin() + 0.3 * (seed as f32 / u32::MAX as f32 - 0.5))
        })
        .collect()
}

fn rows() -> Vec<(&'static str, Vec<(usize, f32)>)> {
    let h = [(idx::H2, 50.0), (idx::H3, 50.0), (idx::H4, 50.0), (idx::H5, 50.0)];
    let mut heavy = vec![(idx::MODE, 5.0), (idx::THRESHOLD, -30.0), (idx::RATIO, 8.0), (idx::SC_ENABLED, 1.0), (idx::OS_MODE, 3.0), (idx::OS_FILTER, 1.0)];
    heavy.extend(h);
    heavy.extend([(idx::TRANSIENT_ENABLED, 1.0), (idx::TRANSIENT_ATTACK, 50.0), (idx::TRANSIENT_SUSTAIN, -30.0)]);
    heavy.extend([(idx::AUTO_GAIN, 1.0), (idx::AUTO_ATTACK, 1.0), (idx::AUTO_RELEASE, 1.0), (idx::MIX, 80.0)]);
    let mut class_a = vec![(idx::MODE, 0.0), (idx::THRESHOLD, -30.0), (idx::RATIO, 8.0), (idx::OS_MODE, 3.0)];
    class_a.extend(h);
    class_a.extend([(idx::AUTO_ATTACK, 1.0), (idx::AUTO_RELEASE, 1.0)]);
    let idle_lin = vec![(idx::OS_FILTER, 1.0)];
    let fet = vec![(idx::MODE, 4.0), (idx::THRESHOLD, -30.0), (idx::RATIO, 8.0), (idx::OS_MODE, 3.0), (idx::OS_FILTER, 1.0), (idx::MIX, 80.0)];
    vec![("idle", vec![]), ("heavy", heavy), ("class-a 8x", class_a), ("idle lin-phase 2x", idle_lin), ("fet 8x lin mix 80", fet)]
}

/// Best of three: (us per block, instructions per sample, cycles per sample).
fn measure(sets: &[(usize, f32)], rate: f32, block: usize, secs: f64) -> (f64, f64, f64) {
    let n = ((rate as f64 * secs) as usize / block).max(1) * block;
    let src_l = programme(rate, n, 0x2545_f491);
    let src_r = programme(rate, n, 0x1b87_3593);
    let mut best = (f64::INFINITY, 0.0, 0.0);
    for _ in 0..3 {
        let mut m = HarmonicCompressor::default();
        for (i, v) in sets {
            m.set_param(*i, *v);
        }
        m.prepare(rate, block);
        let (mut l, mut r) = (src_l.clone(), src_r.clone());
        for (a, b) in l[..n / 4].chunks_mut(block).zip(r[..n / 4].chunks_mut(block)) {
            m.process(a, b);
        }
        let (mut l, mut r) = (src_l.clone(), src_r.clone());
        let c0 = counters();
        let t = Instant::now();
        for (a, b) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
            m.process(a, b);
        }
        let us = t.elapsed().as_secs_f64() * 1e6 / (n / block) as f64;
        let c1 = counters();
        if us < best.0 {
            best = (us, (c1.0 - c0.0) as f64 / n as f64, (c1.1 - c0.1) as f64 / n as f64);
        }
        std::hint::black_box(&l);
    }
    best
}

#[test]
#[ignore]
fn speed_table() {
    let only = std::env::var("PERF_ONLY").unwrap_or_default();
    let secs: f64 = std::env::var("PERF_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let mut text = String::from("row | config | us/block | instr/sample | cycles/sample | IPC\n");
    for (name, sets) in rows() {
        if !name.contains(only.as_str()) {
            continue;
        }
        for (rate, block) in [(48_000.0f32, 64usize), (48_000.0, 512), (96_000.0, 512)] {
            let (us, ins, cyc) = measure(&sets, rate, block, secs);
            let ipc = if cyc > 0.0 { ins / cyc } else { 0.0 };
            let line = format!("{name} | {}k/{block} | {us:.2} | {ins:.0} | {cyc:.0} | {ipc:.2}\n", rate as u32 / 1000);
            print!("{line}");
            text.push_str(&line);
        }
    }
    if let Ok(path) = std::env::var("PERF_OUT") {
        std::fs::write(path, text).expect("write table");
    }
}

/// Instructions and cycles per call of `f`, run `reps` times (best of three).
fn per_call(reps: usize, mut f: impl FnMut()) -> (f64, f64) {
    let mut best = (0.0, f64::INFINITY);
    for _ in 0..3 {
        let c0 = counters();
        for _ in 0..reps {
            f();
        }
        let c1 = counters();
        let (i, c) = ((c1.0 - c0.0) as f64 / reps as f64, (c1.1 - c0.1) as f64 / reps as f64);
        if c < best.1 {
            best = (i, c);
        }
    }
    best
}

/// Per-stage cost at 48 kHz in blocks of 512, per input sample (both channels): each mode's gain
/// computer alone at 8x (its sample-to-sample recurrence is the floor of every 8x row), the
/// harmonic stage at 8x, each oversampler up plus down, the transient designer and the loudness
/// matcher. Run with `cargo test --release --test perf_bench stage_profile -- --ignored --nocapture`.
#[test]
#[ignore]
fn stage_profile() {
    use comp_harmonic::dynamics::{LoudnessMatcher, TransientDesigner};
    use comp_harmonic::harmonics::Harmonics;
    use comp_harmonic::modes::Modes;
    use comp_harmonic::resampler::{Multirate, OsFilter, OsMode};
    let (rate, block) = (48_000.0f32, 512usize);
    let secs: f64 = std::env::var("PERF_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let blocks = ((rate as f64 * secs) as usize / block).max(1);
    let src_l = programme(rate * 8.0, block * 8, 0x2545_f491);
    let src_r = programme(rate * 8.0, block * 8, 0x1b87_3593);
    let mut text = String::from("stage | instr/sample | cycles/sample | IPC\n");
    let mut row = |name: String, (i, c): (f64, f64), per: f64| {
        let (i, c) = (i / per, c / per);
        let line = format!("{name} | {i:.0} | {c:.0} | {:.2}\n", if c > 0.0 { i / c } else { 0.0 });
        print!("{line}");
        text.push_str(&line);
    };
    let n = block as f64;
    for (auto, label) in [(false, ""), (true, " auto")] {
        for mode in Mode::ALL {
            let p = CompParams { threshold_db: -30.0, ratio: 8.0, auto_attack: auto, auto_release: auto, ..CompParams::default() };
            let mut m = Modes::default();
            m.prepare(rate as f64 * 8.0);
            m.update(mode, &p);
            let det: Vec<f32> = src_l.iter().zip(&src_r).map(|(a, b)| a.abs().max(b.abs())).collect();
            let mut out = vec![0.0f32; det.len()];
            let r = per_call(blocks, || {
                for (d, o) in det.chunks(64).zip(out.chunks_mut(64)) {
                    m.process_block(mode, d, o);
                }
                std::hint::black_box(&out);
            });
            row(format!("mode {}{label} 8x", mode.label()), r, n);
        }
    }
    let mut h = Harmonics::default();
    h.prepare(rate as f64 * 8.0);
    h.set_amounts(0.5, 0.5, 0.5, 0.5);
    let (mut l, mut r) = (src_l.clone(), src_r.clone());
    let res = per_call(blocks, || {
        l.copy_from_slice(&src_l);
        r.copy_from_slice(&src_r);
        for (c, ch) in [(&mut l, 0), (&mut r, 1)] {
            for part in c.chunks_mut(comp_harmonic::harmonics::CHUNK) {
                h.run_block(part, ch);
            }
        }
    });
    row("harmonics 8x (incl. copy)".into(), res, n);
    for filter in [OsFilter::MinPhase, OsFilter::LinPhase] {
        for mode in [OsMode::X2, OsMode::X4, OsMode::X8] {
            let mut mr = Multirate::new(block);
            mr.set_config(mode, filter);
            let (mut l, mut r) = (src_l[..block].to_vec(), src_r[..block].to_vec());
            let res = per_call(blocks, || {
                mr.upsample(&l, &r);
                mr.downsample(&mut l, &mut r);
            });
            row(format!("oversampler {mode:?} {filter:?} up+down"), res, n);
        }
    }
    let mut t = TransientDesigner::default();
    t.prepare(rate as f64);
    let (mut l, mut r) = (src_l[..block].to_vec(), src_r[..block].to_vec());
    row("transient on".into(), per_call(blocks, || { std::hint::black_box(t.process(&mut l, &mut r, true, 50.0, -30.0, 10.0)); }), n);
    row("transient off".into(), per_call(blocks, || { std::hint::black_box(t.process(&mut l, &mut r, false, 0.0, 0.0, 10.0)); }), n);
    let mut lm = LoudnessMatcher::default();
    lm.prepare(rate as f64);
    let (l, r) = (src_l[..block].to_vec(), src_r[..block].to_vec());
    row("loudness matcher".into(), per_call(blocks, || lm.process([&l, &r], [&l, &r], block)), n);
    if let Ok(path) = std::env::var("PERF_OUT") {
        std::fs::write(path, text).expect("write table");
    }
}
