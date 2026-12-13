//! Release micro-benchmark of the Dynamic EQ (ignored by default):
//! `cargo test --release --test perf_bench -- --ignored --nocapture --test-threads=1`.
//! Median and mean wall time per block, and the process's retired instructions and cycles
//! per sample (macOS `proc_pid_rusage`), at 48 kHz / 64, 48 kHz / 512 and 96 kHz / 512, on the
//! plug-in's cost programme. `PERF_BENCH_SECONDS` sets the timed audio length (default 2 s),
//! `PERF_BENCH_FILTER` picks rows.

#![allow(dead_code)]

use eq_dynamic::DynamicEq;
use olm_api::Module;

// ---------------------------------------------------------------- module renders

fn set(m: &mut DynamicEq, id: &str, v: f32) {
    let i = DynamicEq::param_index(id).unwrap_or_else(|| panic!("unknown {id}"));
    m.set_param(i, v);
}

/// A preset is a list of parameter settings; `{b}` in an id is every band 1..=32.
fn apply(m: &mut DynamicEq, preset: &[(&str, f32)]) {
    for &(id, v) in preset {
        if id.contains("{b}") {
            for b in 1..=32 {
                set(m, &id.replace("{b}", &b.to_string()), v);
            }
        } else {
            set(m, id, v);
        }
    }
}

const HEAVY: [(&str, f32); 10] = [
    ("b{b}On", 1.0),
    ("b{b}Gain", 3.0),
    ("b{b}Dyn", 1.0),
    ("b{b}Thresh", -40.0),
    ("b{b}Range", -12.0),
    ("b{b}Lookahead", 5.0),
    ("b{b}Transient", 50.0),
    ("lookaheadOn", 1.0),
    ("lookaheadMs", 5.0),
    ("b{b}Q", 1.0),
];

fn preset(name: &str) -> Vec<(&'static str, f32)> {
    let mut p: Vec<(&'static str, f32)> = Vec::new();
    match name {
        "idle" => {}
        "heavy" => p.extend_from_slice(&HEAVY),
        "relative" => {
            p.extend_from_slice(&HEAVY[..5]);
            p.extend_from_slice(&[("b{b}Relative", 60.0), ("b{b}RelFree", 1.0), ("b{b}RelFreq", 2500.0), ("b{b}RelQ", 0.8)]);
            // Every third band compares against the broadband level instead.
            for id in ["b3RelFree", "b6RelFree", "b9RelFree", "b12RelFree", "b15RelFree", "b18RelFree", "b21RelFree", "b24RelFree", "b27RelFree", "b30RelFree"] {
                p.push((id, 0.0));
            }
            p.extend_from_slice(&[("b2RelSource", 1.0), ("b4RelSource", 2.0), ("b5RelSource", 3.0), ("b7RelSource", 4.0)]);
        }
        "auto" => {
            p.extend_from_slice(&HEAVY[..5]);
            p.extend_from_slice(&[("b{b}Auto", 1.0), ("b{b}Knee", 6.0)]);
        }
        "modern" => {
            p.extend_from_slice(&HEAVY[..5]);
            p.extend_from_slice(&[
                ("b{b}BelowOn", 1.0),
                ("b{b}BelowRange", 6.0),
                ("b{b}BelowRatio", 0.5),
                ("b{b}AboveOn", 1.0),
                ("b{b}AboveRange", -9.0),
                ("b{b}AboveRatio", 0.8),
                ("b{b}Knee", 4.0),
                ("b{b}Thresh", -30.0),
            ]);
        }
        "classic" => {
            p.extend_from_slice(&HEAVY[..5]);
            p.extend_from_slice(&[("b{b}Action", 1.0), ("b{b}Range", 9.0), ("b{b}Knee", 3.0), ("b{b}Attack", 2.0), ("b{b}Release", 60.0)]);
            p.extend_from_slice(&[("b2Placement", 1.0), ("b3Placement", 2.0), ("b4Placement", 3.0), ("b5Placement", 4.0), ("b6Placement", 5.0)]);
            p.extend_from_slice(&[("b7Source", 1.0), ("b8Source", 2.0), ("b9Source", 3.0), ("b10Source", 4.0), ("b11DetLink", 0.0), ("b11DetFreq", 300.0), ("b11DetQ", 3.0)]);
            p.extend_from_slice(&[("b12Pan", 50.0), ("b13Type", 1.0), ("b14Type", 2.0), ("b15Solo", 0.0)]);
        }
        "keyed" => {
            p.extend_from_slice(&HEAVY[..5]);
            p.extend_from_slice(&[("b{b}Source", 5.0), ("b2RelSource", 5.0), ("b2Relative", 50.0), ("b3Source", 0.0)]);
        }
        _ => panic!("unknown preset {name}"),
    }
    p
}

fn moves(name: &str) -> Vec<(&'static str, f32)> {
    match name {
        "idle" => vec![("b1Gain", 4.0), ("b2Freq", 300.0), ("b3On", 0.0), ("b4On", 1.0), ("b4Dyn", 1.0), ("b4Thresh", -50.0)],
        _ => vec![("b1Gain", -3.0), ("b2Freq", 900.0), ("b3Q", 0.7), ("b4On", 0.0), ("b5Thresh", -20.0), ("b6Dyn", 0.0), ("lookaheadOn", 0.0), ("b{b}Lookahead", 0.0)],
    }
}

// ---------------------------------------------------------------- timing

#[cfg(target_os = "macos")]
mod counters {
    extern "C" {
        // libproc: rusage_info_v4 (flavor 4) holds ri_instructions and ri_cycles.
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    }
    /// Retired instructions and cycles of this process so far.
    pub fn read() -> Option<(u64, u64)> {
        let mut buf = [0u64; 64];
        // SAFETY: the buffer is larger than rusage_info_v4 (296 bytes).
        let rc = unsafe { proc_pid_rusage(std::process::id() as i32, 4, buf.as_mut_ptr()) };
        if rc != 0 {
            return None;
        }
        // 16 bytes of uuid, then 64-bit fields; ri_instructions is field 29, ri_cycles 30.
        Some((buf[2 + 29], buf[2 + 30]))
    }
}

#[cfg(not(target_os = "macos"))]
mod counters {
    pub fn read() -> Option<(u64, u64)> {
        None
    }
}

/// The plug-in's cost programme: 55 Hz + 1234 Hz + noise, a burst twice a second, the two
/// channels differing in their noise.
fn programme(n: usize, seed: u64, sr: f64) -> Vec<f32> {
    let mut s = seed | 1;
    (0..n)
        .map(|i| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let noise = (s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
            let t = i as f64 / sr;
            let burst = if (t * 2.0).fract() < 0.05 { 2.8 } else { 1.0 };
            (burst * (0.25 * (2.0 * std::f64::consts::PI * 55.0 * t).sin() + 0.12 * (2.0 * std::f64::consts::PI * 1234.0 * t).sin() + 0.05 * noise)) as f32
        })
        .collect()
}

struct Row {
    median_us: f64,
    mean_us: f64,
    cycles_per_sample: f64,
    instr_per_sample: f64,
}

/// Times `blocks_n` blocks of `block` samples after `warm` blocks; per-block wall time, and the
/// process's retired instructions and cycles over the timed run, per sample.
fn time_blocks(process: &mut dyn FnMut(&mut [f32], &mut [f32]), sr: f64, block: usize, warm: usize, blocks_n: usize) -> Row {
    let total = (warm + blocks_n) * block;
    let x = programme(total, 0x0005_eed1, sr);
    let y = programme(total, 0x0005_eed2, sr);
    let (mut l, mut r) = (vec![0.0f32; block], vec![0.0f32; block]);
    for b in 0..warm {
        l.copy_from_slice(&x[b * block..(b + 1) * block]);
        r.copy_from_slice(&y[b * block..(b + 1) * block]);
        process(&mut l, &mut r);
    }
    let mut times = Vec::with_capacity(blocks_n);
    let before = counters::read();
    for b in warm..warm + blocks_n {
        l.copy_from_slice(&x[b * block..(b + 1) * block]);
        r.copy_from_slice(&y[b * block..(b + 1) * block]);
        let t = std::time::Instant::now();
        process(&mut l, &mut r);
        times.push(t.elapsed().as_secs_f64() * 1.0e6);
        std::hint::black_box(&l);
    }
    let after = counters::read();
    let samples = (blocks_n * block) as f64;
    let (instr, cycles) = match (before, after) {
        (Some(a), Some(b)) => ((b.0 - a.0) as f64 / samples, (b.1 - a.1) as f64 / samples),
        _ => (f64::NAN, f64::NAN),
    };
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Row { median_us: times[times.len() / 2], mean_us: mean, cycles_per_sample: cycles, instr_per_sample: instr }
}

/// Best of `passes` runs (lowest median), as the baseline profile did.
fn best(passes: usize, mut run: impl FnMut() -> Row) -> Row {
    let mut out = run();
    for _ in 1..passes {
        let r = run();
        if r.median_us < out.median_us {
            out = r;
        }
    }
    out
}

fn seconds() -> f64 {
    std::env::var("PERF_BENCH_SECONDS").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0)
}

/// `PERF_BENCH_FILTER` keeps the rows whose "<preset> <rate>k/<block>" contains it.
fn selected(name: &str, sr: f64, block: usize) -> bool {
    std::env::var("PERF_BENCH_FILTER").map_or(true, |f| format!("{name} {}k/{block}", sr / 1000.0).contains(&f))
}

fn print_row(module: &str, name: &str, sr: f64, block: usize, r: &Row) {
    println!(
        "BENCH | {module} | {name} | {}k/{block} | median {:.2} us | mean {:.2} us | {:.1} cycles/sample | {:.1} instr/sample |",
        sr / 1000.0,
        r.median_us,
        r.mean_us,
        r.cycles_per_sample,
        r.instr_per_sample
    );
}

#[test]
#[ignore]
fn dynamic_bench() {
    for (sr, block) in [(48_000.0, 64usize), (48_000.0, 512), (96_000.0, 512)] {
        for name in ["idle", "heavy"] {
            if !selected(name, sr, block) {
                continue;
            }
            let blocks_n = ((seconds() * sr) as usize / block).max(50);
            let warm = ((0.5 * sr) as usize / block).max(10);
            let r = best(2, || {
                let mut m = DynamicEq::default();
                apply(&mut m, &preset(name));
                m.prepare(sr as f32, 512);
                time_blocks(&mut |l, r| m.process(l, r), sr, block, warm, blocks_n)
            });
            print_row("eq-dynamic", name, sr, block, &r);
        }
    }
}
