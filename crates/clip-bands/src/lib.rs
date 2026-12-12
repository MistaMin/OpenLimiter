//! `clip-bands`: OpenClip Multiband's 1-to-6-band Linkwitz-Riley multiband clipper as an
//! OpenLimiter [`Module`], blending multiband clipping, single-band clipping and the phase-aligned
//! dry signal ahead of an optional true-peak output ceiling.
//!
//! ```text
//! in -> Input Gain -> Linkwitz-Riley Crossover (1..=6 bands, 12/24/48 dB/oct)
//!    -> Multi:  per band Drive -> Clipper -> Band Gain / Bypass / Solo / Mute -> sum
//!    -> Single: all-pass-matched full band -> Drive -> Clipper
//!    -> Dry:    all-pass-matched full band -> linear twin of the clipper
//!    -> Single <-> Multi blend -> Dry <-> Wet mix -> Output Ceiling -> Output Gain -> out
//! ```
//!
//! One algorithm runs in every clipper. The three paths stay phase-aligned: the crossover's
//! matched all-pass makes the full-band reference phase-identical to the band sum, every clipper
//! shares the same padded section latency, and the dry twin runs the chosen algorithm in its
//! linear region (-60 dB).
//!
//! [`ClipBands::set_linear_phase`] puts a linear-phase crossover in the place of the
//! Linkwitz-Riley one, for a clipper that works on one part of a mix and has to add up with the
//! rest: the bands then sum to the input, delayed, and the clipper changes only what it clips.

pub mod crossover;

pub use clip;
pub use clip::{AA_LABELS, ALGOS, DRAWN_POINTS, Drawn, ENGINES, OS_LABELS, OUTPUT_ENGINES, Pt, Shaper};
use clip::{Clipper, Delay};
use crossover::{Crossover, DEFAULT_FREQS, FREQ_MAX, FREQ_MIN, SLOPE_LABELS, Slope};
use multiband::linear::LinearCrossover;
pub use crossover::{MAX_BANDS, MAX_SPLITS};
use olm_api::{Kind, Meters, Module, ParamDesc};

pub const BAND_COUNT_CHOICES: &[&str] = &["1", "2", "3", "4", "5", "6"];
pub const ENGINE_LABELS: &[&str] = &["Honey", "Flint", "Ghost", "Ember", "Magnet", "Volt"];

// Global parameter indices (Auto Gain, Delta and the editor-only Bands Open switch omitted).
pub const P_INPUT: usize = 0;
pub const P_OUTPUT: usize = 1;
pub const P_ZERO_LATENCY: usize = 2;
pub const P_BAND_COUNT: usize = 3;
pub const P_XOVER_SLOPE: usize = 4;
pub const P_XOVER_BASE: usize = 5; // 5 crossover frequencies: 5..10
pub const P_ALGORITHM: usize = 10;
pub const P_SHAPE: usize = 11;
pub const P_CHARACTER: usize = 12;
/// Single (0 %) to Multi (100 %).
pub const P_BLEND: usize = 13;
/// Dry (0 %) to Wet (100 %).
pub const P_MIX: usize = 14;
pub const P_SINGLE_DRIVE: usize = 15;
pub const P_SINGLE_CEILING: usize = 16;
pub const P_OUT_CEILING_ON: usize = 17;
pub const P_OUT_CEILING: usize = 18;
pub const P_AA: usize = 19;
pub const P_OVERSAMPLING: usize = 20;
/// The drawn curve replaces the algorithm's curve.
pub const P_CURVE_ON: usize = 21;
pub const P_CURVE_BASE: usize = 22; // CURVE_POINTS points: 22..38
pub const CURVE_POINTS: usize = clip::DRAWN_POINTS;
/// One set for all bands; each band's own Drive, Ceiling and Gain add on top.
pub const P_ALL_DRIVE: usize = P_CURVE_BASE + CURVE_POINTS;
pub const P_ALL_CEILING: usize = P_ALL_DRIVE + 1;
pub const P_ALL_GAIN: usize = P_ALL_DRIVE + 2;
pub const P_BAND_BASE: usize = P_ALL_DRIVE + 3;
pub const BAND_STRIDE: usize = 6;
pub const PER_BAND: usize = BAND_STRIDE;
pub const B_DRIVE: usize = 0;
pub const B_CEILING: usize = 1;
pub const B_GAIN: usize = 2;
pub const B_SOLO: usize = 3;
pub const B_MUTE: usize = 4;
pub const B_BYPASS: usize = 5;
pub const PARAM_COUNT: usize = P_BAND_BASE + MAX_BANDS * BAND_STRIDE;

/// Index of a per-band parameter (`band` in `0..MAX_BANDS`, `offset` in `0..BAND_STRIDE`).
pub const fn band_param(band: usize, offset: usize) -> usize {
    P_BAND_BASE + band * BAND_STRIDE + offset
}

/// Parameter indices for one band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BandInfo {
    pub drive: usize,
    pub ceiling: usize,
    pub gain: usize,
    pub solo: usize,
    pub mute: usize,
    pub bypass: usize,
}

pub const BANDS: [BandInfo; MAX_BANDS] = {
    let mut a = [BandInfo { drive: 0, ceiling: 0, gain: 0, solo: 0, mute: 0, bypass: 0 }; MAX_BANDS];
    let mut b = 0;
    while b < MAX_BANDS {
        let p = P_BAND_BASE + b * BAND_STRIDE;
        a[b] = BandInfo { drive: p, ceiling: p + 1, gain: p + 2, solo: p + 3, mute: p + 4, bypass: p + 5 };
        b += 1;
    }
    a
};

const CURVE_DEFAULTS: [f32; CURVE_POINTS] = [
    13.0, 25.0, 38.0, 50.0, 63.0, 75.0, 88.0, 100.0,
    100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0,
];

macro_rules! curve_param {
    ($k:literal, $idx:expr) => {
        ParamDesc::new(
            concat!("curve", $k),
            concat!("Curve Point ", $k),
            0.0,
            100.0,
            CURVE_DEFAULTS[$idx],
            Kind::Percent,
        )
        .steps(101)
    };
}

macro_rules! band_params {
    ($n:literal) => {
        [
            ParamDesc::new(concat!("b", $n, ".drive"), concat!("Band ", $n, " Drive"), -24.0, 24.0, 0.0, Kind::Db).steps(49),
            ParamDesc::new(concat!("b", $n, ".ceiling"), concat!("Band ", $n, " Ceiling"), -24.0, 24.0, 0.0, Kind::Db).steps(481),
            ParamDesc::new(concat!("b", $n, ".gain"), concat!("Band ", $n, " Gain"), -24.0, 24.0, 0.0, Kind::Db).steps(49),
            ParamDesc::toggle(concat!("b", $n, ".solo"), concat!("Band ", $n, " Solo"), false),
            ParamDesc::toggle(concat!("b", $n, ".mute"), concat!("Band ", $n, " Mute"), false),
            ParamDesc::toggle(concat!("b", $n, ".bypass"), concat!("Band ", $n, " Bypass"), false),
        ]
    };
}

const GLOBAL_PARAMS: [ParamDesc; P_BAND_BASE] = [
    ParamDesc::new("input", "Input Gain", -24.0, 24.0, 0.0, Kind::Db).steps(49),
    ParamDesc::new("output", "Output Gain", -24.0, 24.0, 0.0, Kind::Db).steps(49),
    ParamDesc::toggle("zeroLatency", "Zero Latency", false),
    ParamDesc::choice("bandCount", "Bands", BAND_COUNT_CHOICES, 3),
    ParamDesc::choice("xoverSlope", "Crossover Slope", SLOPE_LABELS, 1),
    ParamDesc::new("xover1", "Crossover 1", FREQ_MIN, FREQ_MAX, DEFAULT_FREQS[0], Kind::Hz).log(),
    ParamDesc::new("xover2", "Crossover 2", FREQ_MIN, FREQ_MAX, DEFAULT_FREQS[1], Kind::Hz).log(),
    ParamDesc::new("xover3", "Crossover 3", FREQ_MIN, FREQ_MAX, DEFAULT_FREQS[2], Kind::Hz).log(),
    ParamDesc::new("xover4", "Crossover 4", FREQ_MIN, FREQ_MAX, DEFAULT_FREQS[3], Kind::Hz).log(),
    ParamDesc::new("xover5", "Crossover 5", FREQ_MIN, FREQ_MAX, DEFAULT_FREQS[4], Kind::Hz).log(),
    ParamDesc::choice("algorithm", "Algorithm", ENGINE_LABELS, 0),
    ParamDesc::new("shape", "Shape", 0.0, 100.0, 80.0, Kind::Percent).steps(101),
    ParamDesc::new("character", "Character", 0.0, 100.0, 0.0, Kind::Percent).steps(101),
    ParamDesc::new("blend", "Single/Multi Blend", 0.0, 100.0, 100.0, Kind::Percent).steps(101),
    ParamDesc::new("mix", "Dry/Wet Mix", 0.0, 100.0, 100.0, Kind::Percent).steps(101),
    ParamDesc::new("singleDrive", "Single Drive", 0.0, 24.0, 0.0, Kind::Db).steps(25),
    ParamDesc::new("singleCeiling", "Single Ceiling", -24.0, 0.0, 0.0, Kind::Db).steps(241),
    ParamDesc::toggle("outCeilingOn", "Output Ceiling On", true),
    ParamDesc::new("outCeiling", "Output Ceiling", -24.0, 0.0, -1.0, Kind::Db).steps(241),
    ParamDesc::choice("aa", "Anti-Alias", AA_LABELS, 0),
    ParamDesc::choice("oversampling", "Oversampling", OS_LABELS, 0),
    ParamDesc::toggle("curveDraw", "Drawn Curve", false),
    curve_param!("1", 0),
    curve_param!("2", 1),
    curve_param!("3", 2),
    curve_param!("4", 3),
    curve_param!("5", 4),
    curve_param!("6", 5),
    curve_param!("7", 6),
    curve_param!("8", 7),
    curve_param!("9", 8),
    curve_param!("10", 9),
    curve_param!("11", 10),
    curve_param!("12", 11),
    curve_param!("13", 12),
    curve_param!("14", 13),
    curve_param!("15", 14),
    curve_param!("16", 15),
    ParamDesc::new("allDrive", "All Bands Drive", 0.0, 24.0, 0.0, Kind::Db).steps(25),
    ParamDesc::new("allCeiling", "All Bands Ceiling", -24.0, 0.0, 0.0, Kind::Db).steps(241),
    ParamDesc::new("allGain", "All Bands Gain", -24.0, 24.0, 0.0, Kind::Db).steps(49),
];

const BAND_PARAMS: [[ParamDesc; BAND_STRIDE]; MAX_BANDS] = [
    band_params!("1"),
    band_params!("2"),
    band_params!("3"),
    band_params!("4"),
    band_params!("5"),
    band_params!("6"),
];

const fn build_params() -> [ParamDesc; PARAM_COUNT] {
    let mut out = [GLOBAL_PARAMS[0]; PARAM_COUNT];
    let mut i = 0;
    while i < P_BAND_BASE {
        out[i] = GLOBAL_PARAMS[i];
        i += 1;
    }
    let mut b = 0;
    while b < MAX_BANDS {
        let mut k = 0;
        while k < BAND_STRIDE {
            out[P_BAND_BASE + b * BAND_STRIDE + k] = BAND_PARAMS[b][k];
            k += 1;
        }
        b += 1;
    }
    out
}

pub static PARAMS: [ParamDesc; PARAM_COUNT] = build_params();

/// The lowest dBFS level reported in [`view`].
pub const VIEW_FLOOR_DB: f32 = -200.0;

/// Slot layout of [`Module::view`], covering per-band input/clipped/output levels, section clip
/// telemetry, module peaks and the 7-lane waveform history envelope from OpenClip Multiband's
/// `Shared`.
pub mod view {
    use super::{MAX_BANDS, VIEW_FLOOR_DB};

    /// History lanes: lane 0 is the whole signal, lane `1 + b` is band `b` (`0..MAX_BANDS`).
    pub const HIST_LANES: usize = 1 + MAX_BANDS;

    /// Driven input peak entering band `b`'s clipper (`max(L, R)`, dBFS; dry band peak when
    /// bypassed; `VIEW_FLOOR_DB` when `b >= active_bands`). 6 values.
    pub const BAND_INPUT_DB: usize = 0;
    /// Clipped peak leaving band `b`'s clipper before band gain/solo/mute (`max(L, R)`, dBFS;
    /// equals `BAND_INPUT_DB` when bypassed; `VIEW_FLOOR_DB` when inactive). 6 values.
    pub const BAND_CLIPPED_DB: usize = BAND_INPUT_DB + MAX_BANDS;
    /// Post-band peak of band `b` after band gain, bypass crossfade and solo/mute (`max(L, R)`,
    /// dBFS; matches `Shared::band_summary.level_db`). 6 values.
    pub const BAND_OUTPUT_DB: usize = BAND_CLIPPED_DB + MAX_BANDS;
    /// Deepest clipping gain reduction in band `b` (`max(L, R)`, positive dB; 0 when bypassed or
    /// inactive; `-BAND_GR_DB` matches `Shared::band_summary.gain_db`). 6 values.
    pub const BAND_GR_DB: usize = BAND_OUTPUT_DB + MAX_BANDS;
    /// Per-band clipper signed gain change (`[L, R]` per band, dB, <= 0; matches `Shared::band_clip.gain`). 12 values.
    pub const BAND_CLIP_GAIN_LR: usize = BAND_GR_DB + MAX_BANDS;
    /// Per-band clipper driven input level (`[L, R]` per band, dBFS; matches `Shared::band_clip.level`). 12 values.
    pub const BAND_CLIP_INPUT_LR: usize = BAND_CLIP_GAIN_LR + 2 * MAX_BANDS;
    /// 1.0 when band `b`'s clipper ran in this block (`b < active_bands && !bypassed`), else 0.0. 6 values.
    pub const BAND_ACTIVE: usize = BAND_CLIP_INPUT_LR + 2 * MAX_BANDS;

    /// Single-band clipper signed gain change (`[L, R]`, dB, <= 0; matches `Shared::single.gain`).
    pub const SINGLE_GAIN_LR: usize = BAND_ACTIVE + MAX_BANDS;
    /// Single-band clipper driven input level (`[L, R]`, dBFS; matches `Shared::single.level`).
    pub const SINGLE_INPUT_LR: usize = SINGLE_GAIN_LR + 2;
    /// 1.0 when the single-band path contributes (`blend < 100 %` and `mix > 0 %`), else 0.0.
    pub const SINGLE_ACTIVE: usize = SINGLE_INPUT_LR + 2;

    /// Output ceiling clipper signed gain change (`[L, R]`, dB, <= 0; matches `Shared::output_clip.gain`).
    pub const OUTPUT_GAIN_LR: usize = SINGLE_ACTIVE + 1;
    /// Output ceiling clipper input level (`[L, R]`, dBFS; matches `Shared::output_clip.level`).
    pub const OUTPUT_INPUT_LR: usize = OUTPUT_GAIN_LR + 2;
    /// 1.0 when `outCeilingOn` is enabled, else 0.0.
    pub const OUTPUT_ACTIVE: usize = OUTPUT_INPUT_LR + 2;

    /// Module input peak after `Input Gain` (`[L, R]`, linear; matches `Shared::peaks` input).
    pub const PEAK_IN: usize = OUTPUT_ACTIVE + 1;
    /// Module output peak after `Output Gain` (`[L, R]`, linear; matches `Shared::peaks` output).
    pub const PEAK_OUT: usize = PEAK_IN + 2;

    /// Per-lane history column `[in_min, in_max, out_min, out_max]` of the mid signal `0.5 * (L + R)`
    /// (linear; matches `Shared::HistCol` across `HIST_LANES`). `4 * HIST_LANES` = 28 values.
    pub const HIST_COL: usize = PEAK_OUT + 2;
    pub const HIST_IN_MIN: usize = 0;
    pub const HIST_IN_MAX: usize = 1;
    pub const HIST_OUT_MIN: usize = 2;
    pub const HIST_OUT_MAX: usize = 3;

    /// Per-lane folded input peak `max(|in|)` of the mid signal (linear, `0..HIST_LANES`). 7 values.
    pub const HIST_IN_PEAK: usize = HIST_COL + 4 * HIST_LANES;
    /// Per-lane folded output/clipped peak `max(|out|)` of the mid signal (linear, `0..HIST_LANES`). 7 values.
    pub const HIST_OUT_PEAK: usize = HIST_IN_PEAK + HIST_LANES;

    pub const LEN: usize = HIST_OUT_PEAK + HIST_LANES;

    /// Offset of `[in_min, in_max, out_min, out_max]` for history `lane` (`0..HIST_LANES`).
    pub const fn hist_lane(lane: usize) -> usize {
        HIST_COL + 4 * lane
    }

    pub(crate) const fn silent() -> [f32; LEN] {
        let mut v = [0.0; LEN];
        let mut b = 0;
        while b < MAX_BANDS {
            v[BAND_INPUT_DB + b] = VIEW_FLOOR_DB;
            v[BAND_CLIPPED_DB + b] = VIEW_FLOOR_DB;
            v[BAND_OUTPUT_DB + b] = VIEW_FLOOR_DB;
            v[BAND_CLIP_INPUT_LR + 2 * b] = VIEW_FLOOR_DB;
            v[BAND_CLIP_INPUT_LR + 2 * b + 1] = VIEW_FLOOR_DB;
            b += 1;
        }
        v[SINGLE_INPUT_LR] = VIEW_FLOOR_DB;
        v[SINGLE_INPUT_LR + 1] = VIEW_FLOOR_DB;
        v[OUTPUT_INPUT_LR] = VIEW_FLOOR_DB;
        v[OUTPUT_INPUT_LR + 1] = VIEW_FLOOR_DB;
        v
    }
}

const FADE_MS: f32 = 10.0;
/// Fade out and back in around topology switches (Zero Latency, band count, slope).
const DIP_MS: f32 = 5.0;
/// The dry twin runs this far down, inside every engine's linear region.
const TWIN_SCALE: f32 = 1e-3;
const DEFAULT_SAMPLE_RATE: f32 = 48_000.0;
const DEFAULT_MAX_BLOCK: usize = 512;

// Keep finite outliers within the headroom of the downstream f32 filters and gains.
fn safe_driven_sample(sample: f32, gain: f32) -> f32 {
    const MAX_DRIVEN_SAMPLE: f32 = 1.0e6;
    let driven = sample * gain;
    if driven.abs() <= MAX_DRIVEN_SAMPLE {
        driven
    } else {
        0.0
    }
}

fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Round down so any final fade-out sample can run in a chunk of its own.
fn fade_left(dip: f32, dip_step: f32) -> usize {
    ((dip / dip_step) as usize).max(1)
}

fn lin_to_db(v: f32) -> f32 {
    if v > 1e-9 { 20.0 * v.log10() } else { VIEW_FLOOR_DB }
}

/// Matches `openplugin_core::ParamInfo::clamp` so stepped values match OpenClip Multiband bit for bit.
pub fn clamp_param(d: &ParamDesc, value: f32) -> f32 {
    let v = value.clamp(d.min, d.max);
    let v = match d.kind {
        Kind::Toggle | Kind::Choice(_) => v.round().clamp(d.min, d.max),
        _ => v,
    };
    if d.steps <= 1 || matches!(d.kind, Kind::Toggle | Kind::Choice(_)) {
        return v;
    }
    let span = d.max - d.min;
    let divisions = (d.steps - 1) as f32;
    if span <= 0.0 || !divisions.is_finite() {
        return v;
    }
    let position = ((v - d.min) / span * divisions).round() / divisions;
    d.min + span * position.clamp(0.0, 1.0)
}

/// The output ceiling's clipper (its own engine list).
fn out_clipper(algorithm: f32, shape: f32, character: f32) -> Clipper {
    let mut c = Clipper::with(clip::OUTPUT_ENGINES);
    c.set_param(clip::index::ALGORITHM, algorithm);
    c.set_param(clip::index::SHAPE, shape);
    c.set_param(clip::index::CHARACTER, character);
    c
}

struct BandState {
    clip: Clipper,
    gain: f32,
    gain_target: f32,
    solo: bool,
    mute: bool,
    bypass: bool,
    /// 0 = active, 1 = bypassed (10 ms crossfade).
    bypass_fade: f32,
    /// Smoothed audibility (0 = muted/non-soloed, 1 = audible).
    aud: f32,
    /// Clean crossover band delayed by the clipper latency (the band's history read-out).
    dry_band: [Delay; 2],
    /// Band Bypass: the band through the clipper's linear twin, so a bypassed band keeps the
    /// phase of Dry and Single (Adaptive ADAA's all-pass, the oversampling filters, an
    /// algorithm's own pre and post filters). Runs only while bypassed or fading.
    twin: Clipper,
    twin_on: bool,
}

impl BandState {
    fn new() -> Self {
        Self {
            clip: Clipper::default(),
            gain: 1.0,
            gain_target: 1.0,
            solo: false,
            mute: false,
            bypass: false,
            bypass_fade: 0.0,
            aud: 1.0,
            dry_band: Default::default(),
            twin: {
                let mut t = Clipper::default();
                t.set_twin(true);
                t
            },
            twin_on: false,
        }
    }
}

pub struct ClipBands {
    values: [f32; PARAM_COUNT],
    crossover: Crossover,
    bands: [BandState; MAX_BANDS],
    single: Clipper,
    /// The dry path: the selected algorithm run in its linear region, for phase alignment.
    twin: Clipper,
    out_clip: Clipper,
    out_on: bool,
    out_fade: f32,
    out_dry: [Delay; 2],
    blend: f32,
    blend_target: f32,
    mix: f32,
    mix_target: f32,
    in_gain: f32,
    in_gain_target: f32,
    out_gain: f32,
    out_gain_target: f32,
    smooth: f32,
    fade_step: f32,
    sample_rate: f32,
    max_block: usize,
    prepared: bool,
    streaming: bool,
    // Pre-allocated scratch buffers (zero allocation on audio thread).
    band_l: [Vec<f32>; MAX_BANDS],
    band_r: [Vec<f32>; MAX_BANDS],
    band_dry: [Vec<f32>; 2],
    twin_buf: [Vec<f32>; 2],
    ref_raw: [Vec<f32>; 2],
    single_buf: [Vec<f32>; 2],
    dry_buf: [Vec<f32>; 2],
    pre_delay: [Delay; 2],
    sum: [Vec<f32>; 2],
    clip_view: [f32; 4],
    meters: Meters,
    view_data: [f32; view::LEN],
    // Topology state (dips 5 ms when changed live).
    zero_want: bool,
    zero: bool,
    quality: [f32; 2],
    bands_want: usize,
    bands_active: usize,
    slope_want: Slope,
    slope_active: Slope,
    dip: f32,
    dip_step: f32,
    /// Samples the dip stays at zero after a latency switch while playing: for their new latency
    /// the emptied clippers and delay lines put out nothing, and the fade-in waits for them.
    dip_hold: usize,
    /// The linear-phase crossover, when it takes the place of `crossover` (`set_linear_phase`).
    linear: Option<Box<LinearCrossover>>,
    /// The input as late as the linear-phase crossover: its full-band reference.
    lin_ref: [Delay; 2],
    /// How much of the bands is heard, the rest being the dry signal: 1, except around a change
    /// of the band count or slope of the linear-phase crossover.
    lin_wet: f32,
    /// Samples to go until the linear-phase crossover's bands are whole again after such a change.
    lin_hold: usize,
}

fn linear_slope(slope: Slope) -> multiband::crossover::Slope {
    match slope {
        Slope::Db12 => multiband::crossover::Slope::Db12,
        Slope::Db24 => multiband::crossover::Slope::Db24,
        Slope::Db48 => multiband::crossover::Slope::Db48,
    }
}

impl Default for ClipBands {
    fn default() -> Self {
        let defaults: [f32; PARAM_COUNT] = std::array::from_fn(|i| PARAMS[i].default);
        let mut p = Self {
            values: defaults,
            crossover: Crossover::default(),
            bands: std::array::from_fn(|_| BandState::new()),
            single: Clipper::default(),
            twin: {
                let mut t = Clipper::default();
                t.set_twin(true);
                t
            },
            out_clip: out_clipper(0.0, 50.0, 50.0),
            out_on: true,
            out_fade: 1.0,
            out_dry: Default::default(),
            blend: 1.0,
            blend_target: 1.0,
            mix: 1.0,
            mix_target: 1.0,
            in_gain: 1.0,
            in_gain_target: 1.0,
            out_gain: 1.0,
            out_gain_target: 1.0,
            smooth: 1.0,
            fade_step: 1.0,
            sample_rate: DEFAULT_SAMPLE_RATE,
            max_block: 0,
            prepared: false,
            streaming: false,
            band_l: std::array::from_fn(|_| Vec::new()),
            band_r: std::array::from_fn(|_| Vec::new()),
            band_dry: Default::default(),
            twin_buf: Default::default(),
            ref_raw: Default::default(),
            single_buf: Default::default(),
            dry_buf: Default::default(),
            pre_delay: Default::default(),
            sum: Default::default(),
            clip_view: [0.0; 4],
            meters: Meters::default(),
            view_data: view::silent(),
            zero_want: false,
            zero: false,
            quality: [0.0, 0.0],
            bands_want: 4,
            bands_active: 4,
            slope_want: Slope::Db24,
            slope_active: Slope::Db24,
            dip: 1.0,
            dip_step: 1.0,
            dip_hold: 0,
            linear: None,
            lin_ref: Default::default(),
            lin_wet: 1.0,
            lin_hold: 0,
        };
        for (i, &v) in defaults.iter().enumerate() {
            p.set_param(i, v);
        }
        p.prepare_buffers(DEFAULT_SAMPLE_RATE, DEFAULT_MAX_BLOCK, false);
        p
    }
}

impl ClipBands {
    /// Current plain value of parameter `index`.
    pub fn param(&self, index: usize) -> f32 {
        self.values[index]
    }

    /// Band `b`'s Drive, Ceiling and Gain in force: the all-bands set plus the band's own offset
    /// (up to 48 dB of range per band; a ceiling never goes above 0 dBFS).
    pub fn band_settings(values: &[f32], b: usize) -> [f32; 3] {
        let bl = BANDS[b];
        [
            (values[P_ALL_DRIVE] + values[bl.drive]).clamp(-24.0, 48.0),
            (values[P_ALL_CEILING] + values[bl.ceiling]).clamp(-48.0, 0.0),
            (values[P_ALL_GAIN] + values[bl.gain]).clamp(-48.0, 48.0),
        ]
    }

    /// Every clipper that runs the selected algorithm.
    fn clippers(&mut self) -> impl Iterator<Item = &mut Clipper> {
        self.bands.iter_mut().flat_map(|b| [&mut b.clip, &mut b.twin]).chain([&mut self.single, &mut self.twin])
    }

    fn requested_quality(&self) -> [f32; 2] {
        [self.values[P_AA], self.values[P_OVERSAMPLING]]
    }

    fn latency_transition_pending(&self) -> bool {
        self.zero != self.zero_want || (!self.zero && self.quality != self.requested_quality())
    }

    fn bands_pending(&self) -> bool {
        self.bands_active != self.bands_want || self.slope_active != self.slope_want
    }

    fn topology_pending(&self) -> bool {
        self.latency_transition_pending() || self.bands_pending()
    }

    /// A change that dips the output while it plays. With the linear-phase crossover a new band
    /// count or slope does not: `linear_topology` takes it through the dry signal.
    fn dip_pending(&self) -> bool {
        self.latency_transition_pending() || (self.linear.is_none() && self.bands_pending())
    }

    /// Splits the bands with a linear-phase crossover (`multiband::linear::LinearCrossover`)
    /// in place of the Linkwitz-Riley one, or goes back. Not a parameter: the host of the module
    /// decides it once, on the main thread; it allocates. Off, the module is bit for bit what it
    /// was. On, the bands add up to the input, later by the crossover's latency, which
    /// `latency()` includes (2560 samples at 44.1 and 48 kHz, also in Zero Latency mode), so a
    /// clipper that clips nothing returns its input; a new band count or slope while playing goes
    /// through the dry signal for a moment instead of dipping the output.
    pub fn set_linear_phase(&mut self, on: bool) {
        if on != self.linear.is_some() {
            self.linear = on.then(Box::<LinearCrossover>::default);
            self.prepare_buffers(self.sample_rate, self.max_block, self.prepared);
        }
    }

    /// The highest oversampling this instance offers, as an index into `OS_LABELS`; a higher
    /// choice then counts as it. Not a parameter: the host of the module says it once, on the main
    /// thread, and it allocates. The clippers size their anti-aliasing for the highest oversampling
    /// they can be asked for, which is most of what the module holds (64x unless said otherwise),
    /// so an instance that offers less holds less. Up to that choice the audio is the same.
    pub fn set_top_oversampling(&mut self, os: usize) {
        for c in self.clippers() {
            c.set_top_oversampling(os);
        }
        self.out_clip.set_top_oversampling(os);
        self.prepare_buffers(self.sample_rate, self.max_block, self.prepared);
    }

    /// The linear-phase crossover takes a new band count or slope: the dry signal, which is the
    /// input as late as the bands, is faded in first; then the crossover changes, which empties
    /// it; the bands come back when they are made of whole history again.
    fn linear_topology(&mut self) {
        let pending = self.bands_pending();
        let Some(linear) = &mut self.linear else { return };
        if pending && self.lin_wet <= 0.0 {
            (self.bands_active, self.slope_active) = (self.bands_want, self.slope_want);
            self.crossover.set_topology(self.bands_active, self.slope_active);
            linear.set_topology(self.bands_active, linear_slope(self.slope_active));
            self.lin_hold = 2 * linear.latency();
            for band in &mut self.bands {
                band.clip.reset();
                band.dry_band[0].clear();
                band.dry_band[1].clear();
                band.twin_on = false;
            }
        }
    }

    fn apply_topology(&mut self) {
        self.zero = self.zero_want;
        self.quality = self.requested_quality();
        let moved = self.bands_pending();
        self.bands_active = self.bands_want;
        self.slope_active = self.slope_want;
        self.crossover.set_topology(self.bands_active, self.slope_active);
        if let Some(linear) = &mut self.linear {
            linear.set_topology(self.bands_active, linear_slope(self.slope_active));
            // While playing, the bands of the emptied crossover stay out until they are whole.
            if moved && self.streaming {
                (self.lin_wet, self.lin_hold) = (0.0, 2 * linear.latency());
            }
        }
        let zero = self.zero;
        let [aa, os] = self.quality;
        for c in self.clippers() {
            c.set_param(clip::index::AA, aa);
            c.set_param(clip::index::OS, os);
            c.set_zero_latency(zero);
            c.reset();
        }
        self.out_clip.set_zero_latency(zero);
        self.out_clip.reset();
        for b in &mut self.bands {
            b.dry_band[0].clear();
            b.dry_band[1].clear();
        }
        for d in self.out_dry.iter_mut().chain(self.pre_delay.iter_mut()) {
            d.clear();
        }
        // The linear-phase crossover is not emptied here (`lin_hold` covers it when it is), so
        // only the clippers' latency is waited for.
        if self.streaming && self.dip <= 0.0 {
            self.dip_hold = self.twin.latency() + self.out_clip.latency();
        }
    }

    fn total_latency(&self) -> usize {
        self.twin.latency() + self.out_clip.latency() + self.linear.as_ref().map_or(0, |linear| linear.latency())
    }

    fn apply_band(&mut self, b: usize) {
        let [drive, ceiling, gain] = Self::band_settings(&self.values, b);
        let band = &mut self.bands[b];
        band.clip.set_param(clip::index::DRIVE, drive);
        band.clip.set_param(clip::index::CEILING, ceiling);
        band.gain_target = db_to_gain(gain);
    }

    /// Hands the drawn curve (or none) to every clipper that runs the selected algorithm.
    fn update_custom(&mut self) {
        let mut pts = [0.0f32; CURVE_POINTS];
        for (p, v) in pts.iter_mut().zip(&self.values[P_CURVE_BASE..P_CURVE_BASE + CURVE_POINTS]) {
            *p = v / 100.0;
        }
        let on = self.values[P_CURVE_ON] >= 0.5;
        for c in self.clippers() {
            c.set_custom(on.then_some(&pts));
        }
    }

    fn snap_audibility(&mut self) {
        let any_solo = (0..self.bands_active).any(|b| self.bands[b].solo);
        for b in &mut self.bands {
            b.aud = if any_solo {
                if b.solo { 1.0 } else { 0.0 }
            } else if b.mute {
                0.0
            } else {
                1.0
            };
        }
    }

    fn prepare_buffers(&mut self, sample_rate: f32, max_block: usize, mark_prepared: bool) {
        self.sample_rate = if sample_rate.is_finite() { sample_rate.max(1.0) } else { DEFAULT_SAMPLE_RATE };
        self.max_block = max_block.max(1);
        self.prepared = mark_prepared;
        self.streaming = false;
        let sr = self.sample_rate;
        let block = self.max_block;
        self.crossover.prepare(sr);
        if let Some(linear) = &mut self.linear {
            linear.prepare(sr);
            for split in 0..MAX_SPLITS {
                linear.set_freq(split, self.values[P_XOVER_BASE + split]);
            }
            linear.set_topology(self.bands_active, linear_slope(self.slope_active));
            let late = linear.latency();
            self.lin_ref.iter_mut().for_each(|line| line.alloc(late));
        }
        (self.lin_wet, self.lin_hold) = (1.0, 0);
        for c in self.clippers() {
            c.prepare(sr, block);
        }
        self.out_clip.prepare(sr, block);
        let dry_len = self.twin.max_latency().max(self.out_clip.max_latency()) + 2;
        for b in &mut self.bands {
            b.dry_band[0].alloc(dry_len);
            b.dry_band[1].alloc(dry_len);
            b.twin_on = false;
            b.gain = b.gain_target;
            b.bypass_fade = if b.bypass { 1.0 } else { 0.0 };
        }
        for d in self.out_dry.iter_mut().chain(self.pre_delay.iter_mut()) {
            d.alloc(dry_len);
        }
        self.out_fade = if self.out_on { 1.0 } else { 0.0 };
        let buf = || vec![0.0f32; block];
        self.band_l = std::array::from_fn(|_| buf());
        self.band_r = std::array::from_fn(|_| buf());
        for v in [&mut self.band_dry, &mut self.twin_buf, &mut self.ref_raw, &mut self.single_buf, &mut self.dry_buf, &mut self.sum] {
            *v = [buf(), buf()];
        }

        self.smooth = 1.0 - (-1.0 / (0.005 * sr)).exp();
        self.fade_step = 1.0 / (FADE_MS * 1e-3 * sr);
        self.dip_step = 1.0 / (DIP_MS * 1e-3 * sr);
        if self.topology_pending() {
            self.apply_topology();
        }
        self.snap_audibility();
        self.dip = 1.0;
        self.dip_hold = 0;
        self.in_gain = self.in_gain_target;
        self.out_gain = self.out_gain_target;
        self.blend = self.blend_target;
        self.mix = self.mix_target;
        self.meters = Meters::default();
        self.view_data = view::silent();
    }

    fn merge_max(slot: &mut f32, v: f32, first: bool) {
        *slot = if first { v } else { slot.max(v) };
    }

    fn merge_min(slot: &mut f32, v: f32, first: bool) {
        *slot = if first { v } else { slot.min(v) };
    }

    fn merge_abs_max(slot: &mut f32, v: f32, first: bool) {
        if first || v.abs() > slot.abs() {
            *slot = v;
        }
    }

    fn merge_lane(&mut self, lane: usize, col: [f32; 4], first: bool) {
        let base = view::hist_lane(lane);
        Self::merge_min(&mut self.view_data[base + view::HIST_IN_MIN], col[0], first);
        Self::merge_max(&mut self.view_data[base + view::HIST_IN_MAX], col[1], first);
        Self::merge_min(&mut self.view_data[base + view::HIST_OUT_MIN], col[2], first);
        Self::merge_max(&mut self.view_data[base + view::HIST_OUT_MAX], col[3], first);
        let in_pk = col[0].abs().max(col[1].abs());
        let out_pk = col[2].abs().max(col[3].abs());
        Self::merge_max(&mut self.view_data[view::HIST_IN_PEAK + lane], in_pk, first);
        Self::merge_max(&mut self.view_data[view::HIST_OUT_PEAK + lane], out_pk, first);
    }

    fn run(&mut self, left: &mut [f32], right: &mut [f32], first: bool) {
        let n = left.len();
        if self.dip <= 0.0 && self.dip_pending() && !self.latency_transition_pending() {
            self.apply_topology();
        }
        self.linear_topology();

        let mut peak_in = [0.0f32; 2];
        for i in 0..n {
            self.in_gain += (self.in_gain_target - self.in_gain) * self.smooth;
            left[i] = safe_driven_sample(left[i], self.in_gain);
            right[i] = safe_driven_sample(right[i], self.in_gain);
            peak_in[0] = peak_in[0].max(left[i].abs());
            peak_in[1] = peak_in[1].max(right[i].abs());
        }

        // Split into 1..=6 bands plus the matched all-pass full-band reference.
        let [ref_l, ref_r] = &mut self.ref_raw;
        match &mut self.linear {
            Some(linear) => {
                linear.split_block(left, right, &mut self.band_l, &mut self.band_r);
                let late = linear.latency();
                for i in 0..n {
                    ref_l[i] = self.lin_ref[0].push(left[i], late);
                    ref_r[i] = self.lin_ref[1].push(right[i], late);
                }
            }
            None => self.crossover.split_block(left, right, &mut self.band_l, &mut self.band_r, &mut ref_l[..n], &mut ref_r[..n]),
        }
        let lat = self.twin.latency();

        // Single and dry paths both start from the reference, so they share the band sum's phase.
        for c in 0..2 {
            self.single_buf[c][..n].copy_from_slice(&self.ref_raw[c][..n]);
            for (d, r) in self.dry_buf[c][..n].iter_mut().zip(&self.ref_raw[c][..n]) {
                *d = r * TWIN_SCALE;
            }
        }
        {
            let [sl, sr] = &mut self.single_buf;
            self.single.process(&mut sl[..n], &mut sr[..n]);
            let [dl, dr] = &mut self.dry_buf;
            self.twin.process(&mut dl[..n], &mut dr[..n]);
        }
        for v in self.dry_buf.iter_mut().flat_map(|c| c[..n].iter_mut()) {
            *v /= TWIN_SCALE;
        }
        let read_clip = |m: &Clipper, buf: &mut [f32; 4]| {
            let got = m.view(buf);
            if got >= 4 { ([buf[0], buf[1]], [buf[2], buf[3]]) } else { ([0.0; 2], [VIEW_FLOOR_DB; 2]) }
        };
        let (sg, sd) = read_clip(&self.single, &mut self.clip_view);
        let single_active = self.blend_target < 1.0 && self.mix_target > 0.0;
        for c in 0..2 {
            Self::merge_abs_max(&mut self.view_data[view::SINGLE_GAIN_LR + c], sg[c], first);
            Self::merge_max(&mut self.view_data[view::SINGLE_INPUT_LR + c], sd[c], first);
        }
        self.view_data[view::SINGLE_ACTIVE] = if single_active { 1.0 } else { 0.0 };

        // Multiband path.
        self.sum[0][..n].fill(0.0);
        self.sum[1][..n].fill(0.0);
        let active = self.bands_active;
        let any_solo = (0..active).any(|b| self.bands[b].solo);
        let step = self.fade_step;
        let smooth = self.smooth;
        let mut sub_meters = Meters::default();
        for b in 0..MAX_BANDS {
            if b >= active {
                Self::merge_max(&mut self.view_data[view::BAND_INPUT_DB + b], VIEW_FLOOR_DB, first);
                Self::merge_max(&mut self.view_data[view::BAND_CLIPPED_DB + b], VIEW_FLOOR_DB, first);
                Self::merge_max(&mut self.view_data[view::BAND_OUTPUT_DB + b], VIEW_FLOOR_DB, first);
                Self::merge_max(&mut self.view_data[view::BAND_GR_DB + b], 0.0, first);
                for c in 0..2 {
                    Self::merge_abs_max(&mut self.view_data[view::BAND_CLIP_GAIN_LR + 2 * b + c], 0.0, first);
                    Self::merge_max(&mut self.view_data[view::BAND_CLIP_INPUT_LR + 2 * b + c], VIEW_FLOOR_DB, first);
                }
                self.view_data[view::BAND_ACTIVE + b] = 0.0;
                self.merge_lane(1 + b, [0.0; 4], first);
                continue;
            }
            let bl = &mut self.band_l[b][..n];
            let br = &mut self.band_r[b][..n];
            self.band_dry[0][..n].copy_from_slice(bl);
            self.band_dry[1][..n].copy_from_slice(br);
            let band = &mut self.bands[b];
            let aud_target = if any_solo {
                if band.solo { 1.0 } else { 0.0 }
            } else if band.mute {
                0.0
            } else {
                1.0
            };
            let skip = band.bypass && band.bypass_fade >= 1.0;
            let twin_run = band.bypass || band.bypass_fade > 0.0;
            if twin_run {
                let [tl, tr] = &mut self.twin_buf;
                if !band.twin_on {
                    // Bypass engaged: warm the twin on the band's recent past, which the history
                    // line holds (at least the twin's latency), so it is in step from the first sample.
                    band.twin.reset();
                    let mut ago = band.dry_band[0].capacity();
                    while ago > 0 {
                        let k = ago.min(n);
                        for j in 0..k {
                            tl[j] = band.dry_band[0].past(ago - j) * TWIN_SCALE;
                            tr[j] = band.dry_band[1].past(ago - j) * TWIN_SCALE;
                        }
                        band.twin.process(&mut tl[..k], &mut tr[..k]);
                        ago -= k;
                    }
                    band.twin_on = true;
                }
                for (t, x) in tl[..n].iter_mut().zip(&self.band_dry[0][..n]) {
                    *t = x * TWIN_SCALE;
                }
                for (t, x) in tr[..n].iter_mut().zip(&self.band_dry[1][..n]) {
                    *t = x * TWIN_SCALE;
                }
                band.twin.process(&mut tl[..n], &mut tr[..n]);
                for v in tl[..n].iter_mut().chain(tr[..n].iter_mut()) {
                    *v /= TWIN_SCALE;
                }
            } else {
                band.twin_on = false;
            }
            let (cg, cd, in_db, clipped_db, gr_db) = if skip {
                let mut dl_pk = 0.0f32;
                let mut dr_pk = 0.0f32;
                for (&x, &y) in self.band_dry[0][..n].iter().zip(&self.band_dry[1][..n]) {
                    dl_pk = dl_pk.max(x.abs());
                    dr_pk = dr_pk.max(y.abs());
                }
                let dry_db = lin_to_db(dl_pk.max(dr_pk));
                ([0.0; 2], [lin_to_db(dl_pk), lin_to_db(dr_pk)], dry_db, dry_db, 0.0)
            } else {
                if !band.bypass && band.bypass_fade >= 1.0 {
                    band.clip.reset();
                }
                band.clip.process(bl, br);
                let (g, d) = read_clip(&band.clip, &mut self.clip_view);
                let mut cl_pk = 0.0f32;
                for (&x, &y) in bl.iter().zip(br.iter()) {
                    cl_pk = cl_pk.max(x.abs()).max(y.abs());
                }
                let gr = (-g[0]).max(-g[1]).max(0.0);
                (g, d, d[0].max(d[1]), lin_to_db(cl_pk), gr)
            };
            if aud_target > 0.0 && !band.bypass {
                sub_meters.band_reduction_db[b] = band.clip.meters().reduction_db;
            }
            let byp_target = if band.bypass { 1.0 } else { 0.0 };
            let mut band_peak = 0.0f32;
            let drive = db_to_gain(Self::band_settings(&self.values, b)[0]);
            let mut lane_col = [f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY];
            for i in 0..n {
                let dry_l = band.dry_band[0].push(self.band_dry[0][i], lat);
                let dry_r = band.dry_band[1].push(self.band_dry[1][i], lat);
                let hin = 0.5 * (dry_l + dry_r) * if skip { 1.0 } else { drive };
                let hout = if skip { hin } else { 0.5 * (bl[i] + br[i]) };
                lane_col = [lane_col[0].min(hin), lane_col[1].max(hin), lane_col[2].min(hout), lane_col[3].max(hout)];
                band.gain += (band.gain_target - band.gain) * smooth;
                band.aud += (aud_target - band.aud) * smooth;
                if band.bypass_fade != byp_target {
                    band.bypass_fade = if band.bypass_fade < byp_target { (band.bypass_fade + step).min(1.0) } else { (band.bypass_fade - step).max(0.0) };
                }
                let (byp_l, byp_r) = if twin_run { (self.twin_buf[0][i], self.twin_buf[1][i]) } else { (dry_l, dry_r) };
                let (wl, wr) = if skip {
                    (byp_l, byp_r)
                } else {
                    let (al, ar) = (bl[i] * band.gain, br[i] * band.gain);
                    (al + (byp_l - al) * band.bypass_fade, ar + (byp_r - ar) * band.bypass_fade)
                };
                let (ol, or) = (wl * band.aud, wr * band.aud);
                band_peak = band_peak.max(ol.abs()).max(or.abs());
                self.sum[0][i] += ol;
                self.sum[1][i] += or;
            }
            Self::merge_max(&mut self.view_data[view::BAND_INPUT_DB + b], in_db, first);
            Self::merge_max(&mut self.view_data[view::BAND_CLIPPED_DB + b], clipped_db, first);
            Self::merge_max(&mut self.view_data[view::BAND_OUTPUT_DB + b], lin_to_db(band_peak), first);
            Self::merge_max(&mut self.view_data[view::BAND_GR_DB + b], gr_db, first);
            for c in 0..2 {
                Self::merge_abs_max(&mut self.view_data[view::BAND_CLIP_GAIN_LR + 2 * b + c], cg[c], first);
                Self::merge_max(&mut self.view_data[view::BAND_CLIP_INPUT_LR + 2 * b + c], cd[c], first);
            }
            self.view_data[view::BAND_ACTIVE + b] = if skip { 0.0 } else { 1.0 };
            self.merge_lane(1 + b, lane_col, first);
        }

        // Single <-> Multi, then Dry <-> Wet. Around a change of the linear-phase crossover's band
        // count or slope the dry signal stands in for the bands.
        let linear = self.linear.is_some();
        let lin_to = if self.lin_hold > 0 || (linear && self.bands_pending()) { 0.0 } else { 1.0 };
        self.lin_hold = self.lin_hold.saturating_sub(n);
        for i in 0..n {
            self.blend += (self.blend_target - self.blend) * smooth;
            self.mix += (self.mix_target - self.mix) * smooth;
            if self.lin_wet != lin_to {
                self.lin_wet = if self.lin_wet < lin_to { (self.lin_wet + self.dip_step).min(1.0) } else { (self.lin_wet - self.dip_step).max(0.0) };
            }
            let mix = if linear { self.mix * self.lin_wet } else { self.mix };
            for (c, out) in [&mut *left, &mut *right].into_iter().enumerate() {
                let single = self.single_buf[c][i];
                let wet = single + (self.sum[c][i] - single) * self.blend;
                let dry = self.dry_buf[c][i];
                out[i] = dry + (wet - dry) * mix;
            }
        }

        // Output ceiling (latency kept when off, so switching it never moves the module's delay).
        let out_lat = self.out_clip.latency();
        self.sum[0][..n].copy_from_slice(left);
        self.sum[1][..n].copy_from_slice(right);
        if self.out_on || self.out_fade > 0.0 {
            if self.out_on && self.out_fade <= 0.0 {
                self.out_clip.reset();
            }
            self.out_clip.process(left, right);
        }
        let target = if self.out_on { 1.0 } else { 0.0 };
        let mut whole_col = [f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY];
        for i in 0..n {
            let dl = self.out_dry[0].push(self.sum[0][i], out_lat);
            let dr = self.out_dry[1].push(self.sum[1][i], out_lat);
            if self.out_fade != target {
                self.out_fade = if self.out_fade < target { (self.out_fade + step).min(1.0) } else { (self.out_fade - step).max(0.0) };
            }
            if self.out_fade < 1.0 {
                left[i] = dl + (left[i] - dl) * self.out_fade;
                right[i] = dr + (right[i] - dr) * self.out_fade;
            }
            let pre_l = self.pre_delay[0].push(self.dry_buf[0][i], out_lat);
            let pre_r = self.pre_delay[1].push(self.dry_buf[1][i], out_lat);
            let hin = 0.5 * (pre_l + pre_r);
            let hout = 0.5 * (left[i] + right[i]);
            whole_col = [whole_col[0].min(hin), whole_col[1].max(hin), whole_col[2].min(hout), whole_col[3].max(hout)];
        }
        let (og, od) = read_clip(&self.out_clip, &mut self.clip_view);
        for c in 0..2 {
            Self::merge_abs_max(&mut self.view_data[view::OUTPUT_GAIN_LR + c], if self.out_on { og[c] } else { 0.0 }, first);
            Self::merge_max(&mut self.view_data[view::OUTPUT_INPUT_LR + c], if self.out_on { od[c] } else { VIEW_FLOOR_DB }, first);
        }
        self.view_data[view::OUTPUT_ACTIVE] = if self.out_on { 1.0 } else { 0.0 };
        self.merge_lane(0, whole_col, first);

        let mut peak_out = [0.0f32; 2];
        let dip_to = if self.dip_pending() { 0.0 } else { 1.0 };
        for i in 0..n {
            self.out_gain += (self.out_gain_target - self.out_gain) * smooth;
            if self.dip_hold > 0 {
                self.dip_hold -= 1;
            } else if self.dip != dip_to {
                self.dip = if self.dip < dip_to { (self.dip + self.dip_step).min(1.0) } else { (self.dip - self.dip_step).max(0.0) };
            }
            let g = self.out_gain * self.dip;
            left[i] *= g;
            right[i] *= g;
            peak_out[0] = peak_out[0].max(left[i].abs());
            peak_out[1] = peak_out[1].max(right[i].abs());
        }
        for c in 0..2 {
            Self::merge_max(&mut self.view_data[view::PEAK_IN + c], peak_in[c], first);
            Self::merge_max(&mut self.view_data[view::PEAK_OUT + c], peak_out[c], first);
        }

        let band_red = sub_meters.band_reduction_db.iter().copied().fold(0.0f32, f32::max);
        let single_red = if self.blend < 1.0 || self.blend_target < 1.0 { self.single.meters().reduction_db } else { 0.0 };
        let wet_red = if self.mix > 0.0 || self.mix_target > 0.0 { band_red.max(single_red) } else { 0.0 };
        let out_red = if self.out_on { self.out_clip.meters().reduction_db } else { 0.0 };
        sub_meters.reduction_db = wet_red.max(out_red);
        if first {
            self.meters = sub_meters;
        } else {
            self.meters.reduction_db = self.meters.reduction_db.max(sub_meters.reduction_db);
            for (dst, src) in self.meters.band_reduction_db.iter_mut().zip(sub_meters.band_reduction_db) {
                *dst = dst.max(src);
            }
        }

        // The f64 crossover and the twin's scaling leave values too small for f32; hosts without FTZ must not get denormals.
        for v in left.iter_mut().chain(right.iter_mut()) {
            if v.abs() < 1e-30 {
                *v = 0.0;
            }
        }
    }
}

impl Module for ClipBands {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        self.prepare_buffers(sample_rate, max_block, true);
    }

    fn reset(&mut self) {
        if self.topology_pending() {
            self.apply_topology();
        }
        self.crossover.reset();
        if let Some(linear) = &mut self.linear {
            linear.reset();
        }
        self.lin_ref.iter_mut().for_each(Delay::clear);
        (self.lin_wet, self.lin_hold) = (1.0, 0);
        for c in self.clippers() {
            c.reset();
        }
        self.out_clip.reset();
        for b in &mut self.bands {
            b.dry_band[0].clear();
            b.dry_band[1].clear();
            b.twin_on = false;
            b.gain = b.gain_target;
            b.bypass_fade = if b.bypass { 1.0 } else { 0.0 };
        }
        self.snap_audibility();
        for d in self.out_dry.iter_mut().chain(self.pre_delay.iter_mut()) {
            d.clear();
        }
        self.out_fade = if self.out_on { 1.0 } else { 0.0 };
        self.dip = 1.0;
        self.dip_hold = 0;
        self.in_gain = self.in_gain_target;
        self.out_gain = self.out_gain_target;
        self.blend = self.blend_target;
        self.mix = self.mix_target;
        self.streaming = false;
        self.meters = Meters::default();
        self.view_data = view::silent();
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if value.is_nan() {
            return;
        }
        let Some(d) = PARAMS.get(index) else { return };
        let value = clamp_param(d, value);
        self.values[index] = value;
        let topology = |p: &mut Self| {
            if !p.prepared {
                p.apply_topology();
            }
        };
        match index {
            P_INPUT => self.in_gain_target = db_to_gain(value),
            P_OUTPUT => self.out_gain_target = db_to_gain(value),
            P_ZERO_LATENCY => {
                self.zero_want = value >= 0.5;
                if !self.streaming && self.topology_pending() {
                    self.apply_topology();
                }
            }
            P_BAND_COUNT => {
                self.bands_want = (value.round() as usize + 1).clamp(1, MAX_BANDS);
                topology(self);
            }
            P_XOVER_SLOPE => {
                self.slope_want = Slope::from_param(value);
                topology(self);
            }
            i if (P_XOVER_BASE..P_XOVER_BASE + MAX_SPLITS).contains(&i) => {
                self.crossover.set_freq(i - P_XOVER_BASE, value);
                if let Some(linear) = &mut self.linear {
                    linear.set_freq(i - P_XOVER_BASE, value);
                }
            }
            P_AA | P_OVERSAMPLING => {
                if !self.streaming && self.topology_pending() {
                    self.apply_topology();
                }
            }
            P_ALGORITHM | P_SHAPE | P_CHARACTER => {
                let local = match index {
                    P_ALGORITHM => clip::index::ALGORITHM,
                    P_SHAPE => clip::index::SHAPE,
                    _ => clip::index::CHARACTER,
                };
                for c in self.clippers() {
                    c.set_param(local, value);
                }
            }
            P_BLEND => self.blend_target = value / 100.0,
            P_MIX => self.mix_target = value / 100.0,
            P_SINGLE_DRIVE => self.single.set_param(clip::index::DRIVE, value),
            P_SINGLE_CEILING => self.single.set_param(clip::index::CEILING, value),
            P_OUT_CEILING_ON => self.out_on = value >= 0.5,
            P_OUT_CEILING => self.out_clip.set_param(clip::index::CEILING, value),
            P_ALL_DRIVE | P_ALL_CEILING | P_ALL_GAIN => {
                for b in 0..MAX_BANDS {
                    self.apply_band(b);
                }
            }
            i if i == P_CURVE_ON || (P_CURVE_BASE..P_CURVE_BASE + CURVE_POINTS).contains(&i) => self.update_custom(),
            i => {
                let Some(b) = i.checked_sub(P_BAND_BASE).map(|k| k / BAND_STRIDE).filter(|&b| b < MAX_BANDS) else { return };
                let bl = BANDS[b];
                let band = &mut self.bands[b];
                match i {
                    _ if i == bl.solo => band.solo = value >= 0.5,
                    _ if i == bl.mute => band.mute = value >= 0.5,
                    _ if i == bl.bypass => band.bypass = value >= 0.5,
                    _ => self.apply_band(b),
                }
            }
        }
        if !self.prepared && !self.streaming && self.max_block > 0 {
            self.reset();
        }
    }

    fn latency(&self) -> usize {
        self.total_latency()
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        if frames == 0 || self.max_block == 0 {
            return;
        }
        // A latency switch lands at the bottom of the dip: the chunk ends where the dip reaches
        // zero and the topology is applied right after that chunk. The chain reads one latency
        // figure after this call and delays the keys of later modules (and their timeline
        // position) by it over the whole call: it describes the samples from the switch on, while
        // those before the switch in this call are still at the old figure, off by the figure's
        // step for at most the rest of the fade-out (the dip, 5 ms). Nothing of that is heard: the
        // switch is where this module is at the bottom of its dip, and the stretch before it fades
        // into that silence. The check here applies a switch whose dip ended in an earlier call.
        if self.dip <= 0.0 && self.latency_transition_pending() {
            self.apply_topology();
        }
        self.streaming = true;
        let mut start = 0;
        let mut first = true;
        while start < frames {
            let mut n = (frames - start).min(self.max_block);
            if self.latency_transition_pending() && self.dip > 0.0 {
                n = n.min(fade_left(self.dip, self.dip_step));
            }
            self.run(&mut left[start..start + n], &mut right[start..start + n], first);
            start += n;
            first = false;
            if self.dip <= 0.0 && self.latency_transition_pending() {
                self.apply_topology();
            }
        }
    }

    fn meters(&self) -> Meters {
        self.meters
    }

    fn set_zero_latency(&mut self, on: bool) {
        self.set_param(P_ZERO_LATENCY, if on { 1.0 } else { 0.0 });
    }

    fn view(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(view::LEN);
        out[..n].copy_from_slice(&self.view_data[..n]);
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use olm_api::Module;

    /// The `process` body before a switch landed at the bottom of the dip: the topology is applied
    /// at the start of a call whose dip has already ended, and chunks end only at `max_block`.
    fn process_old(m: &mut ClipBands, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        if frames == 0 || m.max_block == 0 {
            return;
        }
        if m.dip <= 0.0 && m.latency_transition_pending() {
            m.apply_topology();
        }
        m.streaming = true;
        let mut start = 0;
        let mut first = true;
        while start < frames {
            let n = (frames - start).min(m.max_block);
            m.run(&mut left[start..start + n], &mut right[start..start + n], first);
            start += n;
            first = false;
        }
    }

    /// Samples until the fade-out reaches zero at 48 kHz.
    const DIP: usize = (DIP_MS * 1e-3 * DEFAULT_SAMPLE_RATE) as usize + 1;

    fn render(block: usize, write_at: usize, id: usize, value: f32, old: bool) -> (Vec<f32>, Vec<f32>) {
        let n = write_at + 12_288;
        let mut l = Vec::with_capacity(n);
        let mut r = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32;
            l.push(0.3 * (t * 0.05).sin() + 0.2 * (t * 0.31).sin());
            r.push(0.25 * (t * 0.07).cos() + 0.2 * (t * 0.23).sin());
        }
        // Silent through the switchover: the two switch times clear the clipper state at different
        // samples, so a signal playing through the switchover would differ for the short transient
        // after the fade-in. Silent there, only the silence between the fades changes.
        for s in l.iter_mut().chain(r.iter_mut()).skip(write_at).take(4096) {
            *s = 0.0;
        }
        let mut m = ClipBands::default();
        m.prepare(DEFAULT_SAMPLE_RATE, block);
        let mut at = 0;
        while at < n {
            if at == write_at {
                m.set_param(id, value);
            }
            if old {
                process_old(&mut m, &mut l[at..at + block], &mut r[at..at + block]);
            } else {
                m.process(&mut l[at..at + block], &mut r[at..at + block]);
            }
            at += block;
        }
        (l, r)
    }

    /// The old code switched at the start of the first call after the dip had ended.
    fn old_switch(write_at: usize, block: usize) -> usize {
        let dip_end = write_at + DIP;
        dip_end.div_ceil(block) * block
    }

    #[test]
    fn the_split_keeps_the_samples_outside_the_dip_bit_for_bit() {
        let write_at = 4096;
        for (id, value) in [(P_ZERO_LATENCY, 1.0), (P_AA, 2.0), (P_OVERSAMPLING, 1.0)] {
            for block in [1usize, 64, 512, 4096] {
                let (ol, or) = render(block, write_at, id, value, true);
                let (nl, nr) = render(block, write_at, id, value, false);
                // Both switches hold the dip at zero for the new latency before they fade in.
                let hold = {
                    let mut m = ClipBands::default();
                    m.set_param(id, value);
                    m.prepare(DEFAULT_SAMPLE_RATE, block);
                    m.latency()
                };
                let past = old_switch(write_at, block) + hold + DIP;
                for i in 0..ol.len() {
                    if i >= write_at && i < past {
                        continue;
                    }
                    assert_eq!(
                        (ol[i].to_bits(), or[i].to_bits()),
                        (nl[i].to_bits(), nr[i].to_bits()),
                        "param {id} value {value}, block {block}, sample {i}"
                    );
                }
            }
        }
    }
}
