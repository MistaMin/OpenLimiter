//! What a block costs: time, and on macOS the process's instruction and cycle counters, per
//! sample. A measurement, so ignored by default and judged by nobody:
//! `cargo test --release --test perf_bench -- --ignored --nocapture --test-threads=1`.
//! Every row is the best of `TURNS` turns (the machine is rarely idle); the lines that start with
//! `BENCH` are for a table.
mod perf_common;

use multiband::{linear, Multiband, P_BAND_COUNT, P_ZERO_LATENCY};
use olm_api::Module;
use perf_common::*;
use std::time::Instant;

const TURNS: usize = 5;

#[cfg(target_os = "macos")]
mod counters {
    /// `rusage_info_v4` of `<sys/resource.h>`.
    #[repr(C)]
    struct Usage {
        uuid: [u8; 16],
        before: [u64; 29],
        instructions: u64,
        cycles: u64,
        after: [u64; 4],
    }

    extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut Usage) -> i32;
        fn getpid() -> i32;
    }

    /// (instructions, cycles) of this process so far.
    pub fn read() -> (u64, u64) {
        let mut usage = Usage { uuid: [0; 16], before: [0; 29], instructions: 0, cycles: 0, after: [0; 4] };
        // SAFETY: the buffer is a whole `rusage_info_v4`, which flavour 4 fills.
        let status = unsafe { proc_pid_rusage(getpid(), 4, &mut usage) };
        if status == 0 { (usage.instructions, usage.cycles) } else { (0, 0) }
    }
}

#[cfg(not(target_os = "macos"))]
mod counters {
    pub fn read() -> (u64, u64) {
        (0, 0)
    }
}

struct Cost {
    mean_us: f64,
    median_us: f64,
    top_us: f64,
    cycles: f64,
    instructions: f64,
}

/// `blocks` blocks of `block` samples of programme, each timed.
fn measure(module: &mut Multiband, block: usize, blocks: usize, source: &[Vec<f32>; 2], at: &mut usize) -> Cost {
    let mut times = Vec::with_capacity(blocks);
    let (mut left, mut right) = (vec![0.0f32; block], vec![0.0f32; block]);
    let before = counters::read();
    let clock = Instant::now();
    for _ in 0..blocks {
        if *at + block > source[0].len() {
            *at = 0;
        }
        left.copy_from_slice(&source[0][*at..*at + block]);
        right.copy_from_slice(&source[1][*at..*at + block]);
        *at += block;
        let start = Instant::now();
        module.process(&mut left, &mut right);
        times.push(start.elapsed().as_secs_f64() * 1e6);
    }
    let total = clock.elapsed().as_secs_f64() * 1e6;
    let after = counters::read();
    times.sort_by(f64::total_cmp);
    let samples = (blocks * block) as f64;
    Cost {
        mean_us: total / blocks as f64,
        median_us: times[blocks / 2],
        top_us: times[(blocks - 1) * 99 / 100],
        cycles: (after.1 - before.1) as f64 / samples,
        instructions: (after.0 - before.0) as f64 / samples,
    }
}

#[test]
#[ignore = "a measurement"]
fn ordinary_blocks() {
    let source = [programme(1 << 19, 31), programme(1 << 19, 32)];
    println!("BENCH row | us/block mean | median | 99th | cycles/sample | instructions/sample");
    for (config, linear, setup) in [("defaults", false, Vec::new()), ("all_on", false, all_on()), ("all_on_linear", true, all_on()), ("true_peak_on", false, true_peak_on(false))] {
        for (rate, block) in [(48_000.0f32, 64usize), (48_000.0, 512), (96_000.0, 512), (384_000.0, 32)] {
            let mut module = module(linear, &setup, rate, block);
            let mut at = 0;
            // Past every line's filling, and a second of programme a turn.
            let warm = (linear::latency_at(rate) * 3 + rate as usize / 4) / block;
            measure(&mut module, block, warm, &source, &mut at);
            let blocks = rate as usize / block;
            let mut best: Option<Cost> = None;
            for _ in 0..TURNS {
                let cost = measure(&mut module, block, blocks, &source, &mut at);
                if best.as_ref().is_none_or(|b| cost.mean_us < b.mean_us) {
                    best = Some(cost);
                }
            }
            let cost = best.expect("a turn");
            println!(
                "BENCH {config}/{rate}/{block} | {:.2} | {:.2} | {:.2} | {:.1} | {:.1}",
                cost.mean_us, cost.median_us, cost.top_us, cost.cycles, cost.instructions
            );
        }
    }
}

/// The block of a Zero Latency write at 384 kHz in 32-sample blocks (83.3 us), every section on,
/// every look-ahead and hold at its top, RMS detectors. `steady`: the programme plays into the
/// write. `falling`: the programme stops 25 ms before it, so every level falls and the level
/// hold queues are full.
#[test]
#[ignore = "a measurement"]
fn takeover_at_384k() {
    const RATE: f32 = 384_000.0;
    const BLOCK: usize = 32;
    let source = [programme(1 << 19, 33), programme(1 << 19, 34)];
    let quiet = (0.025 * RATE) as usize / BLOCK;
    println!("BENCH row | block of the write to on, us, least | median | most | ordinary block median | block after the write median | block of the write back to off median");
    // The gate's and the de-expander's holds (`.hold`) at their top as well: `dearest_takeover`
    // (whose digests the fixtures hold) has only the limiter's `bassHold` there.
    let mut setup = dearest_takeover();
    setup.extend(at_top(&[".hold"]));
    for linear in [false, true] {
        for falling in [false, true] {
            let mut module = module(linear, &setup, RATE, BLOCK);
            let mut at = 0;
            measure(&mut module, BLOCK, (linear::latency_at(RATE) * 3 + 96_000) / BLOCK, &source, &mut at);
            let (mut writes, mut back, mut ordinary, mut next) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let (mut left, mut right) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
            for round in 0..60 {
                ordinary.push(measure(&mut module, BLOCK, 3000, &source, &mut at).median_us);
                if falling {
                    for _ in 0..quiet {
                        left.fill(0.0);
                        right.fill(0.0);
                        module.process(&mut left, &mut right);
                    }
                }
                let mut block = |module: &mut Multiband, write: Option<f32>| {
                    if falling {
                        left.fill(0.0);
                        right.fill(0.0);
                    } else {
                        left.copy_from_slice(&source[0][..BLOCK]);
                        right.copy_from_slice(&source[1][..BLOCK]);
                    }
                    let start = Instant::now();
                    if let Some(value) = write {
                        module.set_param(P_ZERO_LATENCY, value);
                    }
                    module.process(&mut left, &mut right);
                    start.elapsed().as_secs_f64() * 1e6
                };
                if round % 2 == 0 {
                    writes.push(block(&mut module, Some(1.0)));
                    next.push(block(&mut module, None));
                } else {
                    back.push(block(&mut module, Some(0.0)));
                }
            }
            for times in [&mut writes, &mut back, &mut ordinary, &mut next] {
                times.sort_by(f64::total_cmp);
            }
            println!(
                "BENCH takeover/{}/{} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1}",
                if linear { "linear" } else { "minimum" },
                if falling { "falling" } else { "steady" },
                writes[0],
                writes[writes.len() / 2],
                writes[writes.len() - 1],
                ordinary[ordinary.len() / 2],
                next[next.len() / 2],
                back[back.len() / 2],
            );
        }
    }
}

/// The Zero Latency write of `takeover_at_384k` (its preset) at every position relative to a
/// linear-phase partition boundary: `ahead` blocks before the block in which a partition ends
/// (0: the write lands in the boundary block). Per position the write block and the slowest of the
/// blocks up to and including that boundary, microseconds; then quantiles over the positions.
#[test]
#[ignore = "a measurement"]
fn takeover_positions() {
    const RATE: f32 = 384_000.0;
    const BLOCK: usize = 32;
    let per = linear::latency_at(RATE) / 5 / BLOCK;
    let source = [programme(1 << 19, 35), programme(1 << 19, 36)];
    let quiet = (0.025 * RATE) as usize / BLOCK;
    let mut setup = dearest_takeover();
    setup.extend(at_top(&[".hold"]));
    println!("POSITIONS row | ahead | write block us | slowest block to the boundary us");
    for linear in [false, true] {
        for falling in [false, true] {
            let mut module = module(linear, &setup, RATE, BLOCK);
            let (mut left, mut right) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
            let index = std::cell::Cell::new(0usize);
            let mut play = |module: &mut Multiband, silent: bool, write: Option<f32>| {
                let at = (index.get() * BLOCK) % (source[0].len() - BLOCK);
                if silent {
                    left.fill(0.0);
                    right.fill(0.0);
                } else {
                    left.copy_from_slice(&source[0][at..at + BLOCK]);
                    right.copy_from_slice(&source[1][at..at + BLOCK]);
                }
                let start = Instant::now();
                if let Some(value) = write {
                    module.set_param(P_ZERO_LATENCY, value);
                }
                module.process(&mut left, &mut right);
                index.set(index.get() + 1);
                start.elapsed().as_secs_f64() * 1e6
            };
            for _ in 0..(linear::latency_at(RATE) * 3 + 96_000) / BLOCK {
                play(&mut module, false, None);
            }
            let (mut writes, mut worst) = (Vec::new(), Vec::new());
            for ahead in 0..per {
                for _ in 0..3000 {
                    play(&mut module, false, None);
                }
                if falling {
                    for _ in 0..quiet {
                        play(&mut module, true, None);
                    }
                }
                // Up to the block `ahead` blocks before a boundary block (`(index + 1) % per == 0`).
                while !(index.get() + 1 + ahead).is_multiple_of(per) {
                    play(&mut module, falling, None);
                }
                let write = play(&mut module, falling, Some(1.0));
                let mut slowest = write;
                for _ in 0..ahead {
                    slowest = slowest.max(play(&mut module, falling, None));
                }
                println!("POSITIONS takeover/{}/{} | {ahead} | {write:.1} | {slowest:.1}", if linear { "linear" } else { "minimum" }, if falling { "falling" } else { "steady" });
                writes.push(write);
                worst.push(slowest);
                play(&mut module, falling, Some(0.0));
            }
            let at_edge = writes[0];
            for v in [&mut writes, &mut worst] {
                v.sort_by(f64::total_cmp);
            }
            let q = |v: &[f64], p: usize| v[(v.len() - 1) * p / 100];
            println!(
                "POSITIONS-SUMMARY takeover/{}/{} | write in the boundary block {at_edge:.1} | write block over positions median {:.1} p90 {:.1} max {:.1} | slowest to the boundary median {:.1} p90 {:.1} max {:.1}",
                if linear { "linear" } else { "minimum" },
                if falling { "falling" } else { "steady" },
                q(&writes, 50),
                q(&writes, 90),
                q(&writes, 100),
                q(&worst, 50),
                q(&worst, 90),
                q(&worst, 100)
            );
        }
    }
}

/// For a sampling profiler: with `PERF_PROFILE` set to `defaults`, `all_on` or `all_on_linear`
/// this plays 48 kHz in 64-sample blocks for about 20 seconds; without it, nothing.
#[test]
#[ignore = "a measurement"]
fn profile() {
    let Some(config) = std::env::var_os("PERF_PROFILE") else { return };
    let (linear, setup) = match config.to_str() {
        Some("defaults") => (false, Vec::new()),
        Some("all_on") => (false, all_on()),
        Some("true_peak_on") => (false, true_peak_on(false)),
        _ => (true, all_on()),
    };
    let source = [programme(1 << 19, 31), programme(1 << 19, 32)];
    let mut module = module(linear, &setup, 48_000.0, 64);
    let mut at = 0;
    let clock = Instant::now();
    while clock.elapsed().as_secs() < 20 {
        measure(&mut module, 64, 2000, &source, &mut at);
    }
}

/// Every section on, linear phase, 1, 2, 4 and 6 bands: the time of each block, and apart the
/// blocks in which a partition of the linear-phase crossover ends (all of its transforms run
/// there). The deadline is the block's own length: 83.3 us at 384 kHz / 32, 1,333 us at 48 kHz / 64.
#[test]
#[ignore = "a measurement"]
fn partition_boundaries() {
    println!("DEADLINE row | budget us | boundaries | over | boundary median | p99 | max | other blocks median | p99 | max");
    for (rate, block) in [(384_000.0f32, 32usize), (48_000.0, 64)] {
        for bands in [1usize, 2, 4, 6] {
            let mut setup = all_on();
            setup.push((P_BAND_COUNT, (bands - 1) as f32));
            let mut module = module(true, &setup, rate, block);
            let partition = linear::latency_at(rate) / 5;
            let per = partition / block;
            let source = [programme(1 << 19, 61), programme(1 << 19, 62)];
            let (mut left, mut right) = (vec![0.0f32; block], vec![0.0f32; block]);
            let (mut edge, mut other) = (Vec::new(), Vec::new());
            let (warm, run) = (4 * per, 64 * per);
            for i in 0..warm + run {
                let at = (i * block) % (source[0].len() - block);
                left.copy_from_slice(&source[0][at..at + block]);
                right.copy_from_slice(&source[1][at..at + block]);
                let start = Instant::now();
                module.process(&mut left, &mut right);
                let us = start.elapsed().as_secs_f64() * 1e6;
                if i >= warm {
                    if (i + 1) % per == 0 { edge.push(us) } else { other.push(us) }
                }
            }
            let budget = block as f64 / rate as f64 * 1e6;
            for v in [&mut edge, &mut other] {
                v.sort_by(f64::total_cmp);
            }
            let q = |v: &[f64], p: usize| v[(v.len() - 1) * p / 100];
            println!(
                "DEADLINE {rate}/{block}/{bands} | {budget:.1} | {} | {} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1}",
                edge.len(),
                edge.iter().filter(|&&t| t > budget).count(),
                q(&edge, 50),
                q(&edge, 99),
                q(&edge, 100),
                q(&other, 50),
                q(&other, 99),
                q(&other, 100)
            );
        }
    }
}
