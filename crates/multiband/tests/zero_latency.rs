//! Zero Latency: the figure is told in the block of the write, the audio is at the told figure
//! from there on, and nothing a second write does (Zero Latency again in any phase, a band count or
//! slope write, a Zero Latency write during a band count or slope cross-fade) makes a click, a drop
//! or a jump between two delays. `reset` tells the settings' figure. Dynamics off and on, the
//! linear-phase crossover, mixed block sizes and the host's largest block, 22.05 to 384 kHz.
use multiband::{history_len, lat_fade_samples, Multiband, LAYOUT, MAX_BANDS, PARAMS, P_BAND_COUNT, P_XOVER_SLOPE, P_ZERO_LATENCY};
use olm_api::Module;

/// The largest sample-to-sample step over the programme's own: dynamics off, and on (the paths the
/// source makes start their detectors from rest, so they are briefly louder). As tests/regressions.rs.
const STEP: f32 = 1.1;
const STEP_DYNAMICS: f32 = 1.45;
/// The deepest 10 ms level under the steady one, dB, as tests/regressions.rs.
const DIP_DB: f32 = 4.5;
/// Mixed block sizes, as a host gives them (and as the equality test plays its fixtures).
const BLOCKS: &[usize] = &[1, 7, 64, 3, 256, 33, 128];
const MAX_BLOCK: usize = 256;

/// A write: milliseconds after the first, parameter, value.
type Write = (f32, usize, f32);
/// A write: samples after the first, parameter, value.
type WriteAt = (usize, usize, f32);

fn dynamics_off() -> Vec<(usize, f32)> {
    let sections = LAYOUT.bands.iter().flat_map(|band| band.sections.iter().map(|s| (s.on, 0.0)));
    sections.chain([(LAYOUT.limiter.on, 0.0)]).collect()
}

fn param(id: &str) -> usize {
    PARAMS.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no parameter {id}"))
}

/// Defaults with a compressor that works hard: about 10 dB of gain reduction on the programme.
fn hard_compression() -> Vec<(usize, f32)> {
    (1..=MAX_BANDS).flat_map(|band| [(param(&format!("b{band}.comp.threshold")), -40.0), (param(&format!("b{band}.comp.ratio")), 8.0)]).collect()
}

fn module(linear: bool, setup: &[(usize, f32)]) -> Multiband {
    let mut module = Multiband::default();
    module.set_linear_phase(linear);
    for &(index, value) in setup {
        module.set_param(index, value);
    }
    module
}

/// The figure the settings alone ask for: a fresh module prepared with them.
fn figure(rate: f32, linear: bool, setup: &[(usize, f32)]) -> usize {
    let mut fresh = module(linear, setup);
    fresh.prepare(rate, MAX_BLOCK);
    fresh.latency()
}

/// Eight steady tones with no common period, spread over the bands.
fn programme(n: usize, rate: f32, right: bool) -> Vec<f32> {
    const TONES: [f64; 8] = [137.0, 293.0, 521.0, 953.0, 1789.0, 3371.0, 6173.0, 9_777.0];
    (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            TONES.iter().enumerate().map(|(k, hz)| 0.06 * (std::f64::consts::TAU * hz * t + k as f64 * if right { 2.3 } else { 1.7 }).sin()).sum::<f64>() as f32
        })
        .collect()
}

/// Plays `left`/`right` in mixed blocks; before the block that starts on a write's sample the write
/// is made and `latency()` is checked against the settings' figure so far.
fn play(module: &mut Multiband, rate: f32, linear: bool, setup: &[(usize, f32)], writes: &[(usize, usize, f32)], left: &mut [f32], right: &mut [f32]) {
    play_in(BLOCKS, module, rate, linear, setup, writes, left, right);
}

/// `play` with blocks of these sizes in turn (a block is cut short only to start on a write).
#[allow(clippy::too_many_arguments)]
fn play_in(blocks: &[usize], module: &mut Multiband, rate: f32, linear: bool, setup: &[(usize, f32)], writes: &[(usize, usize, f32)], left: &mut [f32], right: &mut [f32]) {
    let mut settings = setup.to_vec();
    let (mut start, mut k, mut next) = (0, 0, 0);
    while start < left.len() {
        while let Some(&(at, index, value)) = writes.get(next) {
            if at > start {
                break;
            }
            module.set_param(index, value);
            settings.push((index, value));
            next += 1;
            if index == P_ZERO_LATENCY {
                assert_eq!(module.latency(), figure(rate, linear, &settings), "{rate} Hz: the figure in the block of the write at {at}");
            }
        }
        // Cut after the writes due here are taken, so that the block ends on the next one.
        let mut n = blocks[k % blocks.len()].min(left.len() - start);
        if let Some(&(at, _, _)) = writes.get(next) {
            n = n.min(at - start);
        }
        module.process(&mut left[start..start + n], &mut right[start..start + n]);
        start += n;
        k += 1;
    }
    assert_eq!(module.latency(), figure(rate, linear, &settings), "{rate} Hz: the figure at the end");
}

struct Worst {
    zeros: usize,
    dip: f32,
    step: f32,
}

/// Silence, the deepest 10 ms level and the largest step from 10 ms before `from` to 100 ms after
/// it, against the steady programme before `from` and at the end.
fn measure(out: &[Vec<f32>; 2], from: usize, rate: f32) -> Worst {
    let window = (0.01 * rate) as usize;
    let hop = (0.001 * rate) as usize;
    let tenth = (0.1 * rate) as usize;
    let mut worst = Worst { zeros: 0, dip: 0.0, step: 0.0 };
    for channel in out {
        let n = channel.len();
        let quietest = |a: usize, b: usize| (a..b - window).step_by(hop).map(|at| (channel[at..at + window].iter().map(|v| v * v).sum::<f32>() / window as f32).sqrt()).fold(f32::MAX, f32::min);
        let largest = |a: usize, b: usize| channel[a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        let steady = quietest(from - tenth, from).min(quietest(n - tenth, n));
        let own = largest(from - tenth, from).max(largest(n - tenth, n));
        let during = (from - window, (from + tenth).min(n - 1));
        let (mut run, mut zeros) = (0, 0);
        for &sample in &channel[from..] {
            run = if sample == 0.0 { run + 1 } else { 0 };
            zeros = zeros.max(run);
        }
        worst.zeros = worst.zeros.max(zeros);
        worst.dip = worst.dip.max(20.0 * (steady / quietest(during.0, during.1).max(1e-9)).log10());
        worst.step = worst.step.max(largest(during.0, during.1) / own);
    }
    worst
}

/// Runs the programme with a first write at 0.25 s and the rest after it; returns the worst.
fn switch(rate: f32, linear: bool, setup: &[(usize, f32)], writes: &[(f32, usize, f32)]) -> Worst {
    let writes: Vec<(usize, usize, f32)> = writes.iter().map(|&(ms, index, value)| ((ms * 1e-3 * rate) as usize, index, value)).collect();
    switch_in(BLOCKS, rate, linear, setup, &writes)
}

/// `switch` with the writes at sample offsets from the first, in blocks of these sizes.
fn switch_in(blocks: &[usize], rate: f32, linear: bool, setup: &[(usize, f32)], writes: &[(usize, usize, f32)]) -> Worst {
    let at = (0.25 * rate) as usize;
    let n = at + (0.35 * rate) as usize;
    let writes: Vec<(usize, usize, f32)> = writes.iter().map(|&(offset, index, value)| (at + offset, index, value)).collect();
    let mut m = module(linear, setup);
    m.prepare(rate, blocks.iter().copied().max().unwrap_or(MAX_BLOCK).max(MAX_BLOCK));
    let mut out = [programme(n, rate, false), programme(n, rate, true)];
    let [left, right] = &mut out;
    play_in(blocks, &mut m, rate, linear, setup, &writes, left, right);
    measure(&out, at, rate)
}

fn check(case: &str, got: Worst, limit: f32, failures: &mut Vec<String>) {
    if got.zeros > 1 || got.dip > DIP_DB || got.step > limit {
        failures.push(format!("{case}: {} zeros, dip {:.2} dB, step {:.3}", got.zeros, got.dip, got.step));
    }
}

/// The figure moves in the write's block, and the audio carries it from there: an impulse fed
/// 6 ms after the write (past the 5 ms fade, long before the paths have switched) comes out at
/// exactly the told figure, also with the host's largest block, at every rate, both directions,
/// with and without the linear-phase crossover. One band: a pure delay (more bands are an all-pass
/// with the minimum-phase crossover; the equality test covers their audio).
#[test]
fn the_figure_is_told_and_heard_from_the_write() {
    for rate in [22_050.0f32, 44_100.0, 48_000.0, 96_000.0, 384_000.0] {
        for linear in [false, true] {
            for bands in [0.0f32] {
                for to_zero in [true, false] {
                    for block in [64usize, 8192] {
                        let setup: Vec<(usize, f32)> = dynamics_off().into_iter().chain([(P_BAND_COUNT, bands), (P_ZERO_LATENCY, if to_zero { 0.0 } else { 1.0 })]).collect();
                        let mut m = module(linear, &setup);
                        m.prepare(rate, block);
                        let old = m.latency();
                        let mut after = setup.clone();
                        after.push((P_ZERO_LATENCY, if to_zero { 1.0 } else { 0.0 }));
                        let mut fresh = module(linear, &after);
                        fresh.prepare(rate, block);
                        let new = fresh.latency();
                        assert_ne!(old, new);
                        let write = (rate as usize / 2) / block * block + block;
                        let impulse = write + (0.006 * rate) as usize;
                        let n = impulse + old.max(new) + 2 * block;
                        let mut left = vec![0.0f32; n];
                        let mut right = vec![0.0f32; n];
                        left[impulse] = 1.0;
                        right[impulse] = -1.0;
                        for start in (0..n).step_by(block) {
                            if start == write {
                                m.set_param(P_ZERO_LATENCY, if to_zero { 1.0 } else { 0.0 });
                                assert_eq!(m.latency(), new, "{rate} Hz linear {linear}: the write's block");
                            }
                            let end = (start + block).min(n);
                            m.process(&mut left[start..end], &mut right[start..end]);
                            if start >= write {
                                assert_eq!(m.latency(), new, "{rate} Hz linear {linear}: the figure after the write");
                            }
                        }
                        let (at, peak) = left.iter().enumerate().fold((0, 0.0f32), |best, (i, v)| if v.abs() > best.1 { (i, v.abs()) } else { best });
                        assert!(peak > 0.9, "{rate} Hz linear {linear} block {block} to_zero {to_zero}: peak {peak}");
                        assert_eq!(at, impulse + new, "{rate} Hz linear {linear} block {block} to_zero {to_zero}: the impulse came out {} after, the told figure is {new}, the old {old}", at as isize - impulse as isize);
                        assert!(right[at] < -0.9, "{rate} Hz: the right channel");
                    }
                }
            }
        }
    }
}

/// A second write at every moment of a Zero Latency switch: in the 5 ms fade, while the stand-in
/// plays, in the join with the source's path, and after. Zero Latency taken back, taken back and
/// written again, a band count write, a slope write. Dynamics off and on, the linear-phase
/// crossover, mixed blocks. Every write tells the settings' figure in its block.
#[test]
fn second_writes_neither_click_nor_drop() {
    let mut failures = Vec::new();
    let rates: &[f32] = if cfg!(debug_assertions) { &[48_000.0] } else { &[22_050.0, 48_000.0, 96_000.0] };
    let offsets: Vec<f32> = (0..if cfg!(debug_assertions) { 14 } else { 40 }).map(|k| 0.4 + k as f32 * if cfg!(debug_assertions) { 3.0 } else { 1.05 }).collect();
    for &rate in rates {
        for linear in [false, true] {
            for (name, base, limit) in [("dynamics off", dynamics_off(), STEP), ("defaults", Vec::new(), STEP_DYNAMICS)] {
                for to in [1.0f32, 0.0] {
                    let mut setup = base.clone();
                    setup.extend([(P_BAND_COUNT, 3.0), (P_ZERO_LATENCY, 1.0 - to)]);
                    for &ms in &offsets {
                        let seconds: [(&str, Vec<Write>); 4] = [
                            ("taken back", vec![(ms, P_ZERO_LATENCY, 1.0 - to)]),
                            ("taken back and again", vec![(ms, P_ZERO_LATENCY, 1.0 - to), (ms + 2.7, P_ZERO_LATENCY, to)]),
                            ("band count", vec![(ms, P_BAND_COUNT, 5.0)]),
                            ("slope", vec![(ms, P_XOVER_SLOPE, 2.0)]),
                        ];
                        for (second, more) in seconds {
                            let mut writes = vec![(0.0, P_ZERO_LATENCY, to)];
                            writes.extend(more);
                            let got = switch(rate, linear, &setup, &writes);
                            check(&format!("{rate} Hz linear {linear} {name}, Zero Latency {to}, then {second} {ms:.1} ms later"), got, limit, &mut failures);
                        }
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} of them:\n{}", failures.len(), failures.join("\n"));
}

/// Zero Latency written while a band count or slope switch is under way: in the source's dip,
/// while its path fills, in its cross-fade and after.
#[test]
fn zero_latency_during_a_band_count_or_slope_switch() {
    let mut failures = Vec::new();
    let offsets: Vec<f32> = (0..if cfg!(debug_assertions) { 12 } else { 45 }).map(|k| 0.3 + k as f32 * if cfg!(debug_assertions) { 6.0 } else { 1.6 }).collect();
    for linear in [false, true] {
        for (name, base, limit) in [("dynamics off", dynamics_off(), STEP), ("defaults", Vec::new(), STEP_DYNAMICS)] {
            for to in [1.0f32, 0.0] {
                let mut setup = base.clone();
                setup.extend([(P_BAND_COUNT, 3.0), (P_ZERO_LATENCY, 1.0 - to)]);
                for &ms in &offsets {
                    for (first, write) in [("band count", (0.0, P_BAND_COUNT, 5.0)), ("slope", (0.0, P_XOVER_SLOPE, 2.0))] {
                        let got = switch(48_000.0, linear, &setup, &[write, (ms, P_ZERO_LATENCY, to)]);
                        check(&format!("linear {linear} {name}: {first}, then Zero Latency {to} {ms:.1} ms later"), got, limit, &mut failures);
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} of them:\n{}", failures.len(), failures.join("\n"));
}

/// Under heavy gain reduction a Zero Latency switch is no louder and no steeper than the source's own
/// band count switch into a path of the same setting. The stand-in goes on with the gain the heard path had
/// (it does not start its detectors from rest); from the join on the output is the source's, whose
/// new path does start from rest, so its brief swell is the band count switch's, measured beside it.
/// (Its first transients after the join make a larger step than the stand-in's; that is the source.)
#[test]
fn a_switch_holds_the_level_under_gain_reduction() {
    let rate = 48_000.0;
    let level = |x: &[f32]| 20.0 * ((x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()).log10();
    // The loudest 10 ms after `at` against the 100 ms before it, the quietest, the largest step.
    let run = |linear: bool, setup: &[(usize, f32)], write: (usize, f32)| {
        let at = (0.5 * rate) as usize;
        let n = at + (0.35 * rate) as usize;
        let mut m = module(linear, setup);
        m.prepare(rate, MAX_BLOCK);
        let mut out = [programme(n, rate, false), programme(n, rate, true)];
        let input = out[0].clone();
        let [left, right] = &mut out;
        play(&mut m, rate, linear, setup, &[(at, write.0, write.1)], left, right);
        let tenth = (0.1 * rate) as usize;
        let window = (0.01 * rate) as usize;
        let reduction = level(&input[at - tenth..at]) - level(&out[0][at - tenth..at]);
        let steady = level(&out[0][at - tenth..at]);
        let loudest = (at..at + 2 * tenth).step_by(window / 4).map(|i| level(&out[0][i..i + window])).fold(f32::MIN, f32::max);
        // The stand-in alone: from the write until the paths' new path can first be heard (their
        // 5 ms dip and 5 ms fill).
        let largest = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        let stand_in = largest(&out[0][at..at + window]) / largest(&out[0][at - tenth..at]);
        (reduction, loudest - steady, stand_in, measure(&out, at, rate))
    };
    for linear in [false, true] {
        for to in [1.0f32, 0.0] {
            let mut setup = hard_compression();
            setup.extend([(P_BAND_COUNT, 3.0), (P_ZERO_LATENCY, 1.0 - to)]);
            let (reduction, swell, stand_in, got) = run(linear, &setup, (P_ZERO_LATENCY, to));
            // The source's own switch into a path of the new setting: a band count write with it.
            let mut there = setup.clone();
            there.push((P_ZERO_LATENCY, to));
            let (_, own_swell, _, own) = run(linear, &there, (P_BAND_COUNT, 4.0));
            println!(
                "linear {linear}, Zero Latency {to}: {reduction:.1} dB of gain reduction; loudest 10 ms {swell:+.2} dB, quietest {:+.2} dB, largest step {:.3} x ({stand_in:.3} x under the stand-in); the source's band count switch: {own_swell:+.2} dB, {:+.2} dB, {:.3} x",
                -got.dip,
                got.step,
                -own.dip,
                own.step,
            );
            assert!(reduction > 6.0, "the compressor reduces {reduction} dB");
            assert!(got.zeros <= 1 && got.dip < 1.0, "linear {linear} to {to}: a drop");
            assert!(stand_in <= STEP_DYNAMICS, "linear {linear} to {to}: a step under the stand-in");
            assert!(swell <= own_swell.max(0.0) + 0.25, "linear {linear} to {to}: louder than the source's own switch");
        }
    }
}

/// `reset` tells the settings' figure when a Zero Latency write is pending, and leaves a pending
/// band count write as it always did: the figure of a band count switch moves in the middle of
/// its cross-fade, not at the write and not at `reset`.
#[test]
fn reset_and_band_count_figures() {
    for rate in [44_100.0f32, 96_000.0] {
        for zero in [false, true] {
            let setup = [(P_ZERO_LATENCY, if zero { 0.0 } else { 1.0 })];
            let mut m = module(false, &setup);
            m.prepare(rate, MAX_BLOCK);
            let mut buffer = vec![0.0f32; MAX_BLOCK];
            m.process(&mut buffer.clone(), &mut buffer);
            m.set_param(P_ZERO_LATENCY, if zero { 1.0 } else { 0.0 });
            m.reset();
            assert_eq!(m.latency(), figure(rate, false, &[(P_ZERO_LATENCY, if zero { 1.0 } else { 0.0 })]), "{rate} Hz: reset after a Zero Latency write");
        }
        // Band 4 looks further ahead than the others: four bands have a longer figure than three.
        let setup = [(P_BAND_COUNT, 2.0), (param("b4.gate.lookahead"), 8.0)];
        let three = figure(rate, false, &setup);
        let four = figure(rate, false, &[setup[0], setup[1], (P_BAND_COUNT, 3.0)]);
        assert!(four > three, "{four} {three}");
        let mut m = module(false, &setup);
        m.prepare(rate, MAX_BLOCK);
        m.set_param(P_BAND_COUNT, 3.0);
        assert_eq!(m.latency(), three, "{rate} Hz: a band count write moves nothing at once");
        m.reset();
        assert_eq!(m.latency(), three, "{rate} Hz: reset leaves a pending band count write pending");
        let mut moved = None;
        let block = 32;
        for k in 0..(0.3 * rate) as usize / block {
            let mut left = vec![0.1f32; block];
            let mut right = left.clone();
            m.process(&mut left, &mut right);
            if moved.is_none() && m.latency() == four {
                moved = Some(k * block);
            }
        }
        // 5 ms of dip clock, the new path's figure and 5 ms to fill, then half the 10 ms fade.
        let expected = ((0.005 + 0.005 + 0.005) * rate) as usize + four;
        let moved = moved.expect("the figure moves");
        assert!(moved + block >= expected && moved <= expected + 2 * block, "{rate} Hz: the band count figure moved at {moved}, the middle of the fade is near {expected}");
    }
}

/// The histories the stand-ins are read from hold the longest figure any setting gives (every
/// parameter at its top, Zero Latency off, the linear-phase crossover) and the host's largest block,
/// at every rate from 22.05 to 384 kHz; also when the linear-phase crossover is turned on only after
/// `prepare`, where a switch out of Zero Latency is then heard at the told figure. Prints their memory.
#[test]
fn histories_hold_the_longest_figure() {
    let mut longest: Vec<(usize, f32)> = PARAMS.iter().enumerate().map(|(index, p)| (index, p.max)).collect();
    longest.push((P_ZERO_LATENCY, 0.0));
    for rate in [22_050.0f32, 44_100.0, 48_000.0, 88_200.0, 96_000.0, 176_400.0, 192_000.0, 352_800.0, 384_000.0] {
        for block in [64usize, 1024, 8192] {
            let figure = figure_with_block(rate, block, &longest);
            let len = history_len(rate, block);
            assert!(len >= figure + block, "{rate} Hz block {block}: history {len}, longest figure {figure}");
            if block == 8192 {
                println!("{rate} Hz, largest block {block}: longest figure {figure}, history {len} samples, {:.2} MB for five stereo histories", (5 * 2 * 4 * len) as f64 / 1e6);
            }
        }
        // Linear phase turned on after `prepare`, then Zero Latency off: an impulse at the figure.
        let setup: Vec<(usize, f32)> = dynamics_off().into_iter().chain([(P_BAND_COUNT, 0.0), (P_ZERO_LATENCY, 1.0)]).collect();
        let mut m = module(false, &setup);
        m.prepare(rate, 512);
        m.set_linear_phase(true);
        let write = (rate as usize / 4) / 512 * 512;
        let impulse = write + (0.006 * rate) as usize;
        let mut left = vec![0.0f32; impulse + 3 * figure_with_block(rate, 512, &longest)];
        let mut right = left.clone();
        left[impulse] = 1.0;
        let mut new = 0;
        for start in (0..left.len()).step_by(512) {
            if start == write {
                m.set_param(P_ZERO_LATENCY, 0.0);
                new = m.latency();
            }
            let end = (start + 512).min(left.len());
            m.process(&mut left[start..end], &mut right[start..end]);
        }
        let at = left.iter().position(|v| v.abs() > 0.9);
        assert_eq!(at, Some(impulse + new), "{rate} Hz: the impulse after a late linear-phase switch, figure {new}");
    }
}

fn figure_with_block(rate: f32, block: usize, setup: &[(usize, f32)]) -> usize {
    let mut fresh = module(true, setup);
    fresh.prepare(rate, block);
    fresh.latency()
}

/// A reversal in a long block: Zero Latency on, written off, and on again some 20 ms later, just
/// before the paths' own cross-fade into the path without it, with a block of 8192 (and 4096)
/// samples after the second write. The stand-in for the figure on comes from the early path; it
/// must have programme for the whole block, so no silence, no dip and no step. The reviewer's case
/// (48 kHz, one band, dynamics off, 967 samples) and every sample around it, then the same at every
/// millisecond for both directions, dynamics on and both crossovers.
#[test]
fn a_reversal_in_a_long_block() {
    let mut failures = Vec::new();
    let rate = 48_000.0;
    let one_band: Vec<(usize, f32)> = dynamics_off().into_iter().chain([(P_BAND_COUNT, 0.0), (P_ZERO_LATENCY, 1.0)]).collect();
    let around: Vec<usize> = if cfg!(debug_assertions) { (700..1100).step_by(7).collect() } else { (600..1200).collect() };
    for &later in &around {
        for block in [8192usize, 4096] {
            let got = switch_in(&[block], rate, false, &one_band, &[(0, P_ZERO_LATENCY, 0.0), (later, P_ZERO_LATENCY, 1.0)]);
            check(&format!("one band, dynamics off, off then on {later} samples later, block {block}"), got, STEP, &mut failures);
        }
    }
    // Under a working compressor the unprocessed input would be a jump of the depth of its gain
    // reduction, where with dynamics off it sounds like the processed audio.
    let mut squeezed = hard_compression();
    squeezed.extend([(P_BAND_COUNT, 0.0), (P_ZERO_LATENCY, 1.0)]);
    for later in around.iter().copied().step_by(3) {
        let got = swell_in(&[8192], false, &squeezed, &[(0, P_ZERO_LATENCY, 0.0), (later, P_ZERO_LATENCY, 1.0)]);
        if got > SWELL_DB {
            failures.push(format!("one band, hard compression, off then on {later} samples later, block 8192: {got:+.1} dB"));
        }
    }
    let step = if cfg!(debug_assertions) { 4 } else { 1 };
    for linear in [false, true] {
        for (name, base, limit) in [("dynamics off", dynamics_off(), STEP), ("defaults", Vec::new(), STEP_DYNAMICS)] {
            for to in [0.0f32, 1.0] {
                let mut setup = base.clone();
                setup.extend([(P_BAND_COUNT, 3.0), (P_ZERO_LATENCY, 1.0 - to)]);
                for ms in (1..45).step_by(step) {
                    let later = ms * rate as usize / 1000;
                    let got = switch_in(&[8192], rate, linear, &setup, &[(0, P_ZERO_LATENCY, to), (later, P_ZERO_LATENCY, 1.0 - to)]);
                    check(&format!("linear {linear} {name}, Zero Latency {to} then back {ms} ms later, block 8192"), got, limit, &mut failures);
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} of them:\n{}", failures.len(), failures.join("\n"));
}

/// The early path goes on with the key from outside. With the linear-phase crossover a band hears
/// the key as late as the crossover makes the band, from a line the path keeps; a stand-in that
/// started with that line empty would hear no key for the crossover's delay (53 ms at 48 kHz).
/// One band, a gate that only the external key holds open (the input alone is far under its
/// threshold), no hold, 5 ms release, 90 dB range: switching Zero Latency on must not close it.
#[test]
fn the_key_goes_on_into_the_early_path() {
    let rate = 48_000.0;
    let mut setup = dynamics_off();
    setup.extend([
        (P_BAND_COUNT, 0.0),
        (P_ZERO_LATENCY, 0.0),
        (param("b1.gate.on"), 1.0),
        (param("b1.gate.threshold"), -30.0),
        (param("b1.gate.range"), 90.0),
        (param("b1.gate.hold"), 0.0),
        (param("b1.gate.release"), 5.0),
        (param("b1.gate.keySource"), 1.0),
    ]);
    for block in [64usize, 4096] {
        let mut m = module(true, &setup);
        m.prepare(rate, block);
        let at = (0.5 * rate) as usize / block * block;
        let n = at + (0.3 * rate) as usize;
        let tone = |hz: f64, level: f64| -> Vec<f32> { (0..n).map(|i| (level * (std::f64::consts::TAU * hz * i as f64 / f64::from(rate)).sin()) as f32).collect() };
        let input = tone(441.0, 0.003);
        let key = tone(1_000.0, 0.5);
        let mut left = input.clone();
        let mut right = input.clone();
        for start in (0..n).step_by(block) {
            if start == at {
                m.set_param(P_ZERO_LATENCY, 1.0);
            }
            let end = (start + block).min(n);
            m.process_keyed(&mut left[start..end], &mut right[start..end], &key[start..end], &key[start..end]);
        }
        let level = |x: &[f32]| 20.0 * ((x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt().max(1e-12)).log10();
        let window = (0.005 * rate) as usize;
        let open = level(&left[at - 4 * window..at]);
        // From the end of the 5 ms fade between the two delays (a tone faded between two delays
        // dips by itself): a gate that lost its key would close for the crossover's delay.
        let quietest = (at + lat_fade_samples(rate)..n - window).step_by(window / 2).map(|i| level(&left[i..i + window])).fold(f32::MAX, f32::min);
        assert!(open > level(&input[at - 4 * window..at]) - 1.0, "block {block}: the key holds the gate open before the switch: {open} dB");
        assert!(quietest > open - 1.0, "block {block}: the gate closed by {:.1} dB after the switch", open - quietest);
    }
}

/// The figure is the wanted settings', whatever box the paths have free: with unequal look-aheads
/// (band 5's gate looks 8 ms ahead), Zero Latency on, the early path heard, then five bands and
/// Zero Latency off at one boundary; and a band count write that changes the figure after a Zero
/// Latency write, before the paths have taken it. `latency()` is the settings' figure at once, it
/// stays there (no second move when the paths rotate), and the switch neither clicks nor drops.
#[test]
fn the_figure_is_the_wanted_settings() {
    let rate = 48_000.0;
    for (name, base, limit) in [("dynamics off", dynamics_off(), STEP), ("defaults", Vec::new(), STEP_DYNAMICS)] {
        let mut setup = base.clone();
        setup.extend([(P_BAND_COUNT, 2.0), (P_ZERO_LATENCY, 0.0), (param("b5.gate.lookahead"), 8.0)]);
        let ms = |ms: f32| (ms * 1e-3 * rate) as usize;
        let cases: [(&str, Vec<WriteAt>); 3] = [
            ("on, then five bands and off together", vec![(0, P_ZERO_LATENCY, 1.0), (ms(6.0), P_BAND_COUNT, 4.0), (ms(6.0), P_ZERO_LATENCY, 0.0)]),
            ("on, then five bands before the paths take it", vec![(0, P_ZERO_LATENCY, 1.0), (ms(2.0), P_BAND_COUNT, 4.0)]),
            ("off, then five bands before the paths take it", vec![(0, P_ZERO_LATENCY, 1.0), (ms(60.0), P_ZERO_LATENCY, 0.0), (ms(62.0), P_BAND_COUNT, 4.0)]),
        ];
        for (case, writes) in cases {
            for linear in [false, true] {
                let at = (0.25 * rate) as usize;
                let n = at + (0.35 * rate) as usize;
                let writes: Vec<(usize, usize, f32)> = writes.iter().map(|&(offset, index, value)| (at + offset, index, value)).collect();
                let mut m = module(linear, &setup);
                m.prepare(rate, MAX_BLOCK);
                let mut out = [programme(n, rate, false), programme(n, rate, true)];
                let mut settings = setup.clone();
                let (mut start, mut next) = (0, 0);
                let mut told = Vec::new();
                while start < n {
                    while let Some(&(when, index, value)) = writes.get(next) {
                        if when > start {
                            break;
                        }
                        m.set_param(index, value);
                        settings.push((index, value));
                        next += 1;
                    }
                    if next > 0 {
                        told.push((start, m.latency(), figure(rate, linear, &settings)));
                    }
                    let mut end = (start + 64).min(n);
                    if let Some(&(when, _, _)) = writes.get(next) {
                        end = end.min(when);
                    }
                    let [left, right] = &mut out;
                    m.process(&mut left[start..end], &mut right[start..end]);
                    start = end;
                }
                let last = writes.last().map_or(0, |w| w.0);
                for &(when, got, wanted) in told.iter().filter(|t| t.0 >= last) {
                    assert_eq!(got, wanted, "{name}, {case}, linear {linear}: latency() at {} after the last write", when - last);
                }
                let mut failures = Vec::new();
                check(&format!("{name}, {case}, linear {linear}"), measure(&out, at, rate), limit, &mut failures);
                assert!(failures.is_empty(), "{}", failures.join("\n"));
            }
        }
    }
}

/// `reset` in every phase of a Zero Latency switch, with and without a band count write in the
/// same block: afterwards the module plays exactly as a fresh one does that is reset at the
/// settings the reset leaves (the write taken when the paths had not taken the Zero Latency write
/// yet; still pending, as at 703dab6, when they had).
#[test]
fn reset_in_every_phase_is_a_fresh_start() {
    let rate = 48_000.0;
    let ms = |ms: f32| (ms * 1e-3 * rate) as usize;
    for linear in [false, true] {
        for (name, base) in [("dynamics off", dynamics_off()), ("defaults", Vec::new())] {
            for to in [1.0f32, 0.0] {
                for phase in [1.0f32, 4.0, 7.0, 12.0, 18.0, 30.0, 60.0, 120.0] {
                    for band_write in [false, true] {
                        let mut setup = base.clone();
                        setup.extend([(P_BAND_COUNT, 2.0), (P_ZERO_LATENCY, 1.0 - to)]);
                        let at = (0.25 * rate) as usize;
                        let mut m = module(linear, &setup);
                        m.prepare(rate, MAX_BLOCK);
                        let mut before = [programme(at + ms(phase), rate, false), programme(at + ms(phase), rate, true)];
                        let [left, right] = &mut before;
                        play(&mut m, rate, linear, &setup, &[(at, P_ZERO_LATENCY, to)], left, right);
                        if band_write {
                            m.set_param(P_BAND_COUNT, 4.0);
                        }
                        m.reset();
                        // The paths take a Zero Latency write 5 ms after it (the source's dip).
                        let taken = phase >= 5.0;
                        let mut settled = setup.clone();
                        settled.push((P_ZERO_LATENCY, to));
                        if band_write && !taken {
                            settled.push((P_BAND_COUNT, 4.0));
                        }
                        let mut fresh = module(linear, &settled);
                        fresh.prepare(rate, MAX_BLOCK);
                        if band_write && taken {
                            fresh.set_param(P_BAND_COUNT, 4.0);
                        }
                        fresh.reset();
                        assert_eq!(m.latency(), fresh.latency(), "{name} linear {linear} to {to}, reset {phase} ms after, band write {band_write}: the figure");
                        let n = ms(200.0);
                        let mut a = [programme(n, rate, false), programme(n, rate, true)];
                        let mut b = a.clone();
                        let [al, ar] = &mut a;
                        let [bl, br] = &mut b;
                        for start in (0..n).step_by(MAX_BLOCK) {
                            let end = (start + MAX_BLOCK).min(n);
                            m.process(&mut al[start..end], &mut ar[start..end]);
                            fresh.process(&mut bl[start..end], &mut br[start..end]);
                        }
                        let first = (0..n).find(|&i| al[i].to_bits() != bl[i].to_bits() || ar[i].to_bits() != br[i].to_bits());
                        assert_eq!(first, None, "{name} linear {linear} to {to}, reset {phase} ms after, band write {band_write}: differs from a fresh reset from sample {first:?}");
                    }
                }
            }
        }
    }
}

/// What the takeover costs: the block of a Zero Latency write at 384 kHz with every section on in
/// six bands and every look-ahead and hold at its top, against the blocks around it, at a 32-frame
/// block. A measurement for the report (`--ignored --nocapture`), not a test.
#[test]
#[ignore]
fn takeover_cost_at_384k() {
    let rate = 384_000.0;
    let mut setup: Vec<(usize, f32)> = PARAMS.iter().enumerate().filter(|(_, p)| p.id.ends_with(".on") || p.id.ends_with(".lookahead") || p.id.ends_with("Hold")).map(|(i, p)| (i, p.max)).collect();
    setup.extend([(P_BAND_COUNT, 5.0), (P_ZERO_LATENCY, 0.0)]);
    for linear in [false, true] {
        let mut m = module(linear, &setup);
        m.prepare(rate, 32);
        let mut left = programme(32, rate, false);
        let mut right = programme(32, rate, true);
        let time = |m: &mut Multiband, left: &mut [f32], right: &mut [f32]| {
            let clock = std::time::Instant::now();
            m.process(left, right);
            clock.elapsed().as_secs_f64() * 1e6
        };
        let mut ordinary = Vec::new();
        let mut writes = Vec::new();
        for _ in 0..2_000 {
            time(&mut m, &mut left, &mut right);
        }
        for round in 0..60 {
            m.set_param(P_ZERO_LATENCY, if round % 2 == 0 { 1.0 } else { 0.0 });
            writes.push(time(&mut m, &mut left, &mut right));
            for _ in 0..1_500 {
                ordinary.push(time(&mut m, &mut left, &mut right));
            }
        }
        let at = |v: &mut Vec<f64>, q: f64| {
            v.sort_by(f64::total_cmp);
            v[((v.len() - 1) as f64 * q) as usize]
        };
        println!(
            "384 kHz, linear {linear}, six bands, every section and look-ahead at its top: budget of a 32-frame block {:.1} us; ordinary blocks median {:.1} us, 99th percentile {:.1} us; write blocks median {:.1} us, slowest {:.1} us",
            32.0 / f64::from(rate) * 1e6,
            at(&mut ordinary, 0.5),
            at(&mut ordinary, 0.99),
            at(&mut writes, 0.5),
            at(&mut writes, 1.0),
        );
    }
}

/// How far the loudest 10 ms of the 300 ms after a first write rise over the 100 ms before it, in
/// dB, when the writes are played in blocks of these sizes. Under the hard compression of
/// `hard_compression` the unprocessed input stands about 19 dB over the processed programme.
fn swell_in(blocks: &[usize], linear: bool, setup: &[(usize, f32)], writes: &[WriteAt]) -> f32 {
    let rate = 48_000.0;
    let at = (0.25 * rate) as usize;
    let n = at + (0.3 * rate) as usize;
    let writes: Vec<WriteAt> = writes.iter().map(|&(offset, index, value)| (at + offset, index, value)).collect();
    let mut m = module(linear, setup);
    m.prepare(rate, blocks.iter().copied().max().unwrap_or(MAX_BLOCK).max(MAX_BLOCK));
    let mut out = [programme(n, rate, false), programme(n, rate, true)];
    let [left, right] = &mut out;
    play_in(blocks, &mut m, rate, linear, setup, &writes, left, right);
    let level = |x: &[f32]| 20.0 * ((x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt().max(1e-12)).log10();
    let window = (0.01 * rate) as usize;
    let tenth = (0.1 * rate) as usize;
    let mut worst = f32::MIN;
    for channel in &out {
        let steady = level(&channel[at - tenth..at]);
        let loudest = (at..n - window).step_by(window / 4).map(|i| level(&channel[i..i + window])).fold(f32::MIN, f32::max);
        worst = worst.max(loudest - steady);
    }
    worst
}

/// The loudest a write may make the programme under `hard_compression`: the source's own switch
/// starts its new path's compressors from rest, which swells by up to about 5 dB for 10 to 20 ms
/// (`a_switch_holds_the_level_under_gain_reduction`); the unprocessed input is about 19 dB.
const SWELL_DB: f32 = 7.0;

/// No write sequence makes the module play its unprocessed input while it reduces gain. A working
/// compressor (about 19 dB of gain reduction), band 3 looking 8 ms further ahead than the others,
/// three bands: Zero Latency on and off again, and off and on again, 1 to 40 ms apart; Zero Latency
/// on, then one band less, and one band more; blocks of 64, 256 and 2048, both crossovers. Each is
/// held to the swell of the source's own band count switch with the same settings.
#[test]
fn the_unprocessed_input_is_never_heard_under_gain_reduction() {
    let mut failures = Vec::new();
    let ms = |x: usize| x * 48;
    // Band 3's sections, each at most 10 ms ahead: 8 ms in one, 15 ms in two (10 + 5), 40 ms in four.
    type Chain = (&'static [(&'static str, f32)], Vec<usize>);
    let chains: [Chain; 3] = [
        (&[("comp", 8.0)], if cfg!(debug_assertions) { (1..=40).step_by(6).collect() } else { (1..=40).collect() }),
        (&[("comp", 10.0), ("gate", 5.0)], if cfg!(debug_assertions) { (8..=20).step_by(4).collect() } else { (8..=20).collect() }),
        (&[("comp", 10.0), ("gate", 10.0), ("deexp", 10.0), ("decomp", 10.0)], if cfg!(debug_assertions) { (8..=20).step_by(4).collect() } else { (8..=20).collect() }),
    ];
    for (chain, gaps) in &chains {
    for linear in [false, true] {
        for block in [64usize, 256, 2048] {
            for start in [0.0f32, 1.0] {
                let mut setup = hard_compression();
                setup.extend([(P_BAND_COUNT, 2.0), (P_ZERO_LATENCY, start)]);
                setup.extend(chain.iter().map(|&(section, ms)| (param(&format!("b3.{section}.lookahead")), ms)));
                let total: f32 = chain.iter().map(|&(_, ms)| ms).sum();
                let own = swell_in(&[block], linear, &setup, &[(0, P_BAND_COUNT, 3.0)]).max(0.0);
                let back = 1.0 - start;
                let sequences: Vec<(String, Vec<WriteAt>)> = gaps
                    .iter()
                    .flat_map(|&g| {
                        [
                            (format!("Zero Latency {back}, then {start} again {g} ms later"), vec![(0, P_ZERO_LATENCY, back), (ms(g), P_ZERO_LATENCY, start)]),
                            (format!("Zero Latency {back}, then one band more {g} ms later"), vec![(0, P_ZERO_LATENCY, back), (ms(g), P_BAND_COUNT, 3.0)]),
                        ]
                    })
                    .collect();
                for (name, writes) in sequences {
                    let got = swell_in(&[block], linear, &setup, &writes);
                    if got > SWELL_DB.max(own + 1.0) {
                        failures.push(format!("linear {linear} block {block}, a {total} ms chain: {name}: {got:+.1} dB (the source's own switch {own:+.1} dB)"));
                    }
                }
            }
        }
    }
    }
    assert!(failures.is_empty(), "{} of them:\n{}", failures.len(), failures.join("\n"));
}

/// Plays the programme of `switch` with the linear-phase crossover in mixed blocks, writes at
/// milliseconds after 0.25 s. Returns the worst and the samples in whose block `latency()` was not
/// the figure of the settings written so far.
fn linear_told(rate: f32, setup: &[(usize, f32)], writes: &[Write]) -> (Worst, usize) {
    let at = (0.25 * rate) as usize;
    let n = at + (0.35 * rate) as usize;
    let writes: Vec<WriteAt> = writes.iter().map(|&(ms, index, value)| (at + (ms * 1e-3 * rate) as usize, index, value)).collect();
    let mut m = module(true, setup);
    m.prepare(rate, MAX_BLOCK);
    let mut out = [programme(n, rate, false), programme(n, rate, true)];
    let [left, right] = &mut out;
    let mut settings = setup.to_vec();
    let mut want = m.latency();
    let (mut start, mut k, mut next, mut late) = (0, 0, 0, 0);
    while start < n {
        while let Some(&(when, index, value)) = writes.get(next) {
            if when > start {
                break;
            }
            m.set_param(index, value);
            settings.push((index, value));
            want = figure(rate, true, &settings);
            next += 1;
        }
        let mut len = BLOCKS[k % BLOCKS.len()].min(n - start);
        if let Some(&(when, _, _)) = writes.get(next) {
            len = len.min(when - start);
        }
        if m.latency() != want {
            late += len;
        }
        m.process(&mut left[start..start + len], &mut right[start..start + len]);
        start += len;
        k += 1;
    }
    (measure(&out, at, rate), late)
}

/// Band 4 looks 8 ms further ahead than the others: four bands have a longer figure than three.
fn unequal(bands: f32) -> Vec<(usize, f32)> {
    vec![(P_BAND_COUNT, bands), (param("b4.gate.lookahead"), 8.0)]
}

/// With the linear-phase crossover and unequal look-aheads, a band count write that adds or takes
/// away the band looking furthest ahead, a slope write with it or after it, a reversal during the
/// switch and a sweep of writes 7 ms apart tell the wanted settings' figure in the write's block and
/// in every block after it (the figure used to stay until the new path had filled: about 107 ms at
/// 48 kHz), at 44.1 to 384 kHz in mixed blocks; the audio neither drops nor clicks.
#[test]
fn linear_band_count_and_slope_writes_are_told_at_once() {
    let sequences: [(&str, f32, &[Write]); 6] = [
        ("one band more", 2.0, &[(0.0, P_BAND_COUNT, 3.0)]),
        ("one band less", 3.0, &[(0.0, P_BAND_COUNT, 2.0)]),
        ("one band more and the slope", 2.0, &[(0.0, P_BAND_COUNT, 3.0), (0.0, P_XOVER_SLOPE, 2.0)]),
        ("one band less, the slope 20 ms later", 3.0, &[(0.0, P_BAND_COUNT, 2.0), (20.0, P_XOVER_SLOPE, 2.0)]),
        ("one band more, back 30 ms later", 2.0, &[(0.0, P_BAND_COUNT, 3.0), (30.0, P_BAND_COUNT, 2.0)]),
        ("a sweep 7 ms apart", 2.0, &[(0.0, P_BAND_COUNT, 3.0), (7.0, P_BAND_COUNT, 1.0), (14.0, P_XOVER_SLOPE, 2.0), (21.0, P_BAND_COUNT, 4.0), (28.0, P_BAND_COUNT, 2.0)]),
    ];
    let mut failures = Vec::new();
    for rate in [44_100.0f32, 48_000.0, 96_000.0, 384_000.0] {
        assert!(figure(rate, true, &unequal(3.0)) > figure(rate, true, &unequal(2.0)), "{rate} Hz: the look-aheads are not unequal");
        for (name, bands, writes) in sequences {
            let (got, late) = linear_told(rate, &unequal(bands), writes);
            if late > 0 {
                failures.push(format!("{rate} Hz, {name}: the figure was late for {late} samples"));
            }
            check(&format!("{rate} Hz, {name}"), got, STEP_DYNAMICS, &mut failures);
        }
    }
    assert!(failures.is_empty(), "{} of them:\n{}", failures.len(), failures.join("\n"));
}

/// With the linear-phase crossover and equal look-aheads, band count and slope writes leave the
/// figure where it is in every block, and the audio neither drops nor clicks.
#[test]
fn linear_equal_figure_writes_keep_the_figure() {
    let mut failures = Vec::new();
    for rate in [44_100.0f32, 96_000.0] {
        for writes in [&[(0.0, P_BAND_COUNT, 3.0)][..], &[(0.0, P_XOVER_SLOPE, 2.0)], &[(0.0, P_BAND_COUNT, 1.0), (7.0, P_XOVER_SLOPE, 0.0), (14.0, P_BAND_COUNT, 4.0)]] {
            let setup = [(P_BAND_COUNT, 2.0)];
            let (got, late) = linear_told(rate, &setup, writes);
            assert_eq!(figure(rate, true, &setup), figure(rate, true, &[(P_BAND_COUNT, 4.0)]), "the look-aheads are not equal");
            if late > 0 {
                failures.push(format!("{rate} Hz, {writes:?}: the figure moved for {late} samples"));
            }
            check(&format!("{rate} Hz, {writes:?}"), got, STEP_DYNAMICS, &mut failures);
        }
    }
    assert!(failures.is_empty(), "{} of them:\n{}", failures.len(), failures.join("\n"));
}

/// With the linear-phase crossover and unequal look-aheads, `reset` at any point of a band count
/// switch (one band more, one band less, one band more and back) tells the wanted settings' figure
/// and plays exactly as a fresh module reset at those settings.
#[test]
fn linear_reset_mid_switch_is_a_fresh_start() {
    let rate = 48_000.0;
    let ms = |ms: f32| (ms * 1e-3 * rate) as usize;
    for (name, from, writes) in [("one band more", 2.0f32, &[(0.0f32, 3.0f32)][..]), ("one band less", 3.0, &[(0.0, 2.0)]), ("one band more and back", 2.0, &[(0.0, 3.0), (3.0, 2.0)])] {
        for phase in [0.5f32, 1.0, 4.0, 7.0, 12.0, 30.0, 60.0, 110.0, 200.0] {
            let setup = unequal(from);
            let at = (0.25 * rate) as usize;
            let len = at + ms(phase);
            let played: Vec<WriteAt> = writes.iter().map(|&(t, value)| (at + ms(t), P_BAND_COUNT, value)).filter(|w| w.0 < len).collect();
            let mut m = module(true, &setup);
            m.prepare(rate, MAX_BLOCK);
            let mut before = [programme(len, rate, false), programme(len, rate, true)];
            let [left, right] = &mut before;
            play(&mut m, rate, true, &setup, &played, left, right);
            let mut settled = setup.clone();
            settled.extend(played.iter().map(|&(_, index, value)| (index, value)));
            m.reset();
            let mut fresh = module(true, &settled);
            fresh.prepare(rate, MAX_BLOCK);
            fresh.reset();
            assert_eq!(m.latency(), fresh.latency(), "{name}, reset {phase} ms after: the figure");
            let n = ms(300.0);
            let mut a = [programme(n, rate, false), programme(n, rate, true)];
            let mut b = a.clone();
            let [al, ar] = &mut a;
            let [bl, br] = &mut b;
            for start in (0..n).step_by(MAX_BLOCK) {
                let end = (start + MAX_BLOCK).min(n);
                m.process(&mut al[start..end], &mut ar[start..end]);
                fresh.process(&mut bl[start..end], &mut br[start..end]);
                assert_eq!(m.latency(), fresh.latency(), "{name}, reset {phase} ms after: the figure at {end}");
            }
            let first = (0..n).find(|&i| al[i].to_bits() != bl[i].to_bits() || ar[i].to_bits() != br[i].to_bits());
            assert_eq!(first, None, "{name}, reset {phase} ms after: differs from a fresh reset from sample {first:?}");
        }
    }
}
