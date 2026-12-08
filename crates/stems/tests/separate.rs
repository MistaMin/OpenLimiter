//! Stems sum to the mix, stay aligned, cancel, and fail cleanly on bad models and bad input.
//! The toy fixtures have the real model's contract, so these run without the weights;
//! the `real_*` tests also run the shipped model when `build/4stems.onnx` exists.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use stems::{separate, Error, Job, Model, Stems};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn real_model() -> Option<PathBuf> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("build/4stems.onnx");
    // shortcut: the real-model tests skip when the weights are not on disk (CI), until CI fetches them.
    if !p.is_file() {
        eprintln!("skipped: {} not found", p.display());
        return None;
    }
    Some(p)
}

/// Noise, two tones and a click every 0.37 s: broadband, tonal and transient content in both channels.
fn test_mix(rate: f64, seconds: f64) -> (Vec<f32>, Vec<f32>) {
    let n = (rate * seconds) as usize;
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 40) as f32 / (1u64 << 24) as f32 - 0.5
    };
    let click = (0.37 * rate) as usize;
    let mut l = Vec::with_capacity(n);
    let mut r = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 / rate;
        let tone = (0.3 * (std::f64::consts::TAU * 220.0 * t).sin() + 0.1 * (std::f64::consts::TAU * 3_100.0 * t).sin()) as f32;
        let c = if i % click == 0 { 0.8 } else { 0.0 };
        l.push(0.2 * noise() + tone + c);
        r.push(0.2 * noise() + 0.7 * tone - c);
    }
    (l, r)
}

fn run(model: &Model, l: &[f32], r: &[f32], rate: f64) -> Stems {
    separate(model, l, r, rate, &|_| {}, &AtomicBool::new(false)).expect("separation")
}

/// Largest |sum of stems - mix| over both channels.
fn sum_error(stems: &Stems, l: &[f32], r: &[f32]) -> f32 {
    let mut worst = 0.0f32;
    for (c, mix) in [l, r].iter().enumerate() {
        for (i, x) in mix.iter().enumerate() {
            let sum: f32 = stems.audio.iter().map(|s| s[c][i]).sum();
            worst = worst.max((sum - x).abs());
        }
    }
    worst
}

/// Lag in -max..=max at which `a` and `b` correlate most.
fn best_lag(a: &[f32], b: &[f32], max: i64) -> i64 {
    (-max..=max)
        .max_by(|&x, &y| {
            let c = |lag: i64| -> f64 {
                (0..a.len() as i64)
                    .filter_map(|i| b.get((i + lag) as usize).map(|v| a[i as usize] as f64 * *v as f64))
                    .sum()
            };
            c(x).total_cmp(&c(y))
        })
        .unwrap()
}

// Peak level of the test mix is about 1.4; f32 STFT round trips stay near 1e-6 of that.
const SUM_TOLERANCE: f32 = 1e-4;
// Every stage but the network is exact to -130 dB; the network in fp32 differs between runtimes by about -60 dB.
const REFERENCE_SNR_DB: f64 = 55.0;

#[test]
fn stems_sum_to_mix_at_every_rate() {
    let model = Model::load(&fixture("toy3.onnx")).unwrap();
    assert_eq!(model.stem_names(), ["loud", "plain", "soft"]);
    // 30 s at 44.1 kHz is three overlapping segments; short files and odd rates cover the edges.
    for (rate, secs) in [(8_000.0, 3.0), (22_050.0, 4.0), (44_100.0, 30.0), (48_000.0, 13.0), (96_000.0, 5.0), (384_000.0, 2.0), (44_100.0, 0.001)] {
        let (l, r) = test_mix(rate, secs);
        let stems = run(&model, &l, &r, rate);
        assert_eq!(stems.audio.len(), 3);
        assert!(stems.audio.iter().all(|s| s[0].len() == l.len() && s[1].len() == l.len()));
        let err = sum_error(&stems, &l, &r);
        assert!(err < SUM_TOLERANCE, "{rate} Hz: sum error {err}");
        // Each stem carries real signal, or the sum test would be trivial.
        for s in &stems.audio {
            assert!(s[0].iter().map(|x| x * x).sum::<f32>() > 1e-6 * l.iter().map(|x| x * x).sum::<f32>());
        }
    }
}

#[test]
fn stems_are_time_aligned() {
    let model = Model::load(&fixture("toy3.onnx")).unwrap();
    for rate in [44_100.0, 48_000.0] {
        let (l, r) = test_mix(rate, 2.0);
        let stems = run(&model, &l, &r, rate);
        for s in &stems.audio {
            for (c, (mix, stem)) in [&l, &r].into_iter().zip(s).enumerate() {
                assert_eq!(best_lag(mix, stem, 64), 0, "{rate} Hz channel {c}");
            }
        }
    }
}

#[test]
fn cancel_stops_the_job() {
    let (l, r) = test_mix(44_100.0, 240.0);
    let job = Job::start(&fixture("toy3.onnx"), l, r, 44_100.0);
    job.cancel();
    assert!(matches!(job.join(), Err(Error::Cancelled)));
}

#[test]
fn job_reports_progress_and_finishes() {
    let (l, r) = test_mix(44_100.0, 25.0);
    let job = Job::start(&fixture("toy3.onnx"), l.clone(), r.clone(), 44_100.0);
    let stems = job.join().unwrap();
    assert!(sum_error(&stems, &l, &r) < SUM_TOLERANCE);
    let job = Job::start(&fixture("toy3.onnx"), vec![0.0; 10], vec![0.0; 10], 44_100.0);
    while !job.is_finished() {
        std::thread::yield_now();
    }
    assert_eq!(job.progress(), 1.0);
    job.join().unwrap();
}

#[test]
fn bad_models_are_errors() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let garbage = dir.join("garbage.onnx");
    std::fs::write(&garbage, (0..5000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect::<Vec<u8>>()).unwrap();
    let truncated = dir.join("truncated.onnx");
    let toy = std::fs::read(fixture("toy3.onnx")).unwrap();
    std::fs::write(&truncated, &toy[..toy.len() / 2]).unwrap();
    let empty = dir.join("empty.onnx");
    std::fs::write(&empty, b"").unwrap();
    for p in [fixture("missing.onnx"), fixture("wrong_shape.onnx"), garbage, truncated, empty, dir.to_owned()] {
        assert!(matches!(Model::load(&p), Err(Error::Model(_))), "{}", p.display());
    }
    let job = Job::start(&fixture("missing.onnx"), vec![0.0; 100], vec![0.0; 100], 44_100.0);
    assert!(matches!(job.join(), Err(Error::Model(_))));
}

#[test]
fn bad_input_is_an_error() {
    let model = Model::load(&fixture("toy3.onnx")).unwrap();
    let no = AtomicBool::new(false);
    let ok = vec![0.0f32; 1000];
    assert!(matches!(separate(&model, &[], &[], 44_100.0, &|_| {}, &no), Err(Error::Input(_))));
    assert!(matches!(separate(&model, &ok, &ok[..999], 44_100.0, &|_| {}, &no), Err(Error::Input(_))));
    for rate in [0.0, -1.0, f64::NAN, f64::INFINITY, 1e9] {
        assert!(matches!(separate(&model, &ok, &ok, rate, &|_| {}, &no), Err(Error::Input(_))));
    }
    let mut nan = ok.clone();
    nan[500] = f32::NAN;
    assert!(matches!(separate(&model, &nan, &ok, 44_100.0, &|_| {}, &no), Err(Error::Input(_))));
}

fn read_f32(path: &Path) -> Vec<f32> {
    std::fs::read(path).unwrap().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

/// tract runs the exported network as onnxruntime does (probe made by `build/make_fixtures.py`).
#[test]
fn real_model_matches_reference_runtime() {
    use tract_onnx::prelude::*;
    let Some(path) = real_model() else { return };
    let build = path.parent().unwrap();
    let plan = tract_onnx::onnx().model_for_path(&path).unwrap().into_optimized().unwrap().into_runnable().unwrap();
    let input = Tensor::from_shape(&[1, 512, 1024, 2], &read_f32(&build.join("probe_in.f32"))).unwrap();
    let outs = plan.run(tvec!(input.into())).unwrap();
    for (i, o) in outs.iter().enumerate() {
        let want = read_f32(&build.join(format!("probe_out{i}.f32")));
        let got = o.try_as_plain_ram().unwrap();
        let got = got.as_slice::<f32>().unwrap();
        let worst = got.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(worst < 1e-3, "output {i}: max diff {worst}");
    }
}

#[test]
fn real_model_stems_sum_and_align() {
    let Some(path) = real_model() else { return };
    let model = Model::load(&path).unwrap();
    assert_eq!(model.stem_names(), ["vocals", "drums", "bass", "other"]);
    let (l, r) = test_mix(48_000.0, 15.0);
    let stems = run(&model, &l, &r, 48_000.0);
    assert!(sum_error(&stems, &l, &r) < SUM_TOLERANCE);
    for s in stems.audio.iter().filter(|s| s[0].iter().map(|x| x * x).sum::<f32>() > 1.0) {
        assert_eq!(best_lag(&l, &s[0], 64), 0);
    }
}

#[test]
fn htdemucs_fixture_sums_and_aligns_across_rates() {
    let model = Model::load(&fixture("toy_demucs.onnx")).unwrap();
    assert_eq!(model.stem_names(), ["drums", "bass", "other", "vocals"]);
    for rate in [8_000.0, 22_050.0, 44_100.0, 48_000.0, 96_000.0, 384_000.0] {
        // Multiple overlapping 8193-frame segments and a short, odd-sized tail.
        let (l, r) = test_mix(rate, 0.731);
        let stems = run(&model, &l, &r, rate);
        assert_eq!(stems.audio.len(), 4);
        for (index, stem) in stems.audio.iter().enumerate() {
            for (channel, (mix, samples)) in [&l, &r].into_iter().zip(stem).enumerate() {
                assert_eq!(samples.len(), mix.len());
                assert!(samples.iter().all(|sample| sample.is_finite()));
                assert!(samples.iter().any(|sample| sample.abs() > 0.01));
                assert_eq!(best_lag(mix, samples, 32), 0, "{rate} Hz, stem {index}, channel {channel}");
            }
        }
        let error = sum_error(&stems, &l, &r);
        assert!(error < SUM_TOLERANCE, "{rate} Hz: sum error {error}");
    }

    let stems = run(&model, &[0.2], &[-0.1], 44_100.0);
    assert!(sum_error(&stems, &[0.2], &[-0.1]) < SUM_TOLERANCE);
}

#[test]
fn htdemucs_can_cancel_after_first_segment() {
    use std::sync::atomic::Ordering;
    let model = Model::load(&fixture("toy_demucs.onnx")).unwrap();
    let (left, right) = test_mix(48_000.0, 0.75);
    let cancel = AtomicBool::new(false);
    let progress = |value| {
        assert!(value > 0.0 && value < 1.0);
        cancel.store(true, Ordering::Relaxed);
    };
    assert!(matches!(separate(&model, &left, &right, 48_000.0, &progress, &cancel), Err(Error::Cancelled)));
    assert!(cancel.load(Ordering::Relaxed));
}

#[test]
fn htdemucs_requires_the_external_weight_size_and_digest() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("external-weights-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let full = dir.join("toy_demucs_sha.onnx");
    let prefix = dir.join("toy_demucs_prefix.onnx");
    let sidecar = dir.join("toy_demucs.weights");
    std::fs::copy(fixture("toy_demucs_sha.onnx"), &full).unwrap();
    std::fs::copy(fixture("toy_demucs_prefix.onnx"), &prefix).unwrap();
    if sidecar.exists() {
        std::fs::remove_file(&sidecar).unwrap();
    }
    let expect_error = |path: &Path, expected: &str| match Model::load(path) {
        Err(Error::Model(message)) => {
            assert!(message.contains("toy_demucs.weights"), "{message}");
            assert!(message.contains(expected), "{message}");
        }
        _ => panic!("expected a model error containing {expected}"),
    };
    expect_error(&full, "missing weights file");
    let bytes = include_bytes!("fixtures/toy_demucs.weights");
    std::fs::write(&sidecar, &bytes[..bytes.len() - 1]).unwrap();
    expect_error(&full, "expected 24 bytes");
    let mut corrupted = *bytes;
    corrupted[0] ^= 0x80;
    std::fs::write(&sidecar, corrupted).unwrap();
    expect_error(&full, "SHA-256 mismatch");
    expect_error(&prefix, "SHA-256 prefix mismatch");
    std::fs::write(&sidecar, bytes).unwrap();
    let (left, right) = test_mix(44_100.0, 0.12);
    let full = run(&Model::load(&full).unwrap(), &left, &right, 44_100.0);
    let prefix = run(&Model::load(&prefix).unwrap(), &left, &right, 44_100.0);
    let inline = run(&Model::load(&fixture("toy_demucs.onnx")).unwrap(), &left, &right, 44_100.0);
    assert_eq!(full.audio, inline.audio);
    assert_eq!(prefix.audio, inline.audio);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn local_htdemucs_stand_in_separates_end_to_end() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("build/demucs");
    if !dir.is_dir() {
        eprintln!("skipped: stand-in graph directory is absent");
        return;
    }
    let model = Model::load(&dir.join("htdemucs_graph.onnx")).unwrap();
    assert_eq!(model.stem_names(), ["drums", "bass", "other", "vocals"]);
    let (left, right) = test_mix(48_000.0, 0.2);
    let stems = run(&model, &left, &right, 48_000.0);
    assert_eq!(stems.audio.len(), 4);
    for stem in &stems.audio {
        assert!(stem.iter().all(|channel| channel.len() == left.len() && channel.iter().all(|x| x.is_finite())));
        assert!(stem.iter().flatten().any(|x| x.abs() > 1e-6));
    }
    assert!(sum_error(&stems, &left, &right) < SUM_TOLERANCE);
    for (c, mix) in [left, right].into_iter().enumerate() {
        let sum: Vec<f32> = (0..mix.len()).map(|i| stems.audio.iter().map(|s| s[c][i]).sum()).collect();
        assert_eq!(best_lag(&mix, &sum, 32), 0);
    }
}

/// A song through the engine against `demucs.apply.apply_model` on the same weights (recorded by
/// `build/demucs/export_htdemucs.py` and `build/demucs/real/reference.py`). The reference stems do not
/// sum to the mix, so the reference "other" gets the same residual the engine adds.
fn check_against_reference(dir: &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
    // shortcut: skipped unless the weights and a recorded reference are on disk; they are never committed.
    if !dir.join("ref_song/mix.f32").is_file() || !dir.join("htdemucs_graph.onnx").is_file() {
        eprintln!("skipped: {} holds no weights and recorded reference", dir.display());
        return;
    }
    let planar = |name: &str| {
        let mut left = read_f32(&dir.join("ref_song").join(format!("{name}.f32")));
        let right = left.split_off(left.len() / 2);
        [left, right]
    };
    let [left, right] = planar("mix");
    let model = Model::load(&dir.join("htdemucs_graph.onnx")).unwrap();
    let stems = run(&model, &left, &right, 44_100.0);
    assert!(sum_error(&stems, &left, &right) < SUM_TOLERANCE);

    let mut reference: Vec<[Vec<f32>; 2]> = stems.names.iter().map(|name| planar(name)).collect();
    let other = stems.names.iter().position(|name| name == "other").unwrap();
    for (c, mix) in [&left, &right].into_iter().enumerate() {
        for (i, x) in mix.iter().enumerate() {
            let sum: f32 = reference.iter().map(|s| s[c][i]).sum();
            reference[other][c][i] += x - sum;
        }
    }
    for ((name, got), want) in stems.names.iter().zip(&stems.audio).zip(&reference) {
        let (mut err, mut power, mut worst) = (0.0f64, 0.0f64, 0.0f32);
        for (g, w) in got.iter().flatten().zip(want.iter().flatten()) {
            err += f64::from(g - w).powi(2);
            power += f64::from(*w).powi(2);
            worst = worst.max((g - w).abs());
        }
        let snr = 10.0 * (power / err).log10();
        eprintln!("{}: {name} {snr:.1} dB against the reference, largest difference {worst:.1e}", dir.display());
        assert!(snr > REFERENCE_SNR_DB, "{name}: {snr:.1} dB");
    }
}

/// Stand-in weights (every parameter perturbed), 11 s: two segments, the overlap and a short last segment.
#[test]
fn htdemucs_stand_in_matches_the_reference() {
    check_against_reference("build/demucs");
}

/// The publisher's weights, a full 4-minute song.
#[test]
fn htdemucs_real_weights_match_the_reference() {
    check_against_reference("build/demucs/real");
}

/// A graph that names the publisher's file cannot choose its own digest.
#[test]
fn htdemucs_publisher_file_has_a_pinned_digest() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("pinned-weights-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let graph = dir.join("toy_demucs_pinned.onnx");
    std::fs::copy(fixture("toy_demucs_pinned.onnx"), &graph).unwrap();
    std::fs::write(dir.join("955717e8-8726e21a.th"), include_bytes!("fixtures/toy_demucs.weights")).unwrap();
    assert!(matches!(Model::load(&graph), Err(Error::Model(message)) if message.contains("SHA-256 mismatch")));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A model loaded from bytes is the same model as from its file; one whose weights are in another
/// file is refused, since what was checked would not be all that is loaded.
#[test]
fn a_model_loads_from_its_checked_bytes_and_only_whole() {
    let path = fixture("toy_demucs.onnx");
    let from_bytes = Model::load_bytes(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(from_bytes.stem_names(), Model::load(&path).unwrap().stem_names());
    let split = std::fs::read(fixture("toy_demucs_sha.onnx")).unwrap();
    assert!(matches!(Model::load_bytes(&split), Err(Error::Model(_))));
    assert!(matches!(Model::load_bytes(b"not a model"), Err(Error::Model(_))));
}
