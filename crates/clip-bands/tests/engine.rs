//! Bit-for-bit parity against `OpenClipMultiband`, three-path phase alignment, `view()` read-out
//! verification, and ported engine behaviour tests.

use clip_bands::*;
use olm_api::Module;

const FRAMES: usize = 2048;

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

fn stimulus(n: usize) -> (Vec<f32>, Vec<f32>) {
    let mut seed = 0x1357_9bdfu32;
    let mut l = Vec::with_capacity(n);
    let mut r = Vec::with_capacity(n);
    for i in 0..n {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let nz_l = (seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let nz_r = (seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
        let env = if (i / 256) % 2 == 1 { 1.6 } else { 0.35 };
        let t = i as f32;
        let xl = env * (0.45 * (t * 0.011).sin() + 0.30 * (t * 0.14).sin() + 0.20 * (t * 0.93).sin() + 0.15 * nz_l);
        let xr = env * (0.40 * (t * 0.017).cos() + 0.35 * (t * 0.19).sin() + 0.15 * (t * 1.11).cos() + 0.15 * nz_r);
        l.push(xl);
        r.push(xr);
    }
    (l, r)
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

    // 2. Engine output matches OpenClip Multiband bit for bit across all 6 reference scenarios.
    let bin = include_bytes!("fixtures/openclip_ref.bin");
    assert_eq!(&bin[..8], b"OCMBREF1");
    let count = u32::from_le_bytes(bin[8..12].try_into().unwrap()) as usize;
    assert_eq!(count, 6);

    let mid1: &[(&str, f32)] = &[
        ("allDrive", 9.0),
        ("blend", 30.0),
        ("mix", 70.0),
        ("b1.bypass", 1.0),
        ("outCeilingOn", 0.0),
    ];
    let mid2: &[(&str, f32)] = &[("algorithm", 0.0)];

    let got_cases = [
        run_case(48_000.0, 256, &[256], &[], &[]),
        run_case(
            48_000.0,
            256,
            &[1, 17, 64, 129, 256, 33],
            &[
                ("input", 2.0),
                ("output", -1.0),
                ("bandCount", 5.0),
                ("xoverSlope", 2.0),
                ("algorithm", 3.0),
                ("shape", 45.0),
                ("character", 70.0),
                ("aa", 1.0),
                ("oversampling", 1.0),
                ("blend", 40.0),
                ("mix", 65.0),
                ("singleDrive", 8.0),
                ("singleCeiling", -6.0),
                ("allDrive", 6.0),
                ("allCeiling", -3.0),
                ("allGain", -2.0),
                ("b1.drive", 3.0),
                ("b2.ceiling", -4.5),
                ("b3.bypass", 1.0),
                ("b5.mute", 1.0),
                ("outCeilingOn", 1.0),
                ("outCeiling", -1.5),
            ],
            &[],
        ),
        run_case(
            44_100.0,
            512,
            &[128, 300],
            &[
                ("bandCount", 2.0),
                ("xoverSlope", 0.0),
                ("algorithm", 2.0),
                ("aa", 0.0),
                ("oversampling", 2.0),
                ("curveDraw", 1.0),
                ("curve1", 10.0),
                ("curve4", 40.0),
                ("curve8", 68.0),
                ("curve12", 82.0),
                ("curve16", 90.0),
                ("outCeilingOn", 0.0),
            ],
            &[],
        ),
        run_case(
            96_000.0,
            256,
            &[256],
            &[
                ("bandCount", 3.0),
                ("algorithm", 4.0),
                ("shape", 25.0),
                ("character", 80.0),
                ("b2.solo", 1.0),
                ("b2.drive", 9.0),
                ("b2.ceiling", -6.0),
                ("b2.gain", 3.0),
                ("outCeilingOn", 1.0),
                ("outCeiling", -0.5),
            ],
            &[],
        ),
        run_case(
            48_000.0,
            256,
            &[64, 192],
            &[
                ("zeroLatency", 1.0),
                ("bandCount", 0.0),
                ("algorithm", 1.0),
                ("allDrive", 10.0),
                ("allCeiling", -4.0),
                ("blend", 75.0),
                ("mix", 80.0),
                ("singleDrive", 6.0),
                ("singleCeiling", -5.0),
                ("outCeilingOn", 1.0),
                ("outCeiling", -2.0),
            ],
            &[],
        ),
        run_case(
            48_000.0,
            256,
            &[128],
            &[
                ("bandCount", 3.0),
                ("algorithm", 5.0),
                ("aa", 2.0),
                ("oversampling", 1.0),
            ],
            &[(512, mid1), (1024, mid2)],
        ),
    ];

    let mut pos = 12usize;
    for (case_idx, (got_lat, got_l, got_r)) in got_cases.iter().enumerate() {
        let want_lat = u32::from_le_bytes(bin[pos..pos + 4].try_into().unwrap());
        let len = u32::from_le_bytes(bin[pos + 4..pos + 8].try_into().unwrap()) as usize;
        pos += 8;
        assert_eq!(*got_lat, want_lat, "case {case_idx} latency");
        assert_eq!(got_l.len(), len);
        for i in 0..len {
            let wl = f32::from_le_bytes(bin[pos..pos + 4].try_into().unwrap());
            let wr = f32::from_le_bytes(bin[pos + 4..pos + 8].try_into().unwrap());
            pos += 8;
            assert_eq!(
                got_l[i].to_bits(),
                wl.to_bits(),
                "case {case_idx} sample {i} L: got {} ({:#010x}) want {} ({:#010x})",
                got_l[i],
                got_l[i].to_bits(),
                wl,
                wl.to_bits()
            );
            assert_eq!(
                got_r[i].to_bits(),
                wr.to_bits(),
                "case {case_idx} sample {i} R: got {} ({:#010x}) want {} ({:#010x})",
                got_r[i],
                got_r[i].to_bits(),
                wr,
                wr.to_bits()
            );
        }
    }
    assert_eq!(pos, bin.len());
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
    assert_eq!(m.latency(), normal);
    for _ in 0..4 {
        m.process(&mut [0.0; 256], &mut [0.0; 256]);
    }
    assert_eq!(m.latency(), normal);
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
