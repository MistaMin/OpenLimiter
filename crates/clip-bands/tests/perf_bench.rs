//! Speed table: microseconds per block for the crossover kinds, band counts, anti-aliasing,
//! oversampling and Zero Latency modes, output ceiling on and off, at 48 kHz (blocks of 64 and
//! 512) and 96 kHz (512). Ignored by default; run with
//! `cargo test --release --test perf_bench -- --ignored --nocapture`.
//! `PERF_ONLY=<text>` keeps the rows whose name contains it, `PERF_SECS` sets the audio length
//! per measurement (default 2 s, best of 3), `PERF_OUT=<file>` also writes the table there.

use clip_bands::*;
use olm_api::Module;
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

fn noise(n: usize, seed: u64) -> Vec<f32> {
    let mut s = seed | 1;
    (0..n)
        .map(|i| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let w = (s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
            (0.3 * w + 0.3 * (i as f64 * 0.0131).sin()) as f32
        })
        .collect()
}

/// A row: its name, whether it is in the short list, and its parameter writes.
type Row = (String, bool, Vec<(usize, f32)>);

fn rows() -> Vec<Row> {
    let hot = |extra: &[(usize, f32)]| {
        let mut s = vec![(P_ALL_DRIVE, 9.0)];
        s.extend_from_slice(extra);
        s
    };
    vec![
        ("min-phase 1 band".into(), false, hot(&[(P_BAND_COUNT, 0.0)])),
        ("min-phase 4 bands".into(), false, hot(&[])),
        ("min-phase 6 bands".into(), false, hot(&[(P_BAND_COUNT, 5.0)])),
        ("min-phase 6 bands 48 dB".into(), false, hot(&[(P_BAND_COUNT, 5.0), (P_XOVER_SLOPE, 2.0)])),
        ("linear-phase 1 band".into(), true, hot(&[(P_BAND_COUNT, 0.0)])),
        ("linear-phase 6 bands".into(), true, hot(&[(P_BAND_COUNT, 5.0)])),
        ("6 bands adaptive ADAA".into(), false, hot(&[(P_BAND_COUNT, 5.0), (P_AA, 1.0)])),
        ("6 bands no ADAA".into(), false, hot(&[(P_BAND_COUNT, 5.0), (P_AA, 2.0)])),
        ("6 bands 4x".into(), false, hot(&[(P_BAND_COUNT, 5.0), (P_OVERSAMPLING, 1.0)])),
        ("6 bands 8x".into(), false, hot(&[(P_BAND_COUNT, 5.0), (P_OVERSAMPLING, 2.0)])),
        ("6 bands zero latency".into(), false, hot(&[(P_BAND_COUNT, 5.0), (P_ZERO_LATENCY, 1.0)])),
        ("6 bands ceiling off".into(), false, hot(&[(P_BAND_COUNT, 5.0), (P_OUT_CEILING_ON, 0.0)])),
        ("6 bands Ghost".into(), false, hot(&[(P_BAND_COUNT, 5.0), (P_ALGORITHM, 2.0)])),
        ("6 bands Magnet".into(), false, hot(&[(P_BAND_COUNT, 5.0), (P_ALGORITHM, 4.0)])),
        ("1 band Ember 4x adaptive".into(), false, hot(&[(P_BAND_COUNT, 0.0), (P_ALGORITHM, 3.0), (P_OVERSAMPLING, 1.0), (P_AA, 1.0)])),
    ]
}

fn measure(linear: bool, sets: &[(usize, f32)], rate: f32, block: usize, secs: f64) -> (f64, f64, f64) {
    let n = ((rate as f64 * secs) as usize / block).max(1) * block;
    let src_l = noise(n, 91);
    let src_r = noise(n, 92);
    let mut best = (f64::INFINITY, 0.0, 0.0);
    for _ in 0..3 {
        let mut m = ClipBands::default();
        for (i, v) in sets {
            m.set_param(*i, *v);
        }
        m.set_linear_phase(linear);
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
    let mut text = String::from("row | 48k/64 us | 48k/512 us | 96k/512 us | 48k/512 instructions, cycles per sample\n");
    for (name, linear, sets) in rows() {
        if !name.contains(only.as_str()) {
            continue;
        }
        let a = measure(linear, &sets, 48_000.0, 64, secs);
        let b = measure(linear, &sets, 48_000.0, 512, secs);
        let c = measure(linear, &sets, 96_000.0, 512, secs);
        let (a, b, c) = (a.0, b, c.0);
        let line = format!("{name} | {a:.2} | {:.2} | {c:.2} | {:.0}, {:.0}\n", b.0, b.1, b.2);
        print!("{line}");
        text.push_str(&line);
    }
    if let Ok(path) = std::env::var("PERF_OUT") {
        std::fs::write(path, text).expect("write table");
    }
}
