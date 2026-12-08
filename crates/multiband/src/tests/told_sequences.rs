//! Unit tests of the told figure's stand-ins that read what is heard inside (`told::TRACE`): the
//! unprocessed input never has weight, and the one sequence without a processed stand-in at the
//! figure is heard off it within its bound, then reaches it with one fade.
use super::told::{Trace, TRACE};
use super::*;

fn param(id: &str) -> usize {
    PARAMS.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no parameter {id}"))
}

fn programme(n: usize, rate: f32, right: bool) -> Vec<f32> {
    const TONES: [f64; 8] = [137.0, 293.0, 521.0, 953.0, 1789.0, 3371.0, 6173.0, 9_777.0];
    (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            TONES.iter().enumerate().map(|(k, hz)| 0.06 * (std::f64::consts::TAU * hz * t + k as f64 * if right { 2.3 } else { 1.7 }).sin()).sum::<f64>() as f32
        })
        .collect()
}

/// Defaults with a compressor that works hard in every band (about 19 dB of gain reduction).
fn hard_compression() -> Vec<(usize, f32)> {
    (1..=MAX_BANDS).flat_map(|band| [(param(&format!("b{band}.comp.threshold")), -40.0), (param(&format!("b{band}.comp.ratio")), 8.0)]).collect()
}

/// Runs the programme at 48 kHz with writes (samples after 0.25 s) in blocks of `block`. Returns
/// the trace and `latency()` right after each write.
fn run(linear: bool, block: usize, setup: &[(usize, f32)], writes: &[(usize, usize, f32)]) -> (Trace, Vec<usize>) {
    let rate = 48_000.0;
    let mut m = Multiband::default();
    m.set_linear_phase(linear);
    for &(index, value) in setup {
        m.set_param(index, value);
    }
    m.prepare(rate, block.max(256));
    let at = (0.25 * rate) as usize;
    let n = at + (0.3 * rate) as usize;
    let mut left = programme(n, rate, false);
    let mut right = programme(n, rate, true);
    TRACE.with(|x| x.set(Trace::default()));
    let mut told = Vec::new();
    let (mut start, mut next) = (0, 0);
    while start < n {
        while next < writes.len() && at + writes[next].0 <= start {
            m.set_param(writes[next].1, writes[next].2);
            told.push(m.latency());
            next += 1;
        }
        let mut end = (start + block).min(n);
        if next < writes.len() {
            end = end.min(at + writes[next].0);
        }
        m.process(&mut left[start..end], &mut right[start..end]);
        start = end;
    }
    (TRACE.with(|x| x.get()), told)
}

/// The one sequence without a processed stand-in at the figure: Zero Latency on, then off and one
/// band less at once, where the band taken away looked furthest ahead (8 ms). The second write at
/// every 24 samples from the first to F - F_on and two fades past it, under hard compression,
/// blocks of 32 to 2048, both crossovers. Never the unprocessed input; where nothing processed is
/// at F yet, the stand-in heard is off it by at most F - F_on for at most F - F_on samples, and one
/// fade takes it to F. (The 703dab6 digest after it: `tests/rejoin.rs`.)
#[test]
fn the_one_sequence_off_the_figure_never_hears_the_input() {
    let mut setup = hard_compression();
    setup.extend([(P_BAND_COUNT, 2.0), (param("b3.comp.lookahead"), 8.0), (P_ZERO_LATENCY, 0.0)]);
    let mut off_the_figure = 0;
    let mut cases = 0;
    for linear in [false, true] {
        for block in [32usize, 64, 256, 2048] {
            let (_, figures) = run(linear, block, &setup, &[(0, P_ZERO_LATENCY, 1.0), (1, P_ZERO_LATENCY, 0.0), (1, P_BAND_COUNT, 1.0)]);
            let span = figures[2] - figures[0];
            let step = if cfg!(debug_assertions) { 96 } else { 24 };
            for later in (0..span + 2 * lat_fade_samples(48_000.0)).step_by(step) {
                let (trace, figures) = run(linear, block, &setup, &[(0, P_ZERO_LATENCY, 1.0), (later, P_ZERO_LATENCY, 0.0), (later, P_BAND_COUNT, 1.0)]);
                let (on, f) = (figures[0], figures[2]);
                let case = format!("linear {linear} block {block}, off and one band less {later} samples after on (F_on {on}, F {f})");
                cases += 1;
                assert_eq!(trace.dry, 0, "{case}: the unprocessed input had weight in {} samples", trace.dry);
                if trace.offset_samples > 0 {
                    off_the_figure += 1;
                    assert!(trace.offset_max <= f - on, "{case}: off the figure by {}", trace.offset_max);
                    assert!(trace.offset_samples <= (f - on) as u64, "{case}: off the figure for {} samples", trace.offset_samples);
                    assert_eq!(trace.offset_ends, 1, "{case}: {} fades to the figure", trace.offset_ends);
                }
            }
        }
    }
    println!("{off_the_figure} of {cases} cases were heard off the figure for a while");
    assert!(off_the_figure > 0, "the sequence never needed its exception: the test sees nothing");
}

/// Random sequences of two to four Zero Latency, band count and slope writes 0.5 to 60 ms apart,
/// under hard compression with one band looking 8 ms further ahead, blocks of 32 to 4096, both
/// crossovers: the unprocessed input never has weight. A sequence heard off the figure is printed
/// with its writes (only the one sequence of the test above may be).
#[test]
fn random_sequences_never_hear_the_input() {
    random_sequences(if cfg!(debug_assertions) { 60 } else { 600 }, 0x2545_f491_4f6c_dd1d, false);
}

/// As above, and one band's sections look ahead by a random chain of up to 40 ms: 2000 sequences.
#[test]
fn random_sequences_over_long_chains_never_hear_the_input() {
    random_sequences(if cfg!(debug_assertions) { 100 } else { 2000 }, 0x9e37_79b9_7f4a_7c15, true);
}

/// The sweep of the second look (20,000 quick sequences), recorded: run it with
/// `cargo test --release --lib the_sweep -- --ignored --nocapture`.
#[test]
#[ignore]
fn the_sweep() {
    random_sequences(20_000, 0xd1b5_4a32_d192_ed03, true);
}

fn random_sequences(trials: usize, seed: u64, chains: bool) {
    let rate = 48_000.0;
    let mut seed = seed;
    let mut unit = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 40) as f32 / (1u64 << 24) as f32
    };
    let mut offsets = 0;
    let mut wrong = Vec::new();
    for trial in 0..trials {
        let linear = unit() < 0.5;
        let block = [32usize, 64, 256, 1024, 4096][(unit() * 5.0) as usize % 5];
        let mut setup = hard_compression();
        let far = 1 + (unit() * 6.0) as usize % 6;
        setup.extend([
            (P_BAND_COUNT, (unit() * 6.0).floor().min(5.0)),
            (param(&format!("b{far}.comp.lookahead")), if chains { unit() * 10.0 } else { 8.0 }),
            (P_ZERO_LATENCY, f32::from(u8::from(unit() < 0.5))),
            (P_XOVER_SLOPE, (unit() * 3.0).floor().min(2.0)),
        ]);
        if chains {
            for section in ["gate", "deexp", "decomp"] {
                setup.push((param(&format!("b{far}.{section}.lookahead")), if unit() < 0.6 { unit() * 10.0 } else { 0.0 }));
            }
        }
        let mut writes = Vec::new();
        let mut at = 0usize;
        for _ in 0..2 + (unit() * 3.0) as usize % 3 {
            let write = match (unit() * 3.0) as usize % 3 {
                0 => (P_ZERO_LATENCY, f32::from(u8::from(unit() < 0.5))),
                1 => (P_BAND_COUNT, (unit() * 6.0).floor().min(5.0)),
                _ => (P_XOVER_SLOPE, (unit() * 3.0).floor().min(2.0)),
            };
            writes.push((at, write.0, write.1));
            at += (unit() * unit() * 0.06 * rate) as usize + 24;
        }
        let (trace, figures) = run(linear, block, &setup, &writes);
        if trace.dry > 0 {
            wrong.push(format!("trial {trial} linear {linear} block {block}: {} samples; setup {:?}, writes {writes:?}, figures {figures:?}", trace.dry, &setup[2 * MAX_BANDS..]));
        }
        if trace.offset_samples > 0 {
            offsets += 1;
            println!("trial {trial} linear {linear} block {block}: off the figure by up to {} for {} samples ({} on a bridge); writes {writes:?}, figures {figures:?}", trace.offset_max, trace.offset_samples, trace.bridge_samples);
        }
    }
    println!("{offsets} of {trials} random sequences were heard off the figure for a while");
    assert!(wrong.is_empty(), "the unprocessed input had weight in {} of {trials}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Hard compression in three bands, band 3's sections looking `chain` ms ahead in total (each
/// section at most 10 ms): Zero Latency on, then off again `gap` samples later.
fn chain_case(linear: bool, block: usize, chain: f32, gap: usize) -> (Trace, Vec<usize>) {
    let mut setup = hard_compression();
    setup.extend([(P_BAND_COUNT, 2.0), (P_ZERO_LATENCY, 0.0)]);
    let mut left = chain;
    for section in ["comp", "gate", "deexp", "decomp"] {
        let ms = left.min(10.0);
        left -= ms;
        setup.push((param(&format!("b3.{section}.lookahead")), ms));
    }
    run(linear, block, &setup, &[(0, P_ZERO_LATENCY, 1.0), (gap, P_ZERO_LATENCY, 0.0)])
}

/// The second look's loud case: a look-ahead chain of 15 or 40 ms, Zero Latency on, then off again
/// 8 to 20 ms later (every 0.5 ms), blocks of 32 to 2048, both crossovers: never the input.
#[test]
fn on_and_off_again_over_a_long_chain_never_hears_the_input() {
    let step = if cfg!(debug_assertions) { 96 } else { 24 };
    let mut wrong = Vec::new();
    for linear in [false, true] {
        for block in [32usize, 64, 256, 2048] {
            for chain in [15.0, 40.0] {
                for gap in (8 * 48..=20 * 48).step_by(step) {
                    let (trace, _) = chain_case(linear, block, chain, gap);
                    if trace.dry > 0 {
                        wrong.push(format!("linear {linear} block {block} chain {chain} ms gap {gap}: {} samples", trace.dry));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "the unprocessed input had weight in {} cases:\n{}", wrong.len(), wrong.join("\n"));
}
