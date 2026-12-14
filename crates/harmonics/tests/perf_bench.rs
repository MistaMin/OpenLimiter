//! Speed table: microseconds per block, instructions and cycles per sample, at 48 kHz (blocks of
//! 64 and 512) and 96 kHz (512), for the idle and heavy presets of the baseline profile. Ignored by
//! default; run with `cargo test --release --test perf_bench -- --ignored --nocapture`.
//! `PERF_ONLY=<text>` keeps the rows whose name contains it, `PERF_SECS` sets the audio length per
//! measurement (default 2 s, best of 3), `PERF_OUT=<file>` also writes the table there.
//! `PERF_VIEW=1` also reads `view()` after every block, as the plug-in does for a watched slot.

use olm_api::Module;
use harmonics::*;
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
    let max = [(P_H2, H_MAX_DB), (P_H3, H_MAX_DB), (P_H4, H_MAX_DB), (P_H5, H_MAX_DB)];
    let mut heavy = vec![(P_FAMILY, TAPE as f32), (P_ANTI_ALIAS, AA_OS4 as f32), (P_DRIVE, 12.0), (P_BIAS, 30.0)];
    heavy.extend([(P_SRC_LOW, 100.0), (P_SRC_HIGH, 8000.0), (P_HARM_LOW, 100.0), (P_HARM_HIGH, 16000.0), (P_CHANNELS, CH_MID_SIDE as f32)]);
    heavy.extend(max);
    let mut adaa2 = vec![(P_ANTI_ALIAS, AA_ADAA2 as f32), (P_DRIVE, 12.0)];
    adaa2.extend(max);
    let mut os2 = heavy.clone();
    os2.push((P_ANTI_ALIAS, AA_OS2 as f32));
    vec![("idle", vec![]), ("heavy", heavy), ("adaa2", adaa2), ("heavy 2x", os2)]
}

/// Best of three: (us per block, instructions per sample, cycles per sample).
fn measure(sets: &[(usize, f32)], rate: f32, block: usize, secs: f64) -> (f64, f64, f64) {
    let n = ((rate as f64 * secs) as usize / block).max(1) * block;
    let src_l = programme(rate, n, 0x2545_f491);
    let src_r = programme(rate, n, 0x1b87_3593);
    let view = std::env::var_os("PERF_VIEW").is_some();
    let mut shown = [0.0f32; 16];
    let mut best = (f64::INFINITY, 0.0, 0.0);
    for _ in 0..3 {
        let mut m = Harmonics::default();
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
            if view {
                std::hint::black_box(m.view(&mut shown));
            }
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
