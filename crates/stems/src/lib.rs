//! Offline stem separation: a stereo mix in, time-aligned stems out that sum back to the mix.
//!
//! Spleeter uses ratio masks at the source rate. HTDemucs runs at 44.1 kHz and
//! uses centred resampling around its waveform separator. Its residual goes
//! to the other stem so the aligned outputs sum to the original mix.
//! Both paths process overlapping segments and bound the network work in flight.
//! Nothing here is meant for the audio thread: run [`Job::start`] and poll it.

use realfft::{num_complex::Complex32, RealFftPlanner};
use rubato::{sinc_interpolator::{ScalarInterpolator, SincInterpolator}, WindowFunction};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use tract_onnx::prelude::*;

/// Frames shared by two neighbouring segments; the masks are crossfaded across them.
pub const OVERLAP: usize = 64;
/// The model was trained on this rate; the STFT is scaled to keep its bins in place.
const MODEL_RATE: f64 = 44_100.0;
const MODEL_HOP: f64 = 1024.0;
const EPS: f32 = 1e-10;
/// Segments analysed at once; each costs about 110 MB of network activations.
const MAX_WORKERS: usize = 4;
const DEMUCS_NFFT: usize = 4096;
const DEMUCS_HOP: usize = 1024;
const DEMUCS_BINS: usize = DEMUCS_NFFT / 2;
const DEMUCS_OVERLAP: f64 = 0.25;
/// At most 2 htdemucs segments in flight (attention activations take ~1 GB per segment).
const MAX_DEMUCS_WORKERS: usize = 2;

/// One analysis thread's buffers.
struct Work {
    mix: Vec<f32>,
    masks: Vec<f32>,
    time: Vec<f32>,
    spec: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

#[derive(Debug)]
pub enum Error {
    /// The model file is missing, unreadable or not a mask network of the expected shape.
    Model(String),
    /// The audio cannot be analysed (empty, channels of different length, bad sample rate).
    Input(String),
    Cancelled,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Model(m) => write!(f, "model: {m}"),
            Error::Input(m) => write!(f, "input: {m}"),
            Error::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for Error {}

type Plan = Arc<TypedRunnableModel>;

enum ModelKind {
    Mask {
        t: usize,
        f: usize,
    },
    HtDemucs {
        length: usize,
        frames: usize,
        other_stem: usize,
    },
}

pub struct Model {
    plan: Plan,
    names: Vec<String>,
    kind: ModelKind,
}

impl Model {
    pub fn load(path: &Path) -> Result<Self, Error> {
        let path = path.to_owned();
        // A malformed protobuf should come back as an error; the guard covers a parser that panics instead.
        std::panic::catch_unwind(move || Self::load_inner(&path, None))
            .unwrap_or_else(|_| Err(Error::Model("the model file could not be parsed".into())))
    }

    /// A model from bytes that were checked (by size and SHA-256) as they were read: what was
    /// checked is what is loaded. One file: a graph with its weights in another file is refused,
    /// since those would not be what was checked.
    pub fn load_bytes(bytes: &[u8]) -> Result<Self, Error> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Self::load_inner(Path::new("the stem model"), Some(bytes))))
            .unwrap_or_else(|_| Err(Error::Model("the model file could not be parsed".into())))
    }

    fn load_inner(path: &Path, bytes: Option<&[u8]>) -> Result<Self, Error> {
        let bad = |e: TractError| Error::Model(format!("{}: {e}", path.display()));
        if bytes.is_none() && !path.is_file() {
            return Err(Error::Model(format!("{}: no such file", path.display())));
        }
        let onnx = tract_onnx::onnx();
        let proto = match bytes {
            Some(bytes) => onnx.proto_model_for_read(&mut &bytes[..]),
            None => onnx.proto_model_for_path(path),
        }
        .map_err(bad)?;
        let meta: HashMap<&str, &str> = proto.metadata_props.iter().map(|p| (p.key.as_str(), p.value.as_str())).collect();
        match bytes {
            None => verify_external_weights(path, &proto, &meta)?,
            Some(_) if has_external_weights(&proto, &meta) => {
                return Err(Error::Model(format!("{}: its weights are in another file", path.display())));
            }
            Some(_) => {}
        }
        let model = match bytes {
            Some(bytes) => onnx.model_for_read(&mut &bytes[..]),
            None => onnx.model_for_path(path),
        }
        .map_err(bad)?
        .into_optimized()
        .map_err(bad)?;
        let shape = |fact: &TypedFact| fact.shape.as_concrete().map(|s| s.to_vec());
        let n_inputs = model.input_outlets().map_err(bad)?.len();
        let (kind, names) = match n_inputs {
            1 => {
                let input = model.input_fact(0).ok().and_then(shape);
                let (t, f) = match input.as_deref() {
                    Some(&[1, t, f, 2]) if t >= 2 * OVERLAP && f > 0 => (t, f),
                    _ => return Err(Error::Model(format!("{}: input must be [1, T, F, 2], got {input:?}", path.display()))),
                };
                let mut names = Vec::new();
                for (i, outlet) in model.output_outlets().map_err(bad)?.iter().enumerate() {
                    let out = model.output_fact(i).ok().and_then(shape);
                    if out.as_deref() != Some(&[1, t, f, 2][..]) {
                        return Err(Error::Model(format!("{}: output {i} must be [1, {t}, {f}, 2], got {out:?}", path.display())));
                    }
                    let name = model.outlet_label(*outlet).unwrap_or(&model.node(outlet.node).name);
                    names.push(name.split(':').next().unwrap_or(name).to_owned());
                }
                if names.len() < 2 {
                    return Err(Error::Model(format!("{}: needs two or more stem outputs", path.display())));
                }
                (ModelKind::Mask { t, f }, names)
            }
            2 => {
                let in0 = model.input_fact(0).ok().and_then(shape);
                let in1 = model.input_fact(1).ok().and_then(shape);
                let (length, frames) = match (in0.as_deref(), in1.as_deref()) {
                    (Some(&[1, 2, l]), Some(&[1, 4, DEMUCS_BINS, t])) if l >= DEMUCS_NFFT && t == l.div_ceil(DEMUCS_HOP) => (l, t),
                    _ => {
                        return Err(Error::Model(format!(
                            "{}: htdemucs inputs must be [1, 2, L] and [1, 4, {DEMUCS_BINS}, ceil(L/{DEMUCS_HOP})], got {in0:?} and {in1:?}",
                            path.display()
                        )));
                    }
                };
                if model.output_outlets().map_err(bad)?.len() != 2 {
                    return Err(Error::Model(format!("{}: htdemucs graph must have 2 outputs", path.display())));
                }
                let out0 = model.output_fact(0).ok().and_then(shape);
                let out1 = model.output_fact(1).ok().and_then(shape);
                let n_stems = match (out0.as_deref(), out1.as_deref()) {
                    (Some(&[1, s0, 4, DEMUCS_BINS, t]), Some(&[1, s1, 2, l])) if s0 >= 2 && s0 == s1 && t == frames && l == length => s0,
                    _ => {
                        return Err(Error::Model(format!(
                            "{}: htdemucs outputs must be [1, S, 4, {DEMUCS_BINS}, {frames}] and [1, S, 2, {length}], got {out0:?} and {out1:?}",
                            path.display()
                        )));
                    }
                };
                let names: Vec<String> = match meta.get("stems") {
                    Some(csv) => {
                        let parsed: Vec<String> = csv.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
                        if parsed.len() != n_stems {
                            return Err(Error::Model(format!("{}: metadata stems count {} != {n_stems}", path.display(), parsed.len())));
                        }
                        parsed
                    }
                    None if n_stems == 4 => ["drums", "bass", "other", "vocals"].into_iter().map(String::from).collect(),
                    None => (0..n_stems).map(|i| format!("stem{i}")).collect(),
                };
                let other_stem = names.iter().position(|n| n == "other").unwrap_or(n_stems - 1);
                (ModelKind::HtDemucs { length, frames, other_stem }, names)
            }
            _ => return Err(Error::Model(format!("{}: expected 1 or 2 model inputs, got {n_inputs}", path.display()))),
        };
        Ok(Self { plan: model.into_runnable().map_err(bad)?, names, kind })
    }

    pub fn stem_names(&self) -> &[String] {
        &self.names
    }
}

pub struct Stems {
    pub names: Vec<String>,
    /// `audio[stem] = [left, right]`, each as long as the input, at the input's sample rate.
    pub audio: Vec<[Vec<f32>; 2]>,
}

/// Separates from the calling thread, analysing up to `MAX_WORKERS` segments at once on scoped threads.
/// `progress` gets 0..=1 after each segment; `cancel` is checked between batches of segments.
pub fn separate(
    model: &Model,
    left: &[f32],
    right: &[f32],
    sample_rate: f64,
    progress: &dyn Fn(f32),
    cancel: &AtomicBool,
) -> Result<Stems, Error> {
    if left.len() != right.len() || left.is_empty() {
        return Err(Error::Input("channels must be non-empty and of equal length".into()));
    }
    if left.iter().chain(right).any(|x| !x.is_finite()) {
        return Err(Error::Input("the audio holds NaN or infinite samples".into()));
    }
    if !(8_000.0..=768_000.0).contains(&sample_rate) {
        return Err(Error::Input(format!("sample rate {sample_rate} outside 8 kHz..768 kHz")));
    }
    match model.kind {
        ModelKind::Mask { t, f } => separate_mask(model, (t, f), left, right, sample_rate, progress, cancel),
        ModelKind::HtDemucs { length, frames, other_stem } => {
            separate_htdemucs(model, (length, frames, other_stem), left, right, sample_rate, progress, cancel)
        }
    }
}

fn separate_mask(
    model: &Model,
    (t, f): (usize, usize),
    left: &[f32],
    right: &[f32],
    sample_rate: f64,
    progress: &dyn Fn(f32),
    cancel: &AtomicBool,
) -> Result<Stems, Error> {
    let n_stems = model.names.len();
    let hop = (MODEL_HOP * sample_rate / MODEL_RATE).round() as usize;
    let len = 4 * hop;
    let bins = len / 2 + 1;
    let fm = f.min(bins); // model bins this rate can fill
    let n = left.len();
    let input = [left, right];
    // Frame j covers samples j*hop - len .. j*hop, so every sample sits under four frames.
    let frames = (n - 1 + len) / hop + 1;
    let stride = t - OVERLAP;
    let segments = frames.saturating_sub(OVERLAP).div_ceil(stride).max(1);

    let window: Vec<f32> = (0..len).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / len as f64).cos()) as f32).collect();
    // Periodic Hann at a quarter-window hop: the squared windows add to 1.5 everywhere.
    let ola = 1.0 / (1.5 * len as f32);
    let mag_scale = 4096.0 / len as f32; // magnitudes as the model saw them from a 4096-sample window
    let mut planner = RealFftPlanner::<f32>::new();
    let fwd = planner.plan_fft_forward(len);
    let inv = planner.plan_fft_inverse(len);
    let frame = |j: usize, c: usize, time: &mut [f32]| {
        for (i, (v, w)) in time.iter_mut().zip(&window).enumerate() {
            let s = (j * hop + i).wrapping_sub(len);
            *v = input[c].get(s).map_or(0.0, |x| x * w);
        }
    };
    let row = fm + 1;
    let first_frame = |seg: usize| seg * stride;
    let frame_count = |seg: usize| t.min(frames - first_frame(seg));

    // Segment analysis: STFT magnitudes, the network, ratio masks. Several segments run at once.
    let analyse = |seg: usize, w: &mut Work| -> Result<(), Error> {
        let (first, count) = (first_frame(seg), frame_count(seg));
        // Model input: [1, T, F, 2] magnitudes, channels last; frames past the end stay silent.
        w.mix.fill(0.0);
        for k in 0..count {
            for c in 0..2 {
                frame(first + k, c, &mut w.time);
                fwd.process_with_scratch(&mut w.time, &mut w.spec, &mut w.scratch).map_err(|e| Error::Input(e.to_string()))?;
                for b in 0..fm {
                    w.mix[(k * f + b) * 2 + c] = w.spec[b].norm() * mag_scale;
                }
            }
        }
        let tensor = Tensor::from_shape(&[1, t, f, 2], &w.mix).map_err(|e| Error::Model(e.to_string()))?;
        let values = model.plan.run(tvec!(tensor.into())).map_err(|e| Error::Model(e.to_string()))?;
        let outs: Vec<&[f32]> = values
            .iter()
            .map(|o| o.try_as_plain_ram().and_then(|v| v.as_slice::<f32>()))
            .collect::<Result<_, _>>()
            .map_err(|e| Error::Model(e.to_string()))?;
        // Ratio masks per frame, channel and model bin, as the model was trained; bins above F use the
        // frame's mean mask, kept as one extra value per row so memory does not grow with the rate.
        for k in 0..count {
            for c in 0..2 {
                for b in 0..fm {
                    let p = |o: &[f32]| o[(k * f + b) * 2 + c].powi(2);
                    let total: f32 = outs.iter().map(|o| p(o)).sum::<f32>() + EPS;
                    for (s, o) in outs.iter().enumerate() {
                        w.masks[((s * t + k) * 2 + c) * row + b] = (p(o) + EPS / n_stems as f32) / total;
                    }
                }
                for s in 0..n_stems {
                    let m = &mut w.masks[((s * t + k) * 2 + c) * row..][..row];
                    m[fm] = m[..fm].iter().sum::<f32>() / fm as f32;
                }
            }
        }
        Ok(())
    };

    let mut audio: Vec<[Vec<f32>; 2]> = (0..n_stems).map(|_| [vec![0.0; n], vec![0.0; n]]).collect();
    let workers = workers(MAX_WORKERS, segments);
    let mut work: Vec<Work> = (0..workers)
        .map(|_| Work {
            mix: vec![0.0; t * f * 2],
            masks: vec![0.0; n_stems * t * 2 * row],
            time: fwd.make_input_vec(),
            spec: fwd.make_output_vec(),
            scratch: fwd.make_scratch_vec(),
        })
        .collect();
    let mut time = fwd.make_input_vec();
    let mut spec = [fwd.make_output_vec(), fwd.make_output_vec()];
    let mut out_spec = inv.make_input_vec();
    let mut scratch = fwd.make_scratch_vec();
    let mut iscratch = inv.make_scratch_vec();

    for batch in (0..segments).step_by(workers) {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let segs = batch..(batch + workers).min(segments);
        let analyse = &analyse;
        std::thread::scope(|scope| {
            let jobs: Vec<_> = work.iter_mut().zip(segs.clone()).map(|(w, seg)| scope.spawn(move || analyse(seg, w))).collect();
            jobs.into_iter().try_for_each(|j| j.join().unwrap_or_else(|_| Err(Error::Model("the network panicked".into()))))
        })?;

        // Masks are applied in segment order: each frame's stems go back through the inverse STFT and overlap-add.
        for (w, seg) in work.iter().zip(segs) {
            // Crossfade weight of frame k in this segment; neighbours' weights add to one.
            let weight = |k: usize| {
                let up = if seg > 0 && k < OVERLAP { (k as f32 + 0.5) / OVERLAP as f32 } else { 1.0 };
                let down = if seg + 1 < segments && k >= stride { 1.0 - ((k - stride) as f32 + 0.5) / OVERLAP as f32 } else { 1.0 };
                up * down
            };
            for k in 0..frame_count(seg) {
                let j = first_frame(seg) + k;
                for (c, sp) in spec.iter_mut().enumerate() {
                    frame(j, c, &mut time);
                    fwd.process_with_scratch(&mut time, sp, &mut scratch).map_err(|e| Error::Input(e.to_string()))?;
                }
                let gain = weight(k) * ola;
                for (s, stem) in audio.iter_mut().enumerate() {
                    for (c, out) in stem.iter_mut().enumerate() {
                        let m = &w.masks[((s * t + k) * 2 + c) * row..][..row];
                        for (b, (o, x)) in out_spec.iter_mut().zip(&spec[c]).enumerate() {
                            *o = x * (m[b.min(fm)] * gain);
                        }
                        // The inverse wants real DC and Nyquist bins; they are, up to rounding.
                        out_spec[0].im = 0.0;
                        out_spec[bins - 1].im = 0.0;
                        inv.process_with_scratch(&mut out_spec, &mut time, &mut iscratch).map_err(|e| Error::Input(e.to_string()))?;
                        for (i, (v, win)) in time.iter().zip(&window).enumerate() {
                            if let Some(y) = out.get_mut((j * hop + i).wrapping_sub(len)) {
                                *y += v * win;
                            }
                        }
                    }
                }
            }
            progress((seg + 1) as f32 / segments as f32);
        }
    }
    Ok(Stems { names: model.names.clone(), audio })
}

/// Segments analysed at once: one per core, at most `max`.
// shortcut: STEMS_WORKERS overrides `max` for measurements; make it a `Job` option when the plugin has to bound memory.
fn workers(max: usize, segments: usize) -> usize {
    let max = std::env::var("STEMS_WORKERS").ok().and_then(|v| v.parse().ok()).unwrap_or(max);
    std::thread::available_parallelism().map_or(1, |p| p.get()).min(max).min(segments).max(1)
}

/// A separation running on its own thread.
pub struct Job {
    progress: Arc<AtomicU32>,
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<Result<Stems, Error>>,
}

impl Job {
    /// Loads the model and separates on a new thread; takes the audio by value so the caller keeps nothing shared.
    pub fn start(model_path: &Path, left: Vec<f32>, right: Vec<f32>, sample_rate: f64) -> Job {
        let path = model_path.to_owned();
        Self::start_with(move || Model::load(&path), left, right, sample_rate)
    }

    /// The same, with the model from `load`, called on the job's thread.
    pub fn start_with(load: impl FnOnce() -> Result<Model, Error> + Send + 'static, left: Vec<f32>, right: Vec<f32>, sample_rate: f64) -> Job {
        let progress = Arc::new(AtomicU32::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (p, c) = (progress.clone(), cancel.clone());
        let handle = std::thread::spawn(move || {
            let model = load()?;
            separate(&model, &left, &right, sample_rate, &|x| p.store(x.to_bits(), Ordering::Relaxed), &c)
        });
        Job { progress, cancel, handle }
    }

    /// 0..=1, segments finished.
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Ordering::Relaxed))
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_finished(&self) -> bool {
        self.handle.is_finished()
    }

    pub fn join(self) -> Result<Stems, Error> {
        self.handle.join().unwrap_or_else(|_| Err(Error::Model("the separation thread panicked".into())))
    }
}

/// `Complex32` is re-exported so callers need not name the FFT crate.
pub type Bin = Complex32;

/// The publisher's htdemucs file and its SHA-256; a graph that names this file gets this digest
/// whatever its own metadata says.
const PUBLISHER_WEIGHTS: (&str, &str) = ("955717e8-8726e21a.th", "8726e21a993978c7ba086d3872e7608d7d5bfca646ca4aca459ffda844faa8b4");

fn is_hex(s: &str, min_len: usize, max_len: usize) -> bool {
    (min_len..=max_len).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The graph keeps weights in another file.
fn has_external_weights(proto: &tract_onnx::pb::ModelProto, meta: &HashMap<&str, &str>) -> bool {
    let ext_loc = Some(tract_onnx::pb::tensor_proto::DataLocation::External as i32);
    meta.contains_key("weights_file") || proto.graph.as_ref().is_some_and(|g| g.initializer.iter().any(|t| t.data_location == ext_loc || !t.external_data.is_empty()))
}

/// Checks external weight files declared in `metadata_props` before tract resolves external data.
fn verify_external_weights(
    model_path: &Path,
    proto: &tract_onnx::pb::ModelProto,
    meta: &HashMap<&str, &str>,
) -> Result<(), Error> {
    let ext_loc = Some(tract_onnx::pb::tensor_proto::DataLocation::External as i32);
    if !has_external_weights(proto, meta) {
        return Ok(());
    }
    let wf = meta
        .get("weights_file")
        .copied()
        .filter(|s| !s.is_empty() && !s.contains('/') && !s.contains('\\') && Path::new(s).file_name().and_then(|n| n.to_str()) == Some(*s))
        .ok_or_else(|| Error::Model(format!("{}: external weights graph is missing valid weights_file metadata", model_path.display())))?;
    let expected_size: u64 = meta
        .get("weights_size")
        .and_then(|s| s.parse().ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| Error::Model(format!("{wf}: missing or invalid weights_size metadata")))?;
    let want_sha = meta.get("weights_sha256").copied();
    let want_prefix = meta.get("weights_prefix").copied();
    if let Some(h) = want_sha {
        if !is_hex(h, 64, 64) {
            return Err(Error::Model(format!("{wf}: invalid weights_sha256 metadata")));
        }
    }
    if let Some(p) = want_prefix {
        if !is_hex(p, 8, 64) {
            return Err(Error::Model(format!("{wf}: invalid weights_prefix metadata")));
        }
    }
    let want_sha = if wf == PUBLISHER_WEIGHTS.0 { Some(PUBLISHER_WEIGHTS.1) } else { want_sha };
    if want_sha.is_none() && want_prefix.is_none() {
        return Err(Error::Model(format!("{wf}: graph must specify weights_sha256 or weights_prefix")));
    }

    if let Some(g) = &proto.graph {
        for init in g.initializer.iter().filter(|t| t.data_location == ext_loc || !t.external_data.is_empty()) {
            let kv: HashMap<&str, &str> = init.external_data.iter().map(|e| (e.key.as_str(), e.value.as_str())).collect();
            if kv.get("location").copied() != Some(wf) {
                return Err(Error::Model(format!("{wf}: initializer {} points outside {wf}", init.name)));
            }
            let bad_range = || Error::Model(format!("{wf}: initializer {} has invalid external bounds", init.name));
            let off: u64 = kv.get("offset").copied().unwrap_or("0").parse().map_err(|_| bad_range())?;
            let len: u64 = kv.get("length").and_then(|s| s.parse().ok()).ok_or_else(bad_range)?;
            if off.checked_add(len).is_none_or(|end| end > expected_size) {
                return Err(Error::Model(format!("{wf}: initializer {} range out of bounds", init.name)));
            }
        }
    }

    let weights_path = model_path.parent().unwrap_or_else(|| Path::new(".")).join(wf);
    let mut file = std::fs::File::open(&weights_path)
        .map_err(|_| Error::Model(format!("missing weights file {wf} next to {}", model_path.display())))?;
    let actual_size = file
        .metadata()
        .map_err(|e| Error::Model(format!("{wf}: {e}")))?
        .len();
    if actual_size != expected_size {
        return Err(Error::Model(format!("{wf}: expected {expected_size} bytes, got {actual_size}")));
    }

    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = file.read(&mut buf).map_err(|e| Error::Model(format!("{wf}: {e}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut got_hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(got_hex, "{b:02x}");
    }
    if let Some(h) = want_sha {
        if !got_hex.eq_ignore_ascii_case(h) {
            return Err(Error::Model(format!("{wf}: SHA-256 mismatch")));
        }
    }
    if let Some(p) = want_prefix {
        if !got_hex[..p.len()].eq_ignore_ascii_case(p) {
            return Err(Error::Model(format!("{wf}: SHA-256 prefix mismatch")));
        }
    }
    Ok(())
}

/// Exact port of `demucs/hdemucs.py::pad1d(..., mode="reflect")`.
fn reflect_pad(x: &[f32], mut pad_left: usize, mut pad_right: usize) -> Vec<f32> {
    let mut src: std::borrow::Cow<'_, [f32]> = std::borrow::Cow::Borrowed(x);
    let max_pad = pad_left.max(pad_right);
    if src.len() <= max_pad {
        let extra = max_pad - src.len() + 1;
        let extra_right = pad_right.min(extra);
        let extra_left = extra - extra_right;
        pad_left -= extra_left;
        pad_right -= extra_right;
        let mut z = vec![0.0f32; extra_left + src.len() + extra_right];
        z[extra_left..extra_left + src.len()].copy_from_slice(&src);
        src = std::borrow::Cow::Owned(z);
    }
    let n = src.len();
    let mut out = Vec::with_capacity(pad_left + n + pad_right);
    for i in 0..pad_left {
        out.push(src[pad_left - i]);
    }
    out.extend_from_slice(&src);
    for k in 0..pad_right {
        out.push(src[n - 2 - k]);
    }
    out
}

/// Demucs CaC STFT / iSTFT (`demucs/htdemucs.py` `_spec`, `_magnitude`, `_mask`, `_ispec`).
struct DemucsStft {
    length: usize,
    frames: usize,
    pad: usize,
    full_len: usize,
    window: Vec<f32>,
    win_sq: Vec<f32>,
    fwd: Arc<dyn realfft::RealToComplex<f32>>,
    inv: Arc<dyn realfft::ComplexToReal<f32>>,
}

struct DemucsWork {
    time: Vec<f32>,
    bins: Vec<Complex32>,
    fscratch: Vec<Complex32>,
    iscratch: Vec<Complex32>,
    ola: Vec<f32>,
}

struct DemucsSegWork {
    mix_in: Vec<f32>,
    spec_in: Vec<f32>,
    seg_out: Vec<[Vec<f32>; 2]>,
    stft: DemucsWork,
}

fn aligned_interpolator(taps: usize, phases: usize, cutoff: f32) -> Box<dyn SincInterpolator<f32>> {
    let window = WindowFunction::BlackmanHarris2;
    #[cfg(target_arch = "aarch64")]
    if let Ok(interpolator) = rubato::sinc_interpolator::sinc_interpolator_neon::NeonInterpolator::new(taps, phases, cutoff, window) {
        return Box::new(interpolator);
    }
    #[cfg(target_arch = "x86_64")]
    if let Ok(interpolator) = rubato::sinc_interpolator::sinc_interpolator_avx::AvxInterpolator::new(taps, phases, cutoff, window) {
        return Box::new(interpolator);
    }
    Box::new(ScalarInterpolator::new(taps, phases, cutoff, window))
}

fn resample_channels(
    channels: &[&[f32]], ratio: f64, target_len: usize, cancel: &AtomicBool,
) -> Result<Vec<Vec<f32>>, Error> {
    const PHASES: usize = 256;
    const BLOCK: usize = 1024;
    let scale = ratio.min(1.0);
    let taps = ((128.0 / scale).ceil() as usize).next_multiple_of(8);
    let half = taps / 2;
    let interpolator = aligned_interpolator(taps, PHASES, (0.95 * scale) as f32);
    let mut wave = Vec::new();
    let mut out = Vec::with_capacity(channels.len());
    for &source in channels {
        let mut channel = Vec::with_capacity(target_len);
        for start in (0..target_len).step_by(BLOCK) {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let end = (start + BLOCK).min(target_len);
            let base = (start as f64 / ratio).floor() as usize;
            let limit = (end as f64 / ratio).ceil() as usize;
            wave.clear();
            wave.resize(limit - base + taps + 2, 0.0);
            let source_start = base.saturating_sub(half).min(source.len());
            let pad_left = half.saturating_sub(base);
            let available = (source.len() - source_start).min(wave.len() - pad_left);
            wave[pad_left..pad_left + available].copy_from_slice(&source[source_start..source_start + available]);
            for i in start..end {
                let grid = (i as f64 / ratio * PHASES as f64).round() as usize;
                let center = grid / PHASES - base;
                let phase = grid % PHASES;
                // Rubato centres subindex PHASES-1 at the integer sample. The other
                // phases lie immediately before the integer at the next window start.
                let (index, subindex) = if phase == 0 { (center, PHASES - 1) } else { (center + 1, phase - 1) };
                channel.push(interpolator.get_sinc_interpolated(&wave, index, subindex));
            }
        }
        out.push(channel);
    }
    Ok(out)
}

fn separate_htdemucs(
    model: &Model,
    (length, frames, other_stem): (usize, usize, usize),
    left: &[f32],
    right: &[f32],
    sample_rate: f64,
    progress: &dyn Fn(f32),
    cancel: &AtomicBool,
) -> Result<Stems, Error> {
    if cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    let n = left.len();
    let mut audio = if sample_rate == MODEL_RATE {
        run_htdemucs_44k(model, (length, frames), left, right, progress, cancel)?
    } else {
        let len_44k = ((n as f64 * MODEL_RATE / sample_rate).round() as usize).max(1);
        let down = resample_channels(&[left, right], MODEL_RATE / sample_rate, len_44k, cancel)?;
        let stems_44k = run_htdemucs_44k(model, (length, frames), &down[0], &down[1], progress, cancel)?;
        let flat_refs: Vec<&[f32]> = stems_44k.iter().flat_map(|[l, r]| [l.as_slice(), r.as_slice()]).collect();
        let up = resample_channels(&flat_refs, sample_rate / MODEL_RATE, n, cancel)?;
        let mut channels = up.into_iter();
        std::iter::from_fn(|| Some([channels.next()?, channels.next()?])).collect()
    };
    for (c, src) in [left, right].into_iter().enumerate() {
        for (j, &mix_val) in src.iter().enumerate() {
            if j % 1024 == 0 && cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let sum: f32 = audio.iter().map(|s| s[c][j]).sum();
            audio[other_stem][c][j] += mix_val - sum;
        }
    }
    progress(1.0);
    Ok(Stems { names: model.names.clone(), audio })
}

/// Runs HTDemucs at 44.1 kHz with mono mean/std normalisation and 25 %-overlap triangular crossfade
/// (`demucs/separate.py` and `demucs/apply.py` with `shifts=0`).
fn run_htdemucs_44k(
    model: &Model,
    (length, frames): (usize, usize),
    left: &[f32],
    right: &[f32],
    progress: &dyn Fn(f32),
    cancel: &AtomicBool,
) -> Result<Vec<[Vec<f32>; 2]>, Error> {
    let n = left.len();
    let n_stems = model.names.len();

    let mut mono_sum = 0.0f64;
    for (&l, &r) in left.iter().zip(right) {
        mono_sum += 0.5 * (l as f64 + r as f64);
    }
    let mean = mono_sum / n as f64;
    let std = if n > 1 {
        let mut var_sum = 0.0f64;
        for (&l, &r) in left.iter().zip(right) {
            let d = 0.5 * (l as f64 + r as f64) - mean;
            var_sum += d * d;
        }
        (var_sum / (n - 1) as f64).sqrt().max(1e-8)
    } else {
        1.0
    };
    let stride = ((1.0 - DEMUCS_OVERLAP) * length as f64) as usize;
    let stride = stride.max(1);
    let segments = n.div_ceil(stride);

    let half = length / 2;
    let mut weight = Vec::with_capacity(length);
    for i in 1..=half {
        weight.push(i as f32);
    }
    for i in (1..=length - half).rev() {
        weight.push(i as f32);
    }
    let w_max = weight.iter().copied().fold(1.0f32, f32::max);
    for w in &mut weight {
        *w /= w_max;
    }

    let stft = DemucsStft::new(length);
    let workers = workers(MAX_DEMUCS_WORKERS, segments);
    let mut work: Vec<DemucsSegWork> = (0..workers)
        .map(|_| DemucsSegWork {
            mix_in: vec![0.0; 2 * length],
            spec_in: vec![0.0; 4 * DEMUCS_BINS * frames],
            seg_out: (0..n_stems).map(|_| [vec![0.0; length], vec![0.0; length]]).collect(),
            stft: stft.make_work(),
        })
        .collect();

    let mut audio: Vec<[Vec<f32>; 2]> = (0..n_stems).map(|_| [vec![0.0; n], vec![0.0; n]]).collect();

    let analyse = |seg: usize, w: &mut DemucsSegWork| -> Result<(), Error> {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let offset = seg * stride;
        let chunk_len = (n - offset).min(length);
        let delta = length - chunk_len;
        let start = offset as isize - (delta / 2) as isize;
        let end = start + length as isize;
        let correct_start = start.max(0) as usize;
        let correct_end = end.clamp(0, n as isize) as usize;
        let pad_left = (correct_start as isize - start) as usize;
        let copy_len = correct_end - correct_start;

        w.mix_in.fill(0.0);
        for (c, source) in [left, right].into_iter().enumerate() {
            let dest = c * length + pad_left;
            for (dst, &x) in w.mix_in[dest..dest + copy_len].iter_mut().zip(&source[correct_start..correct_end]) {
                *dst = ((f64::from(x) - mean) / std) as f32;
            }
        }

        stft.spec([&w.mix_in[..length], &w.mix_in[length..]], &mut w.spec_in, &mut w.stft)?;
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let t_mix = Tensor::from_shape(&[1, 2, length], &w.mix_in).map_err(|e| Error::Model(e.to_string()))?;
        let t_spec = Tensor::from_shape(&[1, 4, DEMUCS_BINS, frames], &w.spec_in).map_err(|e| Error::Model(e.to_string()))?;
        let values = model.plan.run(tvec!(t_mix.into(), t_spec.into())).map_err(|e| Error::Model(e.to_string()))?;
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let spec_out = values[0]
            .try_as_plain_ram()
            .and_then(|v| v.as_slice::<f32>())
            .map_err(|e| Error::Model(e.to_string()))?;
        let time_out = values[1]
            .try_as_plain_ram()
            .and_then(|v| v.as_slice::<f32>())
            .map_err(|e| Error::Model(e.to_string()))?;
        stft.ispec_and_sum(spec_out, time_out, n_stems, &mut w.seg_out, &mut w.stft)
    };

    for batch in (0..segments).step_by(workers) {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let segs = batch..(batch + workers).min(segments);
        let analyse = &analyse;
        std::thread::scope(|scope| {
            let jobs: Vec<_> = work.iter_mut().zip(segs.clone()).map(|(w, seg)| scope.spawn(move || analyse(seg, w))).collect();
            jobs.into_iter().try_for_each(|j| j.join().unwrap_or_else(|_| Err(Error::Model("the network panicked".into()))))
        })?;

        for (w, seg) in work.iter().zip(segs) {
            let offset = seg * stride;
            let chunk_len = (n - offset).min(length);
            let trim_start = (length - chunk_len) / 2;
            for i in 0..chunk_len {
                let wt = weight[i];
                for (s, stem) in audio.iter_mut().enumerate() {
                    for (c, out_ch) in stem.iter_mut().enumerate() {
                        out_ch[offset + i] += wt * w.seg_out[s][c][trim_start + i];
                    }
                }
            }
            progress((seg + 1) as f32 / (segments + 1) as f32);
        }
    }

    for i in 0..n {
        if i % 1024 == 0 && cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        // At 25% overlap only the current and previous segment can contribute.
        let local = i % stride;
        let previous = if i >= stride { weight.get(local + stride).copied().unwrap_or(0.0) } else { 0.0 };
        let sum_weight = previous + weight[local];
        for stem in &mut audio {
            for ch in stem {
                ch[i] = (f64::from(ch[i] / sum_weight) * std + mean) as f32;
                if !ch[i].is_finite() {
                    return Err(Error::Model("the separator produced a nonfinite sample".into()));
                }
            }
        }
    }
    Ok(audio)
}

impl DemucsStft {
    fn new(length: usize) -> Self {
        let frames = length.div_ceil(DEMUCS_HOP);
        let pad = (DEMUCS_HOP / 2) * 3;
        let frames_z = frames + 4;
        let full_len = DEMUCS_NFFT + (frames_z - 1) * DEMUCS_HOP;
        let window: Vec<f32> = (0..DEMUCS_NFFT)
            .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / DEMUCS_NFFT as f64).cos()) as f32)
            .collect();
        let mut win_sq = vec![0.0f32; full_len];
        for m in 0..frames_z {
            let base = m * DEMUCS_HOP;
            for (dst, &w) in win_sq[base..base + DEMUCS_NFFT].iter_mut().zip(&window) {
                *dst += w * w;
            }
        }
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(DEMUCS_NFFT);
        let inv = planner.plan_fft_inverse(DEMUCS_NFFT);
        Self { length, frames, pad, full_len, window, win_sq, fwd, inv }
    }

    fn make_work(&self) -> DemucsWork {
        DemucsWork {
            time: self.fwd.make_input_vec(),
            bins: self.fwd.make_output_vec(),
            fscratch: self.fwd.make_scratch_vec(),
            iscratch: self.inv.make_scratch_vec(),
            ola: vec![0.0; self.full_len],
        }
    }

    /// Computes CaC input `[1, 4, 2048, frames]` (`[c0.re, c0.im, c1.re, c1.im]`) for stereo `mix` of length `self.length`.
    fn spec(&self, mix: [&[f32]; 2], out: &mut [f32], w: &mut DemucsWork) -> Result<(), Error> {
        let norm = 1.0 / (DEMUCS_NFFT as f32).sqrt();
        let right_pad = self.pad + self.frames * DEMUCS_HOP - self.length;
        for (c, ch) in mix.into_iter().enumerate() {
            let p1 = reflect_pad(ch, self.pad, right_pad);
            let p2 = reflect_pad(&p1, DEMUCS_NFFT / 2, DEMUCS_NFFT / 2);
            for t in 0..self.frames {
                let start = (t + 2) * DEMUCS_HOP;
                for (dst, (&x, &win)) in w.time.iter_mut().zip(p2[start..start + DEMUCS_NFFT].iter().zip(&self.window)) {
                    *dst = x * win;
                }
                self.fwd
                    .process_with_scratch(&mut w.time, &mut w.bins, &mut w.fscratch)
                    .map_err(|e| Error::Input(e.to_string()))?;
                for b in 0..DEMUCS_BINS {
                    out[((2 * c) * DEMUCS_BINS + b) * self.frames + t] = w.bins[b].re * norm;
                    out[((2 * c + 1) * DEMUCS_BINS + b) * self.frames + t] = w.bins[b].im * norm;
                }
            }
        }
        Ok(())
    }

    /// Reconstructs `time_out + _ispec(_mask(spec_out), length)` into `out[stem][channel][0..length]`.
    fn ispec_and_sum(
        &self,
        spec_out: &[f32],
        time_out: &[f32],
        n_stems: usize,
        out: &mut [[Vec<f32>; 2]],
        w: &mut DemucsWork,
    ) -> Result<(), Error> {
        let norm = 1.0 / (DEMUCS_NFFT as f32).sqrt();
        let crop_start = DEMUCS_NFFT / 2 + self.pad;
        for (s, stem_out) in out.iter_mut().enumerate().take(n_stems) {
            for (c, ch_out) in stem_out.iter_mut().enumerate() {
                w.ola.fill(0.0);
                for t in 0..self.frames {
                    for b in 0..DEMUCS_BINS {
                        let re = spec_out[(((s * 4 + 2 * c) * DEMUCS_BINS + b) * self.frames) + t];
                        let im = spec_out[(((s * 4 + 2 * c + 1) * DEMUCS_BINS + b) * self.frames) + t];
                        w.bins[b] = Complex32::new(re * norm, im * norm);
                    }
                    // torch.fft.irfft discards DC and Nyquist imaginary components; realfft requires zero.
                    w.bins[0].im = 0.0;
                    w.bins[DEMUCS_BINS] = Complex32::new(0.0, 0.0);
                    self.inv
                        .process_with_scratch(&mut w.bins, &mut w.time, &mut w.iscratch)
                        .map_err(|e| Error::Input(e.to_string()))?;
                    let base = (t + 2) * DEMUCS_HOP;
                    for (dst, (&v, &win)) in w.ola[base..base + DEMUCS_NFFT].iter_mut().zip(w.time.iter().zip(&self.window)) {
                        *dst += v * win;
                    }
                }
                let t_base = (s * 2 + c) * self.length;
                for j in 0..self.length {
                    let idx = crop_start + j;
                    ch_out[j] = w.ola[idx] / self.win_sq[idx] + time_out[t_base + j];
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_f32(path: &Path) -> Vec<f32> {
        std::fs::read(path).unwrap().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
    }

    /// Error energy over reference energy, in dB.
    fn db(got: &[f32], want: &[f32]) -> f64 {
        assert_eq!(got.len(), want.len());
        let (mut err, mut reference) = (0.0f64, 0.0f64);
        for (g, w) in got.iter().zip(want) {
            err += (f64::from(*g) - f64::from(*w)).powi(2);
            reference += f64::from(*w).powi(2);
        }
        10.0 * (err / reference).log10()
    }

    /// One segment of music, stage by stage, against probes recorded from the PyTorch model
    /// (`build/demucs/export_htdemucs.py`): the forward STFT, the inverse STFT plus the time branch, and the network in tract.
    fn check_segment_probes(dir: &str) {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
        if !dir.join("htdemucs_graph.onnx").is_file() {
            eprintln!("skipped: {} not found", dir.display());
            return;
        }
        let l = 343_980usize;
        let mix = read_f32(&dir.join("probe_mix.f32"));
        let stft = DemucsStft::new(l);
        let mut work = stft.make_work();
        let mut got_spec = vec![0.0f32; 4 * DEMUCS_BINS * stft.frames];
        stft.spec([&mix[..l], &mix[l..]], &mut got_spec, &mut work).unwrap();
        let spec_db = db(&got_spec, &read_f32(&dir.join("probe_spec.f32")));

        // `_ispec(_mask(spec_out), L) + time_out`, as PyTorch computes it from the same network outputs.
        let want_spec_out = read_f32(&dir.join("probe_spec_out.f32"));
        let want_time_out = read_f32(&dir.join("probe_time_out.f32"));
        let mut stems_buf: Vec<[Vec<f32>; 2]> = (0..4).map(|_| [vec![0.0; l], vec![0.0; l]]).collect();
        stft.ispec_and_sum(&want_spec_out, &want_time_out, 4, &mut stems_buf, &mut work).unwrap();
        let got_stems: Vec<f32> = stems_buf.iter().flatten().flatten().copied().collect();
        let ispec_db = db(&got_stems, &read_f32(&dir.join("probe_stems.f32")));

        // The network: tract on the weight-free graph, its weights read from the file's byte ranges.
        let model = Model::load(&dir.join("htdemucs_graph.onnx")).unwrap();
        assert_eq!(model.stem_names(), ["drums", "bass", "other", "vocals"]);
        let t_mix = Tensor::from_shape(&[1, 2, l], &mix).unwrap();
        let t_spec = Tensor::from_shape(&[1, 4, DEMUCS_BINS, stft.frames], &got_spec).unwrap();
        let outs = model.plan.run(tvec!(t_mix.into(), t_spec.into())).unwrap();
        let got_so = outs[0].try_as_plain_ram().unwrap();
        let got_to = outs[1].try_as_plain_ram().unwrap();
        let (got_so, got_to) = (got_so.as_slice::<f32>().unwrap(), got_to.as_slice::<f32>().unwrap());
        let net_db = db(got_so, &want_spec_out).max(db(got_to, &want_time_out));
        eprintln!("{}: stft {spec_db:.1} dB, istft {ispec_db:.1} dB, tract against PyTorch {net_db:.1} dB", dir.display());
        // The transforms are exact; tract and PyTorch agree on the trained network to about -60 dB.
        assert!(spec_db < -120.0 && ispec_db < -120.0 && net_db < -55.0);
    }

    #[test]
    fn demucs_segment_matches_probes_standin() {
        check_segment_probes("build/demucs");
    }

    #[test]
    fn demucs_segment_matches_probes_real_weights() {
        check_segment_probes("build/demucs/real");
    }

    #[test]
    fn resampler_roundtrip_keeps_zero_delay() {
        for rate in [8_000.0f64, 11_025.0, 22_050.0, 32_000.0, 44_100.0, 47_999.5, 48_000.0, 88_200.0, 96_000.0, 176_400.0, 192_000.0, 384_000.0] {
            let n = (rate * 0.5) as usize;
            let sig: Vec<f32> = (0..n)
                .map(|i| {
                    let t = i as f64 / rate;
                    (0.5 * (std::f64::consts::TAU * 220.0 * t).sin() + if i == n / 3 { 1.0 } else { 0.0 }) as f32
                })
                .collect();
            let len_44k = ((n as f64 * MODEL_RATE / rate).round() as usize).max(1);
            let down = resample_channels(&[&sig], MODEL_RATE / rate, len_44k, &AtomicBool::new(false)).unwrap();
            let up = resample_channels(&[&down[0]], rate / MODEL_RATE, n, &AtomicBool::new(false)).unwrap();
            assert_eq!(up[0].len(), n);
            let best_lag = (-32i64..=32)
                .max_by(|&a, &b| {
                    let corr = |lag: i64| -> f64 {
                        (0..n as i64).filter_map(|i| up[0].get((i + lag) as usize).map(|&v| sig[i as usize] as f64 * v as f64)).sum()
                    };
                    corr(a).total_cmp(&corr(b))
                })
                .unwrap();
            assert_eq!(best_lag, 0, "rate {rate} Hz roundtrip lag {best_lag}");
        }
    }
}
