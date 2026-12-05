//! `ResonanceSuppressor::set_unmask`: with a key and the Sidechain switch on, the input is ducked
//! bin by bin where the key has energy over the floor. The key alone says where; the level of the
//! input that is cut says nothing. Off, which is how the module comes, nothing is different: the
//! other test files check that.

use olm_api::Module;
use reso_suppress::ResonanceSuppressor;

const SR: f64 = 48000.0;
const LEN: usize = 48000 * 4;
/// The spacing of the suppressor's bins at this rate: 48000 / 2048.
const BIN: f64 = 23.4375;

fn white(level: f32, seed: u64) -> Vec<f32> {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..LEN)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            ((state >> 40) as f32 / (1u64 << 23) as f32 - 1.0) * level
        })
        .collect()
}

/// Sines at `freqs`, each `level` high.
fn tones(freqs: &[f64], level: f32) -> Vec<f32> {
    (0..LEN).map(|i| freqs.iter().map(|f| level * (std::f64::consts::TAU * f * i as f64 / SR).sin() as f32).sum()).collect()
}

/// The power of `x` within half a bin of `f`, in dB, over the second half of the signal.
fn level_at(x: &[f32], f: f64, delay: usize) -> f64 {
    let start = LEN / 2;
    let mut power = 0.0;
    for step in -4..=4 {
        let w = std::f64::consts::TAU * (f + step as f64 * BIN / 8.0) / SR;
        let (c, s) = (w.cos(), w.sin());
        let (mut re, mut im, mut pr, mut pi) = (0.0, 0.0, 1.0, 0.0);
        for i in start..LEN - 4096 {
            let v = f64::from(x[i + delay]);
            re += v * pr;
            im += v * pi;
            (pr, pi) = (pr * c - pi * s, pr * s + pi * c);
        }
        power += re * re + im * im;
    }
    10.0 * (power + 1e-30).log10()
}

fn suppressor(unmask: bool, settings: &[(&str, f32)]) -> ResonanceSuppressor {
    let mut m = ResonanceSuppressor::default();
    m.set_unmask(unmask);
    for (id, value) in settings {
        m.set_param(ResonanceSuppressor::param_index(id).unwrap_or_else(|| panic!("{id}")), *value);
    }
    m.prepare(SR as f32, 512);
    m
}

/// `target` through the suppressor with `key`, both channels alike.
fn keyed(m: &mut ResonanceSuppressor, target: &[f32], key: &[f32]) -> Vec<f32> {
    let (mut l, mut r) = (target.to_vec(), target.to_vec());
    for at in (0..LEN).step_by(512) {
        let end = (at + 512).min(LEN);
        let (x, y) = (&mut l[at..end], &mut r[at..end]);
        m.process_keyed(x, y, &key[at..end], &key[at..end]);
    }
    l
}

/// How far `out` is from `input` delayed by the latency, in dB of the input, over the second half.
fn null(out: &[f32], input: &[f32], late: usize) -> f64 {
    let (mut err, mut reference) = (0.0f64, 0.0f64);
    for i in LEN / 2..LEN - 4096 {
        err += (f64::from(out[i + late]) - f64::from(input[i])).powi(2);
        reference += f64::from(input[i]).powi(2);
    }
    10.0 * (err / reference + 1e-30).log10()
}

const UNMASK: [(&str, f32); 3] = [("sidechain", 1.0), ("depth", 100.0), ("sharpness", 100.0)];

/// A key of eight partials, 20 bins apart, and a broadband target. The target is cut at the
/// partials and left alone between them, by the same amounts whether the target is loud or quiet.
#[test]
fn the_key_says_where_and_the_targets_level_says_nothing() {
    let partials: Vec<f64> = (1..=8).map(|m| 20.0 * BIN * m as f64).collect();
    let between: Vec<f64> = (1..=8).map(|m| 20.0 * BIN * (m as f64 + 0.5)).collect();
    let key = tones(&partials, 0.1);
    let mut means = Vec::new();
    for level in [0.3f32, 0.03] {
        let target = white(level, 11);
        let mut m = suppressor(true, &UNMASK);
        let late = m.latency();
        let out = keyed(&mut m, &target, &key);
        let change = |freqs: &[f64]| -> Vec<f64> { freqs.iter().map(|f| level_at(&out, *f, late) - level_at(&target, *f, 0)).collect() };
        let (at_key, off_key) = (change(&partials), change(&between));
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        println!("target at {:.0} dB: in the key's bins {:.1?} dB (mean {:.1}), between them {:.2?} dB (mean {:.2})", 20.0 * level.log10(), at_key, mean(&at_key), off_key, mean(&off_key));
        assert!(at_key.iter().all(|c| *c < -9.0), "{at_key:?}");
        assert!(off_key.iter().all(|c| c.abs() < 0.3), "{off_key:?}");
        means.push((mean(&at_key), mean(&off_key)));
    }
    assert!((means[0].0 - means[1].0).abs() < 0.3 && (means[0].1 - means[1].1).abs() < 0.1, "the cut depends on the target's level: {means:?}");
}

/// A key that is silent cuts nothing, a key under the floor cuts nothing, and without a key or
/// with the Sidechain switch off the switch changes nothing.
#[test]
fn no_key_no_cut() {
    let target = white(0.3, 12);
    let reference = |settings: &[(&str, f32)]| {
        let mut m = suppressor(false, settings);
        let late = m.latency();
        (keyed(&mut m, &target, &vec![0.0; LEN]), late)
    };
    // What the module gives with depth 0: the delayed input, as near as its transform returns it.
    let (idle, late) = reference(&[("depth", 0.0)]);
    let floor = null(&idle, &target, late);
    let silent = keyed(&mut suppressor(true, &UNMASK), &target, &vec![0.0; LEN]);
    let quiet = keyed(&mut suppressor(true, &UNMASK), &target, &tones(&[1000.0, 3000.0], 10f32.powf(-90.0 / 20.0)));
    println!("depth 0: {floor:.1} dB from the delayed input; unmask with a silent key {:.1} dB, with a key at -90 dB (floor -80) {:.1} dB", null(&silent, &target, late), null(&quiet, &target, late));
    assert!(floor < -120.0 && null(&silent, &target, late) < -120.0 && null(&quiet, &target, late) < -120.0);
    // Depth 0 with a loud key, unmask on: nothing, and the same latency.
    let loud = tones(&[1000.0, 3000.0], 0.3);
    let mut m = suppressor(true, &[("sidechain", 1.0), ("depth", 0.0)]);
    assert_eq!(m.latency(), late);
    assert!(null(&keyed(&mut m, &target, &loud), &target, late) < -120.0);
    // The Sidechain switch off: the key is not used, and unmask changes nothing at all.
    let settings = [("sidechain", 0.0), ("depth", 100.0)];
    let (off, on) = (keyed(&mut suppressor(false, &settings), &target, &loud), keyed(&mut suppressor(true, &settings), &target, &loud));
    assert!(off == on, "unmask changed the suppressor without a key");
}

/// A second-order low-pass or high-pass (Q 0.707), run twice, in place.
fn filter(x: &mut [f32], hz: f64, high: bool) {
    let w = std::f64::consts::TAU * hz / SR;
    let (alpha, c) = (w.sin() / 2f64.sqrt(), w.cos());
    let b1 = if high { -(1.0 + c) } else { 1.0 - c };
    let (b0, a0, a1, a2) = (b1.abs() / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha);
    for _ in 0..2 {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for v in x.iter_mut() {
            let x0 = f64::from(*v);
            let y0 = (b0 * x0 + b1 * x1 + b0 * x2 - a1 * y1 - a2 * y2) / a0;
            (x2, x1, y2, y1) = (x1, x0, y1, y0);
            *v = y0 as f32;
        }
    }
}

/// What it is for and what the module's own keyed mode does not do: a key that fills a band
/// without sticking out anywhere (a sung consonant, a breath) ducks that whole band; the
/// suppressor proper, which looks for what rings in the key, finds little in it.
#[test]
fn a_broad_key_ducks_its_whole_band() {
    // Noise from 1 to 5 kHz, falling by 24 dB per octave on both sides.
    let mut key = white(0.3, 14);
    filter(&mut key, 1000.0, true);
    filter(&mut key, 5000.0, false);
    let target = white(0.3, 13);
    let probes = [60.0, 125.0, 1500.0, 2200.0, 3000.0, 4000.0, 20_000.0];
    let mut rows = Vec::new();
    for unmask in [true, false] {
        let mut m = suppressor(unmask, &UNMASK);
        let late = m.latency();
        let out = keyed(&mut m, &target, &key);
        let change: Vec<f64> = probes.iter().map(|f| level_at(&out, *f, late) - level_at(&target, *f, 0)).collect();
        println!("{}: at 60 Hz, 125 Hz, 1.5, 2.2, 3, 4, 20 kHz {change:.1?} dB", if unmask { "unmask" } else { "the module's keyed mode" });
        rows.push(change);
    }
    let (inside, outside) = (2..6, [0, 1, 6]);
    assert!(inside.clone().all(|i| rows[0][i] < -10.0), "unmask does not duck the key's band: {:?}", rows[0]);
    assert!(outside.iter().all(|i| rows[0][*i].abs() < 0.3), "unmask cuts where the key is under the floor: {:?}", rows[0]);
    assert!(inside.clone().all(|i| rows[1][i] > -3.0), "the module's keyed mode: {:?}", rows[1]);
}
