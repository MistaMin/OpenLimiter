//! Offline stem separation: a stereo mix in, time-aligned stems out that sum back to the mix.
//!
//! The model is a mask network in ONNX form: input `[1, T, F, 2]` mix magnitudes, one output of
//! the same shape per stem (stem names come from the output names). The STFT, the masks and the
//! inverse STFT are done here, at the mix's own sample rate, so there is no resampler:
//! the hop is `1024 * rate / 44100` samples and the window four hops, which puts every model bin
//! on the frequency it was trained on to within 0.1 %. Masks are ratio masks that sum to one in
//! every bin, so the stems add back to the mix up to float rounding, with no delay.
//!
//! Work is cut into segments of `T` frames that overlap by `OVERLAP` frames and are crossfaded,
//! so memory beyond the input and the output stays bounded whatever the song length.
//! Nothing here is meant for the audio thread: run [`Job::start`] and poll it.

use realfft::{num_complex::Complex32, RealFftPlanner};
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

pub struct Model {
    plan: Plan,
    names: Vec<String>,
    t: usize,
    f: usize,
}

impl Model {
    pub fn load(path: &Path) -> Result<Self, Error> {
        let path = path.to_owned();
        // A malformed protobuf should come back as an error; the guard covers a parser that panics instead.
        std::panic::catch_unwind(move || Self::load_inner(&path))
            .unwrap_or_else(|_| Err(Error::Model("the model file could not be parsed".into())))
    }

    fn load_inner(path: &Path) -> Result<Self, Error> {
        let bad = |e: TractError| Error::Model(format!("{}: {e}", path.display()));
        if !path.is_file() {
            return Err(Error::Model(format!("{}: no such file", path.display())));
        }
        let model = tract_onnx::onnx().model_for_path(path).map_err(bad)?.into_optimized().map_err(bad)?;
        let shape = |fact: &TypedFact| fact.shape.as_concrete().map(|s| s.to_vec());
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
        Ok(Self { plan: model.into_runnable().map_err(bad)?, names, t, f })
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
    let (t, f, n_stems) = (model.t, model.f, model.names.len());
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
    let workers = std::thread::available_parallelism().map_or(1, |p| p.get()).clamp(1, MAX_WORKERS).min(segments);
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

/// A separation running on its own thread.
pub struct Job {
    progress: Arc<AtomicU32>,
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<Result<Stems, Error>>,
}

impl Job {
    /// Loads the model and separates on a new thread; takes the audio by value so the caller keeps nothing shared.
    pub fn start(model_path: &Path, left: Vec<f32>, right: Vec<f32>, sample_rate: f64) -> Job {
        let progress = Arc::new(AtomicU32::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (p, c, path) = (progress.clone(), cancel.clone(), model_path.to_owned());
        let handle = std::thread::spawn(move || {
            let model = Model::load(&path)?;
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
