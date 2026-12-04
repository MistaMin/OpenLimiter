//! Stem Mastering: the master is split into vocals, drums, bass and other, each stem runs through
//! its own tools and level, and the residual (input minus the sum of the stems) is added back, so
//! with every tool off and every level at 0 dB the output is the input.
//!
//! Separation is not live. The song reaches the timeline store in one of two ways: while the
//! host plays, the module records its input by timeline position, or the host side hands it over
//! whole with [`StemMaster::supply`]. A worker thread analyses what is stored with the stem
//! engine; on the next pass the module looks the stems up by position. Where there are no stems,
//! or the input is no longer what was recorded, the stems count as zero and the output is the input.
//!
//! The module follows the host through `Module::set_transport`, called before each `process`.
//! Without it the module passes its input through. It has no switch of its own: it works while
//! it is processed, so the chain slot's On switch is the module's.

mod ring;
mod worker;

use olm_api::{Kind, Module, ParamDesc};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::{Acquire, Release};
use std::sync::LazyLock;
use worker::{Chunk, Update, Worker, CHUNK, FLOOR, MATCH};
pub use worker::{ERROR_ENGINE, ERROR_NONE, ERROR_NO_MODEL, ERROR_STEM_NAMES, STATE_ANALYSING, STATE_CAPTURED, STATE_EMPTY, STATE_ERROR, STATE_READY};

pub const STEMS: usize = 4;
/// The order of the stems everywhere in this module, whatever order the model uses.
pub const STEM_NAMES: [&str; STEMS] = ["vocals", "drums", "bass", "other"];
pub const VOCALS: usize = 0;
pub const DRUMS: usize = 1;
pub const BASS: usize = 2;
pub const OTHER: usize = 3;

/// The parameters start with three per stem, in stem order: `stem_param(stem, P_LEVEL)`.
pub const P_LEVEL: usize = 0;
/// Only the soloed stems are heard, after their tools; the residual is silent meanwhile.
pub const P_SOLO: usize = 1;
/// The stem is left out of the sum. The residual stays.
pub const P_MUTE: usize = 2;
pub const STEM_PARAMS: usize = 3;

pub const fn stem_param(stem: usize, which: usize) -> usize {
    stem * STEM_PARAMS + which
}

/// `view` slots. One of the `STATE_*` values, 0 before `prepare`.
pub const VIEW_STATE: usize = 0;
/// 0..=1 while `STATE_ANALYSING`.
pub const VIEW_PROGRESS: usize = 1;
/// Seconds of timeline captured in whole pages.
pub const VIEW_CAPTURED_S: usize = 2;
/// Seconds of timeline whose stems the audio thread holds.
pub const VIEW_READY_S: usize = 3;
/// One of the `ERROR_*` values.
pub const VIEW_ERROR: usize = 4;
/// 0..=1: how much of the stems went through the tools at the end of the last block (0 where the
/// timeline is not covered or the input changed).
pub const VIEW_ACTIVE: usize = 5;
pub const VIEW_LEN: usize = 6;

/// Samples per page of the timeline. Stems are stored, handed over and dropped in whole pages.
const PAGE: usize = 4096;
/// One page of stems, planar: stem, then channel, then sample.
type Page = Box<[f32; STEMS * 2 * PAGE]>;
/// The timeline the page table covers, from position 0.
const MAX_TIMELINE_S: f64 = 2.0 * 3600.0;
/// Page updates taken per block, so a block's cost stays bounded.
const MAX_UPDATES: usize = 64;
/// The stems fade in and out over this time when they start or stop matching the input; a level,
/// solo or mute change moves at the same speed.
const GATE_S: f32 = 0.005;
/// Averaging time of the comparison between the input and the sum of the stems.
const DETECTOR_S: f32 = 0.010;
/// Longest tool chain latency that is still aligned: this time, and never fewer samples than
/// `MIN_DELAY`, because some tools are as late in samples at every rate. With every tool on one
/// stem at its latest setting the fixed tools need 0.37 s at 48 kHz.
const MAX_DELAY_S: f32 = 0.5;
const MIN_DELAY: usize = 1 << 15;

/// One tool of a stem's chain. Tools of a stem run in the order of the list.
struct Tool {
    stem: usize,
    /// The stems its Stem parameter offers, in the order of the choice; empty: it stays.
    moves: &'static [usize],
    on: bool,
    module: Box<dyn Module>,
}

/// What a parameter of the table sets.
#[derive(Clone, Copy)]
enum Target {
    Level(usize),
    Solo(usize),
    Mute(usize),
    ToolOn(usize),
    /// The stem a movable tool works on.
    ToolStem(usize),
    Tool(usize, usize),
}

/// A tool and its place: the stem it works on, the prefixes of its parameter ids and names, the
/// stems a parameter may move it to, and what of the tool a stem does not offer. The name
/// prefixes are short because Pro Tools cuts a parameter name at 31 characters, the plugin's
/// prefix included.
struct ToolSpec {
    stem: usize,
    /// The stems its Stem parameter offers, in the order of the choice; empty: it stays on `stem`.
    moves: &'static [usize],
    id: String,
    name: String,
    module: Box<dyn Module>,
    /// Its place in the stem's chain, whatever its place in the parameter table: a stem's tools
    /// run from the lowest to the highest, tools of one place in the order of the list.
    place: u8,
    /// The tool's parameters, by id, that a stem does not offer: they keep their value.
    held: fn(&str) -> bool,
    /// Values other than the tool's own defaults, by id, set once: the default of a parameter
    /// that is offered, the fixed value of one that is held.
    preset: &'static [(&'static str, f32)],
}

impl ToolSpec {
    fn new(place: u8, stem: usize, id: &str, name: &str, module: Box<dyn Module>) -> Self {
        Self { stem, moves: &[], id: id.into(), name: name.into(), module, place, held: |_| false, preset: &[] }
    }
}

/// The places of a stem's chain: the dynamics tools, then the tools that add colour, then the
/// clipper, which has the last word on the stem's peaks.
const DYNAMICS: u8 = 20;
const COLOUR: u8 = 30;
const PEAKS: u8 = 40;

/// The stem clipper starts with its Output Ceiling off: the master's limiters follow the stems,
/// each band's ceiling still clips, and the ceiling stage oversamples whatever passes, so with it
/// on a clipper that clips nothing would not return its input.
const DRUM_CLIPPER: &[(&str, f32)] = &[("outCeilingOn", 0.0)];

/// The Overtone Generator starts gentle on a stem, because overtones bring out what the
/// separation left wrong: only the instrument's own range makes overtones, so bleed and artefacts
/// outside it make none (500 Hz is the lowest the source high cut goes), and the vocals get 6 dB
/// less than the tool's own amounts.
const BASS_OVERTONES: &[(&str, f32)] = &[("srcHigh", 500.0)];
const DRUM_OVERTONES: &[(&str, f32)] = &[("srcHigh", 500.0)];
const VOCAL_OVERTONES: &[(&str, f32)] = &[("srcLow", 800.0), ("srcHigh", 4000.0), ("h2", -36.0), ("h3", -46.0)];

const ANY_STEM: [usize; STEMS] = [VOCALS, DRUMS, BASS, OTHER];

/// What the clipper does not offer on the drum stem: its input and output gain (the stem has a
/// level; All Bands Drive and All Bands Gain stay), Zero Latency (the plugin's own zero-latency
/// mode sets it), the single-band path, the drawn curve with its points, and the solo and mute
/// of each band.
fn clipper_held(id: &str) -> bool {
    matches!(id, "input" | "output" | "zeroLatency" | "blend" | "singleDrive" | "singleCeiling") || id.starts_with("curve") || id.ends_with(".solo") || id.ends_with(".mute")
}

/// The fixed tools, in the order of the parameter table: new tools are appended, never inserted.
/// Vocals get the compressor / de-esser, then DualSone; drums get DualSone, then Dynamics
/// Restore. Then the one multiband, with the linear-phase crossover, on the stem its parameter
/// names (drums at first), after that stem's other dynamics tools. On the drums only, Punch &
/// Energy and the multiband clipper. An Overtone Generator each for bass, drums and vocals.
/// A stem's chain runs by `place`: dynamics, overtones, Punch & Energy, the clipper.
/// The multiband and the clipper split their bands with the linear-phase crossover: a stem has
/// to add up with the others and the residual, which a turned phase would spoil.
fn fixed_tools() -> Vec<ToolSpec> {
    let mut multiband = multiband::Multiband::default();
    multiband.set_linear_phase(true);
    let mut clipper = clip_bands::ClipBands::default();
    clipper.set_linear_phase(true);
    let overtones = || Box::<harmonics::Harmonics>::default();
    vec![
        ToolSpec::new(DYNAMICS, VOCALS, "voxComp", "VComp", Box::<comp_dual::CompDual>::default()),
        ToolSpec::new(DYNAMICS, VOCALS, "voxSone", "VSone", Box::<comp_sone::DualSone>::default()),
        ToolSpec::new(DYNAMICS, DRUMS, "drumSone", "DSone", Box::<comp_sone::DualSone>::default()),
        ToolSpec::new(DYNAMICS, DRUMS, "drumRestore", "DRest", Box::<dyn_decompress::Decompressor>::default()),
        ToolSpec { moves: &ANY_STEM, ..ToolSpec::new(DYNAMICS, DRUMS, "mband", "MB", Box::new(multiband)) },
        ToolSpec::new(COLOUR + 1, DRUMS, "drumPunch", "DPunch", Box::<shaper::Shaper>::default()),
        ToolSpec { held: clipper_held, preset: DRUM_CLIPPER, ..ToolSpec::new(PEAKS, DRUMS, "drumClip", "DClip", Box::new(clipper)) },
        ToolSpec { preset: BASS_OVERTONES, ..ToolSpec::new(COLOUR, BASS, "bassOver", "BOver", overtones()) },
        ToolSpec { preset: DRUM_OVERTONES, ..ToolSpec::new(COLOUR, DRUMS, "drumOver", "DOver", overtones()) },
        ToolSpec { preset: VOCAL_OVERTONES, ..ToolSpec::new(COLOUR, VOCALS, "voxOver", "VOver", overtones()) },
    ]
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

const STEM_LABELS: [&str; STEMS] = ["Vocals", "Drums", "Bass", "Other"];

/// The parameter table for a list of tools: level, solo and mute per stem, then per tool its On
/// switch, its stem if it can move, and those of its own parameters a stem offers, under the
/// tool's prefixes.
fn table(tools: &[ToolSpec]) -> (Vec<ParamDesc>, Vec<Target>) {
    let (mut descs, mut targets) = (Vec::new(), Vec::new());
    for (stem, (id, name)) in STEM_NAMES.into_iter().zip(STEM_LABELS).enumerate() {
        descs.push(ParamDesc::new(leak(format!("{id}Level")), leak(format!("{name} Level")), -24.0, 12.0, 0.0, Kind::Db));
        descs.push(ParamDesc::toggle(leak(format!("{id}Solo")), leak(format!("{name} Solo")), false));
        descs.push(ParamDesc::toggle(leak(format!("{id}Mute")), leak(format!("{name} Mute")), false));
        targets.extend([Target::Level(stem), Target::Solo(stem), Target::Mute(stem)]);
    }
    for (tool, spec) in tools.iter().enumerate() {
        let (id, name) = (&spec.id, &spec.name);
        descs.push(ParamDesc::toggle(leak(format!("{id}On")), leak(format!("{name} On")), false));
        targets.push(Target::ToolOn(tool));
        if !spec.moves.is_empty() {
            let labels: Vec<&str> = spec.moves.iter().map(|stem| STEM_LABELS[*stem]).collect();
            let start = spec.moves.iter().position(|stem| *stem == spec.stem).unwrap_or(0);
            descs.push(ParamDesc::choice(leak(format!("{id}Stem")), leak(format!("{name} Stem")), labels.leak(), start));
            targets.push(Target::ToolStem(tool));
        }
        for (index, desc) in spec.module.params().iter().enumerate().filter(|(_, desc)| !(spec.held)(desc.id)) {
            // The tool's id in camel case behind the prefix: "threshold1" and "b1.comp.on" become
            // "Threshold1" and "B1CompOn".
            let own: String = desc.id.split('.').flat_map(|part| part.chars().take(1).map(|c| c.to_ascii_uppercase()).chain(part.chars().skip(1))).collect();
            let default = spec.preset.iter().find(|(preset, _)| *preset == desc.id).map_or(desc.default, |(_, value)| value.clamp(desc.min, desc.max));
            descs.push(ParamDesc { id: leak(format!("{id}{own}")), name: leak(format!("{name} {}", desc.name)), default, ..*desc });
            targets.push(Target::Tool(tool, index));
        }
    }
    (descs, targets)
}

/// The fixed tools' table, made once for the process.
static FIXED: LazyLock<(Vec<ParamDesc>, Vec<Target>)> = LazyLock::new(|| table(&fixed_tools()));

/// A plain delay; with 0 samples it returns its input bit for bit.
#[derive(Default)]
struct Delay {
    buffer: Vec<f32>,
    write: usize,
}

impl Delay {
    fn process(&mut self, samples: &mut [f32], delay: usize) {
        let mask = self.buffer.len().wrapping_sub(1);
        if self.buffer.is_empty() || delay > mask {
            return;
        }
        for sample in samples {
            self.buffer[self.write & mask] = *sample;
            *sample = self.buffer[self.write.wrapping_sub(delay) & mask];
            self.write = self.write.wrapping_add(1);
        }
    }
}

/// Moves `gain` towards `target` and applies it; at a settled gain of 1 it does nothing.
fn fade(samples: &mut [f32], mut gain: f32, target: f32, step: f32) -> f32 {
    if gain == target && target == 1.0 {
        return gain;
    }
    for sample in samples {
        gain += (target - gain).clamp(-step, step);
        *sample *= gain;
    }
    gain
}

impl From<ToolSpec> for Tool {
    /// The tool as it starts: off, on its first stem, with the preset values in.
    fn from(mut spec: ToolSpec) -> Self {
        for (id, value) in spec.preset {
            if let Some(index) = spec.module.params().iter().position(|desc| desc.id == *id) {
                spec.module.set_param(index, *value);
            }
        }
        Self { stem: spec.stem.min(STEMS - 1), moves: spec.moves, on: false, module: spec.module }
    }
}

pub struct StemMaster {
    table: &'static [ParamDesc],
    targets: &'static [Target],
    values: Vec<f32>,
    tools: Vec<Tool>,
    /// The tools in the order they run (`ToolSpec::place`).
    chain: Vec<usize>,
    /// Per stem: the level as a factor, solo, mute.
    level: [f32; STEMS],
    solo: [bool; STEMS],
    mute: [bool; STEMS],
    /// The gain in use now, per stem and then for the residual.
    gains: [f32; STEMS + 1],
    rate: f32,
    max_block: usize,
    model: Option<PathBuf>,
    worker: Option<Worker>,
    /// Stems by timeline page; `None` where nothing is analysed.
    pages: Vec<Option<Page>>,
    ready_pages: usize,
    /// A replaced page the worker has not taken back yet (the audio thread never frees).
    trash: Option<Page>,
    playing: bool,
    position: i64,
    offline: bool,
    chunk: Option<Chunk>,
    /// Scratch, `max_block` each: the stems (stem, channel) and the residual (channel).
    stems: Vec<f32>,
    residual: Vec<f32>,
    /// One per stem channel, then one per residual channel.
    delays: [Delay; STEMS * 2 + 2],
    /// A tool on its way to another stem: `(tool, stem)`. The stems are faded out and every path
    /// runs empty before it moves, so nothing of the old stem comes out on the new one.
    moving: Option<(usize, usize)>,
    /// Samples processed with the gate shut since the move was asked for.
    flushed: usize,
    gate: f32,
    /// The gate in the last block that had stems, for the editor.
    active: f32,
    err: f32,
    reference: f32,
}

impl Default for StemMaster {
    fn default() -> Self {
        Self::build(fixed_tools(), &FIXED.0, &FIXED.1)
    }
}

impl StemMaster {
    fn build(tools: Vec<ToolSpec>, table: &'static [ParamDesc], targets: &'static [Target]) -> Self {
        let mut chain: Vec<usize> = (0..tools.len()).collect();
        chain.sort_by_key(|tool| tools[*tool].place);
        Self {
            table,
            targets,
            values: table.iter().map(|desc| desc.default).collect(),
            tools: tools.into_iter().map(Tool::from).collect(),
            chain,
            level: [1.0; STEMS],
            solo: [false; STEMS],
            mute: [false; STEMS],
            gains: [1.0; STEMS + 1],
            rate: 0.0,
            max_block: 0,
            model: None,
            worker: None,
            pages: Vec::new(),
            ready_pages: 0,
            trash: None,
            playing: false,
            position: 0,
            offline: false,
            chunk: None,
            stems: Vec::new(),
            residual: Vec::new(),
            delays: Default::default(),
            moving: None,
            flushed: 0,
            gate: 0.0,
            active: 0.0,
            err: 0.0,
            reference: 0.0,
        }
    }

    /// The module with other tools than the fixed ones, as `(stem, tool)` in chain order, for
    /// tests of the signal path. Its parameter table is made for this instance and never freed.
    #[doc(hidden)]
    pub fn with_tools(tools: Vec<(usize, Box<dyn Module>)>) -> Self {
        let tools: Vec<ToolSpec> = tools.into_iter().enumerate().map(|(n, (stem, module))| ToolSpec::new(0, stem, &format!("tool{n}"), &format!("Tool {n}"), module)).collect();
        let (descs, targets) = table(&tools);
        Self::build(tools, descs.leak(), targets.leak())
    }

    /// The index of a tool's On switch (tools count in the order of `fixed_tools`).
    pub fn tool_on(&self, tool: usize) -> Option<usize> {
        self.targets.iter().position(|target| matches!(target, Target::ToolOn(t) if *t == tool))
    }

    /// The tools of a stem in the order its chain runs them, on or off. Main thread only.
    #[doc(hidden)]
    pub fn chain(&self, stem: usize) -> Vec<usize> {
        self.chain.iter().copied().filter(|tool| self.tools[*tool].stem == stem).collect()
    }

    /// The index of the parameter that names a movable tool's stem.
    pub fn tool_stem(&self, tool: usize) -> Option<usize> {
        self.targets.iter().position(|target| matches!(target, Target::ToolStem(t) if *t == tool))
    }

    pub fn param(&self, index: usize) -> f32 {
        self.values.get(index).copied().unwrap_or(0.0)
    }

    /// The model file the stem engine loads (a graph of `crates/stems`). Main thread only.
    pub fn set_model(&mut self, path: &Path) {
        self.model = Some(path.to_owned());
        if let Some(worker) = &self.worker {
            if let Ok(mut model) = worker.shared.model.lock() {
                *model = self.model.clone();
            }
            worker.shared.model_version.fetch_add(1, Release);
        }
    }

    /// Hands the module a stretch of the song whole, as its input will be at timeline `position`
    /// and at the prepared sample rate: the same store the capture fills, with no playback pass
    /// (an ARA audio source, mapped through its playback region). Main thread only, after
    /// `prepare`; false when the module is not prepared. A new sample rate drops it like the rest.
    pub fn supply(&mut self, position: u64, left: &[f32], right: &[f32]) -> bool {
        let Some(worker) = &self.worker else { return false };
        let frames = left.iter().zip(right).map(|(l, r)| [*l, *r]).collect();
        worker.shared.supplied.lock().map(|mut inbox| inbox.push((position, frames))).is_ok()
    }

    fn chain_latency(&self, stem: usize) -> usize {
        self.tools.iter().filter(|tool| tool.on && tool.stem == stem).map(|tool| tool.module.latency()).sum()
    }

    /// The gains the level, solo and mute settings ask for: per stem, then the residual.
    fn gain_targets(&self) -> [f32; STEMS + 1] {
        let solo = self.solo.contains(&true);
        std::array::from_fn(|k| match k {
            STEMS => f32::from(u8::from(!solo)),
            stem if self.mute[stem] || (solo && !self.solo[stem]) => 0.0,
            stem => self.level[stem],
        })
    }

    /// Takes finished pages from the worker and gives replaced ones back.
    fn poll(&mut self) {
        let Some(worker) = &mut self.worker else { return };
        for _ in 0..MAX_UPDATES {
            if let Some(page) = self.trash.take() {
                if let Err(page) = worker.trash.push(page) {
                    self.trash = Some(page);
                    return;
                }
            }
            let (index, page) = match worker.updates.pop() {
                Some(Update::Put(index, page)) => (index, Some(page)),
                Some(Update::Drop(index)) => (index, None),
                None => return,
            };
            match self.pages.get_mut(index) {
                Some(slot) => {
                    self.ready_pages = self.ready_pages + usize::from(page.is_some()) - usize::from(slot.is_some());
                    self.trash = std::mem::replace(slot, page);
                }
                None => self.trash = page,
            }
        }
    }

    fn send_chunk(&mut self) {
        if let (Some(chunk), Some(worker)) = (&mut self.chunk, &mut self.worker) {
            if chunk.len > 0 {
                worker.send(*chunk, self.offline);
                chunk.len = 0;
            }
        }
    }

    fn capture(&mut self, left: &[f32], right: &[f32], position: u64) {
        // A jump or a loop: what was collected so far goes out with its own position.
        if self.chunk.as_ref().is_some_and(|chunk| chunk.position + chunk.len as u64 != position) {
            self.send_chunk();
        }
        for (i, (l, r)) in left.iter().zip(right).enumerate() {
            let Some(chunk) = &mut self.chunk else { return };
            if chunk.len == 0 {
                chunk.position = position + i as u64;
            }
            chunk.frames[chunk.len] = [*l, *r];
            chunk.len += 1;
            if chunk.len == CHUNK {
                self.send_chunk();
            }
        }
    }

    /// One block of at most `max_block` samples.
    fn block(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len();
        let mb = self.max_block;
        // shortcut: a block that starts before timeline position 0 (pre-roll) is not captured or
        // looked up as a whole; split it at 0 if hosts with pre-roll need its last samples.
        let position = self.playing.then(|| u64::try_from(self.position).ok()).flatten();
        match position {
            Some(position) => self.capture(left, right, position),
            None => self.send_chunk(),
        }

        // The stems at these timeline positions, zero where the timeline has none.
        let mut done = 0;
        while done < n {
            let at = position.map(|p| p as usize + done);
            let offset = at.map_or(0, |q| q % PAGE);
            let run = (PAGE - offset).min(n - done);
            let page = at.and_then(|q| self.pages.get(q / PAGE)).and_then(|slot| slot.as_deref());
            for channel in 0..STEMS * 2 {
                let out = &mut self.stems[channel * mb + done..][..run];
                match page {
                    Some(page) => out.copy_from_slice(&page[channel * PAGE + offset..][..run]),
                    None => out.fill(0.0),
                }
            }
            done += run;
        }

        // A tool moves to another stem once the stems are faded out and every path has run empty:
        // one latency for the tools to play out, a second so that the padding delays, which the
        // move re-reads from further back, hold only silence.
        let closed = self.gate == 0.0;
        if let Some((tool, stem)) = self.moving {
            if closed && self.flushed > 2 * self.latency() {
                self.tools[tool].stem = stem;
                (self.moving, self.flushed) = (None, 0);
            } else if closed {
                self.flushed += n;
            }
        }

        // Stems are used only while they add up to the input; the gate fades them otherwise.
        // The residual is the input minus exactly what goes into the tools.
        let step = 1.0 / (GATE_S * self.rate);
        let k = 1.0 / (DETECTOR_S * self.rate);
        self.active = 0.0;
        for i in 0..n {
            let x = [left[i], right[i]];
            let mut frame = [[0.0f32; 2]; STEMS];
            for (stem, values) in frame.iter_mut().enumerate() {
                *values = [self.stems[stem * 2 * mb + i], self.stems[(stem * 2 + 1) * mb + i]];
            }
            let sum = |f: &[[f32; 2]; STEMS], c: usize| ((f[0][c] + f[1][c]) + f[2][c]) + f[3][c];
            let present = frame.iter().flatten().any(|v| *v != 0.0);
            if present && x[0].is_finite() && x[1].is_finite() {
                let d = [x[0] - sum(&frame, 0), x[1] - sum(&frame, 1)];
                self.err += k * (d[0] * d[0] + d[1] * d[1] - self.err);
                self.reference += k * (x[0] * x[0] + x[1] * x[1] - self.reference);
            }
            let matched = self.err <= MATCH * self.reference + FLOOR && self.moving.is_none();
            self.gate = if matched { (self.gate + step).min(1.0) } else { (self.gate - step).max(0.0) };
            if present {
                self.active = self.gate;
            }
            for (stem, values) in frame.iter_mut().enumerate() {
                for (c, value) in values.iter_mut().enumerate() {
                    *value *= self.gate;
                    self.stems[(stem * 2 + c) * mb + i] = *value;
                }
            }
            self.residual[i] = x[0] - sum(&frame, 0);
            self.residual[mb + i] = x[1] - sum(&frame, 1);
        }
        // Averages that have decayed to nothing must not linger as denormals.
        if self.err < 1.0e-30 {
            self.err = 0.0;
        }
        if self.reference < 1.0e-30 {
            self.reference = 0.0;
        }

        // Each stem through the tools that are on, padded to the longest chain, then its level.
        let latencies: [usize; STEMS] = std::array::from_fn(|stem| self.chain_latency(stem));
        let latency = latencies.iter().copied().max().unwrap_or(0);
        let targets = self.gain_targets();
        for (stem, own) in latencies.into_iter().enumerate() {
            let (l, r) = self.stems[stem * 2 * mb..(stem * 2 + 2) * mb].split_at_mut(mb);
            let (l, r) = (&mut l[..n], &mut r[..n]);
            for index in &self.chain {
                if let Some(tool) = self.tools.get_mut(*index).filter(|tool| tool.on && tool.stem == stem) {
                    tool.module.process(l, r);
                }
            }
            self.delays[stem * 2].process(l, latency - own);
            self.delays[stem * 2 + 1].process(r, latency - own);
            fade(l, self.gains[stem], targets[stem], step);
            self.gains[stem] = fade(r, self.gains[stem], targets[stem], step);
        }
        let (residual_l, residual_r) = self.residual.split_at_mut(mb);
        let (residual_l, residual_r) = (&mut residual_l[..n], &mut residual_r[..n]);
        self.delays[STEMS * 2].process(residual_l, latency);
        self.delays[STEMS * 2 + 1].process(residual_r, latency);
        fade(residual_l, self.gains[STEMS], targets[STEMS], step);
        self.gains[STEMS] = fade(residual_r, self.gains[STEMS], targets[STEMS], step);

        // The same order of additions as in the residual, so untouched stems cancel exactly.
        for (c, out) in [left, right].into_iter().enumerate() {
            for (i, out) in out.iter_mut().enumerate() {
                let s = |stem: usize| self.stems[(stem * 2 + c) * mb + i];
                *out = (((s(0) + s(1)) + s(2)) + s(3)) + self.residual[c * mb + i];
            }
        }
        if position.is_some() {
            self.position = self.position.saturating_add(n as i64);
        }
    }
}

impl Module for StemMaster {
    fn params(&self) -> &'static [ParamDesc] {
        self.table
    }

    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        let rate = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate.clamp(8_000.0, 768_000.0) } else { 48_000.0 };
        // Stems belong to a sample rate. The same rate again keeps them: hosts prepare often.
        if self.worker.is_none() || rate != self.rate {
            self.worker = None;
            self.pages = (0..(MAX_TIMELINE_S * f64::from(rate)) as usize / PAGE).map(|_| None).collect();
            (self.ready_pages, self.trash) = (0, None);
            self.chunk = Some(Chunk { position: 0, len: 0, frames: [[0.0; 2]; CHUNK] });
            self.worker = Worker::start(f64::from(rate), self.pages.len(), self.model.clone());
        }
        self.rate = rate;
        self.max_block = max_block.max(1);
        self.stems = vec![0.0; STEMS * 2 * self.max_block];
        self.residual = vec![0.0; 2 * self.max_block];
        let delay = ((MAX_DELAY_S * rate) as usize).max(MIN_DELAY).next_power_of_two();
        for line in &mut self.delays {
            *line = Delay { buffer: vec![0.0; delay], write: 0 };
        }
        for tool in &mut self.tools {
            tool.module.prepare(rate, self.max_block);
        }
        self.reset();
    }

    /// Clears the audio state. The captured timeline and its stems stay.
    fn reset(&mut self) {
        for line in &mut self.delays {
            line.buffer.fill(0.0);
        }
        (self.gate, self.active, self.err, self.reference) = (0.0, 0.0, 0.0, 0.0);
        if let Some((tool, stem)) = self.moving.take() {
            self.tools[tool].stem = stem;
        }
        self.flushed = 0;
        self.gains = self.gain_targets();
        for tool in &mut self.tools {
            tool.module.reset();
        }
    }

    fn set_param(&mut self, index: usize, value: f32) {
        let (Some(desc), Some(target)) = (self.table.get(index), self.targets.get(index)) else { return };
        if value.is_nan() {
            return;
        }
        let value = value.clamp(desc.min, desc.max);
        let on = value >= 0.5;
        self.values[index] = match *target {
            Target::Level(stem) => {
                self.level[stem] = 10.0f32.powf(value / 20.0);
                value
            }
            Target::Solo(stem) => {
                self.solo[stem] = on;
                f32::from(u8::from(on))
            }
            Target::Mute(stem) => {
                self.mute[stem] = on;
                f32::from(u8::from(on))
            }
            Target::ToolOn(tool) => {
                self.tools[tool].on = on;
                f32::from(u8::from(on))
            }
            Target::ToolStem(tool) => {
                let choice = value.round();
                let stem = self.tools[tool].moves.get(choice as usize).copied().unwrap_or(self.tools[tool].stem);
                // In use and playing: it moves once the stems have faded out. Otherwise at once.
                if self.max_block > 0 && self.tools[tool].on {
                    self.moving = (self.tools[tool].stem != stem).then_some((tool, stem));
                    self.flushed = 0;
                } else {
                    self.tools[tool].stem = stem;
                }
                choice
            }
            Target::Tool(tool, own) => {
                self.tools[tool].module.set_param(own, value);
                value
            }
        };
    }

    /// The longest chain of switched-on tools; every stem and the residual are padded to it.
    fn latency(&self) -> usize {
        (0..STEMS).map(|stem| self.chain_latency(stem)).max().unwrap_or(0)
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        // Before `prepare` there is nothing to work with: the input passes.
        if self.max_block == 0 {
            return;
        }
        self.poll();
        let n = left.len().min(right.len());
        for (l, r) in left[..n].chunks_mut(self.max_block).zip(right[..n].chunks_mut(self.max_block)) {
            self.block(l, r);
        }
    }

    fn set_transport(&mut self, playing: bool, sample_pos: i64) {
        self.playing = playing;
        self.position = sample_pos;
    }

    fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
        for tool in &mut self.tools {
            tool.module.set_offline(offline);
        }
    }

    fn set_zero_latency(&mut self, on: bool) {
        for tool in &mut self.tools {
            tool.module.set_zero_latency(on);
        }
    }

    fn view(&self, out: &mut [f32]) -> usize {
        let mut values = [0.0; VIEW_LEN];
        let seconds = |samples: u64| (samples as f64 / f64::from(self.rate.max(1.0))) as f32;
        if let Some(worker) = &self.worker {
            values[VIEW_STATE] = worker.shared.state.load(Acquire) as f32;
            values[VIEW_PROGRESS] = f32::from_bits(worker.shared.progress.load(Acquire));
            values[VIEW_CAPTURED_S] = seconds(worker.shared.captured.load(Acquire));
            values[VIEW_ERROR] = worker.shared.error.load(Acquire) as f32;
        }
        values[VIEW_READY_S] = seconds((self.ready_pages * PAGE) as u64);
        values[VIEW_ACTIVE] = self.active;
        let len = out.len().min(VIEW_LEN);
        out[..len].copy_from_slice(&values[..len]);
        len
    }
}
