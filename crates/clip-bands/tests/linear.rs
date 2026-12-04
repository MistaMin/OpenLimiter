//! The linear-phase crossover (`ClipBands::set_linear_phase`): a clipper that clips nothing
//! returns its input, `latency()` later, for every band count and slope, and through a change of
//! either while it plays. Off, which is the default, the module is the released one: the other
//! test files and the recorded fixtures check that.

use clip_bands::*;
use olm_api::Module;

const SR: f32 = 48_000.0;
const BLOCK: usize = 512;

fn noise_stereo(n: usize, seed0: u32, amp: f32) -> (Vec<f32>, Vec<f32>) {
    let mut seed = seed0;
    let mut next = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * amp
    };
    let tone = |i: usize, hz: f32| (std::f32::consts::TAU * hz * i as f32 / SR).sin();
    let left = (0..n).map(|i| next() + 0.2 * tone(i, 90.0) + 0.1 * tone(i, 2_500.0)).collect();
    let right = (0..n).map(|i| next() - 0.2 * tone(i, 140.0) + 0.1 * tone(i, 9_000.0)).collect();
    (left, right)
}

/// A module that clips nothing as long as the signal stays under full scale: no drive, and the
/// output ceiling, which oversamples whatever passes, off.
fn untouched(linear: bool, rate: f32) -> ClipBands {
    let mut m = ClipBands::default();
    m.set_linear_phase(linear);
    m.set_param(P_OUT_CEILING_ON, 0.0);
    m.prepare(rate, BLOCK);
    m
}

fn play(m: &mut ClipBands, left: &[f32], right: &[f32], mut each_block: impl FnMut(&mut ClipBands, usize)) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (left.to_vec(), right.to_vec());
    for (k, (x, y)) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)).enumerate() {
        each_block(m, k);
        m.process(x, y);
    }
    (l, r)
}

/// Error energy over reference energy, in dB, of `got` against `want` delayed by `late`.
fn db(got: &[f32], want: &[f32], late: usize, from: usize) -> f64 {
    let (mut err, mut reference) = (0.0f64, 0.0f64);
    for i in from.max(late)..got.len() {
        err += (f64::from(got[i]) - f64::from(want[i - late])).powi(2);
        reference += f64::from(want[i - late]).powi(2);
    }
    10.0 * (err / reference).log10()
}

#[test]
fn it_is_off_by_default_and_adds_the_crossover_latency_when_on() {
    let mut m = ClipBands::default();
    m.prepare(SR, BLOCK);
    let own = m.latency();
    m.set_linear_phase(true);
    assert_eq!(m.latency(), own + 2560, "the clippers' latency and the crossover's");
    // The crossover cannot be without latency; the clippers can.
    m.set_zero_latency(true);
    assert_eq!(m.latency(), 2560);
    m.set_zero_latency(false);
    m.set_linear_phase(false);
    assert_eq!(m.latency(), own);
    // It follows the sample rate, and every rate works.
    for rate in [22_050.0, 44_100.0, 96_000.0, 192_000.0, 384_000.0] {
        let mut m = untouched(true, rate);
        let mut plain = untouched(false, rate);
        let (l, r) = noise_stereo(16 * BLOCK, 5, 0.1);
        let (out_l, out_r) = play(&mut m, &l, &r, |_, _| {});
        assert!(out_l.iter().chain(&out_r).all(|v| v.is_finite()));
        assert!(m.latency() > plain.latency() + 1000, "{rate}: {}", m.latency());
        plain.process(&mut [0.0; 16], &mut [0.0; 16]);
    }
}

/// The reason for it: with every band count and slope a clipper that clips nothing gives back
/// its input. The Linkwitz-Riley crossover turns the phase instead (printed for the report).
#[test]
fn untouched_it_returns_its_input_for_every_band_count_and_slope() {
    let (l, r) = noise_stereo(48 * BLOCK, 1, 0.1);
    let mut worst = f64::MIN;
    for bands in 1..=MAX_BANDS {
        let mut row = format!("{bands} bands:");
        for slope in 0..3 {
            let figure = |linear: bool| {
                let mut m = untouched(linear, SR);
                m.set_param(P_BAND_COUNT, (bands - 1) as f32);
                m.set_param(P_XOVER_SLOPE, slope as f32);
                m.reset();
                let late = m.latency();
                let (out_l, out_r) = play(&mut m, &l, &r, |_, _| {});
                assert_eq!(m.latency(), late);
                db(&out_l, &l, late, 0).max(db(&out_r, &r, late, 0))
            };
            let (linear, before) = (figure(true), figure(false));
            row += &format!("  {} dB/oct: linear {linear:.1} dB, Linkwitz-Riley {before:.1} dB;", [12, 24, 48][slope]);
            worst = worst.max(linear);
            assert!(linear < -120.0, "{bands} bands, slope {slope}: {linear:.1} dB");
        }
        println!("{row}");
    }
    println!("linear phase, worst of all: {worst:.1} dB");
}

/// A new band count or slope while it plays: the output stays the delayed input all the way
/// through, so nothing clicks and nothing moves in time, and the latency does not change.
#[test]
fn a_live_change_of_band_count_or_slope_keeps_the_output_in_place() {
    let (l, r) = noise_stereo(400 * BLOCK, 2, 0.1);
    let mut m = untouched(true, SR);
    let late = m.latency();
    let (out_l, out_r) = play(&mut m, &l, &r, |m, block| {
        match block {
            40 => m.set_param(P_BAND_COUNT, 1.0),
            // Twice in a row, the second before the first is through.
            100 => m.set_param(P_BAND_COUNT, 5.0),
            101 => m.set_param(P_XOVER_SLOPE, 2.0),
            200 => m.set_param(P_XOVER_SLOPE, 0.0),
            260 => m.set_param(P_BAND_COUNT, 0.0),
            320 => m.set_param(P_BAND_COUNT, 3.0),
            _ => {}
        }
        assert_eq!(m.latency(), late, "block {block}");
    });
    let level = db(&out_l, &l, late, 0).max(db(&out_r, &r, late, 0));
    let step = (late..out_l.len()).map(|i| (out_l[i] - l[i - late]).abs()).fold(0.0f32, f32::max);
    println!("band count and slope changed six times while playing: {level:.1} dB from the delayed input, largest error of a sample {step:.2e}");
    assert!(level < -120.0 && step < 1e-5, "{level:.1} dB, {step:e}");
}

/// It still clips, and the clipping is the released one: with one band there is no crossover to
/// differ, so the driven output is the Linkwitz-Riley module's, later by the crossover's latency.
#[test]
fn driven_with_one_band_it_is_the_released_clipper_later() {
    let (l, r) = noise_stereo(48 * BLOCK, 3, 0.25);
    let driven = |linear: bool| {
        let mut m = untouched(linear, SR);
        m.set_param(P_BAND_COUNT, 0.0);
        m.set_param(P_ALL_DRIVE, 24.0);
        m.set_param(P_ALL_CEILING, -12.0);
        m.reset();
        let late = m.latency();
        (play(&mut m, &l, &r, |_, _| {}), late)
    };
    let ((lin_l, lin_r), late) = driven(true);
    let ((lr_l, lr_r), own) = driven(false);
    assert!(db(&lr_l, &l, own, 0) > -20.0, "it clips");
    let shift = late - own;
    let level = db(&lin_l, &lr_l, shift, 0).max(db(&lin_r, &lr_r, shift, 0));
    println!("one band, 24 dB of drive: linear phase against Linkwitz-Riley {shift} samples later: {level:.1} dB");
    assert!(level < -120.0, "{level:.1} dB");
    // A change of the band count while it clips: the output stays finite.
    let mut m = untouched(true, SR);
    m.set_param(P_ALL_DRIVE, 24.0);
    let (out_l, out_r) = play(&mut m, &l, &r, |m, block| {
        if block == 20 {
            m.set_param(P_BAND_COUNT, 1.0);
        }
    });
    assert!(out_l.iter().chain(&out_r).all(|v| v.is_finite()));
}
