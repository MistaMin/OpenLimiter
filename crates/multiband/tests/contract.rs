use multiband::*;
use olm_api::{Kind, Module};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Counting;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static WATCH: AtomicBool = AtomicBool::new(false);
thread_local! { static ON_THIS_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCH.load(Ordering::Relaxed) && ON_THIS_THREAD.try_with(|value| value.get()).unwrap_or(false) {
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

fn module() -> Multiband {
    let mut module = Multiband::default();
    module.prepare(48_000.0, 512);
    module
}

fn disable_dynamics(module: &mut Multiband) {
    module.set_param(LAYOUT.limiter.on, 0.0);
    for band in &LAYOUT.bands {
        for section in &band.sections {
            module.set_param(section.on, 0.0);
        }
    }
}

fn enable_all(module: &mut Multiband) {
    for band in &LAYOUT.bands {
        for section in &band.sections {
            module.set_param(section.on, 1.0);
        }
    }
}

fn signal(frames: usize) -> [Vec<f32>; 2] {
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for i in 0..frames {
        let t = i as f32 / 48_000.0;
        left.push(0.31 * (t * 613.0).sin() + 0.14 * (t * 1723.0).cos());
        right.push(0.29 * (t * 587.0).cos() + 0.13 * (t * 2017.0).sin());
    }
    [left, right]
}

fn render(module: &mut Multiband, input: &[Vec<f32>; 2], sizes: &[usize]) -> [Vec<f32>; 2] {
    let mut output = [input[0].clone(), input[1].clone()];
    let mut start = 0;
    let mut block = 0;
    while start < output[0].len() {
        let n = sizes[block % sizes.len()].min(output[0].len() - start);
        let [left, right] = &mut output;
        module.process(&mut left[start..start + n], &mut right[start..start + n]);
        start += n;
        block += 1;
    }
    output
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

#[test]
fn parameter_table_and_layout_are_sound() {
    let module = Multiband::default();
    let params = module.params();
    assert_eq!(params.len(), 590);
    assert_eq!(params.len(), PARAM_COUNT);
    assert_eq!(PER_BAND, 95);
    for (index, param) in params.iter().enumerate() {
        assert!(param.min < param.max, "{}", param.id);
        assert!(param.default >= param.min && param.default <= param.max, "{}", param.id);
        assert!(param.id.chars().next().unwrap().is_ascii_lowercase(), "{}", param.id);
        assert!(param.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'), "{}", param.id);
        assert!(params.iter().skip(index + 1).all(|other| other.id != param.id), "duplicate {}", param.id);
        assert_eq!(module.param(index), Some(param.default));
        if param.log {
            assert!(param.min > 0.0, "{}", param.id);
        }
    }
    assert_eq!(params[P_BAND_COUNT].default, 3.0);
    assert!(matches!(params[P_BAND_COUNT].kind, Kind::Choice(labels) if labels.len() == 6));
    assert_eq!(BAND_CHAIN, [3, 0, 1, 2]);
    let last = &LAYOUT.bands[MAX_BANDS - 1].sections[BAND_SECTIONS - 1];
    assert_eq!(last.base + last.count, PARAM_COUNT);
}

#[test]
fn parameters_clamp_round_and_survive_prepare_and_reset() {
    let mut module = Multiband::default();
    module.set_param(P_INPUT, 99.0);
    assert_eq!(module.param(P_INPUT), Some(24.0));
    let ratio = LAYOUT.bands[1].sections[1].base + 1;
    module.set_param(ratio, -3.0);
    assert_eq!(module.param(ratio), Some(1.0));
    module.set_param(P_BAND_COUNT, 2.4);
    assert_eq!(module.param(P_BAND_COUNT), Some(2.0));
    module.set_param(LAYOUT.bands[0].solo, 0.6);
    assert_eq!(module.param(LAYOUT.bands[0].solo), Some(1.0));
    module.set_param(P_INPUT, f32::NAN);
    assert_eq!(module.param(P_INPUT), Some(24.0));
    module.set_param(PARAM_COUNT, 1.0);
    module.set_param(usize::MAX, 1.0);
    module.set_param(ratio, 7.0);
    module.prepare(96_000.0, 64);
    module.reset();
    assert_eq!(module.param(ratio), Some(7.0));
}


#[test]
fn latency_matches_the_first_impulse_sample_for_one_to_six_bands() {
    for bands in 1..=MAX_BANDS {
        let mut module = Multiband::default();
        module.set_param(P_BAND_COUNT, (bands - 1) as f32);
        disable_dynamics(&mut module);
        module.prepare(48_000.0, 4096);
        let latency = module.latency();
        assert!(latency > 0 && latency < 1000, "bands {bands}: {latency}");
        let mut left = vec![0.0f32; 4096];
        left[100] = 0.5;
        let mut right = left.clone();
        module.process(&mut left, &mut right);
        let first = left.iter().position(|sample| sample.abs() > 1e-12).unwrap();
        assert_eq!(first, 100 + latency, "bands {bands}");
        assert!(left[first..].iter().chain(&right[first..]).all(|sample| sample.is_finite()));
    }
}

#[test]
fn zero_latency_removes_all_delay() {
    let mut module = Multiband::default();
    module.set_zero_latency(true);
    module.prepare(48_000.0, 512);
    assert_eq!(module.latency(), 0);
    let mut left = vec![0.0f32; 512];
    left[100] = 0.5;
    let mut right = left.clone();
    module.process(&mut left, &mut right);
    assert_eq!(left.iter().position(|sample| *sample != 0.0), Some(100));
    module.set_zero_latency(false);
    for _ in 0..4 {
        let mut left = [0.0f32; 512];
        let mut right = [0.0f32; 512];
        module.process(&mut left, &mut right);
    }
    assert!(module.latency() > 0);
}

#[test]
fn block_size_does_not_change_the_result() {
    let input = signal(8192);
    let run = |sizes: &[usize]| {
        let mut module = Multiband::default();
        module.set_param(P_BAND_COUNT, 5.0);
        module.set_param(P_XOVER_SLOPE, 2.0);
        enable_all(&mut module);
        module.prepare(48_000.0, 512);
        render(&mut module, &input, sizes)
    };
    let one = run(&[512]);
    let two = run(&[1, 7, 64, 3, 500, 512, 33]);
    assert_eq!(one[0], two[0]);
    assert_eq!(one[1], two[1]);

    let mut module = module();
    module.process(&mut [], &mut []);
    let (mut left, mut right) = ([0.1f32; 8], [0.1f32; 5]);
    module.process(&mut left, &mut right);
}

#[test]
fn reset_matches_a_fresh_pass_and_process_before_prepare_is_safe() {
    let input = signal(4096);
    let mut fresh = module();
    let expected = render(&mut fresh, &input, &[512]);
    let mut reused = module();
    let noise = signal(2048);
    let _ = render(&mut reused, &noise, &[512]);
    reused.reset();
    let actual = render(&mut reused, &input, &[512]);
    assert_eq!(expected[0], actual[0]);
    assert_eq!(expected[1], actual[1]);

    let mut unprepared = Multiband::default();
    let mut left = [0.2f32; 16];
    let mut right = [0.2f32; 16];
    unprepared.process(&mut left, &mut right);
    assert_eq!(left, [0.2; 16]);
    assert_eq!(right, [0.2; 16]);
}

#[test]
fn no_allocation_in_audio_path_calls() {
    let input = signal(8192);
    let key = signal(8192);
    let mut module = module();
    let mut left = input[0].clone();
    let mut right = input[1].clone();
    let mut view = [0.0f32; view::LEN];
    let mut linear = Multiband::default();
    linear.set_linear_phase(true);
    linear.prepare(48_000.0, 512);
    ON_THIS_THREAD.with(|value| value.set(true));
    ALLOCATIONS.store(0, Ordering::SeqCst);
    WATCH.store(true, Ordering::SeqCst);
    for round in 0..4usize {
        module.set_param(P_BAND_COUNT, round as f32);
        module.set_param(P_ZERO_LATENCY, (round % 2) as f32);
        module.set_param(P_XOVER_BASE, 40.0 + 20.0 * round as f32);
        module.set_param(P_XOVER_BASE + 1, 300.0 + 100.0 * round as f32);
        module.set_param(P_XOVER_BASE + 4, 9_000.0 + 100.0 * round as f32);
        module.set_param(LAYOUT.bands[round].sections[1].base + 3, 1.0 + round as f32);
        for (left, right) in left.chunks_mut(256).zip(right.chunks_mut(256)) {
            module.process(left, right);
        }
        module.process_keyed(&mut left[..512], &mut right[..512], &key[0][..512], &key[1][..512]);
        let _ = module.meters();
        let _ = module.lift_db();
        let _ = module.latency();
        module.view(&mut view);
        module.set_offline(round % 2 == 0);
        module.reset();
    }
    // Switches in the middle of switches, so that every path is taken into use, with either
    // crossover; the gaps reach into a cross-fade of each.
    for module in [&mut module, &mut linear] {
        for (turn, gap) in [5_000usize, 300, 1_100, 40, 5_000, 5_000, 1_100, 1_100].iter().cycle().take(32).enumerate() {
            module.set_param(P_BAND_COUNT, (turn % 6) as f32);
            module.set_param(P_XOVER_SLOPE, (turn / 3 % 3) as f32);
            module.set_param(P_ZERO_LATENCY, (turn / 5 % 2) as f32);
            let mut rest = *gap;
            while rest > 0 {
                let n = rest.min(256);
                module.process(&mut left[..n], &mut right[..n]);
                rest -= n;
            }
            let _ = (module.latency(), module.meters(), module.lift_db());
            module.view(&mut view);
        }
    }
    let in_audio_path = ALLOCATIONS.load(Ordering::SeqCst);
    let probe = Vec::<u8>::with_capacity(64);
    assert!(ALLOCATIONS.load(Ordering::SeqCst) > in_audio_path && probe.capacity() == 64);
    WATCH.store(false, Ordering::SeqCst);
    ON_THIS_THREAD.with(|value| value.set(false));
    assert_eq!(in_audio_path, 0);
}

#[test]
fn external_key_ducks_the_selected_compressor() {
    let frames = 8192;
    let quiet: Vec<f32> = (0..frames).map(|i| 0.04 * (i as f32 * 0.03).sin()).collect();
    let loud: Vec<f32> = (0..frames).map(|i| 0.8 * (i as f32 * 0.05).sin()).collect();
    let run = |keyed: bool| {
        let mut module = Multiband::default();
        module.set_param(P_BAND_COUNT, 0.0);
        let band = &LAYOUT.bands[0];
        let comp = &band.sections[1];
        module.set_param(comp.on, 1.0);
        module.set_param(comp.base, -30.0);
        module.set_param(comp.base + 1, 10.0);
        module.set_param(comp.base + 9, 1.0);
        module.prepare(48_000.0, 512);
        let (mut left, mut right) = (quiet.clone(), quiet.clone());
        if keyed {
            module.process_keyed(&mut left, &mut right, &loud, &loud);
        } else {
            module.process(&mut left, &mut right);
        }
        rms(&left[4096..])
    };
    let plain = run(false);
    let keyed = run(true);
    assert!(keyed < plain * 0.7, "plain {plain}, keyed {keyed}");
}

#[test]
fn view_exposes_crossover_levels_and_section_activity() {
    let mut module = Multiband::default();
    module.set_param(P_BAND_COUNT, 0.0);
    let comp = &LAYOUT.bands[0].sections[1];
    module.set_param(comp.base, -45.0);
    module.set_param(comp.base + 1, 20.0);
    module.prepare(48_000.0, 512);
    let input = signal(4096);
    let _ = render(&mut module, &input, &[512]);
    let mut view = [0.0f32; view::LEN];
    assert_eq!(module.view(&mut view), view::LEN);
    assert_eq!(view[view::BAND_COUNT], 1.0);
    assert_eq!(view[view::SLOPE], 1.0);
    assert_eq!(view[view::SAMPLE_RATE], 48_000.0);
    assert_eq!(view[view::XOVER], 0.0);
    assert!(view[view::PEAK_IN] > 0.0 && view[view::PEAK_OUT] > 0.0);
    assert_eq!(view[view::LIMITER + view::ACTIVE], 1.0);
    let comp_view = view::section(0, 1);
    assert_eq!(view[comp_view + view::ACTIVE], 1.0);
    assert!(view[comp_view + view::GAIN] < 0.0);
    assert!(view[comp_view + view::LEVEL] > -200.0);
    assert_eq!(view[view::section(0, 0) + view::ACTIVE], 0.0);
    assert!(view[view::band(0) + view::BAND_LEVEL] > -200.0);
    assert_eq!(view[view::band(1) + view::BAND_LEVEL], -200.0);
    let mut short = [0.0f32; 7];
    assert_eq!(module.view(&mut short), short.len());
}

#[test]
fn nan_and_infinity_in_input_and_key_do_not_poison_state() {
    for keyed in [false, true] {
        let mut module = Multiband::default();
        module.set_param(P_BAND_COUNT, 0.0);
        let comp = &LAYOUT.bands[0].sections[1];
        module.set_param(comp.base, -30.0);
        module.set_param(comp.base + 1, 10.0);
        module.set_param(comp.base + 9, 1.0);
        module.prepare(48_000.0, 512);
        let mut bad = signal(512);
        bad[0][10] = f32::NAN;
        bad[1][20] = f32::INFINITY;
        bad[0][30] = f32::NEG_INFINITY;
        let mut bad_key = signal(512);
        bad_key[0][40] = f32::NAN;
        bad_key[1][50] = f32::INFINITY;
        let [left, right] = &mut bad;
        if keyed {
            module.process_keyed(left, right, &bad_key[0], &bad_key[1]);
        } else {
            module.process(left, right);
        }
        let good = signal(48_512);
        let output = render(&mut module, &good, &[512]);
        assert!(output.iter().all(|channel| channel.iter().all(|sample| sample.is_finite())));
        assert!(rms(&output[0][48_000..]) > 1e-5);
    }
}

#[test]
fn sample_rates_from_22050_to_384000_work() {
    for sample_rate in [22_050.0, 44_100.0, 48_000.0, 96_000.0, 384_000.0] {
        let mut module = Multiband::default();
        module.prepare(sample_rate, 512);
        assert!(module.latency() > 0);
        let input = signal(2048);
        let output = render(&mut module, &input, &[512]);
        assert!(output.iter().all(|channel| channel.iter().all(|sample| sample.is_finite())), "rate {sample_rate}");
        module.prepare(48_000.0, 512);
        let output = render(&mut module, &input, &[512]);
        assert!(output.iter().all(|channel| channel.iter().all(|sample| sample.is_finite())));
    }
}

#[test]
fn prepare_with_a_bad_sample_rate_falls_back_to_48k() {
    for rate in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -48_000.0] {
        let mut module = Multiband::default();
        module.prepare(rate, 512);
        assert_eq!(module.latency(), 487, "rate {rate}");
        let input = signal(4096);
        let output = render(&mut module, &input, &[512]);
        assert!(output.iter().all(|channel| channel.iter().all(|sample| sample.is_finite())), "rate {rate}");
    }
}

#[test]
fn short_key_processes_every_frame() {
    let input = signal(1024);
    let key = [vec![0.8f32; 512], vec![0.8f32; 512]];
    let mut keyed = Multiband::default();
    disable_dynamics(&mut keyed);
    keyed.prepare(48_000.0, 1024);
    let mut with_key = [input[0].clone(), input[1].clone()];
    {
        let (left, right) = with_key.split_at_mut(1);
        keyed.process_keyed(&mut left[0], &mut right[0], &key[0], &key[1]);
    }

    let mut plain = Multiband::default();
    disable_dynamics(&mut plain);
    plain.prepare(48_000.0, 1024);
    let mut without_key = [input[0].clone(), input[1].clone()];
    {
        let (left, right) = without_key.split_at_mut(1);
        plain.process(&mut left[0], &mut right[0]);
    }

    assert_eq!(with_key, without_key);
    assert!(with_key[0][700..].iter().any(|sample| *sample != 0.0), "the tail must be processed");
}
