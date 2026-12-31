//! Bit-for-bit parity against `OpenClipMultiband`, three-path phase alignment, `view()` read-out
//! verification, and ported engine behaviour tests.

use clip_bands::*;
use olm_api::Module;

#[path = "fixtures/cases.rs"]
mod cases;

#[path = "fixtures/verify.rs"]
mod verify;

use verify::{compare, references};
use cases::{stimulus, FRAMES};

fn set_by_id(m: &mut ClipBands, id: &str, value: f32) {
    let idx = PARAMS.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("unknown param {id}"));
    m.set_param(idx, value);
}

fn engine(label: &str) -> f32 {
    clip::engine_index(label).expect(label) as f32
}

fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn tones(n: usize, amp: f32) -> Vec<f32> {
    (0..n).map(|i| amp * (0.4 * (i as f32 * 0.013).sin() + 0.35 * (i as f32 * 0.17).sin() + 0.25 * (i as f32 * 1.2).sin())).collect()
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

fn run_case(
    sr: f32,
    max_block: usize,
    blocks: &[usize],
    setup: &[(&str, f32)],
    mid_changes: &[(usize, &[(&str, f32)])],
) -> (u32, Vec<f32>, Vec<f32>) {
    let mut m = ClipBands::default();
    for &(id, v) in setup {
        set_by_id(&mut m, id, v);
    }
    m.prepare(sr, max_block);
    let (mut l, mut r) = stimulus(FRAMES);
    let (mut at, mut k) = (0usize, 0usize);
    while at < FRAMES {
        for &(when, changes) in mid_changes {
            if at == when {
                for &(id, v) in changes {
                    set_by_id(&mut m, id, v);
                }
            }
        }
        let len = blocks[k % blocks.len()].min(FRAMES - at);
        m.process(&mut l[at..at + len], &mut r[at..at + len]);
        at += len;
        k += 1;
    }
    (m.latency() as u32, l, r)
}

#[test]
fn matches_openclip_multiband_reference_bit_for_bit() {
    // 1. Parameter table matches OpenClip Multiband (with autoGain, delta and bandsOpen omitted).
    let tsv = include_str!("fixtures/openclip_params.tsv");
    let rows: Vec<&str> = tsv.lines().collect();
    assert_eq!(rows.len(), PARAMS.len());
    for (i, (row, d)) in rows.iter().zip(PARAMS.iter()).enumerate() {
        let cols: Vec<&str> = row.split('\t').collect();
        assert_eq!(cols.len(), 6);
        assert_eq!(cols[0], d.id, "index {i} id");
        assert_eq!(cols[1], d.name, "index {i} name");
        assert_eq!(cols[2].parse::<f32>().unwrap(), d.min, "index {i} min");
        assert_eq!(cols[3].parse::<f32>().unwrap(), d.max, "index {i} max");
        assert_eq!(cols[4].parse::<f32>().unwrap(), d.default, "index {i} default");
        let src_steps: u32 = cols[5].parse().unwrap();
        // OpenPluginSDK ParamInfo::new(..., Unit::Toggle) leaves steps=0 while olm_api::ParamDesc::toggle sets steps=2.
        if !matches!(d.kind, olm_api::Kind::Toggle) {
            assert_eq!(src_steps, d.steps, "index {i} ({}) steps", d.id);
        }
    }

    let (arm, intel) = references();
    let actual = cases::render_cases(run_case);
    // Intended differences (REPORT.md): a bypassed band runs the clipper's linear twin instead of
    // an integer delay. Case 1 has band 3 bypassed from the start (Adaptive 4x): it first differs
    // at frame 77, when that band's filtered signal reaches the output. Case 5 bypasses band 1 at
    // frame 512 (No ADAA 4x): exact before the change. Measured worst inside: 3.8e-3 and 9.7e-3.
    const BYPASS_TWIN: &[verify::Window] = &[(1, 77, 0.02), (5, 512, 0.02)];
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        compare(&actual, &arm, true, BYPASS_TWIN);
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        compare(&actual, &intel, true, BYPASS_TWIN);
    } else {
        compare(&actual, &arm, false, BYPASS_TWIN);
    }
}

#[test]
fn references_agree_across_architectures_within_tolerance() {
    let (arm, intel) = references();
    compare(&arm, &intel, false, &[]);
}

/// Ported from OpenClip Multiband: below the ceiling, Single, Multi and Dry are the same signal,
/// so Single, Multi and a 50/50 Blend+Mix all null against the Dry path for every algorithm, band
/// count, slope and quality setting.
#[test]
fn all_three_paths_are_phase_aligned_for_every_algorithm() {
    let src = tones(6000, 0.01);
    let mut worst = Vec::new();
    for (a, (label, _)) in clip::ENGINES.iter().enumerate() {
        for (bands, slope) in [(3usize, 0.0f32), (5, 1.0), (6, 2.0)] {
            for (aa, os) in [(0.0f32, 0.0f32), (1.0, 1.0), (2.0, 0.0)] {
                let render = |blend: f32, mix: f32| {
                    let mut m = ClipBands::default();
                    m.set_param(P_ALGORITHM, a as f32);
                    m.set_param(P_BAND_COUNT, (bands - 1) as f32);
                    m.set_param(P_XOVER_SLOPE, slope);
                    m.set_param(P_AA, aa);
                    m.set_param(P_OVERSAMPLING, os);
                    m.set_param(P_BLEND, blend);
                    m.set_param(P_MIX, mix);
                    m.set_param(P_OUT_CEILING_ON, 0.0);
                    m.prepare(48_000.0, 256);
                    let (mut l, mut r) = (src.clone(), src.clone());
                    m.process(&mut l, &mut r);
                    l
                };
                let dry = render(0.0, 0.0);
                let single = render(0.0, 100.0);
                let multi = render(100.0, 100.0);
                let blended = render(50.0, 50.0);
                for (name, sig) in [("single", &single), ("multi", &multi), ("blend50", &blended)] {
                    let res = sig[3000..].iter().zip(&dry[3000..]).fold(0.0f32, |mx, (x, y)| mx.max((x - y).abs()));
                    if res > 1e-4 {
                        worst.push(format!("{label} ({name}) bands {bands} slope {slope} aa {aa} os {os}: residual {res:.2e}"));
                    }
                }
            }
        }
    }
    assert!(worst.is_empty(), "paths not aligned:\n{}", worst.join("\n"));
}

#[test]
fn mix_zero_with_output_ceiling_off_is_a_delayed_wire() {
    let mut m = ClipBands::default();
    m.set_param(P_ALGORITHM, engine("Flint"));
    m.set_param(P_BAND_COUNT, 0.0);
    m.set_param(P_MIX, 0.0);
    m.set_param(P_OUT_CEILING_ON, 0.0);
    m.prepare(48_000.0, 256);
    let src = tones(2048, 0.5);
    let (mut l, mut r) = (src.clone(), src.clone());
    m.process(&mut l, &mut r);
    let lat = m.latency();
    assert!(lat < 1000, "{lat}");
    let err = l[lat..].iter().zip(&src).fold(0.0f32, |mx, (a, b)| mx.max((a - b).abs()));
    assert!(err < 1e-6, "{err}");
}

#[test]
fn blend_picks_single_or_multi_and_the_output_ceiling_holds() {
    let run = |setup: &dyn Fn(&mut ClipBands)| {
        let mut m = ClipBands::default();
        m.set_param(P_OUT_CEILING_ON, 0.0);
        setup(&mut m);
        m.prepare(48_000.0, 256);
        let src = tones(8192, 1.5);
        let (mut l, mut r) = (src.clone(), src);
        m.process(&mut l, &mut r);
        peak(&l[2048..])
    };
    let single = run(&|m| {
        m.set_param(P_AA, 2.0);
        m.set_param(P_BLEND, 0.0);
        m.set_param(P_SINGLE_CEILING, -12.0);
    });
    assert!(single <= db_to_gain(-12.0) + 1e-4, "{single}");

    let multi = run(&|m| {
        m.set_param(P_AA, 2.0);
        m.set_param(P_SINGLE_CEILING, -24.0);
        for b in &BANDS {
            m.set_param(b.ceiling, -12.0);
        }
    });
    assert!(multi > db_to_gain(-12.0) && multi < 4.0 * db_to_gain(-12.0), "{multi}");

    let capped = run(&|m| {
        m.set_param(P_MIX, 50.0);
        m.set_param(P_OUT_CEILING_ON, 1.0);
        m.set_param(P_OUT_CEILING, -3.0);
    });
    assert!(capped <= db_to_gain(-3.0) + 1e-3, "{capped}");
}

#[test]
fn solo_mute_bypass_and_band_gain_act_independently() {
    let sr = 48_000.0;
    let run_sine = |freq: f32, setup: &dyn Fn(&mut ClipBands)| -> f32 {
        let mut m = ClipBands::default();
        m.set_param(P_OUT_CEILING_ON, 0.0);
        setup(&mut m);
        m.prepare(sr, 256);
        let n = 8192;
        let mut l: Vec<f32> = (0..n).map(|i| 0.4 * (std::f32::consts::TAU * freq * i as f32 / sr).sin()).collect();
        let mut r = l.clone();
        m.process(&mut l, &mut r);
        (l[n / 2..].iter().map(|v| v * v).sum::<f32>() / (n / 2) as f32).sqrt()
    };

    let low_solo = run_sine(60.0, &|m| m.set_param(BANDS[0].solo, 1.0));
    let hi_solo = run_sine(2000.0, &|m| m.set_param(BANDS[0].solo, 1.0));
    assert!(low_solo > 0.25 && hi_solo < 0.005, "solo: low={low_solo} hi={hi_solo}");

    let low_mute = run_sine(60.0, &|m| m.set_param(BANDS[0].mute, 1.0));
    let hi_mute = run_sine(2000.0, &|m| m.set_param(BANDS[0].mute, 1.0));
    assert!(low_mute < 0.02 && hi_mute > 0.25, "mute: low={low_mute} hi={hi_mute}");

    let base_hi = run_sine(12_000.0, &|_| {});
    let boosted_hi = run_sine(12_000.0, &|m| m.set_param(BANDS[3].gain, 6.0));
    let base_low = run_sine(60.0, &|_| {});
    let boosted_low = run_sine(60.0, &|m| m.set_param(BANDS[3].gain, 6.0));
    assert!((boosted_hi / base_hi - db_to_gain(6.0)).abs() < 0.02);
    assert!((boosted_low / base_low - 1.0).abs() < 0.02);

    let clipped = run_sine(60.0, &|m| m.set_param(BANDS[0].ceiling, -24.0));
    let bypassed = run_sine(60.0, &|m| {
        m.set_param(BANDS[0].ceiling, -24.0);
        m.set_param(BANDS[0].bypass, 1.0);
    });
    assert!(clipped < base_low * 0.5 && (bypassed / base_low - 1.0).abs() < 0.02);
}

#[test]
fn zero_latency_reports_and_is_zero() {
    let mut m = ClipBands::default();
    m.prepare(48_000.0, 256);
    let normal = m.latency();
    assert!(normal > 0);
    m.set_param(P_ZERO_LATENCY, 1.0);
    assert_eq!(m.latency(), 0);
    for _ in 0..4 {
        m.process(&mut [0.0; 256], &mut [0.0; 256]);
    }
    assert_eq!(m.latency(), 0);
    m.set_param(P_ZERO_LATENCY, 0.0);
    assert_eq!(m.latency(), 0);
    m.process(&mut [0.0; 256], &mut [0.0; 256]);
    assert_eq!(m.latency(), normal, "the call in which the fade ends commits the buffered path");
    m.process(&mut [0.0; 256], &mut [0.0; 256]);
    assert_eq!(m.latency(), normal, "the figure stays");
}

#[test]
fn switches_do_not_click() {
    let mut m = ClipBands::default();
    m.prepare(48_000.0, 64);
    let mut prev = 0.0f32;
    let mut worst = 0.0f32;
    for b in 0..400 {
        match b {
            80 => m.set_param(P_ZERO_LATENCY, 1.0),
            160 => m.set_param(P_BAND_COUNT, 5.0),
            240 => m.set_param(P_BLEND, 0.0),
            280 => m.set_param(P_MIX, 0.0),
            320 => m.set_param(P_ALGORITHM, engine("Ember")),
            360 => m.set_param(P_OUT_CEILING_ON, 0.0),
            _ => {}
        }
        let mut l: Vec<f32> = (0..64).map(|i| ((b * 64 + i) as f32 * 0.02).sin() * 0.4).collect();
        let mut r = l.clone();
        m.process(&mut l, &mut r);
        for v in l {
            worst = worst.max((v - prev).abs());
            prev = v;
        }
    }
    assert_eq!(m.latency(), 0);
    assert!(worst < 0.03, "click step {worst}");
}

#[test]
fn all_bands_set_adds_to_each_band() {
    let mut m = ClipBands::default();
    m.set_param(P_ALL_DRIVE, 6.0);
    m.set_param(BANDS[1].drive, 4.0);
    m.set_param(P_ALL_CEILING, -20.0);
    m.set_param(BANDS[1].ceiling, -10.0);
    m.set_param(P_ALL_GAIN, 3.0);
    let vals: Vec<f32> = (0..PARAM_COUNT).map(|i| m.param(i)).collect();
    assert!((ClipBands::band_settings(&vals, 0)[0] - 6.0).abs() < 1e-4);
    assert!((ClipBands::band_settings(&vals, 1)[0] - 10.0).abs() < 1e-4);
    assert!((ClipBands::band_settings(&vals, 1)[1] + 30.0).abs() < 1e-4);

    let mut q = ClipBands::default();
    q.set_param(P_OUT_CEILING_ON, 0.0);
    q.set_param(P_AA, 2.0);
    q.set_param(P_ALL_CEILING, -12.0);
    q.set_param(P_BAND_COUNT, 0.0);
    q.prepare(48_000.0, 256);
    let n = 9600;
    let mut l: Vec<f32> = (0..n).map(|i| 0.9 * (std::f32::consts::TAU * 60.0 * i as f32 / 48_000.0).sin()).collect();
    let mut r = l.clone();
    q.process(&mut l, &mut r);
    let pk = peak(&l[4800..]);
    assert!(pk <= db_to_gain(-12.0) + 1e-4, "{pk}");
}

#[test]
fn drawn_curve_reaches_every_clipper() {
    let run = |on: bool| {
        let mut m = ClipBands::default();
        m.set_param(P_OUT_CEILING_ON, 0.0);
        m.set_param(P_AA, 2.0);
        m.set_param(P_BAND_COUNT, 0.0);
        for k in 0..CURVE_POINTS {
            m.set_param(P_CURVE_BASE + k, 25.0);
        }
        m.set_param(P_CURVE_ON, if on { 1.0 } else { 0.0 });
        m.prepare(48_000.0, 256);
        let src = tones(4096, 0.8);
        let (mut l, mut r) = (src.clone(), src);
        m.process(&mut l, &mut r);
        peak(&l[2048..])
    };
    assert!(run(true) < 0.26 && run(false) > 0.5);
}

#[test]
fn view_publishes_band_levels_peaks_and_history_lanes() {
    let mut m = ClipBands::default();
    m.set_param(BANDS[0].ceiling, -12.0);
    m.set_param(BANDS[0].drive, 3.0);
    m.prepare(48_000.0, 256);

    // Short buffer does not panic and returns its length.
    let mut short = [0.0f32; 8];
    assert_eq!(m.view(&mut short), 8);

    let sr = 48_000.0;
    let n = 12_000;
    let mut l: Vec<f32> = (0..n).map(|i| 0.6 * (std::f32::consts::TAU * 60.0 * i as f32 / sr).sin()).collect();
    let mut r = l.clone();
    m.process(&mut l[..n - 512], &mut r[..n - 512]);
    // Measure on a settled steady-state block.
    m.process(&mut l[n - 512..], &mut r[n - 512..]);

    let mut v = [0.0f32; view::LEN + 8];
    assert_eq!(m.view(&mut v), view::LEN);

    // Band 1 (60 Hz, driven +3 dB into -12 dB ceiling): input sits well above clipped level.
    let b0_in = v[view::BAND_INPUT_DB];
    let b0_clip = v[view::BAND_CLIPPED_DB];
    let b0_out = v[view::BAND_OUTPUT_DB];
    let b0_gr = v[view::BAND_GR_DB];
    assert!(b0_in > -3.0, "band 1 driven input dB: {b0_in}");
    assert!(b0_clip < -11.5 && b0_clip > -13.0, "band 1 clipped dB: {b0_clip}");
    assert!((b0_out - b0_clip).abs() < 0.2, "band 1 output dB (0 dB makeup): {b0_out} vs {b0_clip}");
    assert!(b0_gr > 9.0, "band 1 reduction dB: {b0_gr}");
    assert_eq!(v[view::BAND_ACTIVE], 1.0);
    // Inactive bands 5 and 6 (default bandCount = 4) stay at floor / inactive.
    assert_eq!(v[view::BAND_ACTIVE + 4], 0.0);
    assert_eq!(v[view::BAND_ACTIVE + 5], 0.0);
    assert_eq!(v[view::BAND_INPUT_DB + 4], VIEW_FLOOR_DB);

    // History lane 1 (Band 1): input swing exceeds clipped output swing; lane 0 (whole) is populated.
    let b0_lane = view::hist_lane(1);
    let inp_span = v[b0_lane + view::HIST_IN_MAX] - v[b0_lane + view::HIST_IN_MIN];
    let out_span = v[b0_lane + view::HIST_OUT_MAX] - v[b0_lane + view::HIST_OUT_MIN];
    assert!(inp_span > 1.2 && out_span < 2.0 * db_to_gain(-12.0) + 0.05, "in {inp_span} out {out_span}");
    assert!(v[view::HIST_IN_PEAK + 1] > v[view::HIST_OUT_PEAK + 1]);
    let whole = view::hist_lane(0);
    assert!(v[whole + view::HIST_IN_MAX] > 0.5 && v[whole + view::HIST_OUT_MAX] > 0.1);
    assert!(v[view::PEAK_IN] > 0.5 && v[view::PEAK_OUT] > 0.1);
    assert_eq!(v[view::OUTPUT_ACTIVE], 1.0);

    // Reset clears the read-out back to silent.
    m.reset();
    m.view(&mut v);
    assert_eq!(v[view::BAND_INPUT_DB], VIEW_FLOOR_DB);
    assert_eq!(v[view::BAND_GR_DB], 0.0);
    assert_eq!(v[view::PEAK_IN], 0.0);
}


/// A latency written while streaming moves `latency()` by the end of the first 4096-sample block
/// after the write (the dip ends inside that block and the switch lands at its bottom), and the
/// audio is at the new figure from the switch on: an impulse past the switch comes out there.
#[test]
fn a_latency_write_moves_the_figure_and_the_audio_in_the_first_large_block() {
    const RATE: f32 = 48_000.0;
    const BLOCK: usize = 4096;
    const AT: usize = 2000;
    for (id, value) in [("aa", 2.0f32), ("oversampling", 1.0), ("zeroLatency", 1.0)] {
        let mut m = ClipBands::default();
        m.set_param(P_MIX, 0.0);
        m.set_param(P_BAND_COUNT, 0.0);
        m.prepare(RATE, BLOCK);
        m.process(&mut [0.0; BLOCK], &mut [0.0; BLOCK]);
        let old = m.latency();
        set_by_id(&mut m, id, value);
        assert_eq!(m.latency(), old, "{id}: the figure moved at the write");
        let mut l = vec![0.0f32; BLOCK];
        let mut r = vec![0.0f32; BLOCK];
        l[AT] = 0.5;
        r[AT] = 0.5;
        m.process(&mut l, &mut r);
        let new = m.latency();
        assert_ne!(new, old, "{id}: the figure has not moved by the end of the first block after the write");
        if new == 0 {
            assert!(l[AT] > 0.0, "{id}: the audio is not at the zero figure from the switch on");
        } else {
            let at = l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0;
            assert_eq!(at, AT + new, "{id}: the audio is not at the new figure from the switch on");
        }
    }
    // Small blocks: the dip lasts several blocks (241 samples at 48 kHz is eight 32-frame
    // blocks), so the demand is the kit's, not "the first block": the figure moves at the bottom
    // of the dip, about 5 ms after the write, in a block that starts within 50 ms of it.
    for (id, value) in [("aa", 2.0f32), ("oversampling", 1.0), ("zeroLatency", 1.0)] {
        const BLOCK: usize = 32;
        let mut m = ClipBands::default();
        m.set_param(P_MIX, 0.0);
        m.set_param(P_BAND_COUNT, 0.0);
        m.prepare(RATE, BLOCK);
        m.process(&mut [0.0; BLOCK], &mut [0.0; BLOCK]);
        let old = m.latency();
        set_by_id(&mut m, id, value);
        let mut moved_at = None;
        let mut at = 0;
        let window = (0.050 * RATE) as usize;
        while at < window + BLOCK {
            m.process(&mut [0.0; BLOCK], &mut [0.0; BLOCK]);
            at += BLOCK;
            if m.latency() != old {
                moved_at = Some(at);
                break;
            }
        }
        let moved_at = moved_at.unwrap_or_else(|| panic!("{id}: the figure has not moved within 50 ms of the write"));
        assert!(moved_at <= window, "{id}: the figure moved {moved_at} samples after the write");
    }
}

#[test]
fn latency_writes_render_identically_at_block_sizes_1_and_4096() {
    const LARGE_BLOCK: usize = 4096;
    let mut differences = Vec::new();
    for rate in [32_000.0, 88_200.0, 96_000.0, 176_400.0, 352_800.0] {
        let render = |block| {
            let mut m = ClipBands::default();
            m.prepare(rate, block);
            let writes = [
                None,
                Some(("zeroLatency", 1.0)),
                Some(("zeroLatency", 0.0)),
                Some(("aa", 2.0)),
                Some(("oversampling", 1.0)),
            ];
            let (mut l, mut r) = stimulus(writes.len() * LARGE_BLOCK);
            for ((l, r), write) in l.chunks_mut(LARGE_BLOCK).zip(r.chunks_mut(LARGE_BLOCK)).zip(writes) {
                if let Some((id, value)) = write {
                    set_by_id(&mut m, id, value);
                }
                for (l, r) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
                    m.process(l, r);
                }
            }
            l.into_iter().zip(r)
        };
        let first = render(1).zip(render(LARGE_BLOCK)).position(|((l_small, r_small), (l_large, r_large))| {
            l_small.to_bits() != l_large.to_bits() || r_small.to_bits() != r_large.to_bits()
        });
        if let Some(sample) = first {
            differences.push((rate, sample));
        }
    }
    assert!(differences.is_empty(), "first differing sample at each rate: {differences:?}");
}

/// Turning Zero Latency on leaves one silent sample between the fades at 48 kHz.
/// Turning it off or changing anti-aliasing or oversampling empties the clippers and their delay
/// lines: the dip then stays at zero for the new latency as well and fades in without a tick.
#[test]
fn enabling_zero_latency_leaves_one_silent_sample_between_the_fades() {
    const RATE: f32 = 48_000.0;
    for block in [1usize, 32, 64, 512, 4096] {
        let mut m = ClipBands::default();
        m.prepare(RATE, block);
        let n = 8 * block.max(512) + 4096;
        let tone = |i: usize| 0.4 * (i as f32 * 0.037).sin();
        let mut l: Vec<f32> = (0..n).map(tone).collect();
        let mut r = l.clone();
        let write_at = 2 * block.max(512);
        let mut at = 0;
        let mut gap = 0usize;
        let mut worst = 0usize;
        while at < n {
            if at == write_at {
                set_by_id(&mut m, "zeroLatency", 1.0);
            }
            let len = block.min(n - at);
            m.process(&mut l[at..at + len], &mut r[at..at + len]);
            at += len;
        }
        for v in l.iter().take(write_at + 4096).skip(write_at) {
            if v.abs() < 1e-9 {
                gap += 1;
                worst = worst.max(gap);
            } else {
                gap = 0;
            }
        }
        assert_eq!(worst, 1, "block {block}: silent samples between the fades");
    }
}

/// A parameter's id and the value written to it.
type Write = (&'static str, f32);

/// The latency of the linear-phase crossover alone: what the module reports in Zero Latency mode.
fn linear_latency(rate: f32) -> usize {
    let mut m = ClipBands::default();
    m.set_param(P_ZERO_LATENCY, 1.0);
    m.set_linear_phase(true);
    m.prepare(rate, 64);
    m.latency()
}

/// Two quiet sines (220 Hz left, 330 Hz right; nothing clips) through one instance, in calls of
/// `block` samples that also end at every write. Returns both outputs and the clippers' part of
/// the latency after the last write.
fn sines_through_writes(
    rate: f32,
    block: usize,
    linear: bool,
    setup: &[Write],
    writes: &[(usize, Write)],
    n: usize,
) -> (Vec<f32>, Vec<f32>, usize) {
    let mut m = ClipBands::default();
    for &(id, v) in setup {
        set_by_id(&mut m, id, v);
    }
    m.set_linear_phase(linear);
    m.prepare(rate, block);
    let w = std::f32::consts::TAU / rate;
    let mut l: Vec<f32> = (0..n).map(|i| 0.25 * (220.0 * w * i as f32).sin()).collect();
    let mut r: Vec<f32> = (0..n).map(|i| 0.2 * (330.0 * w * i as f32).cos()).collect();
    let mut at = 0;
    while at < n {
        for &(when, (id, v)) in writes {
            if when == at {
                set_by_id(&mut m, id, v);
            }
        }
        let next_write = writes.iter().map(|w| w.0).filter(|&when| when > at).min().unwrap_or(n);
        let end = next_write.min(at + block).min(n);
        m.process(&mut l[at..end], &mut r[at..end]);
        at = end;
    }
    let late = m.latency() - if linear { linear_latency(rate) } else { 0 };
    (l, r, late)
}

fn largest_step(x: &[f32]) -> f32 {
    x.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
}

fn longest_silence(x: &[f32]) -> usize {
    let (mut run, mut longest) = (0usize, 0usize);
    for v in x {
        run = if *v == 0.0 { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

fn first_difference(a: (&[f32], &[f32]), b: (&[f32], &[f32])) -> Option<usize> {
    (0..a.0.len()).find(|&i| a.0[i].to_bits() != b.0[i].to_bits() || a.1[i].to_bits() != b.1[i].to_bits())
}

/// No step between neighbouring samples of `x[write_at..]` is larger than the playing signal's
/// own largest step plus what the 5 ms fade adds per sample at the signal's peak. A fade that
/// meets the signal part of the way up (the tick) steps by a large part of the peak at once.
fn assert_no_tick(x: &[f32], write_at: usize, rate: f32, what: &str) {
    let before = &x[write_at - 2048..write_at];
    let bound = largest_step(before) + peak(before) / (0.005 * rate);
    let step = largest_step(&x[write_at..]);
    assert!(step <= 1.25 * bound, "{what}: a step of {step}, {} times the bound {bound}", step / bound);
}

/// The first write is at a multiple of 4096 samples that leaves the signal time to come out whole.
fn first_write_at(rate: f32, linear: bool) -> usize {
    let lin = if linear { linear_latency(rate) } else { 0 };
    (lin + 4096).div_ceil(4096) * 4096
}

const TICK_RATES: [f32; 4] = [44_100.0, 48_000.0, 96_000.0, 192_000.0];

/// A latency switch empties the clippers and their delay lines at the bottom of the dip, so for
/// the new latency nothing comes out of them. The dip stays at zero for that long (the bottom
/// sample and the new latency are silent) and the fade-in starts with the first whole sample: no
/// tick, at any rate, block size or crossover, and the same samples at every block size.
#[test]
fn a_latency_write_stays_silent_for_the_new_latency_and_fades_in_without_a_tick() {
    let writes: [(&[Write], Write); 4] = [
        (&[("zeroLatency", 1.0)], ("zeroLatency", 0.0)),
        (&[], ("aa", 2.0)),
        (&[], ("oversampling", 1.0)),
        (&[], ("zeroLatency", 1.0)),
    ];
    for rate in TICK_RATES {
        for linear in [false, true] {
            let write_at = first_write_at(rate, linear);
            let n = write_at + 8192;
            for (setup, write) in writes {
                let mut smallest: Option<(Vec<f32>, Vec<f32>)> = None;
                for block in [1usize, 32, 64, 512, 4096] {
                    let what = format!("{rate} Hz, linear {linear}, {} = {}, block {block}", write.0, write.1);
                    let (l, r, late) = sines_through_writes(rate, block, linear, setup, &[(write_at, write)], n);
                    for x in [&l, &r] {
                        assert_no_tick(x, write_at, rate, &what);
                        assert_eq!(longest_silence(&x[write_at..]), late + 1, "{what}: silent samples between the fades");
                    }
                    match &smallest {
                        None => smallest = Some((l, r)),
                        Some(one) => assert_eq!(first_difference((&one.0, &one.1), (&l, &r)), None, "{what}: differs from block 1"),
                    }
                }
            }
        }
    }
}

/// A second latency write that arrives while the dip is held at zero switches at once and holds
/// the silence anew for its own latency: from the bottom of the dip to the second write, then the
/// second latency. No tick, and block size 1 renders what block size 4096 renders.
#[test]
fn a_latency_write_during_the_held_silence_holds_it_anew_without_a_tick() {
    let cases: [(&[Write], Write, Write); 3] = [
        (&[("zeroLatency", 1.0)], ("zeroLatency", 0.0), ("aa", 2.0)),
        (&[], ("aa", 2.0), ("oversampling", 1.0)),
        (&[], ("oversampling", 1.0), ("zeroLatency", 1.0)),
    ];
    for rate in TICK_RATES {
        for linear in [false, true] {
            let write_at = first_write_at(rate, linear);
            let n = write_at + 8192;
            for (setup, first, second) in cases {
                let what = format!("{rate} Hz, linear {linear}, {} = {} then {} = {}", first.0, first.1, second.0, second.1);
                // The first write alone says where its dip ends and how long it holds.
                let (alone, _, held) = sines_through_writes(rate, 4096, linear, setup, &[(write_at, first)], n);
                let bottom = write_at + alone[write_at..].iter().position(|v| *v == 0.0).expect("no dip");
                assert!(held >= 2, "{what}: nothing to hold after the first write");
                let again = bottom + 1 + held / 2;
                let writes = [(write_at, first), (again, second)];
                let (l1, r1, _) = sines_through_writes(rate, 1, linear, setup, &writes, n);
                let (l, r, late) = sines_through_writes(rate, 4096, linear, setup, &writes, n);
                assert_eq!(first_difference((&l1, &r1), (&l, &r)), None, "{what}: block 1 differs from block 4096");
                for x in [&l, &r] {
                    assert_no_tick(x, write_at, rate, &what);
                    assert_eq!(longest_silence(&x[write_at..]), again - bottom + late, "{what}: silent samples between the fades");
                }
            }
        }
    }
}
