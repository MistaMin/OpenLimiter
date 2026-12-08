//! A live change of band count, crossover slope or Zero Latency: the old path sounds until the
//! new one is filled, then the two cross-fade. No silence, no hole in the level, no click.
use multiband::{lat_fade_samples, Multiband, LAT_FADE_MS, LAYOUT, MAX_BANDS, P_BAND_COUNT, P_XOVER_SLOPE, P_ZERO_LATENCY};
use olm_api::Module;

const BLOCK: usize = 128;
/// The level of a 10 ms window may fall this far below the lower of the two steady levels. A
/// cross-fade between two paths whose phases differ costs level: 3 dB on average for unrelated
/// phases, somewhat more when the strong tones line up badly.
const DIP_DB: f32 = 4.5;
/// The largest sample-to-sample step over the programme's own, with the dynamics off: no click.
const STEP: f32 = 1.1;
/// The same with the default compressors and limiter on. The new path starts them from rest, as
/// the source engine does, so it is briefly louder, and its steps with it, while they attack.
const STEP_DYNAMICS: f32 = 1.45;
/// Seconds of programme before the switch, and after it.
const BEFORE: f32 = 0.5;
const AFTER: f32 = 0.7;

/// Eight steady tones with no common period, spread over all six bands.
fn programme(n: usize, rate: f32, right: bool) -> Vec<f32> {
    const TONES: [f64; 8] = [137.0, 293.0, 521.0, 953.0, 1789.0, 3371.0, 6173.0, 11_777.0];
    (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            TONES
                .iter()
                .enumerate()
                .map(|(k, hz)| 0.06 * (std::f64::consts::TAU * hz * t + k as f64 * if right { 2.3 } else { 1.7 }).sin())
                .sum::<f64>() as f32
        })
        .collect()
}

fn render(module: &mut Multiband, rate: f32, change: &[(usize, f32)]) -> ([Vec<f32>; 2], usize) {
    let switch = (BEFORE * rate) as usize / BLOCK * BLOCK;
    let n = switch + (AFTER * rate) as usize;
    let mut out = [programme(n, rate, false), programme(n, rate, true)];
    let [left, right] = &mut out;
    for (block, (l, r)) in left.chunks_mut(BLOCK).zip(right.chunks_mut(BLOCK)).enumerate() {
        if block * BLOCK == switch {
            for &(index, value) in change {
                module.set_param(index, value);
            }
        }
        module.process(l, r);
    }
    (out, switch)
}

#[derive(Clone, Copy, Default)]
struct Worst {
    /// Longest run of exact zeros after the switch, samples.
    zeros: usize,
    /// Deepest 10 ms level below the steady one, dB, positive.
    dip: f32,
    /// Largest step after the switch over the largest steady step.
    step: f32,
}

impl Worst {
    fn merge(&mut self, other: Worst) {
        self.zeros = self.zeros.max(other.zeros);
        self.dip = self.dip.max(other.dip);
        self.step = self.step.max(other.step);
    }
}

fn measure(out: &[Vec<f32>; 2], switch: usize, rate: f32) -> Worst {
    let window = (0.01 * rate) as usize;
    let hop = (0.001 * rate) as usize;
    let tenth = (0.1 * rate) as usize;
    let mut worst = Worst::default();
    for channel in out {
        let n = channel.len();
        let quietest = |from: usize, to: usize| {
            (from..to - window)
                .step_by(hop)
                .map(|at| (channel[at..at + window].iter().map(|v| v * v).sum::<f32>() / window as f32).sqrt())
                .fold(f32::MAX, f32::min)
        };
        let largest = |from: usize, to: usize| channel[from..to].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        let during = (switch - window, switch + 3 * tenth);
        let steady = quietest(switch - tenth, switch).min(quietest(n - tenth, n));
        let own = largest(switch - tenth, switch).max(largest(n - tenth, n));
        let mut run = 0;
        let mut zeros = 0;
        for &sample in &channel[switch..] {
            run = if sample == 0.0 { run + 1 } else { 0 };
            zeros = zeros.max(run);
        }
        worst.merge(Worst { zeros, dip: 20.0 * (steady / quietest(during.0, during.1).max(1e-9)).log10(), step: largest(during.0, during.1) / own });
    }
    worst
}

fn switch(rate: f32, linear: bool, setup: &[(usize, f32)], change: &[(usize, f32)]) -> Worst {
    let mut module = Multiband::default();
    module.set_linear_phase(linear);
    for &(index, value) in setup {
        module.set_param(index, value);
    }
    module.prepare(rate, BLOCK);
    let (out, at) = render(&mut module, rate, change);
    // The module ends where a fresh one with the new settings starts.
    let mut fresh = Multiband::default();
    fresh.set_linear_phase(linear);
    for &(index, value) in setup.iter().chain(change) {
        fresh.set_param(index, value);
    }
    fresh.prepare(rate, BLOCK);
    assert_eq!(module.latency(), fresh.latency(), "latency after the switch, {setup:?} -> {change:?}");
    measure(&out, at, rate)
}

fn check(kind: &str, rate: f32, case: String, limit: f32, got: Worst, worst: &mut Worst, failures: &mut Vec<String>) {
    worst.merge(got);
    if got.zeros > 1 || got.dip > DIP_DB || got.step > limit {
        failures.push(format!("{kind} {rate} Hz {case}: {} zeros, dip {:.2} dB, step {:.3}", got.zeros, got.dip, got.step));
    }
}

fn report(rate: f32, kind: &str, worst: Worst) {
    println!("{rate} Hz {kind}: longest silence {} samples, deepest dip {:.2} dB, largest step {:.3} x the programme's", worst.zeros, worst.dip, worst.step);
}

/// Every section and the limiter off.
fn dynamics_off() -> Vec<(usize, f32)> {
    let sections = LAYOUT.bands.iter().flat_map(|band| band.sections.iter().map(|s| (s.on, 0.0)));
    sections.chain([(LAYOUT.limiter.on, 0.0)]).collect()
}

fn every_switch(rate: f32) {
    let mut failures = Vec::new();
    for (name, base, limit) in [("defaults", Vec::new(), STEP_DYNAMICS), ("dynamics off", dynamics_off(), STEP)] {
        let mut run = |kind: &str, case: String, setup: &[(usize, f32)], change: (usize, f32), worst: &mut Worst| {
            let setup = [&base[..], setup].concat();
            let got = switch(rate, false, &setup, &[change]);
            check(kind, rate, format!("{name}, {case}"), limit, got, worst, &mut failures);
        };

        let mut worst = Worst::default();
        for slope in 0..3 {
            for from in 0..MAX_BANDS {
                for to in (0..MAX_BANDS).filter(|&to| to != from) {
                    let setup = [(P_XOVER_SLOPE, slope as f32), (P_BAND_COUNT, from as f32)];
                    run("bands", format!("slope {slope}, {} -> {}", from + 1, to + 1), &setup, (P_BAND_COUNT, to as f32), &mut worst);
                }
            }
        }
        report(rate, &format!("{name}, band count"), worst);

        let mut worst = Worst::default();
        for bands in 0..MAX_BANDS {
            for from in 0..3 {
                for to in (0..3).filter(|&to| to != from) {
                    let setup = [(P_BAND_COUNT, bands as f32), (P_XOVER_SLOPE, from as f32)];
                    run("slope", format!("{} bands, {from} -> {to}", bands + 1), &setup, (P_XOVER_SLOPE, to as f32), &mut worst);
                }
            }
        }
        report(rate, &format!("{name}, slope"), worst);

        let mut worst = Worst::default();
        for bands in 0..MAX_BANDS {
            for slope in 0..3 {
                for to in [1.0, 0.0] {
                    let setup = [(P_BAND_COUNT, bands as f32), (P_XOVER_SLOPE, slope as f32), (P_ZERO_LATENCY, 1.0 - to)];
                    run("zero latency", format!("{} bands, slope {slope}, to {to}", bands + 1), &setup, (P_ZERO_LATENCY, to), &mut worst);
                }
            }
        }
        report(rate, &format!("{name}, zero latency"), worst);
    }
    assert!(failures.is_empty(), "{} of the switches:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn live_switches_keep_sounding_at_44100() {
    every_switch(44_100.0);
}

#[test]
fn live_switches_keep_sounding_at_48000() {
    every_switch(48_000.0);
}

#[test]
fn live_switches_keep_sounding_at_96000() {
    every_switch(96_000.0);
}

/// All four sections on, so that gates and expanders start from rest in the new path; and the
/// linear-phase crossover.
#[test]
fn live_switches_keep_sounding_with_every_section_and_with_linear_phase() {
    let mut failures = Vec::new();
    for linear in [false, true] {
        let mut worst = Worst::default();
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            let mut setup: Vec<(usize, f32)> = LAYOUT.bands.iter().flat_map(|band| band.sections.iter().map(|s| (s.on, 1.0))).collect();
            setup.push((P_ZERO_LATENCY, 0.0));
            for change in [(P_BAND_COUNT, 5.0), (P_BAND_COUNT, 0.0), (P_XOVER_SLOPE, 2.0), (P_XOVER_SLOPE, 0.0), (P_ZERO_LATENCY, 1.0)] {
                let got = switch(rate, linear, &setup, &[change]);
                check("all sections", rate, format!("linear {linear}, {change:?}"), STEP_DYNAMICS, got, &mut worst, &mut failures);
            }
            setup.push((P_ZERO_LATENCY, 1.0));
            let got = switch(rate, linear, &setup, &[(P_ZERO_LATENCY, 0.0)]);
            check("all sections", rate, format!("linear {linear}, zero latency off"), STEP_DYNAMICS, got, &mut worst, &mut failures);
        }
        println!("all rates, all sections, linear phase {linear}: longest silence {} samples, deepest dip {:.2} dB, largest step {:.3} x", worst.zeros, worst.dip, worst.step);
    }
    assert!(failures.is_empty(), "{} of the switches:\n{}", failures.len(), failures.join("\n"));
}

/// Changes arriving faster than a switch takes: one restarts the path still filling, one asked for
/// during a cross-fade waits behind it. The level holds throughout, and the last request wins.
/// Dynamics off, so every topology has the same steady level.
#[test]
fn switches_that_pile_up_keep_sounding() {
    for linear in [false, true] {
        let rate = 48_000.0;
        let mut module = Multiband::default();
        module.set_linear_phase(linear);
        for (index, value) in dynamics_off() {
            module.set_param(index, value);
        }
        module.prepare(rate, BLOCK);
        let n = 6 * 48_000;
        let mut out = [programme(n, rate, false), programme(n, rate, true)];
        let mut seed = 99u32;
        let mut random = move |below: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % below
        };
        let mut last = [(P_BAND_COUNT, 3.0), (P_XOVER_SLOPE, 1.0), (P_ZERO_LATENCY, 0.0)];
        let (mut at, mut next) = (0, 24_000);
        while at < n {
            if at >= next && at < n - 48_000 {
                let which = random(3) as usize;
                last[which].1 = random([6, 3, 2][which]) as f32;
                module.set_param(last[which].0, last[which].1);
                // From inside the dip to well past a whole switch, the linear crossover's too.
                let span = [300, 1_500, 8_000][random(3) as usize];
                next = at + 1 + random(span) as usize;
            }
            let end = (at + 1 + random(BLOCK as u32) as usize).min(n);
            let [left, right] = &mut out;
            module.process(&mut left[at..end], &mut right[at..end]);
            at = end;
        }
        let mut fresh = Multiband::default();
        fresh.set_linear_phase(linear);
        for (index, value) in dynamics_off().into_iter().chain(last) {
            fresh.set_param(index, value);
        }
        fresh.prepare(rate, BLOCK);
        assert_eq!(module.latency(), fresh.latency(), "linear {linear}");
        for channel in &out {
            let level = |from: usize| (channel[from..from + 480].iter().map(|v| v * v).sum::<f32>() / 480.0).sqrt();
            let steady = (14_400..23_520).step_by(48).map(level).fold(f32::MAX, f32::min);
            let lowest = (24_000..n - 480).step_by(48).map(level).fold(f32::MAX, f32::min);
            let down = 20.0 * (steady / lowest).log10();
            println!("switches piling up, linear phase {linear}: lowest 10 ms level {down:.2} dB under the first steady one");
            assert!(down < DIP_DB, "{down} dB");
            assert!(channel[24_000..].windows(2).all(|pair| pair != [0.0, 0.0]));
        }
    }
}

/// The case that measured the fault: a 153 Hz sine, defaults, four bands to six.
#[test]
fn live_band_count_switch_has_no_silence() {
    let mut module = Multiband::default();
    module.prepare(48_000.0, 64);
    let mut out: Vec<f32> = (1..=120 * 64).map(|i| 0.4 * (0.02 * i as f32).sin()).collect();
    for (block, left) in out.chunks_mut(64).enumerate() {
        if block == 40 {
            module.set_param(P_BAND_COUNT, 5.0);
        }
        let mut right = left.to_vec();
        module.process(left, &mut right);
    }
    let (mut run, mut longest) = (0usize, 0usize);
    for &sample in &out[40 * 64..] {
        run = if sample.abs() < 1e-4 { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    println!("live band-count switch: longest stretch under -80 dBFS: {longest} samples");
    assert!(longest <= 1, "{longest} samples");
}

/// `latency()` is the delay of what is heard, and a Zero Latency write moves it in its own block.
/// One band with everything off is a pure delay, so the output says which delay it carries: the
/// old one until the write, a linear fade of `LAT_FADE_MS` (the code's own figure,
/// `lat_fade_samples`) in which the new delay's share only rises, and from the fade's end the new
/// delay alone, exactly. (Until 703dab6 the figure moved in the middle of the 10 ms cross-fade,
/// 64 to 96 ms after the write, and the old delay held until then.)
#[test]
fn latency_changes_in_the_middle_of_the_cross_fade() {
    for rate in [44_100.0f32, 48_000.0, 96_000.0] {
        for to_zero in [true, false] {
            let mut module = Multiband::default();
            module.set_param(P_BAND_COUNT, 0.0);
            module.set_param(LAYOUT.limiter.on, 0.0);
            module.set_param(P_ZERO_LATENCY, if to_zero { 0.0 } else { 1.0 });
            for section in &LAYOUT.bands[0].sections {
                module.set_param(section.on, 0.0);
            }
            module.prepare(rate, 64);
            let old = module.latency();
            let mut seed = 7u32;
            let input: Vec<f32> = (0..(0.2 * rate) as usize)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
                })
                .collect();
            let at = input.len() / 4;
            let (mut out, mut latencies) = (input.clone(), Vec::new());
            for (i, sample) in out.iter_mut().enumerate() {
                if i == at {
                    module.set_param(P_ZERO_LATENCY, if to_zero { 1.0 } else { 0.0 });
                }
                let mut right = [*sample];
                module.process(std::slice::from_mut(sample), &mut right);
                latencies.push(module.latency());
            }
            let new = module.latency();
            assert!(old != new && (old == 0) != (new == 0), "{old} -> {new}");
            let changed = latencies.iter().position(|&l| l == new).unwrap();
            assert!(latencies[..changed].iter().all(|&l| l == old) && latencies[changed..].iter().all(|&l| l == new));
            assert_eq!(changed, at, "{rate} Hz: the figure moves in the block of the write");
            let fade = lat_fade_samples(rate);
            assert_eq!(fade, (LAT_FADE_MS * 1e-3 * rate).round() as usize);
            let mut rising = 0.0f32;
            let delayed = |i: usize, d: usize| if i >= d { input[i - d] } else { 0.0 };
            let mut mixed = 0usize;
            for (i, &heard) in out.iter().enumerate().skip(old.max(new)) {
                let (a, b) = (delayed(i, old), delayed(i, new));
                if heard != a && heard != b {
                    mixed += 1;
                }
                if (b - a).abs() > 0.05 {
                    let mix = (heard - a) / (b - a);
                    if i < changed {
                        assert!(mix < 0.51, "{rate} Hz sample {i}: {mix} of the new path before latency() moved");
                    } else if i < changed + fade {
                        assert!(mix >= rising - 1e-4, "{rate} Hz sample {i}: the new share fell back from {rising} to {mix}");
                        rising = rising.max(mix);
                    } else {
                        assert!(mix > 0.49, "{rate} Hz sample {i}: {mix} of the new path after the fade");
                    }
                }
                if i < changed {
                    assert_eq!(heard.to_bits(), a.to_bits(), "{rate} Hz sample {i}: not the old delay before the write");
                } else if i >= changed + fade {
                    assert_eq!(heard.to_bits(), b.to_bits(), "{rate} Hz sample {i}: not the new delay after the fade");
                }
            }
            assert!(mixed > fade * 9 / 10 && mixed <= fade + 1, "{rate} Hz: {mixed} samples between the two delays");
        }
    }
}
