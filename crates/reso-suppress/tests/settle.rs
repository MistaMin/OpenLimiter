//! The module returns to exactly the state of a fresh object after a run of digital silence.
//!
//! The first test of this task: a signal, then a stretch of exact digital silence of the length
//! the module says it needs (`settle_samples`), then the same signal again, compared against a
//! fresh object prepared the same way, bit for bit, in blocks of mixed sizes, at 44.1, 48 and
//! 96 kHz, at the defaults and at the settings that hold state longest.

use olm_api::Module;
use reso_suppress::{
    view, ResonanceSuppressor, P_ATTACK, P_DEPTH, P_HARD, P_RELEASE, SETTLE_BOUND,
};

const CHUNK: usize = 1024;
const RATES: [f32; 3] = [44_100.0, 48_000.0, 96_000.0];
/// Mixed block sizes, as a host would give them.
const BLOCKS: [usize; 8] = [64, 255, 1, 512, 97, 31, 700, 13];

fn make(sr: f32, values: &[(usize, f32)]) -> ResonanceSuppressor {
    let mut m = ResonanceSuppressor::default();
    m.prepare(sr, CHUNK);
    for &(index, value) in values {
        m.set_param(index, value);
    }
    m
}

fn random(state: &mut u64) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    ((*state >> 40) as f32 / 8_388_608.0) - 1.0
}

/// A deterministic, music-like stereo signal: pink-ish noise plus a few tones, with a slow
/// level curve. Peaks stay below full scale.
fn program(len: usize, sr: f32, seed: u64) -> (Vec<f32>, Vec<f32>) {
    let mut left = Vec::with_capacity(len);
    let mut right = Vec::with_capacity(len);
    let mut state = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    let mut lp_l = 0.0f32;
    let mut lp_r = 0.0f32;
    for i in 0..len {
        let t = i as f32 / sr;
        let wl = random(&mut state);
        let wr = random(&mut state);
        lp_l += 0.08 * (wl - lp_l);
        lp_r += 0.08 * (wr - lp_r);
        let env = (0.5
            + 0.35 * (2.0 * core::f32::consts::PI * 0.6 * t).sin()
            + 0.2 * (2.0 * core::f32::consts::PI * 0.17 * t + 0.7).sin())
        .clamp(0.05, 1.0);
        let tone = |f: f32| (2.0 * core::f32::consts::PI * f * t).sin();
        let l = env * (0.20 * tone(330.0) + 0.16 * tone(3_150.0) + 0.10 * tone(7_900.0))
            + 0.22 * lp_l;
        let r = env * (0.20 * tone(440.0) + 0.14 * tone(4_200.0) + 0.08 * tone(6_800.0))
            + 0.22 * lp_r;
        left.push(l.clamp(-0.95, 0.95));
        right.push(r.clamp(-0.95, 0.95));
    }
    (left, right)
}

fn process_blocks(
    m: &mut ResonanceSuppressor,
    left: &mut [f32],
    right: &mut [f32],
    offset: usize,
) {
    let mut pos = 0;
    let mut k = offset;
    while pos < left.len() {
        let n = BLOCKS[k % BLOCKS.len()].min(left.len() - pos);
        m.process(&mut left[pos..pos + n], &mut right[pos..pos + n]);
        pos += n;
        k += 1;
    }
}

fn assert_bits(name: &str, sr: f32, got: &[f32], want: &[f32]) {
    assert_eq!(got.len(), want.len());
    for (i, (a, b)) in got.iter().zip(want).enumerate() {
        if a.to_bits() != b.to_bits() {
            panic!(
                "{name} at {sr} Hz: sample {i} differs: {a:?} (0x{:08x}) vs fresh {b:?} (0x{:08x}), difference {:e}",
                a.to_bits(),
                b.to_bits(),
                (*a as f64 - *b as f64).abs()
            );
        }
    }
}

fn run_case(name: &str, sr: f32, values: &[(usize, f32)]) {
    let mut m = make(sr, values);
    let settle = m.settle_samples() as usize;
    assert!(settle > 0);
    let latency = m.latency();

    let signal_len = (0.6 * sr) as usize;
    let tail_len = (0.35 * sr) as usize;
    let (signal_l, signal_r) = program(signal_len, sr, 0x5EED_1234);
    let (tail_l, tail_r) = program(tail_len, sr, 0x0BAD_9876);

    let tail_start = signal_len + settle;
    let total = tail_start + tail_len;
    let mut left = Vec::with_capacity(total);
    let mut right = Vec::with_capacity(total);
    left.extend_from_slice(&signal_l);
    right.extend_from_slice(&signal_r);
    left.resize(tail_start, 0.0);
    right.resize(tail_start, 0.0);
    left.extend_from_slice(&tail_l);
    right.extend_from_slice(&tail_r);

    process_blocks(&mut m, &mut left, &mut right, 0);
    assert_eq!(
        m.latency(),
        latency,
        "{name} at {sr} Hz: latency moved at the reset"
    );

    let mut fresh = make(sr, values);
    let mut fresh_l = tail_l;
    let mut fresh_r = tail_r;
    process_blocks(&mut fresh, &mut fresh_l, &mut fresh_r, 3);

    assert_bits(name, sr, &left[tail_start..], &fresh_l);
    assert_bits(name, sr, &right[tail_start..], &fresh_r);
}

#[test]
fn silence_returns_the_fresh_state() {
    // The longest time settings: the release and the attack at their maxima. At these settings
    // the settle time is 34 s (17 release times); the test uses that longer silence. Depth stays
    // at its default 0 here, as the task names the settings that hold state longest (time
    // constants); the engaged cases below check exactness with the cut in use at 48 kHz.
    let longest = [(P_RELEASE, 2_000.0), (P_ATTACK, 500.0)];
    let engaged_default_timing = [(P_DEPTH, 100.0)];
    let engaged = [(P_RELEASE, 2_000.0), (P_DEPTH, 100.0), (P_HARD, 1.0)];
    for &sr in &RATES {
        run_case("defaults", sr, &[]);
        run_case("longest", sr, &longest);
    }
    run_case("default timing, Depth 100", 48_000.0, &engaged_default_timing);
    run_case("longest, Depth 100", 48_000.0, &engaged);
}

/// The meters and the page's read-out may fall to rest with the reset but must not jump to
/// another value, and the latency must not move.
#[test]
fn reports_fall_to_rest_at_the_reset() {
    let sr = 48_000.0;
    let values = [(P_DEPTH, 100.0)];
    let mut m = make(sr, &values);
    let settle = m.settle_samples() as usize;
    let latency = m.latency();
    let (signal_l, signal_r) = program((0.6 * sr) as usize, sr, 0x1111_2222);
    let mut left = signal_l;
    let mut right = signal_r;
    process_blocks(&mut m, &mut left, &mut right, 0);

    let mut deepest = [0.0f32; view::LEN];
    assert_eq!(m.view(&mut deepest), view::LEN);
    let mut previous = m.meters().reduction_db;
    let mut previous_deepest = deepest[view::DEEPEST_DB];
    let mut done = 0;
    let mut blocks = 0;
    while done < settle + 4_096 {
        let n = BLOCKS[blocks % BLOCKS.len()].min(settle + 4_096 - done);
        let mut silence_l = vec![0.0f32; n];
        let mut silence_r = vec![0.0f32; n];
        m.process(&mut silence_l, &mut silence_r);
        let now = m.meters().reduction_db;
        assert!(
            now <= previous + 1.0e-5,
            "reduction jumped {previous} -> {now}"
        );
        assert_eq!(m.view(&mut deepest), view::LEN);
        assert!(
            deepest[view::DEEPEST_DB] <= previous_deepest + 1.0e-5,
            "display jumped {previous_deepest} -> {}",
            deepest[view::DEEPEST_DB]
        );
        assert_eq!(m.latency(), latency, "latency moved at the reset");
        previous = now;
        previous_deepest = deepest[view::DEEPEST_DB];
        done += n;
        blocks += 1;
    }
    assert_eq!(
        m.meters().reduction_db,
        0.0,
        "the meter must settle to exactly rest"
    );
}

fn run_with_silence(
    sr: f32,
    values: &[(usize, f32)],
    silence: usize,
    tail_l: &[f32],
    tail_r: &[f32],
) -> (Vec<f32>, Vec<f32>) {
    let mut m = make(sr, values);
    // Fix 4: a real signal before the silence, so there is state that has to decay.
    let (signal_l, signal_r) = program((0.5 * sr) as usize, sr, 0x51E7_0100);
    let mut signal_l = signal_l;
    let mut signal_r = signal_r;
    process_blocks(&mut m, &mut signal_l, &mut signal_r, 0);
    let mut zeros_l = vec![0.0f32; silence];
    let mut zeros_r = vec![0.0f32; silence];
    process_blocks(&mut m, &mut zeros_l, &mut zeros_r, 0);
    let mut left = tail_l.to_vec();
    let mut right = tail_r.to_vec();
    process_blocks(&mut m, &mut left, &mut right, 5);
    (left, right)
}

fn max_difference(a: &[f32], b: &[f32]) -> (f64, usize) {
    assert_eq!(a.len(), b.len());
    let mut worst = (0.0f64, 0usize);
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        let d = (*x as f64 - *y as f64).abs();
        assert!(d.is_finite(), "non-finite output at sample {i}");
        if d > worst.0 {
            worst = (d, i);
        }
    }
    worst
}

/// The bound: the largest old-against-new output difference on the same non-silent signal after
/// silences just shorter, exactly and just longer than the settle time. The old code is the same
/// code with a run one sample too short to reset (`settle - 1`), which is exactly its path; at
/// the settle point itself the old residual is one sample further decayed, so this measurement is
/// on the safe side. `settle + 1` must be identical to `settle`.
#[test]
fn settle_bound_around_the_settle_point() {
    let longest = [(P_RELEASE, 2_000.0), (P_ATTACK, 500.0)];
    for &sr in &RATES {
        for (name, values) in [("defaults", &[][..]), ("longest", &longest[..])] {
            let settle = make(sr, values).settle_samples() as usize;
            let (tail_l, tail_r) = program((0.5 * sr) as usize, sr, 0xB0A7_1234);
            let old = run_with_silence(sr, values, settle - 1, &tail_l, &tail_r);
            let exact = run_with_silence(sr, values, settle, &tail_l, &tail_r);
            let longer = run_with_silence(sr, values, settle + 1, &tail_l, &tail_r);
            assert_bits("settle + 1", sr, &longer.0, &exact.0);
            assert_bits("settle + 1", sr, &longer.1, &exact.1);
            let (dl, il) = max_difference(&old.0, &exact.0);
            let (dr, ir) = max_difference(&old.1, &exact.1);
            let worst = dl.max(dr);
            println!(
                "bound {name} at {sr} Hz: settle {settle} samples, old-against-new left {dl:e} at {il}, right {dr:e} at {ir}"
            );
            assert!(
                worst <= SETTLE_BOUND as f64,
                "{name} at {sr} Hz: old-against-new difference {worst:e} exceeds the bound {SETTLE_BOUND:e}"
            );
        }
    }
}
/// Fix 1: the settle time may lengthen while a pause continues (a setting changed after the
/// reset). The module must stay clean: the zeros are not processed into a fresh state, and the
/// first sound gets a reset at the new settings.
#[test]
fn settings_changed_during_a_pause_are_clean() {
    let sr = 48_000.0;
    let mut m = make(sr, &[]);
    let (signal_l, signal_r) = program((0.3 * sr) as usize, sr, 0x51E7_0001);
    let mut left = signal_l;
    let mut right = signal_r;
    process_blocks(&mut m, &mut left, &mut right, 0);
    let settle = m.settle_samples() as usize;
    let mut zeros_l = vec![0.0f32; settle + 4_096];
    let mut zeros_r = vec![0.0f32; settle + 4_096];
    process_blocks(&mut m, &mut zeros_l, &mut zeros_r, 0);
    m.set_param(P_RELEASE, 2_000.0);
    assert!(
        m.settle_samples() as usize > settle,
        "the setting must lengthen the settle time"
    );
    let mut more_l = vec![0.0f32; 4_096];
    let mut more_r = vec![0.0f32; 4_096];
    process_blocks(&mut m, &mut more_l, &mut more_r, 0);
    let (tail_l, tail_r) = program((0.3 * sr) as usize, sr, 0x51E7_0002);
    let mut live_l = tail_l.clone();
    let mut live_r = tail_r.clone();
    process_blocks(&mut m, &mut live_l, &mut live_r, 3);
    let mut fresh = make(sr, &[(P_RELEASE, 2_000.0)]);
    let mut fresh_l = tail_l;
    let mut fresh_r = tail_r;
    process_blocks(&mut fresh, &mut fresh_l, &mut fresh_r, 3);
    assert_bits("settle lengthened in the pause", sr, &live_l, &fresh_l);
    assert_bits("settle lengthened in the pause", sr, &live_r, &fresh_r);
}

/// Fix 1, second part: `prepare` at a new rate after a pause must leave the module clean.
#[test]
fn prepare_at_a_new_rate_after_a_pause_is_clean() {
    let mut m = make(48_000.0, &[]);
    let (signal_l, signal_r) = program((0.3 * 48_000.0) as usize, 48_000.0, 0x51E7_0003);
    let mut left = signal_l;
    let mut right = signal_r;
    process_blocks(&mut m, &mut left, &mut right, 0);
    let settle = m.settle_samples() as usize;
    let mut zeros_l = vec![0.0f32; settle + 4_096];
    let mut zeros_r = vec![0.0f32; settle + 4_096];
    process_blocks(&mut m, &mut zeros_l, &mut zeros_r, 0);
    m.prepare(96_000.0, CHUNK);
    let mut more_l = vec![0.0f32; 4_096];
    let mut more_r = vec![0.0f32; 4_096];
    process_blocks(&mut m, &mut more_l, &mut more_r, 0);
    let (tail_l, tail_r) = program((0.3 * 96_000.0) as usize, 96_000.0, 0x51E7_0004);
    let mut live_l = tail_l.clone();
    let mut live_r = tail_r.clone();
    process_blocks(&mut m, &mut live_l, &mut live_r, 3);
    let mut fresh = make(96_000.0, &[]);
    let mut fresh_l = tail_l;
    let mut fresh_r = tail_r;
    process_blocks(&mut fresh, &mut fresh_l, &mut fresh_r, 3);
    assert_bits("prepare at a new rate", 96_000.0, &live_l, &fresh_l);
    assert_bits("prepare at a new rate", 96_000.0, &live_r, &fresh_r);
}

/// Fix 3: a region that begins with digital zeros is part of the fresh state. The live module
/// skips them; a fresh copy must skip the same zeros, not process them into its counters.
#[test]
fn a_region_starting_with_zeros_is_bit_exact() {
    let sr = 48_000.0;
    let mut m = make(sr, &[]);
    let (signal_l, signal_r) = program((0.3 * sr) as usize, sr, 0x51E7_0005);
    let mut left = signal_l;
    let mut right = signal_r;
    process_blocks(&mut m, &mut left, &mut right, 0);
    let settle = m.settle_samples() as usize;
    let mut zeros_l = vec![0.0f32; settle + 4_096];
    let mut zeros_r = vec![0.0f32; settle + 4_096];
    process_blocks(&mut m, &mut zeros_l, &mut zeros_r, 0);
    let (tail_l, tail_r) = program((0.3 * sr) as usize, sr, 0x51E7_0006);
    let mut region_l = vec![0.0f32; 100];
    let mut region_r = vec![0.0f32; 100];
    region_l.extend_from_slice(&tail_l);
    region_r.extend_from_slice(&tail_r);
    let mut live_l = region_l.clone();
    let mut live_r = region_r.clone();
    process_blocks(&mut m, &mut live_l, &mut live_r, 3);
    let mut fresh = make(sr, &[]);
    let mut fresh_l = region_l;
    let mut fresh_r = region_r;
    process_blocks(&mut fresh, &mut fresh_l, &mut fresh_r, 3);
    assert_bits("region starts with zeros", sr, &live_l, &fresh_l);
    assert_bits("region starts with zeros", sr, &live_r, &fresh_r);
}

/// Fix 5: the 20 ms detector keeps the cut alive for about 0.4 s after the input goes silent,
/// and only then does the Release start. With Release 20 ms the cut is still several dB at 17
/// release times, which is what the reset used to throw away; the settle time must cover the
/// detector hold as well. This measures the state one sample before the reset, so the STFT frame
/// phase (which a reset also realigns) cannot hide a residual.
#[test]
fn the_detector_hold_is_covered() {
    let sr = 48_000.0;
    let values = [(P_RELEASE, 20.0), (P_DEPTH, 100.0), (P_HARD, 1.0)];
    let mut m = make(sr, &values);
    // A loud tone that stays loud to the last sample: the detector level is still high when the
    // silence begins, which is what holds the cut through the old settle time.
    let len = (0.3 * sr) as usize;
    let mut signal_l = Vec::with_capacity(len);
    let mut signal_r = Vec::with_capacity(len);
    for i in 0..len {
        let t = i as f32 / sr;
        let tone = (2.0 * core::f32::consts::PI * 3_150.0 * t).sin();
        signal_l.push((0.85 * tone).clamp(-0.95, 0.95));
        signal_r.push((0.80 * tone).clamp(-0.95, 0.95));
    }
    process_blocks(&mut m, &mut signal_l, &mut signal_r, 0);
    let latency = m.latency();
    let settle = m.settle_samples() as usize;
    // One sample short of the reset: what the old code would keep and the reset would drop.
    let mut zeros_l = vec![0.0f32; settle - 1];
    let mut zeros_r = vec![0.0f32; settle - 1];
    process_blocks(&mut m, &mut zeros_l, &mut zeros_r, 0);
    let reduction = m.meters().reduction_db;
    // The gain effect is about 0.115 * reduction_db; the bound is 1e-6 of full scale.
    assert!(
        reduction <= SETTLE_BOUND / 0.116,
        "cut {reduction} dB is still there one sample before the reset (limit {})",
        SETTLE_BOUND / 0.116
    );
    assert_eq!(m.latency(), latency, "latency moved");
}
