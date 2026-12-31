//! The module returns to exactly the state of a fresh object after a run of digital silence.
//!
//! The first test of this task: a signal, then a stretch of exact digital silence of the length
//! the module says it needs (`settle_samples`), then the same signal again, compared against a
//! fresh object prepared the same way, bit for bit, in blocks of mixed sizes, at 44.1, 48 and
//! 96 kHz, at the defaults and at the settings that hold state longest.

use comp_bands::{
    band_param, view, BandCompressor, BANDS, B_ATTACK, B_CEILING, B_RATIO, B_RELEASE, B_THRESHOLD, MODE_DOWNWARD, MODE_LIFT, MODE_PARALLEL_UNLINKED, P_BAND_LIMITER, P_FLOOR_GUARD_RATIO, P_FLOOR_GUARD_THRESHOLD, P_MODE, P_REFERENCE,
    P_BAND_LIMITER_RELEASE, SETTLE_BOUND,
};
use olm_api::Module;

const CHUNK: usize = 1024;
const RATES: [f32; 3] = [44_100.0, 48_000.0, 96_000.0];
/// Mixed block sizes, as a host would give them.
const BLOCKS: [usize; 8] = [64, 255, 1, 512, 97, 31, 700, 13];

fn make(sr: f32, values: &[(usize, f32)]) -> BandCompressor {
    let mut m = BandCompressor::default();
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

fn process_blocks(m: &mut BandCompressor, left: &mut [f32], right: &mut [f32], offset: usize) {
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

fn longest_release_settings() -> Vec<(usize, f32)> {
    let mut values = Vec::new();
    for b in 0..BANDS {
        values.push((band_param(b, B_RELEASE), 7_000.0));
        values.push((band_param(b, B_ATTACK), 350.0));
    }
    values
}

#[test]
fn silence_returns_the_fresh_state() {
    // The longest release settings (all five releases at 7000 ms) need a settle time of 28.2 s,
    // the longer silence this test uses.
    let longest = longest_release_settings();
    // Band limiter on with a 1 s release: its exponential envelope needs its own settle time.
    let mut limiter = Vec::new();
    for b in 0..BANDS {
        // No compression, so the band limiter itself does the work and its envelope is used.
        limiter.push((band_param(b, B_THRESHOLD), 20.0));
        limiter.push((band_param(b, B_RELEASE), 20.0));
        limiter.push((band_param(b, B_CEILING), -24.0));
    }
    limiter.push((P_BAND_LIMITER, 1.0));
    limiter.push((P_BAND_LIMITER_RELEASE, 1_000.0));

    for &sr in &RATES {
        run_case("defaults", sr, &[]);
        run_case("longest", sr, &longest);
    }
    run_case("band limiter, 1 s release", 48_000.0, &limiter);
}

/// The meters and the page's read-out may fall to rest with the reset but must not jump to
/// another value, and the latency must not move.
#[test]
fn reports_fall_to_rest_at_the_reset() {
    let sr = 48_000.0;
    let mut m = make(sr, &[]);
    let settle = m.settle_samples() as usize;
    let latency = m.latency();
    let (signal_l, signal_r) = program((0.6 * sr) as usize, sr, 0x1111_2222);
    let mut left = signal_l;
    let mut right = signal_r;
    process_blocks(&mut m, &mut left, &mut right, 0);

    let mut out = [0.0f32; view::LEN];
    assert_eq!(m.view(&mut out), view::LEN);
    let mut previous = m.meters().reduction_db;
    let mut previous_gr = [0.0f32; BANDS];
    previous_gr.copy_from_slice(&out[view::GR..view::GR + BANDS]);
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
        assert_eq!(m.view(&mut out), view::LEN);
        for b in 0..BANDS {
            assert!(
                out[view::GR + b] <= previous_gr[b] + 1.0e-5,
                "gain reduction of band {b} jumped {} -> {}",
                previous_gr[b],
                out[view::GR + b]
            );
            previous_gr[b] = out[view::GR + b];
        }
        assert_eq!(m.latency(), latency, "latency moved at the reset");
        previous = now;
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
    let signal_len = (0.5 * sr) as usize;
    let (mut signal_l, mut signal_r) = program(signal_len, sr, 0x51E8_0100);
    // A loud 1 kHz tone on top of the programme puts one band at full scale, which is where
    // the largest reduction these settings can reach lives (Reference -24, Threshold -25).
    for i in 0..signal_len {
        let tone = (0.95 * (2.0 * core::f32::consts::PI * 1_000.0 * i as f32 / sr).sin()).clamp(-0.95, 0.95);
        signal_l[i] = (signal_l[i] + tone).clamp(-0.99, 0.99);
        signal_r[i] = (signal_r[i] + tone).clamp(-0.99, 0.99);
    }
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

fn measure_bound(name: &str, sr: f32, values: &[(usize, f32)]) {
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

/// The bound: the largest old-against-new output difference on the same non-silent signal after
/// silences just shorter, exactly and just longer than the settle time. The old code is the same
/// code with a run one sample too short to reset (`settle - 1`), which is exactly its path; at
/// the settle point itself the old residual is one sample further decayed, so this measurement is
/// on the safe side. `settle + 1` must be identical to `settle`.
#[test]
fn settle_bound_around_the_settle_point() {
    let longest = longest_release_settings();
    for &sr in &RATES {
        measure_bound("defaults", sr, &[]);
        measure_bound("longest", sr, &longest);
    }
    measure_bound("worst reduction", 48_000.0, &worst_reduction_settings());
}

/// Fix 1: the settle time may lengthen while a pause continues (a setting changed after the
/// reset). The module must stay clean: the zeros are not processed into a fresh state, and the
/// first sound gets a reset at the new settings.
#[test]
fn settings_changed_during_a_pause_are_clean() {
    let sr = 48_000.0;
    let mut m = make(sr, &[]);
    let (signal_l, signal_r) = program((0.3 * sr) as usize, sr, 0x51E8_0001);
    let mut left = signal_l;
    let mut right = signal_r;
    process_blocks(&mut m, &mut left, &mut right, 0);
    let settle = m.settle_samples() as usize;
    let mut zeros_l = vec![0.0f32; settle + 4_096];
    let mut zeros_r = vec![0.0f32; settle + 4_096];
    process_blocks(&mut m, &mut zeros_l, &mut zeros_r, 0);
    let longer = longest_release_settings();
    for &(index, value) in &longer {
        m.set_param(index, value);
    }
    assert!(
        m.settle_samples() as usize > settle,
        "the settings must lengthen the settle time"
    );
    let mut more_l = vec![0.0f32; 4_096];
    let mut more_r = vec![0.0f32; 4_096];
    process_blocks(&mut m, &mut more_l, &mut more_r, 0);
    let (tail_l, tail_r) = program((0.3 * sr) as usize, sr, 0x51E8_0002);
    let mut live_l = tail_l.clone();
    let mut live_r = tail_r.clone();
    process_blocks(&mut m, &mut live_l, &mut live_r, 3);
    let mut fresh = make(sr, &longer);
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
    let (signal_l, signal_r) = program((0.3 * 48_000.0) as usize, 48_000.0, 0x51E8_0003);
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
    let (tail_l, tail_r) = program((0.3 * 96_000.0) as usize, 96_000.0, 0x51E8_0004);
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
    let (signal_l, signal_r) = program((0.3 * sr) as usize, sr, 0x51E8_0005);
    let mut left = signal_l;
    let mut right = signal_r;
    process_blocks(&mut m, &mut left, &mut right, 0);
    let settle = m.settle_samples() as usize;
    let mut zeros_l = vec![0.0f32; settle + 4_096];
    let mut zeros_r = vec![0.0f32; settle + 4_096];
    process_blocks(&mut m, &mut zeros_l, &mut zeros_r, 0);
    let (tail_l, tail_r) = program((0.3 * sr) as usize, sr, 0x51E8_0006);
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

fn worst_reduction_settings() -> Vec<(usize, f32)> {
    // Reference -24 and Threshold -25 leave a threshold 49 dB under full scale; with an infinite
    // ratio the band gain has to move 49 dB, more than four release times at 9.75 dB each.
    let mut values = vec![(P_REFERENCE, -24.0)];
    for b in 0..BANDS {
        values.push((band_param(b, B_THRESHOLD), -25.0));
        values.push((band_param(b, B_RATIO), 100.0));
        // The longest release keeps the largest reduction away from rest for longest.
        values.push((band_param(b, B_RELEASE), 7_000.0));
    }
    values
}


/// The owner's decision: Low-Level Lift with Floor Guard on keeps its memory through a pause.
/// The module must not reset in that mode and must be bit for bit the old audio path; the store
/// simply does not use the stems prepared ahead. `set_silence_settle(false)` is that old path
/// (the same code with the detection off), so a whole stream is compared.
#[test]
fn lift_with_floor_guard_keeps_its_memory_through_a_pause() {
    let sr = 48_000.0;
    let values = [
        (P_MODE, MODE_LIFT),
        (P_FLOOR_GUARD_RATIO, 100.0),
        (P_FLOOR_GUARD_THRESHOLD, -30.0),
    ];
    let mut kept = make(sr, &values);
    let mut old = make(sr, &values);
    old.set_silence_settle(false);
    let settle = kept.settle_samples() as usize;
    let pause = settle + 4_096;
    let signal_len = (0.3 * sr) as usize;
    let (signal_l, signal_r) = program(signal_len, sr, 0x51EA_0001);
    let (tail_l, tail_r) = program((0.3 * sr) as usize, sr, 0x51EA_0002);
    let mut left = signal_l;
    let mut right = signal_r;
    left.resize(signal_len + pause, 0.0);
    right.resize(signal_len + pause, 0.0);
    left.extend_from_slice(&tail_l);
    right.extend_from_slice(&tail_r);
    let mut old_left = left.clone();
    let mut old_right = right.clone();
    process_blocks(&mut kept, &mut left, &mut right, 0);
    process_blocks(&mut old, &mut old_left, &mut old_right, 0);
    assert_bits("lift keeps its memory", sr, &left, &old_left);
    assert_bits("lift keeps its memory", sr, &right, &old_right);
}

/// The owner's decision, second case: a keep-memory mode written after `prepare`, with zeros
/// before the first sound. The module is still marked settled from `prepare`; that must not keep
/// it skipping the zeros. The old audio path (detection off) is the reference, bit for bit.
#[test]
fn lift_written_after_prepare_processes_leading_zeros() {
    let sr = 48_000.0;
    let mut kept = make(sr, &[]);
    let mut old = make(sr, &[]);
    old.set_silence_settle(false);
    let keep = [
        (P_MODE, MODE_LIFT),
        (P_FLOOR_GUARD_RATIO, 100.0),
        (P_FLOOR_GUARD_THRESHOLD, -30.0),
    ];
    for &(index, value) in &keep {
        kept.set_param(index, value);
        old.set_param(index, value);
    }
    let zeros_len = sr as usize;
    let (tail_l, tail_r) = program((0.3 * sr) as usize, sr, 0x51EB_0001);
    let mut left = vec![0.0f32; zeros_len];
    let mut right = vec![0.0f32; zeros_len];
    left.extend_from_slice(&tail_l);
    right.extend_from_slice(&tail_r);
    let mut old_left = left.clone();
    let mut old_right = right.clone();
    process_blocks(&mut kept, &mut left, &mut right, 0);
    process_blocks(&mut old, &mut old_left, &mut old_right, 0);
    assert_bits("lift written after prepare", sr, &left, &old_left);
    assert_bits("lift written after prepare", sr, &right, &old_right);
}

/// The same when the keep-memory mode is switched on after a pause has already reset the module:
/// the zeros that follow must be processed as the old code processed them.
#[test]
fn lift_switched_on_after_the_reset_processes_zeros() {
    let sr = 48_000.0;
    let mut kept = make(sr, &[]);
    let mut old = make(sr, &[]);
    old.set_silence_settle(false);
    let settle = kept.settle_samples() as usize;
    let (signal_l, signal_r) = program((0.3 * sr) as usize, sr, 0x51EB_0002);
    let mut kept_l = signal_l.clone();
    let mut kept_r = signal_r.clone();
    let mut old_l = signal_l;
    let mut old_r = signal_r;
    process_blocks(&mut kept, &mut kept_l, &mut kept_r, 0);
    process_blocks(&mut old, &mut old_l, &mut old_r, 0);
    let zeros_len = settle + 4_096;
    let mut kept_zl = vec![0.0f32; zeros_len];
    let mut kept_zr = vec![0.0f32; zeros_len];
    let mut old_zl = vec![0.0f32; zeros_len];
    let mut old_zr = vec![0.0f32; zeros_len];
    process_blocks(&mut kept, &mut kept_zl, &mut kept_zr, 0);
    process_blocks(&mut old, &mut old_zl, &mut old_zr, 0);
    // The pause has reset `kept`; now switch the keep-memory mode on.
    let keep = [
        (P_MODE, MODE_LIFT),
        (P_FLOOR_GUARD_RATIO, 100.0),
        (P_FLOOR_GUARD_THRESHOLD, -30.0),
    ];
    for &(index, value) in &keep {
        kept.set_param(index, value);
        old.set_param(index, value);
    }
    let mut kept_ml = vec![0.0f32; sr as usize];
    let mut kept_mr = vec![0.0f32; sr as usize];
    let mut old_ml = vec![0.0f32; sr as usize];
    let mut old_mr = vec![0.0f32; sr as usize];
    process_blocks(&mut kept, &mut kept_ml, &mut kept_mr, 0);
    process_blocks(&mut old, &mut old_ml, &mut old_mr, 0);
    let (tail_l, tail_r) = program((0.3 * sr) as usize, sr, 0x51EB_0003);
    let mut kept_tl = tail_l.clone();
    let mut kept_tr = tail_r.clone();
    let mut old_tl = tail_l;
    let mut old_tr = tail_r;
    process_blocks(&mut kept, &mut kept_tl, &mut kept_tr, 3);
    process_blocks(&mut old, &mut old_tl, &mut old_tr, 3);
    assert_bits("lift switched on after the reset", sr, &kept_tl, &old_tl);
    assert_bits("lift switched on after the reset", sr, &kept_tr, &old_tr);
}

/// Silent runs shorter than the settle time, each made of whole silent blocks and separated by
/// whole blocks of sound, never add up to it: a block with no zero pair clears the count (once,
/// up front, in the fast form). So the module stays bit for bit the one with the silence
/// detection off, output, meters and view, at three block sizes and with the limiter.
#[test]
fn whole_sounding_blocks_clear_the_silence_count() {
    let sr = 48_000.0;
    let mut short = Vec::new();
    for b in 0..BANDS {
        short.push((band_param(b, B_RELEASE), 20.0));
        short.push((band_param(b, B_THRESHOLD), -20.0));
    }
    let mut limited = short.clone();
    limited.extend([(P_BAND_LIMITER, 1.0), (P_BAND_LIMITER_RELEASE, 10.0)]);
    for values in [short, limited] {
        for block in [64usize, 512, 1024] {
            let mut on = make(sr, &values);
            let mut off = make(sr, &values);
            off.set_silence_settle(false);
            let settle = on.settle_samples() as usize;
            // whole silent blocks, about 60 % of the settle time per run
            let run = ((settle * 6 / 10) / block).max(1) * block;
            assert!(run < settle, "a run must stay under the settle time");
            let (sound_l, sound_r) = program(block * 12, sr, 0x0DD5_EED5);
            let mut view_on = [0.0f32; 64];
            let mut view_off = [0.0f32; 64];
            for round in 0..12 {
                for (k, len) in [(0, block), (1, run)] {
                    let (mut l, mut r) = if k == 0 {
                        (sound_l[round * block..(round + 1) * block].to_vec(), sound_r[round * block..(round + 1) * block].to_vec())
                    } else {
                        (vec![0.0f32; len], vec![0.0f32; len])
                    };
                    let (mut left_b, mut right_b) = (l.clone(), r.clone());
                    for (a, b) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
                        on.process(a, b);
                    }
                    for (a, b) in left_b.chunks_mut(block).zip(right_b.chunks_mut(block)) {
                        off.process(a, b);
                    }
                    let name = format!("block {block}, round {round}");
                    assert_bits(&name, sr, &l, &left_b);
                    assert_bits(&name, sr, &r, &right_b);
                    let ka = on.view(&mut view_on);
                    let kb = off.view(&mut view_off);
                    assert_bits(&format!("{name}, view"), sr, &view_on[..ka], &view_off[..kb]);
                    assert_bits(&format!("{name}, meters"), sr, &on.meters().band_reduction_db, &off.meters().band_reduction_db);
                }
            }
        }
    }
}

/// `reset` after blocks that run only sample by sample (each holds a zero pair; every mode) or only
/// in the staged form (no zero pair, the keep-memory Low-Level Lift, which starts unsettled) lands
/// on the fresh state, bit for bit, with the band limiter: the rings those blocks wrote are cleared.
/// So does the module's own reset inside one block of sound and then a settle time of silence
/// right after a reset; and `reset` after a limiter toggle, and after Parallel Unlinked followed
/// by a linked mode and Parallel Unlinked again.
#[test]
fn reset_after_blocks_of_either_form_is_fresh() {
    let keep_memory = [(P_MODE, MODE_LIFT), (P_FLOOR_GUARD_RATIO, 4.0), (P_FLOOR_GUARD_THRESHOLD, -20.0), (P_BAND_LIMITER, 1.0)];
    let mut cases: Vec<(bool, Vec<(usize, f32)>)> = [0.0f32, 1.0, 2.0, 3.0].iter().map(|&mode| (true, vec![(P_MODE, mode), (P_BAND_LIMITER, 1.0)])).collect();
    cases.push((false, keep_memory.to_vec()));
    for sr in RATES {
        for (zeros, values) in &cases {
            let mut m = make(sr, values);
            // after the settings, so that the keep-memory lift starts unsettled
            m.reset();
            let (mut l, mut r) = program((0.3 * sr) as usize, sr, 0x2E5E_7001);
            for (a, b) in l.chunks_mut(64).zip(r.chunks_mut(64)) {
                if *zeros {
                    a[0] = 0.0;
                    b[0] = 0.0;
                }
                m.process(a, b);
            }
            m.reset();
            let (tail_l, tail_r) = program((0.2 * sr) as usize, sr, 0x7A11_0002);
            let (mut got_l, mut got_r) = (tail_l.clone(), tail_r.clone());
            process_blocks(&mut m, &mut got_l, &mut got_r, 0);
            let mut fresh = make(sr, values);
            let (mut want_l, mut want_r) = (tail_l, tail_r);
            process_blocks(&mut fresh, &mut want_l, &mut want_r, 0);
            let name = format!("{values:?}, zero pairs {zeros}");
            assert_bits(&name, sr, &got_l, &want_l);
            assert_bits(&name, sr, &got_r, &want_r);
        }
        // the band limiter limiting and every band compressing, so that the rings hold more than
        // zeros (and the limiter's box sum drifts)
        let mut limiter: Vec<(usize, f32)> = (0..BANDS).map(|b| (band_param(b, B_THRESHOLD), -30.0)).collect();
        limiter.extend((0..BANDS).map(|b| (band_param(b, B_CEILING), -18.0)));
        limiter.push((P_BAND_LIMITER, 1.0));
        let mut unlinked = limiter.clone();
        unlinked.push((P_MODE, MODE_PARALLEL_UNLINKED));
        // Right after a reset, one block of sound, a whole settle time of silence and sound again:
        // the module resets itself inside that block, in the silence and at the sound, and the
        // rings the block wrote before are cleared there.
        for values in [&limiter[..], &unlinked[..]] {
            let mut m = make(sr, values);
            m.reset();
            let settle = m.settle_samples() as usize;
            let (sound_l, sound_r) = program((0.1 * sr) as usize, sr, 0x0B10_C4A1);
            let quiet = settle + (0.05 * sr) as usize;
            let len = 2 * sound_l.len() + quiet;
            let (mut block_l, mut block_r) = (vec![0.0f32; len], vec![0.0f32; len]);
            block_l[..sound_l.len()].copy_from_slice(&sound_l);
            block_r[..sound_r.len()].copy_from_slice(&sound_r);
            block_l[sound_l.len() + quiet..].copy_from_slice(&sound_l);
            block_r[sound_r.len() + quiet..].copy_from_slice(&sound_r);
            let (tail_l, tail_r) = program((0.2 * sr) as usize, sr, 0x7A11_0003);
            let mut fresh = make(sr, values);
            let mut outs = Vec::new();
            // the fresh module takes the block cut after the first sound: one object that skips a
            // clear inside a single block would do so in both, and the two would still agree
            for (m, cut) in [(&mut m, 0), (&mut fresh, sound_l.len())] {
                let (mut l, mut r) = (block_l.clone(), block_r.clone());
                m.process(&mut l[..cut], &mut r[..cut]);
                m.process(&mut l[cut..], &mut r[cut..]);
                let (mut tl, mut tr) = (tail_l.clone(), tail_r.clone());
                process_blocks(m, &mut tl, &mut tr, 0);
                outs.push([l, r, tl, tr]);
            }
            for (k, (got, want)) in outs[0].iter().zip(&outs[1]).enumerate() {
                assert_bits(&format!("{values:?}, one block of sound then silence, part {k}"), sr, got, want);
            }
        }
        // A limiter toggle before the reset (off and on, with and without a block between).
        for between in [false, true] {
            let mut m = make(sr, &limiter);
            let (mut l, mut r) = program((0.3 * sr) as usize, sr, 0x2E5E_7002);
            process_blocks(&mut m, &mut l, &mut r, 0);
            m.set_param(P_BAND_LIMITER, 0.0);
            if between {
                let (mut l, mut r) = program(700, sr, 0x2E5E_7003);
                m.process(&mut l, &mut r);
            }
            m.set_param(P_BAND_LIMITER, 1.0);
            m.reset();
            let (tail_l, tail_r) = program((0.2 * sr) as usize, sr, 0x7A11_0004);
            let (mut got_l, mut got_r) = (tail_l.clone(), tail_r.clone());
            process_blocks(&mut m, &mut got_l, &mut got_r, 0);
            let mut fresh = make(sr, &limiter);
            let (mut want_l, mut want_r) = (tail_l, tail_r);
            process_blocks(&mut fresh, &mut want_l, &mut want_r, 0);
            let name = format!("limiter toggled before the reset, a block between {between}");
            assert_bits(&name, sr, &got_l, &want_l);
            assert_bits(&name, sr, &got_r, &want_r);
        }
        // Parallel Unlinked before the reset (both channels' rows written), then linked, then
        // unlinked again.
        let mut m = make(sr, &unlinked);
        let (mut l, mut r) = program((0.3 * sr) as usize, sr, 0x2E5E_7004);
        process_blocks(&mut m, &mut l, &mut r, 0);
        m.reset();
        let mut fresh = make(sr, &unlinked);
        let (tail_l, tail_r) = program((0.4 * sr) as usize, sr, 0x7A11_0005);
        let mut outs = Vec::new();
        for m in [&mut m, &mut fresh] {
            let (mut l, mut r) = (tail_l.clone(), tail_r.clone());
            let half = l.len() / 2;
            m.set_param(P_MODE, MODE_DOWNWARD);
            process_blocks(m, &mut l[..half], &mut r[..half], 0);
            m.set_param(P_MODE, MODE_PARALLEL_UNLINKED);
            process_blocks(m, &mut l[half..], &mut r[half..], 3);
            outs.push([l, r]);
        }
        assert_bits("unlinked before the reset, then linked, then unlinked: left", sr, &outs[0][0], &outs[1][0]);
        assert_bits("unlinked before the reset, then linked, then unlinked: right", sr, &outs[0][1], &outs[1][1]);
    }
}
