//! Release micro-benchmark of the Parametric EQ (ignored by default):
//! `cargo test --release --test perf_bench -- --ignored --nocapture --test-threads=1`.
//! Median and mean wall time per block, and the process's retired instructions and cycles
//! per sample (macOS `proc_pid_rusage`), at 48 kHz / 64, 48 kHz / 512 and 96 kHz / 512, on the
//! plug-in's cost programme. `PERF_BENCH_SECONDS` sets the timed audio length (default 2 s),
//! `PERF_BENCH_FILTER` picks rows.

#![allow(dead_code)]

use eq_parametric::ParametricEq;
use olm_api::Module;

// ---------------------------------------------------------------- module renders

fn set(m: &mut ParametricEq, id: &str, v: f32) {
    let i = ParametricEq::param_index(id).unwrap_or_else(|| panic!("unknown {id}"));
    m.set_param(i, v);
}

/// A preset is a list of parameter settings; `{b}` in an id is every band 1..=32.
fn apply(m: &mut ParametricEq, preset: &[(&str, f32)]) {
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

const ALL_ON: [(&str, f32); 3] = [("b{b}On", 1.0), ("b{b}Gain", 3.0), ("b{b}Q", 2.0)];

fn preset(name: &str) -> Vec<(&'static str, f32)> {
    let mut p: Vec<(&'static str, f32)> = Vec::new();
    match name {
        "idle" => {}
        "lp_max" => {
            p.extend_from_slice(&ALL_ON);
            p.extend_from_slice(&[("processingMode", 1.0), ("linearPhaseQuality", 3.0), ("autoGain", 1.0)]);
        }
        "zl32" => p.extend_from_slice(&ALL_ON),
        "zl32_os_split" => {
            p.extend_from_slice(&ALL_ON);
            p.extend_from_slice(&[("oversample2x", 1.0), ("b{b}Split", 1.0), ("b{b}SplitTrans", 2.0), ("b{b}SplitTail", -1.5)]);
        }
        "natural" => {
            p.extend_from_slice(&ALL_ON);
            p.extend_from_slice(&[("processingMode", 2.0), ("linearPhaseQuality", 1.0)]);
        }
        "mix_mode" => {
            p.extend_from_slice(&[("b1On", 1.0), ("b1Gain", 6.0), ("b2On", 1.0), ("b2Gain", -4.0), ("b2Phase", 60.0), ("b3Placement", 5.0), ("b3Gain", 2.0)]);
            p.extend_from_slice(&[("processingMode", 3.0), ("linearPhaseQuality", 0.0)]);
        }
        "analog_zl" => {
            p.extend_from_slice(&[("b1On", 1.0), ("b1Gain", 6.0), ("b2Gain", -4.0), ("b3Placement", 3.0), ("b3Gain", 2.0)]);
            p.extend_from_slice(&[("processingMode", 4.0), ("linearPhaseQuality", 0.0)]);
        }
        "kitchen" => {
            p.extend_from_slice(&ALL_ON);
            p.extend_from_slice(&[
                ("b2Placement", 1.0),
                ("b3Placement", 2.0),
                ("b4Placement", 3.0),
                ("b5Placement", 4.0),
                ("b6Placement", 5.0),
                ("b7Pan", 40.0),
                ("b8Pan", -70.0),
                ("b9Type", 3.0),
                ("b9Slope", 60.0),
                ("b10Type", 1.0),
                ("b11Type", 13.0),
                ("b12Type", 21.0),
                ("b13Placement", 5.0),
                ("b13Pan", 30.0),
                ("b14Placement", 5.0),
                ("digitalPlus", 2.0),
                ("drive", 30.0),
                ("stereoWidth", 150.0),
                ("sideGain", -3.0),
                ("outputPan", 20.0),
                ("outputGain", -3.0),
                ("inputGain", 2.0),
                ("polarity", 1.0),
            ]);
        }
        "ultra" => {
            p.extend_from_slice(&[("b1On", 1.0), ("b1Gain", 6.0), ("b2Gain", -4.0), ("b2Placement", 5.0), ("b3Gain", 2.0)]);
            p.extend_from_slice(&[("ultraPrecision", 1.0), ("oversample2x", 1.0)]);
        }
        _ => panic!("unknown preset {name}"),
    }
    p
}

/// Parameter moves applied once, a third of the way through the programme.
fn moves(name: &str) -> Vec<(&'static str, f32)> {
    match name {
        "idle" => vec![("b1Gain", 4.0), ("b2Freq", 300.0), ("b3On", 0.0), ("b4On", 1.0), ("b4Gain", -6.0)],
        "lp_max" | "natural" | "mix_mode" | "analog_zl" => vec![("b5Gain", -2.0), ("b6Freq", 700.0), ("b7On", 0.0)],
        "kitchen" => vec![("b1Gain", -3.0), ("b2Freq", 900.0), ("stereoWidth", 80.0), ("bypass", 1.0), ("b6Pan", -40.0), ("b3On", 0.0)],
        _ => vec![("b1Gain", -3.0), ("b2Freq", 900.0), ("b3Q", 0.7), ("b4On", 0.0), ("b9Placement", 5.0)],
    }
}

/// Waits for the kernel worker without running audio, so a kernel is taken at a fixed block.
fn wait_designs(m: &ParametricEq, before: u64) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while m.kernel_designs() <= before && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// Prepares the preset and settles it on silence: the kernel modes wait for their kernel and
/// flush the convolution, so the render that follows does not depend on the worker's timing.
fn settled(sr: f64, preset_name: &str) -> ParametricEq {
    let mut m = ParametricEq::default();
    apply(&mut m, &preset(preset_name));
    m.prepare(sr as f32, 512);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let (mut a, mut b) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        m.process(&mut a, &mut b);
        if m.kernel_ready() || std::time::Instant::now() > deadline {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(m.kernel_ready(), "no kernel for {preset_name}");
    let n = 4096.max(2 * m.latency() + 1024) + (0.2 * sr) as usize;
    let mut done = 0;
    while done < n {
        let (mut a, mut b) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        m.process(&mut a, &mut b);
        done += 512;
    }
    m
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
fn parametric_bench() {
    for (sr, block) in [(48_000.0, 64usize), (48_000.0, 512), (96_000.0, 512)] {
        for name in ["idle", "lp_max", "zl32", "zl32_os_split"] {
            if !selected(name, sr, block) {
                continue;
            }
            let blocks_n = ((seconds() * sr) as usize / block).max(50);
            let warm = ((0.5 * sr) as usize / block).max(10);
            let r = best(2, || {
                let mut m = settled(sr, name);
                time_blocks(&mut |l, r| m.process(l, r), sr, block, warm, blocks_n)
            });
            print_row("eq-parametric", name, sr, block, &r);
        }
    }
}
