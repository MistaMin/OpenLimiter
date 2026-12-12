pub mod crossover;
pub mod linear;
mod params;
mod told;
#[cfg(test)]
#[path = "tests/told_sequences.rs"]
mod told_sequences;

use crossover::{Crossover, Slope};
use dyn_decompress::Decompressor;
use dyn_deexpand::DeExpander;
use linear::LinearCrossover;
use olm_api::{Kind, Meters, Module, ParamDesc};
use std::any::Any;

pub use crossover::{MAX_BANDS, MAX_SPLITS};
pub use params::*;

pub mod view {
    use super::{MAX_BANDS, MAX_SPLITS};

    pub const BAND_COUNT: usize = 0;
    pub const SLOPE: usize = 1;
    pub const XOVER: usize = 2;
    pub const SAMPLE_RATE: usize = XOVER + MAX_SPLITS;
    pub const KEY_PRESENT: usize = SAMPLE_RATE + 1;
    pub const PEAK_IN: usize = KEY_PRESENT + 1;
    pub const PEAK_OUT: usize = PEAK_IN + 2;
    pub const LIMITER: usize = PEAK_OUT + 2;
    pub const BANDS: usize = LIMITER + SECTION_STRIDE;

    pub const GAIN: usize = 0;
    pub const LEVEL: usize = 2;
    pub const ACTIVE: usize = 4;
    pub const SECTION_STRIDE: usize = 5;
    pub const BAND_GAIN: usize = 0;
    pub const BAND_LEVEL: usize = 1;
    pub const BAND_SECTION_BASE: usize = 2;
    pub const BAND_STRIDE: usize = BAND_SECTION_BASE + super::BAND_SECTIONS * SECTION_STRIDE;
    pub const LEN: usize = BANDS + MAX_BANDS * BAND_STRIDE;

    pub const fn band(band: usize) -> usize {
        BANDS + band * BAND_STRIDE
    }

    pub const fn section(band: usize, section: usize) -> usize {
        self::band(band) + BAND_SECTION_BASE + section * SECTION_STRIDE
    }
}

/// A section's module, with the way back to its type: a path that takes over a switch needs it.
trait SectionModule: Module {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: Module + 'static> SectionModule for T {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// The one thing a module keeps through `reset` that comes from the audio: the Auto Attack /
/// Auto Release timing of the de-expander and the decompressor.
fn adopt_timing(to: &mut dyn SectionModule, from: &dyn SectionModule) {
    if let (Some(to), Some(from)) = (to.as_any_mut().downcast_mut::<DeExpander>(), from.as_any().downcast_ref::<DeExpander>()) {
        to.adopt_timing(from);
    }
    if let (Some(to), Some(from)) = (to.as_any_mut().downcast_mut::<Decompressor>(), from.as_any().downcast_ref::<Decompressor>()) {
        to.adopt_timing(from);
    }
}

/// For the early path only: `to` goes on with `from`'s detector and gain state (see the sections'
/// `adopt_state`). The source engine's own switch never does this; its paths start from rest.
fn adopt_state(to: &mut dyn SectionModule, from: &dyn SectionModule) {
    if let (Some(to), Some(from)) = (to.as_any_mut().downcast_mut::<dynamics::Gate>(), from.as_any().downcast_ref::<dynamics::Gate>()) {
        to.adopt_state(from);
    }
    if let (Some(to), Some(from)) = (to.as_any_mut().downcast_mut::<dynamics::Compressor>(), from.as_any().downcast_ref::<dynamics::Compressor>()) {
        to.adopt_state(from);
    }
    if let (Some(to), Some(from)) = (to.as_any_mut().downcast_mut::<DeExpander>(), from.as_any().downcast_ref::<DeExpander>()) {
        to.adopt_state(from);
    }
    if let (Some(to), Some(from)) = (to.as_any_mut().downcast_mut::<Decompressor>(), from.as_any().downcast_ref::<Decompressor>()) {
        to.adopt_state(from);
    }
    if let (Some(to), Some(from)) = (to.as_any_mut().downcast_mut::<dynamics::Limiter>(), from.as_any().downcast_ref::<dynamics::Limiter>()) {
        to.adopt_state(from);
    }
}

fn band_modules() -> [Box<dyn SectionModule>; BAND_SECTIONS] {
    [
        Box::new(dynamics::Gate::default()),
        Box::new(dynamics::Compressor::default()),
        Box::new(DeExpander::default()),
        Box::new(Decompressor::default()),
    ]
}

fn max_latency_samples(sample_rate: f32) -> usize {
    (42.0 * 1e-3 * sample_rate).ceil() as usize + dyn_decompress::TP_DELAY
}

/// The length of each channel of the told figure's histories (three paths, the early path and the
/// input): the longest figure a path can have and a block more.
pub fn history_len(sample_rate: f32, max_block: usize) -> usize {
    linear::latency_at(sample_rate) + max_latency_samples(sample_rate) + max_block + 2
}

/// The paths' cross-fade from one topology into the next, and so the join of a told figure.
pub const FADE_MS: f32 = 10.0;
/// The fade from the old output into the stand-in at the told latency when a Zero Latency write
/// moves the figure, and the longest a write taken back needs to return.
pub const LAT_FADE_MS: f32 = 5.0;

/// `LAT_FADE_MS` in samples at a rate.
pub fn lat_fade_samples(sample_rate: f32) -> usize {
    ((LAT_FADE_MS * 1e-3 * sample_rate).round() as usize).max(1)
}
/// The source engine dips its output this long before it switches. Here nothing dips; the same
/// count only keeps a switch on the sample where the source makes it.
const DIP_MS: f32 = 5.0;
/// How long a new path runs, beyond filling its delay lines, before it is faded in: its
/// crossover rings in and its detectors see the programme.
const SETTLE_MS: f32 = 5.0;
/// Paths: one that sounds, one that fades in, and one for a switch asked for during that fade.
const PATHS: usize = 3;

#[derive(Default)]
struct Delay {
    buf: Vec<f32>,
    pos: usize,
}

impl Delay {
    fn alloc(&mut self, len: usize) {
        self.buf = vec![0.0; len.max(1)];
        self.pos = 0;
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }

    #[inline]
    fn push(&mut self, x: f32, delay: usize) -> f32 {
        let n = self.buf.len();
        if n == 0 || delay == 0 {
            return x;
        }
        self.buf[self.pos] = x;
        let out = self.buf[(self.pos + n - delay.min(n - 1)) % n];
        self.pos = (self.pos + 1) % n;
        out
    }

    /// Takes over `other`'s contents when both have the same length. Never allocates.
    fn copy_from(&mut self, other: &Delay) {
        if self.buf.len() == other.buf.len() {
            self.buf.copy_from_slice(&other.buf);
            self.pos = other.pos;
        }
    }

    /// Keeps `x` without reading: for a line that is read with `past`.
    #[inline]
    fn keep(&mut self, x: f32) {
        if let Some(slot) = self.buf.get_mut(self.pos) {
            *slot = x;
            self.pos = (self.pos + 1) % self.buf.len();
        }
    }

    /// The sample kept `back` samples ago: 1 is the newest.
    #[inline]
    fn past(&self, back: usize) -> f32 {
        let n = self.buf.len();
        if n == 0 {
            return 0.0;
        }
        self.buf[(self.pos + n - back.min(n)) % n]
    }
}

struct Section {
    module: Box<dyn SectionModule>,
    on: bool,
    fade: f32,
    dry: [Delay; 2],
}

impl Section {
    fn new(module: Box<dyn SectionModule>) -> Self {
        Self { module, on: false, fade: 0.0, dry: Default::default() }
    }
}

struct BandState {
    sections: [Section; BAND_SECTIONS],
    gain: f32,
    gain_target: f32,
    solo: bool,
    mute: bool,
    bypass: bool,
    bypass_fade: f32,
    aud: f32,
    align: [Delay; 2],
    dry_band: [Delay; 2],
}

impl BandState {
    fn new() -> Self {
        let sections: [Section; BAND_SECTIONS] = band_modules().into_iter().map(Section::new).collect::<Vec<_>>().try_into().ok().expect("4 sections");
        Self {
            sections,
            gain: 1.0,
            gain_target: 1.0,
            solo: false,
            mute: false,
            bypass: false,
            bypass_fade: 0.0,
            aud: 1.0,
            align: Default::default(),
            dry_band: Default::default(),
        }
    }

    fn latency(&self) -> usize {
        self.sections.iter().map(|section| section.module.latency()).sum()
    }
}

/// Everything one topology needs between the gained input and the master limiter's output, with
/// its own state.
struct Path {
    crossover: Crossover,
    /// The linear-phase crossover, when it takes the place of `crossover` (`set_linear_phase`).
    linear: Option<Box<LinearCrossover>>,
    /// The key from outside as it came, kept as long as the linear-phase split and a band's
    /// sections can make a band late, and whether the block before had one.
    key: [Delay; 2],
    keyed: bool,
    bands: [BandState; MAX_BANDS],
    limiter: Section,
    zero: bool,
    bands_active: usize,
    slope_active: Slope,
    /// Samples run since `apply_topology`.
    age: usize,
    /// A path waiting to fade in may start this many samples into the current block.
    wait: usize,
    out: [Vec<f32>; 2],
    /// The output kept for the told figure's stand-ins, indexed by sample time.
    hist: [Vec<f32>; 2],
    /// The generation the path runs (0: none), from when its output is programme, and the sample
    /// time its history is written up to; the same for the generation before.
    uid: u64,
    ready: u64,
    written: u64,
    prev_uid: u64,
    prev_ready: u64,
    prev_end: u64,
}

/// Work buffers the paths share, as they run one after another.
#[derive(Default)]
struct Scratch {
    band_l: [Vec<f32>; MAX_BANDS],
    band_r: [Vec<f32>; MAX_BANDS],
    band_dry_l: Vec<f32>,
    band_dry_r: Vec<f32>,
    sec_dry: [Vec<f32>; 2],
    key: [Vec<f32>; 2],
    section_view: [f32; 16],
}

pub struct Multiband {
    values: [f32; PARAM_COUNT],
    /// `paths[..used]`, oldest first: `paths[0]` sounds, `paths[1]` fades in over it once it is
    /// filled, `paths[2]` waits for that fade to end. The newest one has the latest topology and
    /// carries exactly the state the source engine would have. The rest of the array is spare.
    /// Every path takes every parameter.
    paths: [Box<Path>; PATHS],
    used: usize,
    /// How far `paths[1]` is faded in.
    mix: f32,
    scratch: Scratch,
    in_gain: f32,
    in_gain_target: f32,
    out_gain: f32,
    out_gain_target: f32,
    smooth: f32,
    fade_step: f32,
    sample_rate: f32,
    max_block: usize,
    view_data: [f32; view::LEN],
    /// Where the paths that are not read out write their read-outs.
    view_unread: [f32; view::LEN],
    zero_want: bool,
    bands_want: usize,
    slope_want: Slope,
    /// The source engine's output dip, kept only as its clock (see `DIP_MS`).
    dip: f32,
    dip_step: f32,
    settle: usize,
    key_hold: usize,
    /// Sample time: samples run since `prepare`.
    now: u64,
    next_uid: u64,
    /// The gained input, indexed by sample time, from `dry_from` on.
    dry: [Vec<f32>; 2],
    dry_from: u64,
    /// The zero-latency stand-in that takes over the heard path's state on a Zero Latency write.
    early: Box<Path>,
    early_on: bool,
    /// The early box holds the path the paths' last cross-fade took out, kept running until
    /// `keep_until` (`told::keep_leaving`).
    early_kept: bool,
    keep_until: u64,
    /// The paths have run this block: the early path can no longer start in it.
    rendered: bool,
    told: told::Told,
}

fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn lin_to_db(value: f32) -> f32 {
    if value > 1e-9 { 20.0 * value.log10() } else { -200.0 }
}

impl Default for Multiband {
    fn default() -> Self {
        let values = PARAMS.map(|param| param.default);
        let mut module = Self {
            values,
            paths: std::array::from_fn(|_| Box::new(Path::new())),
            used: 1,
            mix: 0.0,
            scratch: Scratch::default(),
            in_gain: 1.0,
            in_gain_target: 1.0,
            out_gain: 1.0,
            out_gain_target: 1.0,
            smooth: 1.0,
            fade_step: 1.0,
            sample_rate: 48_000.0,
            max_block: 0,
            view_data: [0.0; view::LEN],
            view_unread: [0.0; view::LEN],
            zero_want: false,
            bands_want: 4,
            slope_want: Slope::Db24,
            dip: 1.0,
            dip_step: 1.0,
            settle: 0,
            key_hold: 0,
            now: 0,
            next_uid: 0,
            dry: Default::default(),
            dry_from: 0,
            early: Box::new(Path::new()),
            early_on: false,
            early_kept: false,
            keep_until: 0,
            rendered: false,
            told: told::Told::default(),
        };
        for (index, &value) in values.iter().enumerate() {
            module.set_param(index, value);
        }
        module.apply_wanted();
        for path in module.paths.iter_mut().chain(std::iter::once(&mut module.early)) {
            path.snap_fades();
        }
        module
    }
}

impl Path {
    fn new() -> Self {
        Self {
            crossover: Crossover::default(),
            linear: None,
            key: Default::default(),
            keyed: false,
            bands: std::array::from_fn(|_| BandState::new()),
            limiter: Section::new(Box::new(dynamics::Limiter::default())),
            zero: false,
            bands_active: 4,
            slope_active: Slope::Db24,
            age: 0,
            wait: 0,
            out: Default::default(),
            hist: Default::default(),
            uid: 0,
            ready: 0,
            written: 0,
            prev_uid: 0,
            prev_ready: 0,
            prev_end: 0,
        }
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if (P_XOVER_BASE..P_XOVER_BASE + MAX_SPLITS).contains(&index) {
            self.crossover.set_freq(index - P_XOVER_BASE, value);
            if let Some(linear) = &mut self.linear {
                linear.set_freq(index - P_XOVER_BASE, value);
            }
            return;
        }

        let limiter = &LAYOUT.limiter;
        if index == limiter.on {
            self.limiter.on = value >= 0.5;
            return;
        }
        if (limiter.base..limiter.base + limiter.count).contains(&index) {
            self.limiter.module.set_param(index - limiter.base, value);
            return;
        }

        for (band, band_layout) in self.bands.iter_mut().zip(LAYOUT.bands.iter()) {
            if index == band_layout.gain {
                band.gain_target = db_to_gain(value);
                return;
            }
            if index == band_layout.solo {
                band.solo = value >= 0.5;
                return;
            }
            if index == band_layout.mute {
                band.mute = value >= 0.5;
                return;
            }
            if index == band_layout.bypass {
                band.bypass = value >= 0.5;
                return;
            }
            for (section, section_layout) in band.sections.iter_mut().zip(band_layout.sections.iter()) {
                if index == section_layout.on {
                    section.on = value >= 0.5;
                    return;
                }
                if (section_layout.base..section_layout.base + section_layout.count).contains(&index) {
                    section.module.set_param(index - section_layout.base, value);
                    return;
                }
            }
        }
    }

    fn snap_fades(&mut self) {
        for band in &mut self.bands {
            band.bypass_fade = if band.bypass { 1.0 } else { 0.0 };
            for section in &mut band.sections {
                section.fade = if section.on { 1.0 } else { 0.0 };
            }
        }
        self.limiter.fade = if self.limiter.on { 1.0 } else { 0.0 };
    }

    /// The key's lines hold a block, the delay of the linear-phase split and the most a band's
    /// sections add to it. Allocates.
    fn size_key(&mut self, sample_rate: f32, max_block: usize) {
        let len = self.linear.as_ref().map_or(0, |linear| linear.latency() + max_latency_samples(sample_rate) + max_block + 2);
        self.key.iter_mut().for_each(|line| line.alloc(len));
        self.keyed = false;
    }

    fn clear_key(&mut self) {
        self.key.iter_mut().for_each(Delay::clear);
        self.keyed = false;
    }

    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        let dry_len = max_latency_samples(sample_rate) + 2;
        self.crossover.prepare(sample_rate);
        if let Some(linear) = &mut self.linear {
            linear.prepare(sample_rate);
            linear.set_topology(self.bands_active, self.slope_active);
        }
        self.size_key(sample_rate, max_block);
        for band in &mut self.bands {
            for section in &mut band.sections {
                section.module.prepare(sample_rate, max_block);
                section.dry[0].alloc(dry_len);
                section.dry[1].alloc(dry_len);
            }
            band.align[0].alloc(dry_len);
            band.align[1].alloc(dry_len);
            band.dry_band[0].alloc(dry_len);
            band.dry_band[1].alloc(dry_len);
            band.gain = band.gain_target;
        }
        self.limiter.module.prepare(sample_rate, max_block);
        self.limiter.dry[0].alloc(dry_len);
        self.limiter.dry[1].alloc(dry_len);
        self.snap_fades();
        self.out = [vec![0.0; max_block], vec![0.0; max_block]];
    }

    fn reset(&mut self) {
        self.crossover.reset();
        if let Some(linear) = &mut self.linear {
            linear.reset();
        }
        self.clear_key();
        for band in &mut self.bands {
            for section in &mut band.sections {
                section.module.reset();
                section.dry[0].clear();
                section.dry[1].clear();
            }
            band.align[0].clear();
            band.align[1].clear();
            band.dry_band[0].clear();
            band.dry_band[1].clear();
            band.gain = band.gain_target;
        }
        self.limiter.module.reset();
        self.limiter.dry[0].clear();
        self.limiter.dry[1].clear();
        self.snap_fades();
    }

    /// Takes over from `from` what `apply_topology` does not clear, so that applying the next
    /// topology here does what the source engine does to its one set of state. Never allocates.
    fn follow(&mut self, from: &Path, bands: usize, slope: Slope) {
        (self.zero, self.bands_active, self.slope_active) = (from.zero, from.bands_active, from.slope_active);
        self.crossover = from.crossover.clone();
        if let (Some(linear), Some(from)) = (&mut self.linear, &from.linear) {
            linear.follow(from, bands, slope);
        }
        for (band, from) in self.bands.iter_mut().zip(&from.bands) {
            (band.gain, band.aud, band.bypass_fade) = (from.gain, from.aud, from.bypass_fade);
            for (section, from) in band.sections.iter_mut().zip(&from.sections) {
                section.fade = from.fade;
                adopt_timing(&mut *section.module, &*from.module);
            }
        }
        self.limiter.fade = from.limiter.fade;
    }

    /// After `apply_topology`: every section of the active bands goes on with `from`'s gains, and
    /// the key from outside goes on as `from` kept it (the early path only).
    fn warm_from(&mut self, from: &Path) {
        for (mine, theirs) in self.key.iter_mut().zip(&from.key) {
            mine.copy_from(theirs);
        }
        self.keyed = from.keyed;
        for (band, from) in self.bands.iter_mut().zip(&from.bands).take(self.bands_active) {
            for (section, from) in band.sections.iter_mut().zip(&from.sections) {
                adopt_state(&mut *section.module, &*from.module);
            }
        }
        adopt_state(&mut *self.limiter.module, &*from.limiter.module);
    }

    fn apply_topology(&mut self, zero: bool, bands: usize, slope: Slope) {
        self.zero = zero;
        self.bands_active = bands;
        self.slope_active = slope;
        self.age = 0;
        self.crossover.set_topology(self.bands_active, self.slope_active);
        if let Some(linear) = &mut self.linear {
            linear.set_topology(self.bands_active, self.slope_active);
        }
        self.clear_key();
        for band in &mut self.bands {
            for section in &mut band.sections {
                section.module.set_zero_latency(self.zero);
                section.module.reset();
                section.dry[0].clear();
                section.dry[1].clear();
            }
            band.align[0].clear();
            band.align[1].clear();
            band.dry_band[0].clear();
            band.dry_band[1].clear();
        }
        self.limiter.module.set_zero_latency(self.zero);
        self.limiter.module.reset();
        self.limiter.dry[0].clear();
        self.limiter.dry[1].clear();
    }

    /// A new generation starts at sample time `now`; the one before stays readable where it was kept.
    fn generation(&mut self, uid: u64, now: u64, ready_after: u64) {
        (self.prev_uid, self.prev_ready, self.prev_end) = (self.uid, self.ready, self.written);
        self.uid = uid;
        self.ready = now.saturating_add(ready_after);
    }

    /// Keeps the block just run, which starts at sample time `now`.
    fn keep(&mut self, now: u64, n: usize) {
        let len = self.hist[0].len();
        if len == 0 {
            return;
        }
        let mut at = (now % len as u64) as usize;
        for i in 0..n {
            self.hist[0][at] = self.out[0][i];
            self.hist[1][at] = self.out[1][i];
            at += 1;
            if at == len {
                at = 0;
            }
        }
        self.written = now + n as u64;
    }

    /// The output of generation `uid` at sample time `at`, or silence where it has none.
    fn read(&self, uid: u64, at: u64) -> [f32; 2] {
        let len = self.hist[0].len() as u64;
        let (ready, end) = if uid == self.uid {
            (self.ready, self.written)
        } else if uid == self.prev_uid {
            (self.prev_ready, self.prev_end)
        } else {
            return [0.0; 2];
        };
        if len == 0 || at < ready || at >= end || at + len < self.written {
            return [0.0; 2];
        }
        let at = (at % len) as usize;
        [self.hist[0][at], self.hist[1][at]]
    }

    fn max_band_latency(&self) -> usize {
        (0..self.bands_active).map(|band| self.bands[band].latency()).max().unwrap_or(0)
    }

    fn latency(&self) -> usize {
        self.linear.as_ref().map_or(0, |linear| linear.latency()) + self.max_band_latency() + self.limiter.module.latency()
    }

    /// Samples still to run before the output of this path is made of programme throughout.
    fn unfilled(&self, settle: usize) -> usize {
        let lines = (self.latency() + settle).saturating_sub(self.age);
        lines.max(self.linear.as_ref().map_or(0, |linear| linear.unfilled()))
    }

    /// Splits, processes and sums `left`/`right` into `out`, through the master limiter.
    #[allow(clippy::too_many_arguments)]
    fn run(
        &mut self,
        left: &[f32],
        right: &[f32],
        key: Option<[&[f32]; 2]>,
        scratch: &mut Scratch,
        view: &mut [f32; view::LEN],
        smooth: f32,
        step: f32,
    ) {
        let n = left.len();
        self.age = self.age.saturating_add(n);

        match &mut self.linear {
            Some(linear) => linear.split_block(left, right, &mut scratch.band_l, &mut scratch.band_r),
            None => self.crossover.split_block_no_ref(left, right, &mut scratch.band_l, &mut scratch.band_r),
        }
        // The bands of the linear-phase split are late by its delay, and a band is later still
        // behind each of its sections. A key from outside is kept, so that every section can be
        // given it as late as its band is there: or the band would react that long before the
        // event that keys it.
        let split = self.linear.as_ref().map(|linear| linear.latency());
        match (split, key) {
            (Some(_), Some([key_left, key_right])) => {
                for (x, y) in key_left.iter().zip(key_right) {
                    self.key[0].keep(*x);
                    self.key[1].keep(*y);
                }
                self.keyed = true;
            }
            // The key stopped: what the lines hold must not be played into a later one.
            (Some(_), None) if self.keyed => self.clear_key(),
            _ => {}
        }

        let max_band_lat = self.max_band_latency();
        let [sum_l, sum_r] = &mut self.out;
        let (sum_l, sum_r) = (&mut sum_l[..n], &mut sum_r[..n]);
        sum_l.fill(0.0);
        sum_r.fill(0.0);

        let active = self.bands_active;
        let any_solo = (0..active).any(|band| self.bands[band].solo);

        for band_index in 0..MAX_BANDS {
            if band_index >= active {
                for section in 0..BAND_SECTIONS {
                    Multiband::band_section_view(view, band_index, section, [0.0; 2], [-200.0; 2], false);
                }
                Multiband::band_summary_view(view, band_index, 0.0, -200.0);
                continue;
            }
            let band_lat = self.bands[band_index].latency();
            let align_d = max_band_lat.saturating_sub(band_lat);
            let band_left = &mut scratch.band_l[band_index][..n];
            let band_right = &mut scratch.band_r[band_index][..n];
            scratch.band_dry_l[..n].copy_from_slice(band_left);
            scratch.band_dry_r[..n].copy_from_slice(band_right);

            let band = &mut self.bands[band_index];
            let aud_target = if any_solo {
                if band.solo { 1.0 } else { 0.0 }
            } else if band.mute {
                0.0
            } else {
                1.0
            };

            let mut net_gain_db = 0.0f32;
            let skip_chain = band.bypass && band.bypass_fade >= 1.0;
            if skip_chain {
                for section in 0..BAND_SECTIONS {
                    Multiband::band_section_view(view, band_index, section, [0.0; 2], [-200.0; 2], false);
                }
            } else {
                if !band.bypass && band.bypass_fade >= 1.0 {
                    for section in &mut band.sections {
                        section.module.reset();
                    }
                    band.align[0].clear();
                    band.align[1].clear();
                }
                // How late the band is where the next section runs: the latency of those before.
                let mut before = 0;
                for section_index in BAND_CHAIN {
                    let section = &mut band.sections[section_index];
                    let latency = section.module.latency();
                    let here = before;
                    before += latency;
                    if !section.on && section.fade <= 0.0 {
                        for i in 0..n {
                            band_left[i] = section.dry[0].push(band_left[i], latency);
                            band_right[i] = section.dry[1].push(band_right[i], latency);
                        }
                        Multiband::band_section_view(view, band_index, section_index, [0.0; 2], [-200.0; 2], false);
                        continue;
                    }
                    if section.on && section.fade <= 0.0 {
                        section.module.reset();
                    }
                    scratch.sec_dry[0][..n].copy_from_slice(band_left);
                    scratch.sec_dry[1][..n].copy_from_slice(band_right);
                    match (key, split) {
                        (Some(_), Some(split)) => {
                            // Block sample `i` was kept `n - i` samples ago.
                            let back = n + split + here;
                            let [late_left, late_right] = &mut scratch.key;
                            for (i, (x, y)) in late_left[..n].iter_mut().zip(late_right[..n].iter_mut()).enumerate() {
                                (*x, *y) = (self.key[0].past(back - i), self.key[1].past(back - i));
                            }
                            section.module.process_keyed(band_left, band_right, &late_left[..n], &late_right[..n]);
                        }
                        (Some([key_left, key_right]), None) => section.module.process_keyed(band_left, band_right, key_left, key_right),
                        (None, _) => section.module.process_keyed(band_left, band_right, &scratch.sec_dry[0][..n], &scratch.sec_dry[1][..n]),
                    }
                    let target = if section.on { 1.0 } else { 0.0 };
                    for i in 0..n {
                        let dry_left = section.dry[0].push(scratch.sec_dry[0][i], latency);
                        let dry_right = section.dry[1].push(scratch.sec_dry[1][i], latency);
                        if section.fade != target {
                            section.fade = if section.fade < target { (section.fade + step).min(1.0) } else { (section.fade - step).max(0.0) };
                        }
                        if section.fade < 1.0 {
                            band_left[i] = dry_left + (band_left[i] - dry_left) * section.fade;
                            band_right[i] = dry_right + (band_right[i] - dry_right) * section.fade;
                        }
                    }
                    let got = section.module.view(&mut scratch.section_view);
                    let lift = section.module.lift_db();
                    let reduction = section.module.meters().reduction_db;
                    let (gain, detector) = if got >= 4 {
                        ([scratch.section_view[0], scratch.section_view[1]], [scratch.section_view[2], scratch.section_view[3]])
                    } else {
                        ([lift - reduction; 2], [-200.0; 2])
                    };
                    let dominant = if gain[0].abs() >= gain[1].abs() { gain[0] } else { gain[1] };
                    net_gain_db += dominant * section.fade;
                    Multiband::band_section_view(view, band_index, section_index, gain, detector, true);
                }
            }

            let bypass_target = if band.bypass { 1.0 } else { 0.0 };
            let mut band_peak = 0.0f32;
            for i in 0..n {
                let dry_left = band.dry_band[0].push(scratch.band_dry_l[i], max_band_lat);
                let dry_right = band.dry_band[1].push(scratch.band_dry_r[i], max_band_lat);
                band.gain += (band.gain_target - band.gain) * smooth;
                band.aud += (aud_target - band.aud) * smooth;
                if band.bypass_fade != bypass_target {
                    band.bypass_fade = if band.bypass_fade < bypass_target {
                        (band.bypass_fade + step).min(1.0)
                    } else {
                        (band.bypass_fade - step).max(0.0)
                    };
                }
                let (wet_left, wet_right) = if skip_chain {
                    (dry_left, dry_right)
                } else {
                    let aligned_left = band.align[0].push(band_left[i], align_d) * band.gain;
                    let aligned_right = band.align[1].push(band_right[i], align_d) * band.gain;
                    if band.bypass_fade > 0.0 {
                        (
                            aligned_left + (dry_left - aligned_left) * band.bypass_fade,
                            aligned_right + (dry_right - aligned_right) * band.bypass_fade,
                        )
                    } else {
                        (aligned_left, aligned_right)
                    }
                };
                let out_left = wet_left * band.aud;
                let out_right = wet_right * band.aud;
                band_peak = band_peak.max(out_left.abs()).max(out_right.abs());
                sum_l[i] += out_left;
                sum_r[i] += out_right;
            }
            Multiband::band_summary_view(view, band_index, if skip_chain { 0.0 } else { net_gain_db }, lin_to_db(band_peak));
        }

        let (left, right) = (sum_l, sum_r);

        {
            let section = &mut self.limiter;
            let latency = section.module.latency();
            if !section.on && section.fade <= 0.0 {
                for i in 0..n {
                    left[i] = section.dry[0].push(left[i], latency);
                    right[i] = section.dry[1].push(right[i], latency);
                }
                Multiband::limiter_view(view, [0.0; 2], [-200.0; 2], false);
            } else {
                if section.on && section.fade <= 0.0 {
                    section.module.reset();
                }
                scratch.sec_dry[0][..n].copy_from_slice(left);
                scratch.sec_dry[1][..n].copy_from_slice(right);
                section.module.process_keyed(left, right, &scratch.sec_dry[0][..n], &scratch.sec_dry[1][..n]);
                let target = if section.on { 1.0 } else { 0.0 };
                for i in 0..n {
                    let dry_left = section.dry[0].push(scratch.sec_dry[0][i], latency);
                    let dry_right = section.dry[1].push(scratch.sec_dry[1][i], latency);
                    if section.fade != target {
                        section.fade = if section.fade < target { (section.fade + step).min(1.0) } else { (section.fade - step).max(0.0) };
                    }
                    if section.fade < 1.0 {
                        left[i] = dry_left + (left[i] - dry_left) * section.fade;
                        right[i] = dry_right + (right[i] - dry_right) * section.fade;
                    }
                }
                let got = section.module.view(&mut scratch.section_view);
                let reduction = section.module.meters().reduction_db;
                let (gain, detector) = if got >= 4 {
                    ([scratch.section_view[0], scratch.section_view[1]], [scratch.section_view[2], scratch.section_view[3]])
                } else {
                    ([-reduction; 2], [-200.0; 2])
                };
                Multiband::limiter_view(view, gain, detector, true);
            }
        }
    }
}

impl Multiband {
    /// Splits the bands with the linear-phase crossover (`linear::LinearCrossover`) instead of the
    /// Linkwitz-Riley one: the bands then add up to the input, `latency()` grows by the
    /// crossover's delay, and no parameter changes. Not a parameter itself: a host of this module
    /// chooses it once. Main thread only (it allocates); off by default.
    pub fn set_linear_phase(&mut self, on: bool) {
        for path in self.paths.iter_mut().chain(std::iter::once(&mut self.early)) {
            if on == path.linear.is_some() {
                continue;
            }
            path.linear = on.then(|| {
                let mut linear = Box::new(LinearCrossover::default());
                for (split, value) in self.values[P_XOVER_BASE..P_XOVER_BASE + MAX_SPLITS].iter().enumerate() {
                    linear.set_freq(split, *value);
                }
                if self.max_block > 0 {
                    linear.prepare(self.sample_rate);
                }
                linear.set_topology(path.bands_active, path.slope_active);
                linear
            });
            if self.max_block > 0 {
                path.size_key(self.sample_rate, self.max_block);
            }
        }
    }

    pub fn param(&self, index: usize) -> Option<f32> {
        self.values.get(index).copied()
    }

    fn newest(&self) -> &Path {
        &self.paths[self.used - 1]
    }

    /// The path that `latency()` and the read-outs describe: the one that makes up most of the output.
    fn leading(&self) -> usize {
        usize::from(self.used > 1 && self.mix >= 0.5)
    }

    /// Drops every path but the newest, which holds the engine's state.
    fn keep_newest(&mut self) {
        self.paths.swap(0, self.used - 1);
        self.used = 1;
        self.mix = 0.0;
    }

    fn snap_glides(&mut self) {
        let path = &mut self.paths[0];
        let active = path.bands_active;
        let any_solo = (0..active).any(|band| path.bands[band].solo);
        for band in &mut path.bands {
            band.aud = if any_solo {
                if band.solo { 1.0 } else { 0.0 }
            } else if band.mute {
                0.0
            } else {
                1.0
            };
        }
        self.dip = 1.0;
        self.in_gain = self.in_gain_target;
        self.out_gain = self.out_gain_target;
        self.key_hold = 0;
        self.view_data[view::KEY_PRESENT] = 0.0;
    }

    fn topology_pending(&self) -> bool {
        let path = self.newest();
        path.zero != self.zero_want || path.bands_active != self.bands_want || path.slope_active != self.slope_want
    }

    /// Applies the wanted topology to the newest path, which starts again from silence.
    fn apply_wanted(&mut self) {
        let (zero, bands, slope) = (self.zero_want, self.bands_want, self.slope_want);
        let (uid, now, settle) = (self.new_uid(), self.now, self.settle);
        let path = &mut self.paths[self.used - 1];
        path.apply_topology(zero, bands, slope);
        let ready = path.unfilled(settle) as u64;
        path.generation(uid, now, ready);
    }

    /// A switch while audio runs: the wanted topology starts on a path nobody hears yet, and the
    /// paths that sound carry on until it is filled. A newest path that is still waiting is
    /// simply started again.
    fn switch(&mut self) {
        let newest = self.used - 1;
        let heard = newest == 0 || (newest == 1 && self.mix > 0.0);
        if heard {
            let (bands, slope) = (self.bands_want, self.slope_want);
            let (used, spare) = self.paths.split_at_mut(self.used);
            if let (Some(from), Some(path)) = (used.last(), spare.first_mut()) {
                path.follow(from, bands, slope);
                self.used += 1;
            }
        }
        self.apply_wanted();
    }

    fn band_section_view(data: &mut [f32; view::LEN], band: usize, section: usize, gain: [f32; 2], level: [f32; 2], active: bool) {
        let offset = view::section(band, section);
        data[offset + view::GAIN] = gain[0];
        data[offset + view::GAIN + 1] = gain[1];
        data[offset + view::LEVEL] = level[0];
        data[offset + view::LEVEL + 1] = level[1];
        data[offset + view::ACTIVE] = if active { 1.0 } else { 0.0 };
    }

    fn band_summary_view(data: &mut [f32; view::LEN], band: usize, gain_db: f32, level_db: f32) {
        let offset = view::band(band);
        data[offset + view::BAND_GAIN] = gain_db;
        data[offset + view::BAND_LEVEL] = level_db;
    }

    fn limiter_view(data: &mut [f32; view::LEN], gain: [f32; 2], level: [f32; 2], active: bool) {
        data[view::LIMITER + view::GAIN] = gain[0];
        data[view::LIMITER + view::GAIN + 1] = gain[1];
        data[view::LIMITER + view::LEVEL] = level[0];
        data[view::LIMITER + view::LEVEL + 1] = level[1];
        data[view::LIMITER + view::ACTIVE] = if active { 1.0 } else { 0.0 };
    }

    fn run(&mut self, left: &mut [f32], right: &mut [f32], key: Option<[&[f32]; 2]>) {
        let n = left.len();
        if self.dip <= 0.0 && self.topology_pending() {
            self.switch();
        }
        for value in left.iter_mut().chain(right.iter_mut()) {
            if !value.is_finite() {
                *value = 0.0;
            }
        }

        let mut peak_in = [0.0f32; 2];
        for i in 0..n {
            self.in_gain += (self.in_gain_target - self.in_gain) * self.smooth;
            left[i] *= self.in_gain;
            right[i] *= self.in_gain;
            peak_in[0] = peak_in[0].max(left[i].abs());
            peak_in[1] = peak_in[1].max(right[i].abs());
        }

        let len = self.dry[0].len();
        if len > 0 {
            let mut at = (self.now % len as u64) as usize;
            for i in 0..n {
                self.dry[0][at] = left[i];
                self.dry[1][at] = right[i];
                at += 1;
                if at == len {
                    at = 0;
                }
            }
        }

        if self.early_kept && self.now >= self.keep_until && !self.early_heard() {
            self.stop_early();
        }
        if self.told.active {
            self.prestart_early(n);
        }
        let leading = self.leading();
        for (index, path) in self.paths[..self.used].iter_mut().enumerate() {
            path.wait = path.unfilled(self.settle);
            let view = if index == leading { &mut self.view_data } else { &mut self.view_unread };
            path.run(left, right, key, &mut self.scratch, view, self.smooth, self.fade_step);
        }
        if self.early_on {
            self.early.run(left, right, key, &mut self.scratch, &mut self.view_unread, self.smooth, self.fade_step);
            self.early.keep(self.now, n);
        }
        for path in &mut self.paths[..self.used] {
            path.keep(self.now, n);
        }

        self.rendered = true;
        if self.told.active {
            self.output_told(left, right, n);
        } else if self.used == 1 {
            left.copy_from_slice(&self.paths[0].out[0][..n]);
            right.copy_from_slice(&self.paths[0].out[1][..n]);
        } else {
            for i in 0..n {
                // Once begun, a fade runs to its end.
                if self.used > 1 && (self.mix > 0.0 || i >= self.paths[1].wait) {
                    self.mix += self.fade_step;
                    if self.mix >= 1.0 {
                        self.paths.rotate_left(1);
                        self.used -= 1;
                        self.mix = 0.0;
                        self.keep_leaving();
                    }
                }
                let [first, second, _] = &self.paths;
                left[i] = first.out[0][i];
                right[i] = first.out[1][i];
                if self.mix > 0.0 {
                    left[i] += (second.out[0][i] - left[i]) * self.mix;
                    right[i] += (second.out[1][i] - right[i]) * self.mix;
                }
            }
        }

        let mut peak_out = [0.0f32; 2];
        let dip_target = if self.topology_pending() { 0.0 } else { 1.0 };
        for i in 0..n {
            self.out_gain += (self.out_gain_target - self.out_gain) * self.smooth;
            if self.dip != dip_target {
                self.dip = if self.dip < dip_target { (self.dip + self.dip_step).min(1.0) } else { (self.dip - self.dip_step).max(0.0) };
            }
            left[i] *= self.out_gain;
            right[i] *= self.out_gain;
            peak_out[0] = peak_out[0].max(left[i].abs());
            peak_out[1] = peak_out[1].max(right[i].abs());
        }
        self.view_data[view::PEAK_IN] = peak_in[0];
        self.view_data[view::PEAK_IN + 1] = peak_in[1];
        self.view_data[view::PEAK_OUT] = peak_out[0];
        self.view_data[view::PEAK_OUT + 1] = peak_out[1];

        for value in left.iter_mut().chain(right.iter_mut()) {
            if value.abs() < 1e-30 {
                *value = 0.0;
            }
        }
        self.rendered = false;
        self.now += n as u64;
    }

    fn note_key(&mut self, key: Option<[&[f32]; 2]>, frames: usize) {
        let heard = key.is_some_and(|[left, right]| left.iter().chain(right.iter()).any(|value| value.abs() > 1e-5));
        self.key_hold = if heard { self.sample_rate as usize } else { self.key_hold.saturating_sub(frames) };
        self.view_data[view::KEY_PRESENT] = if self.key_hold > 0 { 1.0 } else { 0.0 };
    }

    fn process_impl(&mut self, left: &mut [f32], right: &mut [f32], key: Option<[&[f32]; 2]>) {
        if self.max_block == 0 {
            return;
        }
        let n = left.len().min(right.len());
        let mut start = 0;
        while start < n {
            let mut block = (n - start).min(self.max_block);
            if self.topology_pending() && self.dip > 0.0 {
                block = block.min(((self.dip / self.dip_step).ceil() as usize).max(1));
            }
            let block_key = key.map(|[key_left, key_right]| [&key_left[start..start + block], &key_right[start..start + block]]);
            self.run(&mut left[start..start + block], &mut right[start..start + block], block_key);
            start += block;
        }
    }
}

impl Module for Multiband {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        // The vendored sections fall back to 48 kHz for anything below 8 kHz or not finite; do the
        // same here so a hostile rate cannot size the delay buffers from an infinity.
        let sample_rate = if sample_rate.is_finite() && sample_rate >= 8_000.0 { sample_rate } else { 48_000.0 };
        self.sample_rate = sample_rate;
        self.max_block = max_block.max(1);
        self.keep_newest();
        for path in self.paths.iter_mut().chain(std::iter::once(&mut self.early)) {
            path.prepare(self.sample_rate, self.max_block);
        }

        let buffer = || vec![0.0; self.max_block];
        self.scratch = Scratch {
            band_l: std::array::from_fn(|_| buffer()),
            band_r: std::array::from_fn(|_| buffer()),
            band_dry_l: buffer(),
            band_dry_r: buffer(),
            sec_dry: [buffer(), buffer()],
            key: [buffer(), buffer()],
            section_view: [0.0; 16],
        };

        self.smooth = 1.0 - (-1.0 / (0.005 * self.sample_rate)).exp();
        self.fade_step = 1.0 / (FADE_MS * 1e-3 * self.sample_rate);
        self.dip_step = 1.0 / (DIP_MS * 1e-3 * self.sample_rate);
        self.settle = (SETTLE_MS * 1e-3 * self.sample_rate) as usize;
        if self.topology_pending() {
            self.apply_wanted();
        }
        self.snap_glides();
        self.view_data[view::SAMPLE_RATE] = self.sample_rate;
        // The histories reach back the longest figure a path can have, and a block more; with the
        // linear-phase crossover's figure, also when it is turned on only after `prepare`.
        let len = history_len(self.sample_rate, self.max_block);
        let now = self.now;
        for path in self.paths.iter_mut().chain(std::iter::once(&mut self.early)) {
            path.hist = [vec![0.0; len], vec![0.0; len]];
            path.written = now;
            (path.uid, path.prev_uid) = (0, 0);
        }
        for index in 0..PATHS {
            let uid = self.new_uid();
            let ready = self.paths[index].unfilled(self.settle) as u64;
            self.paths[index].generation(uid, now, ready);
        }
        self.dry = [vec![0.0; len], vec![0.0; len]];
        self.dry_from = now;
        self.go_idle();
        self.stop_early();
    }


    /// Also ends a switch in progress: the newest topology is the one that stays.
    fn reset(&mut self) {
        self.keep_newest();
        // A Zero Latency write the paths have not taken yet is taken now, so that the figure after
        // `reset` is the settings'. With the linear-phase crossover so is a pending band count or
        // slope write that moves the figure (it was told at the write); otherwise one waits as before.
        if self.paths[0].zero != self.zero_want || self.linear_figure_pending() {
            self.apply_wanted();
        }
        self.paths[0].reset();
        let (uid, now) = (self.new_uid(), self.now);
        let ready = (self.paths[0].latency() + self.settle) as u64;
        self.paths[0].generation(uid, now, ready);
        self.go_idle();
        self.stop_early();
        self.dry_from = now;
        self.snap_glides();
    }

    fn set_param(&mut self, index: usize, value: f32) {
        let Some(info) = PARAMS.get(index) else { return };
        if value.is_nan() {
            return;
        }
        let mut value = value.clamp(info.min, info.max);
        if info.steps > 0 || matches!(info.kind, Kind::Toggle | Kind::Choice(_)) {
            value = value.round();
        }
        self.values[index] = value;
        let mut zero_changed = false;
        match index {
            P_INPUT => {
                self.in_gain_target = db_to_gain(value);
                return;
            }
            P_OUTPUT => {
                self.out_gain_target = db_to_gain(value);
                return;
            }
            P_ZERO_LATENCY => {
                let wanted = value >= 0.5;
                zero_changed = wanted != self.zero_want;
                self.zero_want = wanted;
            }
            P_BAND_COUNT => self.bands_want = (value.round() as usize + 1).clamp(1, MAX_BANDS),
            P_XOVER_SLOPE => self.slope_want = Slope::from_param(value),
            _ => {
                for path in self.paths.iter_mut().chain(std::iter::once(&mut self.early)) {
                    path.set_param(index, value);
                }
                return;
            }
        }
        // A topology parameter. Before `prepare` there is no audio to keep going. A Zero Latency
        // write is told now; the paths switch as they always did.
        if self.max_block == 0 {
            self.apply_wanted();
        } else if zero_changed {
            self.zero_written();
        } else if self.told.active || self.paths[0].linear.is_some() {
            self.topology_written();
        }
    }

    fn latency(&self) -> usize {
        if self.told.active {
            self.told.figure
        } else {
            self.exact_latency()
        }
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.max_block == 0 {
            return;
        }
        let n = left.len().min(right.len());
        self.note_key(None, n);
        self.process_impl(left, right, None);
    }

    /// A key shorter than the block keys the prefix; the rest falls back to the module's own
    /// signal, like `process`, so every input frame is processed and none is left untouched.
    fn process_keyed(&mut self, left: &mut [f32], right: &mut [f32], key_left: &[f32], key_right: &[f32]) {
        if self.max_block == 0 {
            return;
        }
        let n = left.len().min(right.len());
        let key_n = key_left.len().min(key_right.len()).min(n);
        self.note_key(if key_n > 0 { Some([&key_left[..key_n], &key_right[..key_n]]) } else { None }, n);
        if key_n > 0 {
            self.process_impl(&mut left[..key_n], &mut right[..key_n], Some([&key_left[..key_n], &key_right[..key_n]]));
        }
        if key_n < n {
            self.process_impl(&mut left[key_n..n], &mut right[key_n..n], None);
        }
    }

    fn meters(&self) -> Meters {
        let mut meters = Meters::default();
        let path = &self.paths[self.leading()];
        for band in 0..path.bands_active {
            if path.bands[band].bypass || path.bands[band].mute {
                continue;
            }
            meters.band_reduction_db[band] = path.bands[band]
                .sections
                .iter()
                .filter(|section| section.on)
                .map(|section| section.module.meters().reduction_db)
                .fold(0.0f32, f32::max);
        }
        let band_peak = meters.band_reduction_db.iter().copied().fold(0.0f32, f32::max);
        let limiter = if path.limiter.on { path.limiter.module.meters().reduction_db } else { 0.0 };
        meters.reduction_db = band_peak.max(limiter);
        meters
    }

    fn set_offline(&mut self, offline: bool) {
        for path in self.paths.iter_mut().chain(std::iter::once(&mut self.early)) {
            for band in &mut path.bands {
                for section in &mut band.sections {
                    section.module.set_offline(offline);
                }
            }
            path.limiter.module.set_offline(offline);
        }
    }

    fn set_zero_latency(&mut self, on: bool) {
        self.set_param(P_ZERO_LATENCY, if on { 1.0 } else { 0.0 });
    }

    fn lift_db(&self) -> f32 {
        let path = &self.paths[self.leading()];
        path.bands
            .iter()
            .take(path.bands_active)
            .filter(|band| !band.bypass && !band.mute)
            .flat_map(|band| band.sections.iter().filter(|section| section.on))
            .map(|section| section.module.lift_db())
            .fold(0.0f32, f32::max)
    }

    fn view(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(view::LEN);
        out[..n].copy_from_slice(&self.view_data[..n]);
        let path = &self.paths[self.leading()];
        if n > view::BAND_COUNT {
            out[view::BAND_COUNT] = path.bands_active as f32;
        }
        if n > view::SLOPE {
            out[view::SLOPE] = path.slope_active as usize as f32;
        }
        let mut frequencies = [0.0f32; MAX_SPLITS];
        path.crossover.write_active_freqs(&mut frequencies);
        for (offset, &frequency) in frequencies.iter().enumerate() {
            let slot = view::XOVER + offset;
            if slot < n {
                out[slot] = frequency;
            }
        }
        n
    }
}
