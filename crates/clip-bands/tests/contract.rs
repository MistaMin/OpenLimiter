//! The `Module` contract for `ClipBands`: parameters, exact impulse latency across every
//! algorithm / anti-aliasing / oversampling setting, block-size independence, zero allocation on
//! the audio path, reset and pre-prepare usability, keyed processing, meters, sample rates
//! 22.05 kHz..384 kHz, and NaN / infinity recovery.

use clip_bands::*;
use olm_api::{Kind, Module};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Counting;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static WATCH: AtomicBool = AtomicBool::new(false);
thread_local! { static ON_THIS_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCH.load(Ordering::Relaxed) && ON_THIS_THREAD.try_with(|v| v.get()).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

const SR: f32 = 48_000.0;

fn module() -> ClipBands {
    let mut m = ClipBands::default();
    m.prepare(SR, 512);
    m
}

fn noise_stereo(n: usize, seed0: u32, amp: f32) -> (Vec<f32>, Vec<f32>) {
    let mut seed = seed0;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    };
    let mut l = Vec::with_capacity(n);
    let mut r = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32;
        l.push(amp * (0.5 * (t * 0.019).sin() + 0.3 * (t * 0.23).sin() + 0.2 * next()));
        r.push(amp * (0.45 * (t * 0.027).cos() + 0.35 * (t * 0.17).sin() + 0.2 * next()));
    }
    (l, r)
}

#[test]
fn parameter_table_is_sound() {
    let m = module();
    let p = m.params();
    assert_eq!(p.len(), PARAM_COUNT);
    assert_eq!(PARAM_COUNT, 77);
    let engine_labels: Vec<&str> = clip::ENGINES.iter().map(|e| e.0).collect();
    assert_eq!(ENGINE_LABELS, engine_labels.as_slice());

    let mut names31 = std::collections::HashSet::new();
    for (i, d) in p.iter().enumerate() {
        assert!(d.min < d.max && d.default >= d.min && d.default <= d.max, "{}", d.id);
        assert!(
            d.id.chars().next().unwrap().is_ascii_lowercase()
                && d.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'),
            "{}",
            d.id
        );
        assert!(p.iter().skip(i + 1).all(|o| o.id != d.id), "duplicate id {}", d.id);
        assert!((m.param(i) - d.default).abs() < 1e-5, "{}: {} vs {}", d.id, m.param(i), d.default);
        assert_eq!(m.param(i), clamp_param(d, d.default));
        if d.log {
            assert!(d.min > 0.0, "{}", d.id);
        }
        // Even with a 12-char module prefix ("Clip Bands "), 31-char Pro Tools names stay unique.
        let prefixed = format!("Clip Bands {}", d.name);
        let short: String = prefixed.chars().take(31).collect();
        assert!(names31.insert(short.clone()), "duplicate 31-char name {short:?} ({})", d.id);
    }

    // Left-out parameters are not in the table; Zero Latency stays.
    for omitted in ["autoGain", "delta", "bandsOpen"] {
        assert!(p.iter().all(|d| d.id != omitted), "{omitted} must be omitted");
    }
    assert_eq!(p[P_ZERO_LATENCY].id, "zeroLatency");
    assert_eq!(p[P_BAND_COUNT].default, 3.0);
    assert_eq!(p[P_XOVER_SLOPE].default, 1.0);
    assert_eq!(
        [p[P_XOVER_BASE].default, p[P_XOVER_BASE + 1].default, p[P_XOVER_BASE + 2].default, p[P_XOVER_BASE + 3].default, p[P_XOVER_BASE + 4].default],
        [120.0, 750.0, 3000.0, 8000.0, 14_000.0]
    );
    assert_eq!(p[P_SHAPE].default, 80.0);
    assert_eq!(p[P_CHARACTER].default, 0.0);
    assert_eq!(p[P_BLEND].default, 100.0);
    assert_eq!(p[P_MIX].default, 100.0);
    assert_eq!(p[P_OUT_CEILING_ON].default, 1.0);
    assert_eq!(p[P_OUT_CEILING].default, -1.0);
    assert_eq!(p[BANDS[2].ceiling].id, "b3.ceiling");
    assert_eq!(BANDS[MAX_BANDS - 1].bypass + 1, PARAM_COUNT);
    for k in 1..=CURVE_POINTS {
        let want = (100.0 * (2.0 * k as f32 / CURVE_POINTS as f32).min(1.0)).round();
        assert_eq!(p[P_CURVE_BASE + k - 1].default, want);
    }
}

#[test]
fn db_controls_move_in_whole_steps_and_ceilings_in_tenths() {
    let mut m = module();
    for (i, d) in PARAMS.iter().enumerate().filter(|(_, d)| matches!(d.kind, Kind::Db)) {
        assert!(d.steps > 1, "{} is not stepped", d.id);
        let unit = if d.id.to_lowercase().ends_with("ceiling") { 0.1 } else { 1.0 };
        let on_grid = |v: f32| ((v / unit) - (v / unit).round()).abs() < 1e-3;
        assert!(on_grid(d.default), "{} default {}", d.id, d.default);
        for v in [d.min + 0.37, (d.min + d.max) * 0.5 + 0.21, d.max - 0.04] {
            m.set_param(i, v);
            assert!(on_grid(m.param(i)), "{}: {v} -> {}", d.id, m.param(i));
        }
    }
}

#[test]
fn set_param_clamps_and_ignores_unknown() {
    let mut m = module();
    m.set_param(P_INPUT, 99.0);
    assert_eq!(m.param(P_INPUT), 24.0);
    m.set_param(P_INPUT, f32::NEG_INFINITY);
    assert_eq!(m.param(P_INPUT), -24.0);
    m.set_param(P_OUT_CEILING, f32::INFINITY);
    assert_eq!(m.param(P_OUT_CEILING), 0.0);
    m.set_param(P_ALGORITHM, 2.4);
    assert_eq!(m.param(P_ALGORITHM), 2.0);
    m.set_param(P_SHAPE, 63.0);
    m.set_param(P_SHAPE, f32::NAN);
    assert_eq!(m.param(P_SHAPE), 63.0);
    m.set_param(PARAM_COUNT, 1.0);
    m.set_param(usize::MAX, 1.0);

    // Parameters survive prepare and reset.
    m.set_param(BANDS[4].drive, 7.0);
    m.prepare(96_000.0, 64);
    m.reset();
    assert_eq!(m.param(BANDS[4].drive), 7.0);

    // Module::set_zero_latency mirrors P_ZERO_LATENCY and zeroes latency.
    assert!(m.latency() > 0);
    m.set_zero_latency(true);
    assert_eq!(m.param(P_ZERO_LATENCY), 1.0);
    assert_eq!(m.latency(), 0);
    m.set_zero_latency(false);
    assert_eq!(m.param(P_ZERO_LATENCY), 0.0);
    assert!(m.latency() > 0);
}

#[test]
fn latency_is_exact_for_every_algorithm_aa_and_oversampling() {
    let n0 = 64usize;
    let amp = 1e-3f32;
    let len = 2048usize;

    let check_impulse = |algo: usize, aa: usize, os: usize, zero: bool, out_on: bool, sr: f32| {
        let mut m = ClipBands::default();
        // 1 band avoids crossover IIR all-pass dispersion so the impulse isolates clipper + master delay.
        m.set_param(P_BAND_COUNT, 0.0);
        m.set_param(P_ALGORITHM, algo as f32);
        m.set_param(P_AA, aa as f32);
        m.set_param(P_OVERSAMPLING, os as f32);
        m.set_param(P_ZERO_LATENCY, if zero { 1.0 } else { 0.0 });
        m.set_param(P_OUT_CEILING_ON, if out_on { 1.0 } else { 0.0 });
        m.prepare(sr, 256);
        let lat_prep = m.latency();
        m.reset();
        assert_eq!(m.latency(), lat_prep);
        if zero {
            assert_eq!(lat_prep, 0);
        }

        let mut l = vec![0.0f32; len];
        l[n0] = amp;
        let mut r = l.clone();
        for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
            m.process(a, b);
        }
        assert_eq!(m.latency(), lat_prep);
        let peak_at = (0..len).max_by(|&a, &b| l[a].abs().total_cmp(&l[b].abs())).unwrap();

        if zero || (aa == 1 && os == 0) {
            // Adaptive ADAA at 1x is the causal 1-pole all-pass (1/3 + z^-1) / (1 + z^-1/3):
            // without Master 8x's linear-phase FIR (zero || !out_on) it is strictly zero before
            // n0 + lat, arrives at n0 + lat with amp/3, and peaks at n0 + lat + 1 with 8/9 amp.
            if zero || !out_on {
                let pre_max = l[..n0 + lat_prep].iter().fold(0.0f32, |mx, v| mx.max(v.abs()));
                assert_eq!(
                    pre_max, 0.0,
                    "algo={} aa={aa} os={os} zero={zero} out={out_on} sr={sr}: pre-arrival {pre_max}",
                    ENGINE_LABELS[algo]
                );
            }
            let min_onset = if zero && out_on { amp * 0.10 } else { amp * 0.25 };
            assert!(
                l[n0 + lat_prep] > min_onset,
                "algo={} aa={aa} os={os} zero={zero} out={out_on} sr={sr}: onset {} at {}",
                ENGINE_LABELS[algo],
                l[n0 + lat_prep],
                n0 + lat_prep
            );
            let max_shift = if zero && out_on { 2 } else { 1 };
            assert!(
                (n0 + lat_prep + 1..=n0 + lat_prep + max_shift).contains(&peak_at),
                "algo={} aa={aa} os={os} zero={zero} out={out_on} sr={sr}: peak {peak_at} vs {}",
                ENGINE_LABELS[algo],
                n0 + lat_prep
            );
        } else {
            assert_eq!(
                peak_at,
                n0 + lat_prep,
                "algo={} aa={aa} os={os} zero={zero} out={out_on} sr={sr}: peak {} vs want {}",
                ENGINE_LABELS[algo],
                peak_at,
                n0 + lat_prep
            );
            assert!(l[peak_at] > amp * 0.7, "impulse peak {} too small", l[peak_at]);
        }
    };

    for algo in 0..ENGINE_LABELS.len() {
        for aa in 0..AA_LABELS.len() {
            for os in 0..OS_LABELS.len() {
                check_impulse(algo, aa, os, false, true, SR);
            }
        }
        check_impulse(algo, 0, 0, false, false, SR);
        check_impulse(algo, 0, 3, true, true, SR);
    }
    for sr in [22_050.0, 44_100.0, 96_000.0, 192_000.0, 384_000.0] {
        check_impulse(0, 0, 1, false, true, sr);
        check_impulse(2, 2, 0, false, true, sr);
    }
}

#[test]
fn block_size_does_not_change_the_result() {
    let (l, r) = noise_stereo(12_000, 21, 1.4);
    let run = |sizes: &[usize]| {
        let mut m = ClipBands::default();
        m.set_param(P_ALGORITHM, 3.0);
        m.set_param(P_BAND_COUNT, 4.0);
        m.set_param(P_BLEND, 55.0);
        m.set_param(P_MIX, 75.0);
        m.set_param(P_ALL_DRIVE, 8.0);
        m.set_param(P_ALL_CEILING, -4.0);
        m.prepare(SR, 512);
        let (mut a, mut b) = (l.clone(), r.clone());
        let (mut i, mut k) = (0, 0);
        while i < a.len() {
            let n = sizes[k % sizes.len()].min(a.len() - i);
            m.process(&mut a[i..i + n], &mut b[i..i + n]);
            i += n;
            k += 1;
        }
        (a, b)
    };
    let one = run(&[512]);
    let two = run(&[1, 7, 64, 3, 500, 512, 33]);
    let oversized = run(&[2048, 1024]);
    assert_eq!(one, two);
    assert_eq!(one, oversized);

    // Empty and unequal slices do not panic.
    let mut m = module();
    m.process(&mut [], &mut []);
    let (mut a, mut b) = ([0.1f32; 8], [0.1f32; 5]);
    m.process(&mut a, &mut b);
}

#[test]
fn reset_clears_state_and_default_is_usable_without_prepare() {
    let (l, r) = noise_stereo(8192, 4, 1.3);
    let mut m = ClipBands::default(); // no prepare call
    m.set_param(P_ALL_DRIVE, 6.0);
    let (mut a1, mut b1) = (l.clone(), r.clone());
    m.process(&mut a1, &mut b1);
    m.reset();
    let (mut a2, mut b2) = (l.clone(), r.clone());
    m.process(&mut a2, &mut b2);
    assert_eq!(a1, a2);
    assert_eq!(b1, b2);
    assert!(a1.iter().chain(&b1).all(|v| v.is_finite()));
    assert!(a1.iter().any(|&v| v != 0.0));
}

#[test]
fn no_allocation_in_process_set_param_or_reset() {
    let (mut l, mut r) = noise_stereo(4096, 9, 1.2);
    let (kl, kr) = noise_stereo(512, 19, 0.5);
    let mut m = module();
    let mut view_buf = [0.0f32; view::LEN];

    ON_THIS_THREAD.with(|v| v.set(true));
    ALLOCATIONS.store(0, Ordering::SeqCst);
    WATCH.store(true, Ordering::SeqCst);

    for (round, band) in BANDS.iter().enumerate().take(4) {
        m.set_param(P_ALGORITHM, round as f32);
        m.set_param(P_BAND_COUNT, round as f32);
        m.set_param(P_XOVER_SLOPE, (round % 3) as f32);
        m.set_param(P_AA, (round % 3) as f32);
        m.set_param(P_OVERSAMPLING, (round % 3) as f32);
        m.set_param(P_XOVER_BASE + 1, 500.0 + 150.0 * round as f32);
        m.set_param(P_CURVE_ON, (round % 2) as f32);
        m.set_param(P_CURVE_BASE + 3, 45.0 + round as f32);
        m.set_param(band.drive, 3.0 * round as f32);
        for (k, (a, b)) in l.chunks_mut(256).zip(r.chunks_mut(256)).enumerate() {
            // Band Bypass on and off live: its twin starts warm on the band's history.
            if k == 3 || k == 10 {
                m.set_param(BANDS[0].bypass, if k == 3 { 1.0 } else { 0.0 });
            }
            m.process(a, b);
        }
        m.process_keyed(&mut l[..512], &mut r[..512], &kl, &kr);
        let _ = m.meters();
        let _ = m.view(&mut view_buf);
        let _ = m.latency();
        m.set_offline(round % 2 == 1);
        m.set_zero_latency(round == 3);
        m.reset();
    }

    let in_audio_path = ALLOCATIONS.load(Ordering::SeqCst);
    let probe = std::hint::black_box(Vec::<u8>::with_capacity(64));
    assert!(ALLOCATIONS.load(Ordering::SeqCst) > in_audio_path && probe.capacity() >= 64);
    WATCH.store(false, Ordering::SeqCst);
    ON_THIS_THREAD.with(|v| v.set(false));
    assert_eq!(in_audio_path, 0);
}

#[test]
fn keyed_processing_matches_plain_process() {
    let (l, r) = noise_stereo(2048, 33, 1.2);
    let (kl, kr) = noise_stereo(2048, 77, 0.9);
    let mut plain = module();
    plain.set_param(P_ALL_DRIVE, 8.0);
    let mut keyed = module();
    keyed.set_param(P_ALL_DRIVE, 8.0);

    let (mut pl, mut pr) = (l.clone(), r.clone());
    plain.process(&mut pl, &mut pr);
    let (mut ql, mut qr) = (l, r);
    keyed.process_keyed(&mut ql, &mut qr, &kl, &kr);
    assert_eq!(pl, ql);
    assert_eq!(pr, qr);
}

#[test]
fn meters_report_per_band_and_overall_reduction() {
    let mut m = module();
    m.set_param(P_OUT_CEILING_ON, 0.0);
    m.set_param(BANDS[0].ceiling, -12.0);
    assert_eq!(m.meters().reduction_db, 0.0);

    let n = 9600;
    let x: Vec<f32> = (0..n).map(|i| 0.8 * (std::f32::consts::TAU * 60.0 * i as f32 / SR).sin()).collect();
    let (mut l, mut r) = (x.clone(), x);
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        m.process(a, b);
    }
    let mt = m.meters();
    assert!(mt.band_reduction_db[0] > 8.0, "band 0 reduction {}", mt.band_reduction_db[0]);
    assert!(mt.band_reduction_db[3] < 0.5, "band 3 reduction {}", mt.band_reduction_db[3]);
    assert!(mt.band_reduction_db[4..].iter().all(|&v| v == 0.0));
    assert_eq!(mt.reduction_db, mt.band_reduction_db[0]);
}

#[test]
fn works_across_sample_rates_22k05_to_384k() {
    let mut m = ClipBands::default();
    for sr in [22_050.0f32, 44_100.0, 48_000.0, 88_200.0, 96_000.0, 176_400.0, 192_000.0, 384_000.0] {
        // Re-prepare live without calling reset between rates.
        m.set_param(P_ALL_DRIVE, 6.0);
        m.set_param(P_AA, 2.0);
        m.set_param(P_OUT_CEILING, -3.0);
        m.prepare(sr, 256);
        let n = (sr as usize / 10).max(2048);
        let mut l: Vec<f32> = (0..n).map(|i| 0.8 * (std::f32::consts::TAU * 400.0 * i as f32 / sr).sin()).collect();
        let mut r = l.clone();
        for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
            m.process(a, b);
        }
        assert!(l.iter().chain(&r).all(|v| v.is_finite()), "non-finite at {sr} Hz");
        let pk = l[n / 2..].iter().fold(0.0f32, |mx, v| mx.max(v.abs()));
        let ceil = 10f32.powf(-3.0 / 20.0);
        assert!(pk > 0.2 && pk <= ceil + 2e-3, "sr {sr}: peak {pk} vs ceiling {ceil}");
    }
}

#[test]
fn nan_and_inf_recovery() {
    for bands in [0.0f32, 3.0, 5.0] {
        for (algo, &label) in ENGINE_LABELS.iter().enumerate() {
            let mut m = ClipBands::default();
            m.set_param(P_BAND_COUNT, bands);
            m.set_param(P_XOVER_SLOPE, 2.0);
            m.set_param(P_ALGORITHM, algo as f32);
            m.set_param(P_ALL_DRIVE, 6.0);
            m.prepare(SR, 256);

            // Hostile burst of NaN, +Inf and -Inf.
            let mut bad_l = vec![f32::NAN; 256];
            let mut bad_r = vec![f32::INFINITY; 256];
            for i in 128..256 {
                bad_l[i] = f32::NEG_INFINITY;
                bad_r[i] = f32::NAN;
            }
            m.process(&mut bad_l, &mut bad_r);
            assert!(
                bad_l.iter().chain(&bad_r).all(|v| v.is_finite()),
                "non-finite during burst: bands={bands} algo={label}",
            );

            // Clean tone immediately after: must come out finite and non-silent.
            let n = 4096;
            let mut l: Vec<f32> = (0..n).map(|i| 0.4 * (std::f32::consts::TAU * 300.0 * i as f32 / SR).sin()).collect();
            let mut r = l.clone();
            for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
                m.process(a, b);
            }
            assert!(l.iter().chain(&r).all(|v| v.is_finite()), "state poisoned: bands={bands} algo={label}");
            let pk = l[n / 2..].iter().fold(0.0f32, |mx, v| mx.max(v.abs()));
            assert!(pk > 0.2, "signal lost after NaN burst: {pk}");

            // Silence decays without denormals.
            let mut sl = vec![0.0f32; 24_000];
            let mut sr = vec![0.0f32; 24_000];
            m.process(&mut sl, &mut sr);
            assert!(sl.iter().chain(&sr).all(|v| !v.is_subnormal()));
        }
    }
}

#[test]
fn finite_input_overflow_recovers_without_reset() {
    let mut m = ClipBands::default();
    m.prepare(SR, 256);
    m.set_param(P_INPUT, 24.0);
    m.set_param(P_ALL_DRIVE, 24.0);
    m.set_param(BANDS[0].drive, 24.0);
    m.set_param(P_OUT_CEILING_ON, 0.0);
    let clean: Vec<f32> = (0..4096).map(|i| (i as f32 * 0.04).sin() * 0.002).collect();
    for (zero, oversampling) in [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0)] {
        m.set_param(P_ZERO_LATENCY, zero);
        m.set_param(P_OVERSAMPLING, oversampling);
        for bands in 0..MAX_BANDS {
            m.set_param(P_BAND_COUNT, bands as f32);
            for (algo, &label) in ENGINE_LABELS.iter().enumerate() {
                m.set_param(P_ALGORITHM, algo as f32);
                m.reset();
                // The first half overflows the input multiplication. The second stays finite
                // there but would overflow later f32 paths without the finite-outlier guard.
                let mut left = [f32::MAX; 64];
                let mut right = [-f32::MAX; 64];
                left[32..].fill(f32::MAX / 32.0);
                right[32..].fill(-f32::MAX / 32.0);
                m.process(&mut left, &mut right);
                assert!(left.iter().chain(&right).all(|x| x.is_finite()), "{label}, bands index {bands}");

                let mut left = clean.clone();
                let mut right = clean.clone();
                m.process(&mut left, &mut right);
                for channel in [&left, &right] {
                    assert!(channel.iter().all(|x| x.is_finite()), "{label}, bands index {bands}");
                    assert!(channel[3072..].iter().any(|x| x.abs() > 0.0001), "{label}, bands index {bands}: silent after overflow");
                }
                m.reset();
                m.process(&mut [0.0; 64], &mut [0.0; 64]);
                let mut expected_left = clean.clone();
                let mut expected_right = clean.clone();
                m.process(&mut expected_left, &mut expected_right);
                assert_eq!(left, expected_left, "{label}, bands index {bands} left");
                assert_eq!(right, expected_right, "{label}, bands index {bands} right");
                let mut view = [0.0; view::LEN];
                m.view(&mut view);
                assert!(view.iter().all(|x| x.is_finite()), "{label}, bands index {bands}");
            }
        }
    }
}
