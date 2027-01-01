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
//!
//! The latency is the longest chain of the tools that are switched on, and it is told in the
//! block in which a switch is written. A chain changes (a tool comes, goes, moves, or changes its
//! own latency) while its stem is heard unprocessed and in step: the stem fades out of the chain
//! as it was, every other path crosses over to the new latency, the chain as it will be runs in
//! unheard, and the stem fades into it. With the residual the unprocessed stem is the input,
//! later by the latency, so the output stays whole and in time all the way.
//!
//! `prepare` makes every tool (`TOOLS_ON_DEMAND` is off; on, the worker thread makes a tool when
//! it is first switched on, and its latency is told only then).

#![deny(unsafe_code)]

mod record;
mod reverb;
mod ring;
mod session;
mod store;
mod supply;
mod unmask;
mod worker;
mod pin;

/// The time the tools take in `process`, for the speed table's split of the module's own cost from
/// its tools' (`--features probe`; not in a build without it).
#[cfg(feature = "probe")]
#[doc(hidden)]
pub mod probe {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::Instant;
    static NANOS: AtomicU64 = AtomicU64::new(0);
    pub(crate) fn add(begun: Instant) {
        NANOS.fetch_add(begun.elapsed().as_nanos() as u64, Relaxed);
    }
    pub fn tool_nanos() -> u64 {
        NANOS.load(Relaxed)
    }
}

use olm_api::{Kind, Module, ParamDesc};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::{Acquire, Release};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use worker::{Arrival, Ask, Chunk, Make, Plan, ToolPlan, Update, Worker, ASK, CHUNK, FLOOR, MATCH, WARM_S};
use store::Mix;
pub use store::{holding_place, Place, HOLDING_PLACE_LIMIT, KEPT_FAILED, KEPT_NOTHING, KEPT_ON_DISK};
pub use worker::{ERROR_ENGINE, ERROR_MODEL_UNUSABLE, ERROR_NONE, ERROR_NO_MODEL, ERROR_STEM_NAMES, STATE_ANALYSING, STATE_CAPTURED, STATE_EMPTY, STATE_ERROR, STATE_READY};
pub use supply::Door;
pub use record::{Answer, Record};
pub use session::{FolderState, Storage, StorageView};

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
/// 1 while the plugin's sidechain reaches the module (the last block came with one), 0 without:
/// a tool whose Ext Key is the sidechain then goes by its own detector, and the page says so.
pub const VIEW_SIDECHAIN: usize = 6;
/// Seconds of the timeline whose stems came from disk and not from an analysis of this object:
/// read while it was prepared, or found by their content since. For the page ("restored").
pub const VIEW_RESTORED_S: usize = 7;
/// Whether what this object analysed is on disk: one of the `KEPT_*` values. `KEPT_FAILED` when a
/// write failed (no room, a folder that cannot be written): the stems are then in memory only.
pub const VIEW_KEPT: usize = 8;
/// Seconds of the timeline that played (or were rendered) without stems that were on disk: found
/// by their content only after their audio had gone by. For the page's warning.
pub const VIEW_MISSED_S: usize = 9;
pub const VIEW_LEN: usize = 10;

/// Stems of a page that came from disk and is not trusted yet are let in only where what plays
/// has been, for this many samples in a row, the audio they were made from to the bit.
const SAME_RUN: usize = 64;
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
/// The loudest sample the match detector takes as it is: 24 dB over full scale.
const LOUD: f32 = 16.0;
/// Longest tool chain latency that is still aligned: this time, and never fewer samples than
/// `MIN_DELAY`, because some tools are as late in samples at every rate. With every tool on one
/// stem at its latest setting the fixed tools need 0.37 s at 48 kHz.
const MAX_DELAY_S: f32 = 0.5;
const MIN_DELAY: usize = 1 << 15;
/// Whether a tool is made only when it is first switched on (the worker makes it), or in
/// `prepare`.
///
/// On, the owner's decision: an instance with every tool off holds 4 MB and not 36. The price
/// is when a switch's latency is told. A tool has no latency to tell until it is made, so the
/// figure moves when the tool is there and not in the block of the write: after the worker's
/// next look and the making (`LATENCY_SETTLE_WALL_MS`). Off, every tool is made in `prepare`
/// and the figure moves in the block of the write.
pub const TOOLS_ON_DEMAND: bool = true;

/// The longest a tool made on demand may take from the write of its switch to its latency
/// being told, in milliseconds on the clock. The plugin's conformance run allows a latency
/// change that long after a parameter write (`Options::latency_settle_wall_ms`), and this
/// crate's own test holds every tool to it.
///
/// How it is derived (measured on 5 December 2026 on ten cores at a machine load of about 20,
/// with `cargo run --example budget switch [rate]`, with and without `--release`). From the
/// write of a tool's switch to its latency being told the worker has to look (every 10 ms
/// while the host plays, every 100 ms once nothing was captured for 2 s) and make the tool.
/// Making takes 12 to 34 ms for every tool but the clipper, which takes 32 to 56 ms in a
/// release build (48 to 384 kHz) and 198 to 221 ms in an unoptimised one (44.1 to 96 kHz), the
/// build the kit's quick tier runs in: about 0.35 s in all on that machine when it is quiet.
/// It grows with how busy the machine is. At a load of 250 to 290, at which this plugin's
/// checks are often run and about fourteen times the load of the measurement, the clipper
/// would take about 3 s. The allowance is three times that.
///
/// It is no sharper at 2 s than at 10 s: the kit plays far faster than real time, so one of
/// its sessions is short on the clock, and inside the allowance every latency change passes,
/// whatever caused it.
pub const LATENCY_SETTLE_WALL_MS: f64 = 10_000.0;

/// How long a chain runs in, beyond the latency and one block, before it is heard again after a
/// change: what a tool needs to fade back in after it was cleared or after it changed its own
/// latency (the tools' own fades are 5 ms down and 5 ms up).
///
/// A tool that designs a filter on a thread of its own (`ToolSpec::warm`) is given `WARM_S`
/// instead, and is not cleared when it comes into a chain. Cleared, it asks for its filter
/// again and takes it the moment it comes, without what it was given before: the audio of that
/// time is lost, and when that is depends on the clock, not on the samples. Left as it is, what
/// it still holds has run out of it within `WARM_S`, a new filter is handed over without a gap,
/// and after a change of its latency it waits at most 0.5 s for one: all counted in samples, so
/// an offline render gets the same.
const RUN_IN_S: f32 = 0.05;

/// In an offline render the audio thread waits for the worker (a tool just switched on, pages on
/// their way from disk, the answers to its look-ups, room for what it captured) for as long as the
/// worker keeps ending its passes: a busy machine makes a render slower, never one without its
/// stems. Waits for a worker that ends none (`worker::wait_offline`: a disk that hangs) count
/// against this bound, one for the whole render from the start of its playback: such a worker
/// costs a render this once, and the rest plays without what did not come.
const OFFLINE_BUDGET: Duration = Duration::from_secs(5);

/// The render's waits in all, for a worker that works but never delivers what is waited for.
const OFFLINE_MOST: Duration = Duration::from_secs(60);

/// One tool of a stem's chain.
struct Tool {
    /// The stem whose chain it is in, or would be in.
    stem: usize,
    /// The stem its parameter names; `stem` follows once that can be done unheard.
    want: usize,
    /// The stems its Stem parameter offers, in the order of the choice; empty: it stays.
    moves: &'static [usize],
    /// Its switch.
    on: bool,
    /// It runs in the chain of `stem`: switched on, made and taken in.
    live: bool,
    /// The worker was asked for it and it is not here yet.
    ordered: bool,
    /// One of its parameters moved while it was on order: all are set again when it comes.
    stale: bool,
    /// Its state holds no audio: it was just made or reset.
    clean: bool,
    /// The latency it told when its chain was last started: the chain is in step for that one.
    told: usize,
    /// It has a key input, and what its external key is: 0 the plugin's sidechain, then the stems.
    keyed: bool,
    key: usize,
    /// It is given no key when its key is the stem it is on.
    not_by_itself: bool,
    /// Without the plugin's sidechain it is handed its own stem as its key (`ToolSpec::own_key`).
    own_key: bool,
    /// It is a send: its stem does not pass through it. It is given what the stem gives out,
    /// after the stem's tools and level, and what it returns is added to the sum.
    send: bool,
    /// How far a send's return is in: it fades in and out with the send's switch.
    back: f32,
    /// The tool itself, once it is switched on for the first time since `prepare`.
    module: Option<Box<dyn Module>>,
}

impl Tool {
    /// Its place in the chains is not what its switch and its stem ask for. A send is in no
    /// chain: it comes and goes with a fade of its return alone.
    fn differs(&self) -> bool {
        let wanted = self.on && self.module.is_some();
        !self.send && (wanted != self.live || (wanted && self.want != self.stem))
    }

    /// A tool takes up a setting of its own while it runs, and tells the latency of it then.
    /// One that is switched on and in no chain yet does not run: cleared, it tells the latency
    /// of its settings at once, so that the figure moves in the block of the write (its switch,
    /// or a parameter of its own while it waits for its chain) and not when it has run.
    fn take_up(&mut self) {
        if let (true, false, Some(module)) = (self.on, self.live, &mut self.module) {
            module.reset();
            self.clean = true;
        }
    }
}

/// Where a stem is in a change of its chain.
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    /// Its chain is heard.
    Steady,
    /// Its chain as it was still runs and is heard, at the time it had, and fades into the stem
    /// unprocessed (how far: 0 to 1). At 1 the chain is free to change.
    Leaving(f32),
    /// Only the unprocessed stem is heard, while its chain runs in.
    Warming,
    /// The unprocessed stem fades into its chain (how far: 0 to 1).
    Entering(f32),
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
    /// What a tool's external key is: the plugin's sidechain or a stem.
    ToolKey(usize),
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
    /// How the tool is made when it is switched on ...
    make: Option<Make>,
    /// ... or the tool itself, given whole (the tests' tools): it is there from the start and stays.
    whole: Option<Box<dyn Module>>,
    /// Its place in the stem's chain, whatever its place in the parameter table: a stem's tools
    /// run from the lowest to the highest, tools of one place in the order of the list.
    place: u8,
    /// The tool's parameters, by id, that a stem does not offer: they keep their value.
    held: fn(&str) -> bool,
    /// Values other than the tool's own defaults, by id, set once: the default of a parameter
    /// that is offered, the fixed value of one that is held.
    preset: &'static [(&'static str, f32)],
    /// Choices of the tool, by id, that a stem offers only up to this one.
    top: &'static [(&'static str, usize)],
    /// The tool has a key input (`Module::process_keyed`): it gets an Ext Key choice.
    keyed: bool,
    /// The tool is silent until a thread of its own has designed its filters: it is run on
    /// silence when it is made, so that it arrives ready and its stem does not drop out.
    warm: bool,
    /// Parameters of the tool, by id, that came when the table already ended with later tools:
    /// they follow the block of the tool `late_after`, which was the last one then.
    late: fn(&str) -> bool,
    late_after: usize,
    /// The tool is given no key when its Ext Key names the stem it is on.
    not_by_itself: bool,
    /// The tool takes its key as given: without one it would hear silence and do nothing. When
    /// its Ext Key is the plugin's sidechain and there is none, it is handed its own stem, so
    /// that it goes by its own detector, as the other tools do by themselves.
    own_key: bool,
    /// The tool is a send of its stem, not a part of its chain.
    send: bool,
}

impl ToolSpec {
    fn new(place: u8, stem: usize, id: &str, name: &str, make: Make) -> Self {
        Self { stem, moves: &[], id: id.into(), name: name.into(), make: Some(make), whole: None, place, held: |_| false, preset: &[], top: &[], keyed: false, warm: false, late: |_| false, late_after: usize::MAX, not_by_itself: false, own_key: false, send: false }
    }
}

/// The places of a stem's chain: the tools that correct the spectrum, then the dynamics tools,
/// then the tools that add colour, then the clipper, which has the last word on the stem's peaks.
const CORRECTION: u8 = 10;
const DYNAMICS: u8 = 20;
const COLOUR: u8 = 30;
const PEAKS: u8 = 40;

/// The stem clipper starts with its Output Ceiling off: the master's limiters follow the stems,
/// each band's ceiling still clips, and the ceiling stage oversamples whatever passes, so with it
/// on a clipper that clips nothing would not return its input.
const DRUM_CLIPPER: &[(&str, f32)] = &[("outCeilingOn", 0.0)];

/// The bands the DynEQ and the PrecisionEQ offer on a stem, of the 32 they have: the main DynEQ
/// and PrecisionEQ of the chain keep all of them for the whole mix. A released parameter cannot be
/// taken back and a missing one can be appended, so this starts small.
const EQ_BANDS: usize = 8;

/// The band an EQ parameter belongs to ("b12Freq" is of band 12), if it is a band's.
fn band(id: &str) -> Option<usize> {
    let digits: String = id.strip_prefix('b')?.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// What the DynEQ does not offer on a stem: the bands above `EQ_BANDS`.
fn dyn_eq_held(id: &str) -> bool {
    band(id).is_some_and(|band| band > EQ_BANDS)
}

/// The PrecisionEQ on a stem is the linear-phase one. Held: the bands above `EQ_BANDS`; the
/// processing mode, at Linear Phase; what only its other modes use (the transient / tonal split,
/// which runs in Zero Latency mode alone, the mix crossover, the phase steps, the 117-bit
/// recursion, the 2x oversampling); and what a stem has otherwise or does not need (input trim,
/// width, side level, balance, drive, polarity, bypass: the stem has a level and the tool a switch).
fn precision_eq_held(id: &str) -> bool {
    band(id).is_some_and(|band| band > EQ_BANDS)
        || id.contains("Split")
        || id.starts_with("split")
        || matches!(id, "processingMode" | "mixCrossover" | "digitalPlus" | "ultraPrecision" | "oversample2x" | "inputGain" | "stereoWidth" | "sideGain" | "outputPan" | "drive" | "polarity" | "bypass")
}
const PRECISION_EQ: &[(&str, f32)] = &[("processingMode", 1.0)];

/// The Suppressor on a stem starts with its Floor at -60 dB, the owner's choice by ear and by
/// measure: with Unmask at full Depth the rest loses about 11 dB under a singer with the Floor
/// at -80 dB, and about 5 dB, almost nothing of it above 4 kHz, at -60 dB. The chain's
/// Suppressor keeps its own -80 dB.
const SUPPRESSOR: &[(&str, f32)] = &[("floor", -60.0)];

/// The Suppressor works on the vocals or on the rest, never on the drums: it smears transients.
const SUPPRESSOR_STEMS: [usize; 2] = [VOCALS, OTHER];

/// The highest oversampling the stem clipper offers: 8x, the third of 1x, 4x, 8x, 16x, 32x, 64x.
/// The clipper holds memory for the highest oversampling it can be asked for, and that is most
/// of what it holds: 6.5 MB at 48 kHz for 8x against 36 MB for 64x. On one stem 8x already costs
/// more than every other tool together; the OpenClip module keeps all six for the whole mix.
const CLIPPER_TOP_OVERSAMPLING: usize = 2;

/// The Overtone Generator starts gentle on a stem, because overtones bring out what the
/// separation left wrong: only the instrument's own range makes overtones, so bleed and artefacts
/// outside it make none (500 Hz is the lowest the source high cut goes), and the vocals get 6 dB
/// less than the tool's own amounts.
const BASS_OVERTONES: &[(&str, f32)] = &[("srcHigh", 500.0)];
const DRUM_OVERTONES: &[(&str, f32)] = &[("srcHigh", 500.0)];
const VOCAL_OVERTONES: &[(&str, f32)] = &[("srcLow", 800.0), ("srcHigh", 4000.0), ("h2", -36.0), ("h3", -46.0)];

const ANY_STEM: [usize; STEMS] = [VOCALS, DRUMS, BASS, OTHER];

/// What a tool's external key can be. The tool's own Key Source still says whether its detector
/// listens to its own stem (Internal) or to this (External).
const KEY_LABELS: [&str; 1 + STEMS] = ["Sidechain", "Vocals", "Drums", "Bass", "Other"];
/// The tools before this one had their place in the parameter table before keys came: their Ext
/// Key choices follow the block of the tool before it. From this tool on, a keyed tool has its
/// Ext Key choice in its own block.
const FIRST_WITH_OWN_KEY: usize = 10;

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
/// Energy and the multiband clipper. An Overtone Generator each for bass, drums and vocals. One
/// Suppressor for the vocals or the rest, one DynEQ and one linear-phase PrecisionEQ for any stem.
/// A stem's chain runs by `place`: Suppressor, DynEQ, PrecisionEQ, dynamics, overtones, Punch &
/// Energy, the clipper.
/// The multiband and the clipper split their bands with the linear-phase crossover: a stem has
/// to add up with the others and the residual, which a turned phase would spoil.
/// Nothing is made here: each entry says how its tool is made when it is switched on.
fn fixed_tools() -> Vec<ToolSpec> {
    let multiband: Make = || {
        let mut multiband = multiband::Multiband::default();
        multiband.set_linear_phase(true);
        Box::new(multiband)
    };
    let clipper: Make = || {
        let mut clipper = clip_bands::ClipBands::default();
        clipper.set_top_oversampling(CLIPPER_TOP_OVERSAMPLING);
        clipper.set_linear_phase(true);
        Box::new(clipper)
    };
    let overtones: Make = || Box::<harmonics::Harmonics>::default();
    vec![
        ToolSpec { keyed: true, own_key: true, ..ToolSpec::new(DYNAMICS, VOCALS, "voxComp", "VComp", || Box::<comp_dual::CompDual>::default()) },
        ToolSpec::new(DYNAMICS, VOCALS, "voxSone", "VSone", || Box::<comp_sone::DualSone>::default()),
        ToolSpec::new(DYNAMICS, DRUMS, "drumSone", "DSone", || Box::<comp_sone::DualSone>::default()),
        ToolSpec { keyed: true, ..ToolSpec::new(DYNAMICS, DRUMS, "drumRestore", "DRest", || Box::<dyn_decompress::Decompressor>::default()) },
        ToolSpec { keyed: true, moves: &ANY_STEM, ..ToolSpec::new(DYNAMICS, DRUMS, "mband", "MB", multiband) },
        ToolSpec::new(COLOUR + 1, DRUMS, "drumPunch", "DPunch", || Box::<shaper::Shaper>::default()),
        ToolSpec { held: clipper_held, preset: DRUM_CLIPPER, top: &[("oversampling", CLIPPER_TOP_OVERSAMPLING)], ..ToolSpec::new(PEAKS, DRUMS, "drumClip", "DClip", clipper) },
        ToolSpec { preset: BASS_OVERTONES, ..ToolSpec::new(COLOUR, BASS, "bassOver", "BOver", overtones) },
        ToolSpec { preset: DRUM_OVERTONES, ..ToolSpec::new(COLOUR, DRUMS, "drumOver", "DOver", overtones) },
        ToolSpec { preset: VOCAL_OVERTONES, ..ToolSpec::new(COLOUR, VOCALS, "voxOver", "VOver", overtones) },
        // One each, on the stem its parameter names; in a chain they come first, in this order.
        // The Suppressor with Unmask. Its own stem as its key would have the stem turn itself down
        // wherever it sounds (Unmask), or look for its resonances in its own copy, which it does
        // without a key: so it is given none then.
        ToolSpec { keyed: true, not_by_itself: true, late: |id| id == "unmask", late_after: 12, moves: &SUPPRESSOR_STEMS, preset: SUPPRESSOR, ..ToolSpec::new(CORRECTION, VOCALS, "supp", "Supp", || Box::<unmask::StemSuppressor>::default()) },
        ToolSpec { keyed: true, moves: &ANY_STEM, held: dyn_eq_held, ..ToolSpec::new(CORRECTION + 1, BASS, "deq", "DEQ", || Box::<eq_dynamic::DynamicEq>::default()) },
        ToolSpec { warm: true, moves: &ANY_STEM, held: precision_eq_held, preset: PRECISION_EQ, ..ToolSpec::new(CORRECTION + 2, VOCALS, "peq", "PEQ", || Box::<eq_parametric::ParametricEq>::default()) },
        // A touch of space on the vocals alone: a send, off as it comes.
        ToolSpec { send: true, ..ToolSpec::new(PEAKS + 10, VOCALS, "voxVerb", "VVerb", || Box::<reverb::VocalReverb>::default()) },
    ]
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

const STEM_LABELS: [&str; STEMS] = ["Vocals", "Drums", "Bass", "Other"];

/// The parameter table for a list of tools: level, solo and mute per stem, then per tool its On
/// switch, its stem if it can move, and those of its own parameters a stem offers, under the
/// tool's prefixes. To read a tool's own parameters the tool is made once and dropped again.
fn table(tools: &[ToolSpec]) -> Layout {
    let (mut descs, mut targets, mut params) = (Vec::new(), Vec::new(), vec![Vec::new(); tools.len()]);
    for (stem, (id, name)) in STEM_NAMES.into_iter().zip(STEM_LABELS).enumerate() {
        descs.push(ParamDesc::new(leak(format!("{id}Level")), leak(format!("{name} Level")), -24.0, 12.0, 0.0, Kind::Db));
        descs.push(ParamDesc::toggle(leak(format!("{id}Solo")), leak(format!("{name} Solo")), false));
        descs.push(ParamDesc::toggle(leak(format!("{id}Mute")), leak(format!("{name} Mute")), false));
        targets.extend([Target::Level(stem), Target::Solo(stem), Target::Mute(stem)]);
    }
    let ext_key = |descs: &mut Vec<ParamDesc>, targets: &mut Vec<Target>, tool: usize| {
        let (id, name) = (&tools[tool].id, &tools[tool].name);
        descs.push(ParamDesc::choice(leak(format!("{id}ExtKey")), leak(format!("{name} Ext Key")), &KEY_LABELS, 0));
        targets.push(Target::ToolKey(tool));
    };
    // One of a tool's own parameters, under the tool's prefixes.
    let offer = |descs: &mut Vec<ParamDesc>, targets: &mut Vec<Target>, params: &mut Vec<Vec<(usize, usize)>>, tool: usize, index: usize, desc: &ParamDesc| {
        let spec = &tools[tool];
        // The tool's id in camel case behind the prefix: "threshold1" and "b1.comp.on" become
        // "Threshold1" and "B1CompOn".
        let own: String = desc.id.split('.').flat_map(|part| part.chars().take(1).map(|c| c.to_ascii_uppercase()).chain(part.chars().skip(1))).collect();
        let default = spec.preset.iter().find(|(preset, _)| *preset == desc.id).map_or(desc.default, |(_, value)| value.clamp(desc.min, desc.max));
        params[tool].push((descs.len(), index));
        let mut offered = ParamDesc { id: leak(format!("{}{own}", spec.id)), name: leak(format!("{} {}", spec.name, desc.name)), default, ..*desc };
        // A choice a stem offers only in part ends at its highest choice here.
        if let (Some((_, top)), Kind::Choice(labels)) = (spec.top.iter().find(|(id, _)| desc.id == *id), offered.kind) {
            let labels = &labels[..labels.len().min(top + 1)];
            (offered.kind, offered.max, offered.steps) = (Kind::Choice(labels), (labels.len() - 1) as f32, labels.len() as u32);
        }
        descs.push(offered);
        targets.push(Target::Tool(tool, index));
    };
    let mut own: Vec<&'static [ParamDesc]> = Vec::new();
    let late_keys = |descs: &mut Vec<ParamDesc>, targets: &mut Vec<Target>| {
        for tool in (0..tools.len().min(FIRST_WITH_OWN_KEY)).filter(|tool| tools[*tool].keyed) {
            ext_key(descs, targets, tool);
        }
    };
    for (tool, spec) in tools.iter().enumerate() {
        if tool == FIRST_WITH_OWN_KEY {
            late_keys(&mut descs, &mut targets);
        }
        let (id, name) = (&spec.id, &spec.name);
        descs.push(ParamDesc::toggle(leak(format!("{id}On")), leak(format!("{name} On")), false));
        targets.push(Target::ToolOn(tool));
        if !spec.moves.is_empty() {
            let labels: Vec<&str> = spec.moves.iter().map(|stem| STEM_LABELS[*stem]).collect();
            let start = spec.moves.iter().position(|stem| *stem == spec.stem).unwrap_or(0);
            descs.push(ParamDesc::choice(leak(format!("{id}Stem")), leak(format!("{name} Stem")), labels.leak(), start));
            targets.push(Target::ToolStem(tool));
        }
        if spec.keyed && tool >= FIRST_WITH_OWN_KEY {
            ext_key(&mut descs, &mut targets, tool);
        }
        let own_params = match (&spec.whole, spec.make) {
            (Some(module), _) => module.params(),
            (None, Some(make)) => make().params(),
            (None, None) => &[],
        };
        own.push(own_params);
        for (index, desc) in own_params.iter().enumerate().filter(|(_, desc)| !(spec.held)(desc.id) && !(spec.late)(desc.id)) {
            offer(&mut descs, &mut targets, &mut params, tool, index, desc);
        }
        // What earlier tools got when this tool's block was the end of the table.
        for (earlier, spec) in tools.iter().enumerate().filter(|(_, spec)| spec.late_after == tool) {
            for (index, desc) in own[earlier].iter().enumerate().filter(|(_, desc)| (spec.late)(desc.id) && !(spec.held)(desc.id)) {
                offer(&mut descs, &mut targets, &mut params, earlier, index, desc);
            }
        }
    }
    if tools.len() <= FIRST_WITH_OWN_KEY {
        late_keys(&mut descs, &mut targets);
    }
    Layout { descs, targets, params }
}

/// The parameter table of a list of tools, and for each tool which of the table's parameters
/// are its own: (index in the table, the tool's own index).
struct Layout {
    descs: Vec<ParamDesc>,
    targets: Vec<Target>,
    params: Vec<Vec<(usize, usize)>>,
}

/// The fixed tools' table, made once for the process.
static FIXED: LazyLock<Layout> = LazyLock::new(|| table(&fixed_tools()));

/// A delay; with 0 samples it returns its input bit for bit. A new delay is faded in from the
/// old one, so a change of latency is a short crossfade between two times and not a step.
#[derive(Default)]
struct Delay {
    buffer: Vec<f32>,
    write: usize,
    /// The delay in use and the one it is fading from; `None` until the first block after a clear.
    now: Option<usize>,
    from: usize,
    /// 1 when only `now` is heard.
    blend: f32,
    /// How many of the samples written last are known to be +0 (at most the ring's length).
    zeros: usize,
}

impl Delay {
    fn process(&mut self, samples: &mut [f32], delay: usize, step: f32) {
        let mask = self.buffer.len().wrapping_sub(1);
        if self.buffer.is_empty() || delay > mask {
            return;
        }
        self.zeros = 0;
        match self.now {
            // A new delay waits for a crossfade that is still running, so two changes in a row
            // are two crossfades and never a step.
            Some(now) if now != delay && self.blend >= 1.0 => (self.from, self.blend, self.now) = (now, 0.0, Some(delay)),
            Some(_) => {}
            None => (self.blend, self.now) = (1.0, Some(delay)),
        }
        let now = self.now.unwrap_or(delay);
        let mut rest = samples;
        // A crossfade sample by sample, until only `now` is heard.
        while self.blend < 1.0 {
            let Some((sample, tail)) = rest.split_first_mut() else { return };
            self.buffer[self.write & mask] = *sample;
            let late = self.buffer[self.write.wrapping_sub(now) & mask];
            self.blend = (self.blend + step).min(1.0);
            let old = self.buffer[self.write.wrapping_sub(self.from) & mask];
            *sample = cross(old, late, self.blend);
            self.write = self.write.wrapping_add(1);
            rest = tail;
        }
        // Then the block goes into the ring whole, and comes out `now` samples late: a sample
        // read is one written before it or in this block, never one this block overwrote,
        // because the block and the delay fit in the ring together.
        let (n, len) = (rest.len(), self.buffer.len());
        if n + now > len {
            for sample in rest {
                self.buffer[self.write & mask] = *sample;
                *sample = self.buffer[self.write.wrapping_sub(now) & mask];
                self.write = self.write.wrapping_add(1);
            }
            return;
        }
        let at = self.write & mask;
        let first = (len - at).min(n);
        self.buffer[at..at + first].copy_from_slice(&rest[..first]);
        self.buffer[..n - first].copy_from_slice(&rest[first..]);
        // With no delay the block is its own output.
        if now > 0 {
            let at = self.write.wrapping_sub(now) & mask;
            let first = (len - at).min(n);
            rest[..first].copy_from_slice(&self.buffer[at..at + first]);
            rest[first..].copy_from_slice(&self.buffer[..n - first]);
        }
        self.write = self.write.wrapping_add(n);
    }

    /// Empties the line; the next delay asked for applies from its first sample.
    fn clear(&mut self) {
        self.buffer.fill(0.0);
        self.now = None;
        self.zeros = self.buffer.len();
    }

    /// `process` of a block that is all +0, which the line then knows of.
    fn process_silent(&mut self, samples: &mut [f32], delay: usize, step: f32) {
        let zeros = self.zeros;
        self.process(samples, delay, step);
        if delay < self.buffer.len() {
            self.zeros = (zeros + samples.len()).min(self.buffer.len());
        }
    }

    /// Whether a block of +0 at this delay would come out as +0 and change nothing but the ring:
    /// no crossfade, and every sample it reads written as +0.
    fn rests(&self, delay: usize) -> bool {
        delay < self.buffer.len() && self.now == Some(delay) && self.blend >= 1.0 && self.zeros >= delay
    }

    /// `process` of a block of `n` samples of +0 where `rests` holds: the samples are left as they
    /// are (+0) and the ring takes in the zeros.
    fn rest(&mut self, n: usize) {
        let len = self.buffer.len();
        let at = self.write & (len - 1);
        let first = (len - at).min(n);
        self.buffer[at..at + first].fill(0.0);
        self.buffer[..(n - first).min(len)].fill(0.0);
        self.write = self.write.wrapping_add(n);
        self.zeros = (self.zeros + n).min(len);
    }
}

/// One stem as the timeline has it, from position `from` on: zero where the timeline has none,
/// before its start and while the host does not play.
/// The audio that the lent pages at these places were made from; not a number where a page is
/// not lent, or there is none.
fn read_mix(lent: &[Option<Mix>], from: Option<i64>, left: &mut [f32], right: &mut [f32]) -> bool {
    left.fill(f32::NAN);
    right.fill(f32::NAN);
    let Some(from) = from else { return false };
    let mut any = false;
    let n = left.len().min(right.len());
    let mut done = usize::try_from(-from).unwrap_or(0).min(n);
    while done < n {
        let Some(at) = from.checked_add(done as i64).and_then(|at| usize::try_from(at).ok()) else { return any };
        let (offset, run) = (at % PAGE, (PAGE - at % PAGE).min(n - done));
        if let Some(mix) = lent.get(at / PAGE).and_then(|slot| slot.as_deref()) {
            for (k, frame) in mix[offset..offset + run].iter().enumerate() {
                (left[done + k], right[done + k]) = (frame[0], frame[1]);
            }
            any = true;
        }
        done += run;
    }
    any
}

/// One stem at these places of the timeline, zero where there is no page. With `not_lent`, also
/// zero where the page is one of those.
fn read_stem(pages: &[Option<Page>], not_lent: Option<&[Option<Mix>]>, stem: usize, from: Option<i64>, left: &mut [f32], right: &mut [f32]) -> bool {
    left.fill(0.0);
    right.fill(0.0);
    let Some(from) = from else { return false };
    let mut any = false;
    let n = left.len().min(right.len());
    let mut done = usize::try_from(-from).unwrap_or(0).min(n);
    while done < n {
        // Past the last position there is, nothing: the sum must not wrap round to a page.
        let Some(at) = from.checked_add(done as i64).and_then(|at| usize::try_from(at).ok()) else { return any };
        let (offset, run) = (at % PAGE, (PAGE - at % PAGE).min(n - done));
        let lent = not_lent.is_some_and(|lent| lent.get(at / PAGE).is_some_and(Option::is_some));
        if let Some(page) = pages.get(at / PAGE).and_then(|slot| slot.as_deref()).filter(|_| !lent) {
            left[done..done + run].copy_from_slice(&page[stem * 2 * PAGE + offset..][..run]);
            right[done..done + run].copy_from_slice(&page[(stem * 2 + 1) * PAGE + offset..][..run]);
            any = true;
        }
        done += run;
    }
    any
}

/// `a + b` with `a` as the first operand of the machine add, so that where both are NaN the
/// result is `a`'s NaN. To the compiler `+` is commutative, and which NaN a build keeps is then
/// its own choice, site by site. The adds of the module's own audio path that can meet two NaNs
/// (`cross`, `sum`, `send_add`) take the order of 813660a's release build through this, which
/// no change of the code around them can move.
#[inline(always)]
#[allow(unsafe_code)]
fn add_first(a: f32, b: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        let mut r = a;
        // SAFETY: one SSE scalar add on registers (SSE is part of every x86_64 target); no
        // memory or stack touched.
        unsafe { core::arch::asm!("addss {r}, {b}", r = inout(xmm_reg) r, b = in(xmm_reg) b, options(pure, nomem, nostack)) };
        r
    }
    #[cfg(target_arch = "aarch64")]
    {
        let r: f32;
        // SAFETY: one scalar add on registers; no memory or stack touched.
        unsafe { core::arch::asm!("fadd {r:s}, {a:s}, {b:s}", r = lateout(vreg) r, a = in(vreg) a, b = in(vreg) b, options(pure, nomem, nostack)) };
        r
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        a + b
    }
}

/// A delay line's crossfade, `old + (late - old) * blend`. Both can be NaN (a tool's output);
/// 813660a's x86_64 build has the product first in that add, its aarch64 build `old`, the order
/// this build gives too.
#[inline(always)]
fn cross(old: f32, late: f32, blend: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        add_first((late - old) * blend, old)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        old + (late - old) * blend
    }
}

/// A send's return added to the output, `out + send`. Both can be NaN: 813660a's x86_64 build
/// has the send first, its aarch64 build the output.
#[inline(always)]
fn send_add(out: f32, send: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        add_first(send, out)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        add_first(out, send)
    }
}

/// One channel of the output, `(((s0 + s1) + s2) + s3) + residual` per sample. Two terms can be
/// NaN, and 813660a's x86_64 build adds them in two orders: four samples at a time with each new
/// term first, and the last one to four samples of the block one by one with the sum so far
/// first. The aarch64 build adds every sample as written, the order this build gives too.
fn sum(out: &mut [f32], s0: &[f32], s1: &[f32], s2: &[f32], s3: &[f32], residual: &[f32]) {
    let n = out.len();
    let (s0, s1, s2, s3, residual) = (&s0[..n], &s1[..n], &s2[..n], &s3[..n], &residual[..n]);
    #[cfg(target_arch = "x86_64")]
    {
        let body = if n > 4 { n - (n - 1) % 4 - 1 } else { 0 };
        sum4(&mut out[..body], s0, s1, s2, s3, residual);
        for (i, out) in out.iter_mut().enumerate().skip(body) {
            *out = add_first(add_first(add_first(add_first(s0[i], s1[i]), s2[i]), s3[i]), residual[i]);
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    for (i, out) in out.iter_mut().enumerate() {
        *out = (((s0[i] + s1[i]) + s2[i]) + s3[i]) + residual[i];
    }
}

/// `sum` four samples at a time, each new term the first operand: `residual + (s3 + (s2 + (s1 +
/// s0)))` per lane. `out` holds a multiple of four samples, the others at least as many.
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
fn sum4(out: &mut [f32], s0: &[f32], s1: &[f32], s2: &[f32], s3: &[f32], residual: &[f32]) {
    use core::arch::x86_64::{_mm_loadu_ps, _mm_storeu_ps};
    for i in (0..out.len()).step_by(4) {
        let (o, a, b, c, d, e) = (&mut out[i..i + 4], &s0[i..i + 4], &s1[i..i + 4], &s2[i..i + 4], &s3[i..i + 4], &residual[i..i + 4]);
        // SAFETY: each slice holds the four floats read or written (the indexing above checks
        // it); SSE is part of every x86_64 target; the adds touch registers only.
        unsafe {
            let (a, b, c, d, mut e) = (_mm_loadu_ps(a.as_ptr()), _mm_loadu_ps(b.as_ptr()), _mm_loadu_ps(c.as_ptr()), _mm_loadu_ps(d.as_ptr()), _mm_loadu_ps(e.as_ptr()));
            core::arch::asm!(
                "addps {b}, {a}",
                "addps {c}, {b}",
                "addps {d}, {c}",
                "addps {e}, {d}",
                a = in(xmm_reg) a,
                b = inout(xmm_reg) b => _,
                c = inout(xmm_reg) c => _,
                d = inout(xmm_reg) d => _,
                e = inout(xmm_reg) e,
                options(pure, nomem, nostack),
            );
            _mm_storeu_ps(o.as_mut_ptr(), e);
        }
    }
}

/// Moves `gain` towards `target` and applies it; at a settled gain of 1 it does nothing.
fn fade(samples: &mut [f32], mut gain: f32, target: f32, step: f32) -> f32 {
    if gain == target && target == 1.0 {
        return gain;
    }
    // Settled: `target - gain` is +0 and `gain + 0` is `gain` (but for a gain of -0, which then
    // becomes +0, so that one takes the loop below).
    if gain == target && (gain != 0.0 || gain.is_sign_positive()) {
        for sample in samples {
            *sample *= gain;
        }
        return gain;
    }
    for sample in samples {
        gain += (target - gain).clamp(-step, step);
        *sample *= gain;
    }
    gain
}

pub struct StemMaster {
    table: &'static [ParamDesc],
    targets: &'static [Target],
    values: Vec<f32>,
    tools: Vec<Tool>,
    /// The tools in the order they run (`ToolSpec::place`).
    chain: Vec<usize>,
    /// How the tools are made, shared with the worker.
    plan: Arc<Plan>,
    /// Counts `prepare`s, so a tool ordered before one is not taken in after it.
    generation: u32,
    /// A tool that came for nothing, on its way back to the worker: the audio thread never frees.
    scrap: Option<Box<dyn Module>>,
    /// Where each stem is in a change of its chain.
    phase: [Phase; STEMS],
    /// The padding behind each stem's chain. It is kept while the stem leaves the chain.
    pad: [usize; STEMS],
    /// Samples each stem's chain has run since it was last changed, and how many it has to have
    /// run, beyond the latency, before it is heard: what is behind its padding from before the
    /// change is not the stem at the right time.
    since: [usize; STEMS],
    margin: [usize; STEMS],
    /// A block was processed since the audio state was last cleared, so a chain that changes
    /// is heard changing.
    running: bool,
    zero_latency: bool,
    /// Per stem: the level as a factor, solo, mute.
    level: [f32; STEMS],
    solo: [bool; STEMS],
    mute: [bool; STEMS],
    /// The gain in use now, per stem and then for the residual.
    gains: [f32; STEMS + 1],
    rate: f32,
    max_block: usize,
    model: Option<PathBuf>,
    /// The installed models (`set_checked_models`): the one in use is found where it is installed,
    /// and loaded from its checked bytes only. Empty: `model` is a file named by `set_model`.
    checked: &'static [model_install::Model],
    worker: Option<Worker>,
    /// Where `supply` reaches the worker from other threads (`door`).
    door: Door,
    /// Stems by timeline page; `None` where nothing is analysed.
    pages: Vec<Option<Page>>,
    ready_pages: usize,
    /// A replaced page the worker has not taken back yet (the audio thread never frees).
    trash: Option<Page>,
    /// The audio each page from disk was made from, while the page is lent and not trusted
    /// (`Update::Lend`); one that is done with, on its way back to the worker; and that audio
    /// for the block at hand, not a number where no page is lent.
    lent: Vec<Option<Mix>>,
    /// Per page, how the audio began the last time its start played (`store::start_key`; 0: not
    /// yet): a page analysed or trusted here was made from that audio.
    starts: Vec<u64>,
    /// What is left of this render's time to wait for the worker (`OFFLINE_BUDGET`).
    wait_left: Duration,
    /// What is left of this render's waits in all (`OFFLINE_MOST`).
    most_left: Duration,
    /// What this render's waits came to, and when it began (offline only): `render_waits`.
    waits: worker::Waits,
    render_begun: Option<Instant>,
    mix_scrap: Option<Mix>,
    proof: Vec<f32>,
    /// How many samples in a row were, to the bit, the audio a lent page was made from.
    same: usize,
    /// A page that must be looked up by how it begins and started in the last frames of the
    /// buffer before (fewer than `store::PREFIX`): its place and those frames.
    tail: Option<(usize, usize, [[f32; 2]; store::PREFIX])>,
    playing: bool,
    position: i64,
    offline: bool,
    chunk: Option<Chunk>,
    /// Scratch, `max_block` each: the stems (stem, channel) and the residual (channel).
    stems: Vec<f32>,
    residual: Vec<f32>,
    /// Scratch, `max_block` per channel: the key of the tool that is running.
    key: Vec<f32>,
    /// The plugin's sidechain as it came in, kept as long as the padding delays, so that a tool
    /// further down a chain reads it as late as its stem; and where the next sample goes.
    side: [Vec<f32>; 2],
    side_at: usize,
    /// One per stem channel, then one per residual channel.
    delays: [Delay; STEMS * 2 + 2],
    /// One per stem channel: the stem as it goes into its tools, kept as late as the module. With
    /// the residual it is the input, so a stem is heard from here while its chain changes.
    raws: [Delay; STEMS * 2],
    /// Scratch, `max_block` per channel: one stem out of `raws`.
    raw: Vec<f32>,
    gate: f32,
    /// The gate in the last block that had stems, for the editor.
    active: f32,
    /// The last block came with the plugin's sidechain.
    sidechained: bool,
    /// Where the stems are kept and what the session says of it (`Storage`), and how many pages
    /// were read from there while preparing.
    shelf: Arc<session::Shelf>,
    restored_pages: usize,
    /// The session's listener stays while this lives.
    on_load: Option<Box<dyn std::any::Any + Send>>,
    err: f32,
    reference: f32,
}

impl Default for StemMaster {
    fn default() -> Self {
        Self::build(fixed_tools(), &FIXED)
    }
}

impl StemMaster {
    fn build(tools: Vec<ToolSpec>, layout: &'static Layout) -> Self {
        let mut chain: Vec<usize> = (0..tools.len()).collect();
        chain.sort_by_key(|tool| tools[*tool].place);
        let plan = Plan {
            tools: tools.iter().zip(&layout.params).map(|(spec, params)| ToolPlan { make: spec.make, preset: spec.preset, params: params.clone(), warm: spec.warm }).collect(),
            values: layout.descs.iter().map(|desc| AtomicU32::new(desc.default.to_bits())).collect(),
            block: AtomicUsize::new(0),
            offline: AtomicBool::new(false),
            zero_latency: AtomicBool::new(false),
        };
        let tool = |spec: ToolSpec| {
            let stem = spec.stem.min(STEMS - 1);
            Tool { stem, want: stem, moves: spec.moves, on: false, live: false, ordered: false, stale: false, clean: true, told: 0, keyed: spec.keyed, key: 0, not_by_itself: spec.not_by_itself, own_key: spec.own_key, send: spec.send, back: 0.0, module: spec.whole }
        };
        Self {
            table: &layout.descs,
            targets: &layout.targets,
            values: layout.descs.iter().map(|desc| desc.default).collect(),
            tools: tools.into_iter().map(tool).collect(),
            chain,
            plan: Arc::new(plan),
            generation: 0,
            scrap: None,
            phase: [Phase::Steady; STEMS],
            pad: [0; STEMS],
            since: [usize::MAX; STEMS],
            margin: [0; STEMS],
            running: false,
            zero_latency: false,
            level: [1.0; STEMS],
            solo: [false; STEMS],
            mute: [false; STEMS],
            gains: [1.0; STEMS + 1],
            rate: 0.0,
            max_block: 0,
            model: None,
            checked: &[],
            worker: None,
            door: Door::default(),
            pages: Vec::new(),
            ready_pages: 0,
            trash: None,
            lent: Vec::new(),
            starts: Vec::new(),
            wait_left: OFFLINE_BUDGET,
            most_left: OFFLINE_MOST,
            waits: worker::Waits::default(),
            render_begun: None,
            mix_scrap: None,
            proof: Vec::new(),
            same: 0,
            tail: None,
            playing: false,
            position: 0,
            offline: false,
            chunk: None,
            stems: Vec::new(),
            residual: Vec::new(),
            key: Vec::new(),
            side: [Vec::new(), Vec::new()],
            side_at: 0,
            delays: Default::default(),
            raws: Default::default(),
            raw: Vec::new(),
            gate: 0.0,
            active: 0.0,
            sidechained: false,
            shelf: Arc::default(),
            restored_pages: 0,
            on_load: None,
            err: 0.0,
            reference: 0.0,
        }
    }

    /// The module with other tools than the fixed ones, as `(stem, tool)` in chain order, for
    /// tests of the signal path. Its parameter table is made for this instance and never freed.
    #[doc(hidden)]
    pub fn with_tools(tools: Vec<(usize, Box<dyn Module>)>) -> Self {
        let spec = |(n, (stem, module)): (usize, (usize, Box<dyn Module>))| ToolSpec { make: None, whole: Some(module), keyed: true, ..ToolSpec::new(0, stem, &format!("tool{n}"), &format!("Tool {n}"), || unreachable!()) };
        let tools: Vec<ToolSpec> = tools.into_iter().enumerate().map(spec).collect();
        let layout = Box::leak(Box::new(table(&tools)));
        Self::build(tools, layout)
    }

    /// The index of a tool's On switch (tools count in the order of `fixed_tools`).
    pub fn tool_on(&self, tool: usize) -> Option<usize> {
        self.targets.iter().position(|target| matches!(target, Target::ToolOn(t) if *t == tool))
    }

    /// The tools of a stem in the order its chain runs them, on or off. Main thread only.
    #[doc(hidden)]
    pub fn chain(&self, stem: usize) -> Vec<usize> {
        self.chain.iter().copied().filter(|tool| self.tools[*tool].stem == stem && !self.tools[*tool].send).collect()
    }

    /// Whether a tool exists (it was switched on since `prepare`), and whether it runs in a chain.
    #[doc(hidden)]
    pub fn tool_state(&self, tool: usize) -> (bool, bool) {
        self.tools.get(tool).map_or((false, false), |tool| (tool.module.is_some(), tool.live))
    }

    /// The index of the parameter that names a keyed tool's external key.
    pub fn tool_key(&self, tool: usize) -> Option<usize> {
        self.targets.iter().position(|target| matches!(target, Target::ToolKey(t) if *t == tool))
    }

    /// The index of the parameter that names a movable tool's stem.
    pub fn tool_stem(&self, tool: usize) -> Option<usize> {
        self.targets.iter().position(|target| matches!(target, Target::ToolStem(t) if *t == tool))
    }

    pub fn param(&self, index: usize) -> f32 {
        self.values.get(index).copied().unwrap_or(0.0)
    }

    /// The models that can be installed: the one in use (`model_install::in_use`, or picked for this
    /// session with [`use_model_in_place`]) is used once it is there, and each load reads it whole
    /// and checks its size and SHA-256 first. When the user takes another one, in any host, it makes
    /// the stems from then on; the stems there are stay, whichever of them made them. Before
    /// `prepare`; main thread only.
    pub fn set_checked_models(&mut self, models: &'static [model_install::Model]) {
        self.checked = models;
    }

    /// The model file the stem engine loads (a graph of `crates/stems`). Main thread only.
    pub fn set_model(&mut self, path: &Path) {
        self.model = Some(path.to_owned());
        if let Some(worker) = &self.worker {
            if let Ok(mut model) = worker.shared.model.lock() {
                *model = self.model.clone();
                worker.shared.model_version.fetch_add(1, Release);
            }
            self.pages.iter_mut().for_each(|page| *page = None);
            self.lent.iter_mut().for_each(|mix| *mix = None);
            (self.ready_pages, self.restored_pages) = (0, 0);
            (self.gate, self.active, self.err, self.reference, self.same) = (0.0, 0.0, 0.0, 0.0, 0);
        }
    }

    /// Where this instance keeps its stems on disk, and who it is (`Place`). Main thread only,
    /// before `prepare`: the stems the place holds for this instance are read when the module
    /// is prepared, and are in before the first block. Without a call nothing is kept on disk.
    pub fn set_place(&mut self, place: Place) {
        self.shelf.lock().place = place;
    }

    /// The place as it is in use: with the identifier the instance has, once it is prepared.
    /// This is what the session is to carry.
    pub fn place(&self) -> Place {
        self.shelf.lock().place.clone()
    }

    /// Where the stems are kept, for the page, with the user's answers. Main thread.
    pub fn storage(&self) -> Storage {
        Storage(Arc::clone(&self.shelf))
    }

    /// Tests only: the worker's next look at the folders takes `time` longer, as on a share that
    /// hangs.
    #[doc(hidden)]
    pub fn hold_storage_look(&self, time: Duration) {
        if let Some(worker) = &self.worker {
            worker.shared.look_hold_ms.store(time.as_millis() as u64, Release);
            worker.wake();
        }
    }

    /// Tests only: once, the worker waits `time` between its look at the place and its taking of
    /// the page's orders.
    #[doc(hidden)]
    pub fn pause_before_orders(&self, time: Duration) {
        if let Some(worker) = &self.worker {
            worker.shared.pause_ms.store(time.as_millis() as u64, Release);
            worker.wake();
        }
    }

    /// Tests only: every pass of the worker takes `time` longer, as on a machine too busy to give it
    /// time (`Duration::ZERO`: as fast as it can).
    #[doc(hidden)]
    pub fn slow_worker(&self, time: Duration) {
        if let Some(worker) = &self.worker {
            worker.shared.slow_ms.store(time.as_millis() as u64, Release);
        }
    }

    /// Tests only: each tool the worker makes from now on takes `time` longer.
    #[doc(hidden)]
    pub fn slow_make(&self, time: Duration) {
        if let Some(worker) = &self.worker {
            worker.shared.make_ms.store(time.as_millis() as u64, Release);
        }
    }

    /// Tests only: each installed model the worker loads from now on takes `time` longer.
    #[doc(hidden)]
    pub fn slow_load(&self, time: Duration) {
        if let Some(worker) = &self.worker {
            worker.shared.load_ms.store(time.as_millis() as u64, Release);
        }
    }

    /// Tests only: each stem file of `folder` takes `time` longer to take into the lookup index
    /// (`Duration::ZERO`: as fast as it can), as a large folder on a busy machine.
    #[doc(hidden)]
    pub fn hold_index(folder: &Path, time: Duration) {
        if let Ok(mut holds) = store::INDEX_HOLD.lock() {
            match holds.iter_mut().find(|(held, ..)| held == folder) {
                Some((_, held_for, _)) => *held_for = time,
                None => holds.push((folder.to_path_buf(), time, 0)),
            }
        }
    }

    /// Tests only: what the last offline render's waits for the worker came to, for a failure
    /// message: what counted against its bound, the longest time without a step of the worker, the
    /// steps, and when the worker opened its store.
    #[doc(hidden)]
    pub fn render_waits(&self) -> String {
        let w = self.waits;
        let opened = self.worker.as_ref().and_then(|worker| *worker.shared.opened.lock().ok()?);
        let opened = match (opened, self.render_begun) {
            (None, _) => "has not opened its store".to_string(),
            (Some(at), Some(begun)) if at > begun => format!("opened its store {:.2} s into the render", (at - begun).as_secs_f64()),
            (Some(at), Some(begun)) => format!("opened its store {:.2} s before the render", (begun - at).as_secs_f64()),
            (Some(_), None) => "opened its store (the render's start is not known)".to_string(),
        };
        format!(
            "the render waited {:.2} s for the worker, {:.2} s of it counted as hung (bound {} s); longest time without a worker step {:.2} s; {} steps; the worker {opened}",
            w.waited.as_secs_f64(),
            w.hung.as_secs_f64(),
            OFFLINE_BUDGET.as_secs(),
            w.longest_gap.as_secs_f64(),
            w.steps
        )
    }

    /// Tests only: how many stem files of `folder` `hold_index` has held so far.
    #[doc(hidden)]
    pub fn index_held(folder: &Path) -> u64 {
        store::INDEX_HOLD.lock().ok().and_then(|holds| holds.iter().find(|(held, ..)| held == folder).map(|(.., held)| *held)).unwrap_or(0)
    }

    /// Tests only: holds the list of `identifier` in `dir` as an open copy of that instance does (or
    /// a child process that inherited its locks), for as long as the file returned is open.
    #[doc(hidden)]
    pub fn hold_list_for_test(home: &std::path::Path, dir: &std::path::Path, identifier: [u8; 12]) -> Option<Vec<std::fs::File>> {
        store::list_hold(home, &store::list_path(dir, &identifier))
    }

    /// Tests only: how many of this instance's workers still run (one let go counts until it ends).
    #[doc(hidden)]
    pub fn workers_running_for_test(&self) -> impl Fn() -> u32 + Send + Sync + 'static {
        let shelf = Arc::clone(&self.shelf);
        move || shelf.lock().running
    }

    /// Tests only: whether this instance's worker took the stall `stall_worker` gave it, at the top
    /// of its next pass: deaf from then on. Until then a pass under way may see a stop first.
    #[doc(hidden)]
    pub fn stall_taken_for_test(&self) -> bool {
        self.worker.as_ref().is_none_or(|worker| worker.shared.stall_ms.load(Acquire) == 0)
    }

    /// Tests only: how the last workers of this instance ended, and failed starts.
    #[doc(hidden)]
    pub fn worker_ends_for_test(&self) -> Vec<String> {
        self.shelf.lock().ends.iter().cloned().collect()
    }

    /// Tests only: this instance's worker tries the copies it found held again every 50 ms, not
    /// each second, and those left after their tries every half second, not each minute.
    #[doc(hidden)]
    pub fn quick_retries_for_test(&self) {
        if let Some(worker) = &self.worker {
            worker.shared.quick.store(true, Release);
            worker.wake();
        }
    }

    /// Tests only: the next worker started on this thread (at `prepare`) cannot be started, as
    /// when the system refuses a thread.
    #[doc(hidden)]
    pub fn fail_next_worker() {
        worker::SPAWN_FAILS.set(true);
    }

    /// Tests only: the next worker started on this thread (at `prepare`) stops for `time` before
    /// its first pass, as on a machine too busy to start it.
    #[doc(hidden)]
    pub fn stall_next_worker(time: Duration) {
        worker::STALL_FIRST.set(time.as_millis() as u64);
    }

    /// Tests only: the worker stops for `time` once, deaf to everything, as on a disk that does
    /// not answer.
    #[doc(hidden)]
    pub fn stall_worker(&self, time: Duration) {
        if let Some(worker) = &self.worker {
            worker.shared.stall_ms.store(time.as_millis() as u64, Release);
            worker.wake();
        }
    }

    /// Analyses this object has started. For tests and for the page's read-out.
    #[doc(hidden)]
    pub fn analyses(&self) -> u32 {
        self.worker.as_ref().map_or(0, |worker| worker.shared.analyses.load(Acquire))
    }

    /// Hands the module a stretch of the song whole, as its input will be at timeline `position`
    /// and at the prepared sample rate: the same store the capture fills, with no playback pass
    /// (an ARA audio source, mapped through its playback region). Main thread only, after
    /// `prepare`; false when the module is not prepared. A new sample rate drops it like the rest.
    pub fn supply(&mut self, position: u64, left: &[f32], right: &[f32]) -> bool {
        let Some(worker) = &self.worker else { return false };
        let frames = left.iter().zip(right).map(|(l, r)| [*l, *r]).collect();
        let shared = &worker.shared;
        shared.supplied.lock().map(|mut inbox| {
            inbox.push((position, frames));
            shared.supplies.fetch_add(1, Release);
        }).is_ok()
    }

    fn chain_latency(&self, stem: usize) -> usize {
        self.tools.iter().filter(|tool| tool.live && !tool.send && tool.stem == stem).filter_map(|tool| tool.module.as_ref()).map(|module| module.latency()).sum()
    }

    /// Asks the worker for every tool that is switched on and not made yet.
    fn order(&mut self) {
        let Some(worker) = &mut self.worker else { return };
        for (index, tool) in self.tools.iter_mut().enumerate() {
            if tool.on && tool.module.is_none() && !tool.ordered && self.plan.tools.get(index).is_some_and(|plan| plan.make.is_some()) {
                tool.ordered = worker.orders.push((index, self.generation)).is_ok();
                tool.stale = false;
            }
        }
    }

    /// Takes in the tools the worker made. One that is not wanted (asked for before the last
    /// `prepare`, or there already) goes back to be freed.
    fn take_tools(&mut self) {
        let Some(worker) = &mut self.worker else { return };
        loop {
            if let Some(module) = self.scrap.take() {
                if let Err(module) = worker.scrap.push(module) {
                    self.scrap = Some(module);
                    return;
                }
            }
            let Some(Arrival { tool: index, generation, mut module }) = worker.arrivals.pop() else { return };
            match self.tools.get_mut(index) {
                Some(tool) if generation == self.generation && tool.module.is_none() => {
                    if tool.stale {
                        for (param, own) in self.plan.tools.get(index).map_or(&[][..], |plan| &plan.params) {
                            module.set_param(*own, self.values.get(*param).copied().unwrap_or(0.0));
                        }
                    }
                    module.set_offline(self.offline);
                    module.set_zero_latency(self.zero_latency);
                    (tool.module, tool.ordered, tool.stale, tool.clean) = (Some(module), false, false, true);
                }
                _ => self.scrap = Some(module),
            }
        }
    }

    /// In an offline render a tool that was just switched on is waited for, so that a render
    /// does not depend on how fast the worker is. Never in real time.
    fn await_tools(&mut self) {
        self.wait_while(|m| {
            m.take_tools();
            m.worker.is_some() && m.tools.iter().any(|tool| tool.ordered)
        });
    }

    /// Offline only: waits while `pending` says so (it is asked first, then every 0.2 ms), within
    /// what is left of the render's bounds (`OFFLINE_BUDGET`, `OFFLINE_MOST`).
    fn wait_while(&mut self, mut pending: impl FnMut(&mut Self) -> bool) {
        let (hung_most, most, mut tally) = (self.wait_left, self.most_left, self.waits);
        let (hung, all) = worker::wait_offline(hung_most, most, &mut tally, || pending(self).then(|| self.worker.as_ref().map_or(0, |worker| worker.shared.passes.load(Acquire))));
        self.waits = tally;
        self.wait_left = self.wait_left.saturating_sub(hung);
        self.most_left = self.most_left.saturating_sub(all);
    }

    /// In an offline render a block waits for the page at its place while the worker still reads
    /// this instance's pages from disk: a bounce does not run ahead of stems that are on their
    /// way. Never in real time.
    fn await_pages(&mut self) {
        let Some(page) = self.playing.then(|| usize::try_from(self.position).ok()).flatten().map(|at| at / PAGE) else { return };
        let loading = |worker: &Option<Worker>| worker.as_ref().is_some_and(|worker| worker.shared.loading.load(Acquire) > 0);
        self.wait_while(|m| {
            m.poll();
            m.pages.get(page).is_some_and(Option::is_none) && loading(&m.worker)
        });
    }

    /// In an offline render, a page that starts in this buffer and has no stems for the audio that
    /// plays (none, or lent stems of other audio) is looked for among the stored pages by how it
    /// begins, and waited for (within the offline budget): a version of a song put back where
    /// other versions were analysed has its own stems in its first render. A page that starts in
    /// the last frames of the buffer (fewer than `store::PREFIX`) is asked for with the next one:
    /// its frames until then, and the proof's run after them, pass without stems. Never in real time.
    fn ask_starts(&mut self, left: &[f32], right: &[f32]) {
        let Some(position) = self.playing.then(|| usize::try_from(self.position).ok()).flatten() else { return };
        let n = left.len().min(right.len());
        let frame = |at: usize| [left[at], right[at]];
        // How each page that starts here begins: in real time only noted, offline also compared.
        let mut start = position.div_ceil(PAGE) * PAGE;
        let mut changed = [None; 4];
        while start + store::PREFIX <= position + n {
            let (index, at) = (start / PAGE, start - position);
            start += PAGE;
            let mut first = [[0.0; 2]; store::PREFIX];
            (0..store::PREFIX).for_each(|i| first[i] = frame(at + i));
            let (Some(key), Some(seen)) = (store::start_key(&first), self.starts.get_mut(index)) else { continue };
            if *seen != 0 && *seen != key {
                if let Some(free) = changed.iter_mut().find(|slot| slot.is_none()) {
                    *free = Some(index);
                }
            }
            *seen = key;
        }
        if !self.offline {
            return;
        }
        let mut asks: [Option<Ask>; 4] = [None; 4];
        // A page that started at the end of the buffer before: its frames then, and these.
        if let Some((index, len, kept)) = self.tail.take().filter(|(index, len, _)| index * PAGE + len == position) {
            let mut ask = Ask { index, len: (len + n).min(ASK), frames: [[0.0; 2]; ASK] };
            ask.frames[..len].copy_from_slice(&kept[..len]);
            (len..ask.len).for_each(|i| ask.frames[i] = frame(i - len));
            asks[0] = Some(ask);
        }
        let mut start = position.div_ceil(PAGE) * PAGE;
        while start < position + n {
            let (index, at) = (start / PAGE, start - position);
            start += PAGE;
            let unknown = match (self.pages.get(index), self.lent.get(index)) {
                (Some(None), _) => true,
                (Some(Some(_)), Some(Some(mix))) => (0..store::PREFIX.min(n - at)).any(|i| mix[i] != frame(at + i)),
                // A page analysed or trusted here, made from audio that began otherwise.
                (Some(Some(_)), _) => changed.contains(&Some(index)),
                _ => false,
            };
            if !unknown {
                continue;
            }
            if n - at < store::PREFIX {
                let mut kept = [[0.0; 2]; store::PREFIX];
                (0..n - at).for_each(|i| kept[i] = frame(at + i));
                self.tail = Some((index, n - at, kept));
                continue;
            }
            let mut ask = Ask { index, len: (n - at).min(ASK), frames: [[0.0; 2]; ASK] };
            (0..ask.len).for_each(|i| ask.frames[i] = frame(at + i));
            if let Some(free) = asks.iter_mut().find(|slot| slot.is_none()) {
                *free = Some(ask);
            }
        }
        let Some(worker) = &mut self.worker else { return };
        let sent = asks.into_iter().flatten().filter(|ask| worker.ask(*ask)).count();
        if sent == 0 {
            return;
        }
        let waiting = |worker: &Option<Worker>| worker.as_ref().is_some_and(|worker| worker.shared.answers.load(Acquire) < worker.asked);
        self.wait_while(|m| {
            m.poll();
            waiting(&m.worker)
        });
        self.poll();
    }

    /// Puts every tool where its switch and its stem ask for, at once: for when nothing is heard.
    fn settle(&mut self) {
        for tool in &mut self.tools {
            (tool.stem, tool.live) = (tool.want, tool.on && tool.module.is_some());
            tool.told = tool.module.as_ref().map_or(0, |module| module.latency());
            tool.back = f32::from(u8::from(tool.live));
        }
        (self.phase, self.since) = ([Phase::Steady; STEMS], [usize::MAX; STEMS]);
    }

    /// The stems whose chain is not what it should be: a tool is to come into it, leave it or
    /// move (where it runs now and where it will run), or a tool in it tells another latency
    /// than the chain was started with.
    fn touched(&mut self) -> [bool; STEMS] {
        let mut stems = [false; STEMS];
        for tool in &mut self.tools {
            if tool.differs() {
                stems[tool.stem] |= tool.live;
                stems[tool.want] |= tool.on && tool.module.is_some();
            } else if !tool.live {
                // A tool that is in no chain follows its stem parameter at once.
                tool.stem = tool.want;
            } else if !tool.send && tool.module.as_ref().is_some_and(|module| module.latency() != tool.told) {
                stems[tool.stem] = true;
            }
        }
        stems
    }

    /// A chain changes without the latency waiting for it. The latency a switch brings is told
    /// in the block of the switch (`latency` goes by the switches) and every path that does not
    /// change crosses over to it in 5 ms. A stem whose chain is to change (a tool comes, goes or
    /// moves, or a tool in it changed its own latency) is heard unprocessed and in step
    /// meanwhile: it fades out of the chain as it was in the same 5 ms, the chain is changed and
    /// runs in unheard, and the stem fades into it. With the residual the unprocessed stem is
    /// the input, later by the latency, so the output stays whole and in time all the way.
    fn rearrange(&mut self) {
        if !self.running {
            self.settle();
            return;
        }
        // A send is in no chain: it follows its switch at once, and its return fades.
        for tool in self.tools.iter_mut().filter(|tool| tool.send) {
            tool.live = tool.on && tool.module.is_some();
        }
        let latency = self.latency();
        // A stem is heard through its chain while the chain is what the switches ask for and has
        // run long enough for the latency: its padding reaches back that far.
        for (stem, touched) in self.touched().into_iter().enumerate() {
            let sound = !touched && self.since[stem] >= latency + self.margin[stem];
            self.phase[stem] = match self.phase[stem] {
                Phase::Steady if !sound => {
                    // Not heard yet, the unprocessed stem takes a new latency at once: the stem
                    // then goes from its chain at the old time to itself at the new one in the
                    // crossfade every other path makes.
                    for line in self.raws[stem * 2..stem * 2 + 2].iter_mut().filter(|line| line.blend >= 1.0) {
                        line.now = Some(latency);
                    }
                    Phase::Leaving(0.0)
                }
                Phase::Entering(far) if !sound => Phase::Leaving(1.0 - far),
                Phase::Leaving(far) if far >= 1.0 => Phase::Warming,
                other => other,
            };
        }
        // A tool changes its place once no stem it touches is heard through its chain, and a
        // chain that changed starts its run again.
        let (quick, slow) = ((RUN_IN_S * self.rate) as usize + self.max_block, (WARM_S * self.rate) as usize + self.max_block);
        let phase = self.phase;
        let unheard = |stem: usize| phase[stem] == Phase::Warming;
        let mut restart = [None; STEMS];
        for (index, tool) in self.tools.iter_mut().enumerate() {
            let wanted = tool.on && tool.module.is_some();
            let own = if self.plan.tools.get(index).is_some_and(|plan| plan.warm) { slow } else { quick };
            if tool.differs() {
                if (tool.live && !unheard(tool.stem)) || (wanted && !unheard(tool.want)) {
                    continue;
                }
                // A tool that comes into a chain starts from silence, not from where it left.
                if let (true, false, false, Some(module)) = (wanted, tool.clean, own == slow, &mut tool.module) {
                    module.reset();
                    tool.clean = true;
                }
                if tool.live {
                    restart[tool.stem] = restart[tool.stem].max(Some(quick));
                }
                if wanted {
                    restart[tool.want] = restart[tool.want].max(Some(own));
                }
                (tool.stem, tool.live) = (tool.want, wanted);
            } else if tool.live && !tool.send && unheard(tool.stem) && tool.module.as_ref().is_some_and(|module| module.latency() != tool.told) {
                // The tool changed its own latency. When its audio has it is the tool's affair.
                restart[tool.stem] = restart[tool.stem].max(Some(own));
            }
        }
        for tool in self.tools.iter_mut().filter(|tool| tool.live && !tool.send && restart[tool.stem].is_some()) {
            tool.told = tool.module.as_ref().map_or(0, |module| module.latency());
        }
        for (stem, margin) in restart.into_iter().enumerate() {
            if let Some(margin) = margin {
                (self.since[stem], self.margin[stem]) = (0, margin);
            }
        }
        // A chain that is what the switches ask for and has run in is heard again.
        for (stem, touched) in self.touched().into_iter().enumerate() {
            if self.phase[stem] == Phase::Warming && !touched && self.since[stem] >= latency + self.margin[stem] {
                self.phase[stem] = Phase::Entering(0.0);
            }
        }
    }

    fn run(&mut self, left: &mut [f32], right: &mut [f32], side: Option<(&[f32], &[f32])>) {
        // Before `prepare` there is nothing to work with: the input passes.
        if self.max_block == 0 {
            return;
        }
        self.take_tools();
        self.order();
        if self.offline {
            self.await_tools();
        }
        self.poll();
        if self.offline {
            self.await_pages();
        }
        self.ask_starts(left, right);
        let n = left.len().min(right.len());
        let side = side.filter(|(l, r)| l.len() >= n && r.len() >= n);
        let mut start = 0;
        while start < n {
            let mut end = (start + self.max_block).min(n);
            // A block that starts before the timeline does (pre-roll) and runs into it is cut at
            // position 0: from there on its samples are captured and looked up like any others.
            if self.playing && self.position < 0 {
                end = end.min(start.saturating_add(usize::try_from(self.position.unsigned_abs()).unwrap_or(usize::MAX)));
            }
            self.block(&mut left[start..end], &mut right[start..end], side.map(|(l, r)| (&l[start..end], &r[start..end])));
            start = end;
        }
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
        let current_model = worker.shared.model_version.load(Acquire);
        for _ in 0..MAX_UPDATES {
            if let Some(page) = self.trash.take() {
                if let Err(page) = worker.trash.push(page) {
                    self.trash = Some(page);
                    return;
                }
            }
            // The audio of a lent page that is done with goes back to where it can be freed.
            if let Some(mix) = self.mix_scrap.take() {
                if let Err(mix) = worker.mixes.push(mix) {
                    self.mix_scrap = Some(mix);
                    return;
                }
            }
            let Some((version, update)) = worker.updates.pop() else { return };
            let (index, page, mix) = match update {
                Update::Put(index, page) => (index, Some(page), None),
                Update::Lend(index, page, mix) => (index, Some(page), Some(mix)),
                Update::Drop(index) => (index, None, None),
                Update::Trust(index) if version == current_model => {
                    self.mix_scrap = self.lent.get_mut(index).and_then(Option::take);
                    continue;
                }
                Update::Trust(_) => continue,
            };
            if version != current_model {
                self.trash = page;
                self.mix_scrap = mix;
                continue;
            }
            self.mix_scrap = match self.lent.get_mut(index) {
                Some(slot) => std::mem::replace(slot, mix),
                None => mix,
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
                let bounds = if self.offline { (self.wait_left, self.most_left) } else { (Duration::ZERO, Duration::ZERO) };
                let (hung, all) = worker.send(*chunk, bounds, &mut self.waits);
                (self.wait_left, self.most_left) = (self.wait_left.saturating_sub(hung), self.most_left.saturating_sub(all));
                chunk.len = 0;
            }
        }
    }

    fn capture(&mut self, left: &[f32], right: &[f32], position: u64) {
        // A jump or a loop: what was collected so far goes out with its own position.
        if self.chunk.as_ref().is_some_and(|chunk| chunk.position + chunk.len as u64 != position) {
            self.send_chunk();
        }
        let (n, mut i) = (left.len().min(right.len()), 0);
        while i < n {
            let Some(chunk) = &mut self.chunk else { return };
            if chunk.len == 0 {
                chunk.position = position + i as u64;
            }
            let take = (CHUNK - chunk.len).min(n - i);
            // A full chunk that could not go (no worker) takes no more.
            if take == 0 {
                return;
            }
            for (frame, (l, r)) in chunk.frames[chunk.len..chunk.len + take].iter_mut().zip(left[i..i + take].iter().zip(&right[i..i + take])) {
                *frame = [*l, *r];
            }
            (chunk.len, i) = (chunk.len + take, i + take);
            if chunk.len == CHUNK {
                self.send_chunk();
            }
        }
    }

    /// A block without stems or proof: nothing is compared, the gate moves on its own, the stems
    /// stay +0 (+0 times a gate, which is never -0 or not a number) and the residual is the input
    /// made finite (`x - +0` is `x`). What the per-sample loop of `stem_maths` does then.
    fn no_stems(&mut self, left: &[f32], right: &[f32], step: f32) {
        let n = left.len();
        if n == 0 {
            return;
        }
        self.same = 0;
        let matched = self.err <= MATCH * self.reference + FLOOR;
        // The gate is held at 1 going up and at +0 going down: from there each step leaves it.
        let held: f32 = if matched { 1.0 } else { 0.0 };
        let mut steps = n;
        while steps > 0 && self.gate.to_bits() != held.to_bits() {
            self.gate = if matched { (self.gate + step).min(1.0) } else { (self.gate - step).max(0.0) };
            steps -= 1;
        }
        let (residual_l, residual_r) = self.residual.split_at_mut(self.max_block);
        for (out, x) in residual_l[..n].iter_mut().zip(left).chain(residual_r[..n].iter_mut().zip(&right[..n])) {
            *out = if x.is_finite() { *x } else { 0.0 };
        }
    }

    /// The stems of a block against the input: the gate, the gated stems and the residual (the
    /// input minus exactly what goes into the tools).
    fn stem_maths(&mut self, left: &[f32], right: &[f32], step: f32, k: f32) {
        let (n, mb) = (left.len(), self.max_block);
        let (s0, rest) = self.stems.split_at_mut(2 * mb);
        let (s1, rest) = rest.split_at_mut(2 * mb);
        let (s2, s3) = rest.split_at_mut(2 * mb);
        let ((s0l, s0r), (s1l, s1r)) = (s0.split_at_mut(mb), s1.split_at_mut(mb));
        let ((s2l, s2r), (s3l, s3r)) = (s2.split_at_mut(mb), s3[..2 * mb].split_at_mut(mb));
        let (s0l, s0r, s1l, s1r) = (&mut s0l[..n], &mut s0r[..n], &mut s1l[..n], &mut s1r[..n]);
        let (s2l, s2r, s3l, s3r) = (&mut s2l[..n], &mut s2r[..n], &mut s3l[..n], &mut s3r[..n]);
        let (proof_l, proof_r) = self.proof.split_at(mb);
        let (proof_l, proof_r, right) = (&proof_l[..n], &proof_r[..n], &right[..n]);
        let (residual_l, residual_r) = self.residual.split_at_mut(mb);
        let (residual_l, residual_r) = (&mut residual_l[..n], &mut residual_r[..n]);
        let (mut err, mut reference, mut gate, mut same, mut active) = (self.err, self.reference, self.gate, self.same, self.active);
        // The detector hears nothing louder than `LOUD`. The square of an absurd sample is
        // infinite, the averages are then not numbers, and the gate would stay shut for good;
        // bounded, it is shut as long as for any other mismatch.
        let heard = |v: f32| v.clamp(-LOUD, LOUD);
        for i in 0..n {
            // What is not a number is not audio: it is not compared, not kept in a delay line and
            // not passed on. (The worker takes that stretch of the timeline back.)
            let (l, r) = (left[i], right[i]);
            let finite = l.is_finite() && r.is_finite();
            let (x0, x1) = (if l.is_finite() { l } else { 0.0 }, if r.is_finite() { r } else { 0.0 });
            // Stems of a lent page are in only where what plays is the audio they were made
            // from, to the bit: not on the average over some milliseconds, as for a page that
            // was analysed here or is trusted, but for this very sample. At the first sample
            // that is other audio there are no stems and the gate is shut, at once.
            // One sample that happens to be the same proves nothing: only after `SAME_RUN` of
            // them in a row is it that audio.
            let lent = !proof_l[i].is_nan();
            same = if lent && l == proof_l[i] && r == proof_r[i] { same.saturating_add(1) } else { 0 };
            let other_audio = lent && same < SAME_RUN;
            // Per stem left and right, stem by stem.
            let mut f = if other_audio { [0.0; 8] } else { [s0l[i], s0r[i], s1l[i], s1r[i], s2l[i], s2r[i], s3l[i], s3r[i]] };
            let present = f.iter().any(|v| *v != 0.0);
            if present && finite {
                let (h0, h1) = (heard(x0), heard(x1));
                let d0 = h0 - heard(((f[0] + f[2]) + f[4]) + f[6]);
                let d1 = h1 - heard(((f[1] + f[3]) + f[5]) + f[7]);
                err += k * (d0 * d0 + d1 * d1 - err);
                reference += k * (h0 * h0 + h1 * h1 - reference);
            }
            let matched = err <= MATCH * reference + FLOOR;
            gate = match (other_audio, matched) {
                (true, _) => 0.0,
                (false, true) => (gate + step).min(1.0),
                (false, false) => (gate - step).max(0.0),
            };
            for v in &mut f {
                *v *= gate;
            }
            (s0l[i], s0r[i], s1l[i], s1r[i], s2l[i], s2r[i], s3l[i], s3r[i]) = (f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7]);
            if present {
                active = gate;
            }
            residual_l[i] = x0 - (((f[0] + f[2]) + f[4]) + f[6]);
            residual_r[i] = x1 - (((f[1] + f[3]) + f[5]) + f[7]);
        }
        (self.err, self.reference, self.gate, self.same, self.active) = (err, reference, gate, same, active);
    }

    /// One block of at most `max_block` samples.
    fn block(&mut self, left: &mut [f32], right: &mut [f32], side: Option<(&[f32], &[f32])>) {
        let n = left.len();
        let mb = self.max_block;
        // The plugin's sidechain is kept, so that a tool further down a chain can read it as late
        // as its stem is there. Without one, silence is kept.
        let side_mask = self.side[0].len().wrapping_sub(1);
        let sidechain = side.is_some() && !self.side[0].is_empty();
        self.sidechained = sidechain;
        let len = self.side[0].len();
        if len > 0 {
            let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
            let at = self.side_at & side_mask;
            let first = (len - at).min(n);
            for (c, line) in self.side.iter_mut().enumerate() {
                let input = side.map(|(l, r)| if c == 0 { l } else { r });
                if n > len {
                    // A block longer than the ring: written round it, the last samples stay.
                    for i in 0..n {
                        line[self.side_at.wrapping_add(i) & side_mask] = input.map_or(0.0, |x| clean(x[i]));
                    }
                    continue;
                }
                let (head, tail) = line.split_at_mut(at);
                let (tail, head) = (&mut tail[..first], &mut head[..n - first]);
                match input {
                    Some(x) => {
                        tail.iter_mut().zip(&x[..first]).for_each(|(d, v)| *d = clean(*v));
                        head.iter_mut().zip(&x[first..n]).for_each(|(d, v)| *d = clean(*v));
                    }
                    None => {
                        tail.fill(0.0);
                        head.fill(0.0);
                    }
                }
            }
            self.side_at = self.side_at.wrapping_add(n);
        }
        // Before position 0 (pre-roll) there is no timeline: nothing is captured or looked up.
        let position = self.playing.then(|| u64::try_from(self.position).ok()).flatten();
        match position {
            Some(position) => self.capture(left, right, position),
            None => self.send_chunk(),
        }

        // The stems at these timeline positions, zero where the timeline has none.
        let from = position.map(|position| position as i64);
        let mut stems_in = false;
        for stem in 0..STEMS {
            let (l, r) = self.stems[stem * 2 * mb..(stem * 2 + 2) * mb].split_at_mut(mb);
            stems_in |= read_stem(&self.pages, None, stem, from, &mut l[..n], &mut r[..n]);
        }
        // Where a page is lent (it came from disk and is not trusted yet): the audio it was made from.
        let (proof_l, proof_r) = self.proof.split_at_mut(mb);
        let lent_in = read_mix(&self.lent, from, &mut proof_l[..n], &mut proof_r[..n]);

        // The tools take their places, as far as that can be done unheard.
        self.rearrange();

        // Stems are used only while they add up to the input; the gate fades them otherwise.
        // The residual is the input minus exactly what goes into the tools.
        let step = 1.0 / (GATE_S * self.rate);
        let k = 1.0 / (DETECTOR_S * self.rate);
        self.active = 0.0;
        if !stems_in && !lent_in {
            self.no_stems(left, right, step);
        } else {
            self.stem_maths(left, right, step, k);
        }
        // Averages that have decayed to nothing must not linger as denormals.
        if self.err < 1.0e-30 {
            self.err = 0.0;
        }
        if self.reference < 1.0e-30 {
            self.reference = 0.0;
        }

        // Each stem through the tools that are in its chain, padded to the latency, then its
        // level. The latency is what the switches ask for: told at once, and every path is
        // padded to it.
        let latency = self.latency();
        let targets = self.gain_targets();
        let gate = self.gate;
        // With no stems at these places every stem is +0 here.
        let silent = !stems_in && !lent_in;
        let mut rested = 0;
        for (stem, target) in targets.into_iter().take(STEMS).enumerate() {
            let own = self.chain_latency(stem);
            let (l, r) = self.stems[stem * 2 * mb..(stem * 2 + 2) * mb].split_at_mut(mb);
            let (l, r) = (&mut l[..n], &mut r[..n]);
            // No tool runs on the stem: what goes into its padding is +0 too.
            let bare = !self.tools.iter().any(|tool| tool.live && !tool.send && tool.stem == stem && tool.module.is_some());
            // A silent stem with nothing on it, in no crossfade, at a settled gain that keeps +0
            // as +0, whose lines all rest: every step below leaves it +0, and only the lines move.
            let gain = self.gains[stem];
            let lines = [&self.raws[stem * 2], &self.raws[stem * 2 + 1], &self.delays[stem * 2], &self.delays[stem * 2 + 1]];
            if silent
                && bare
                && matches!(self.phase[stem], Phase::Steady)
                && gain == target
                && gain.is_finite()
                && gain.is_sign_positive()
                && lines.iter().all(|line| line.rests(latency))
            {
                self.pad[stem] = latency;
                for line in self.raws[stem * 2..stem * 2 + 2].iter_mut().chain(&mut self.delays[stem * 2..stem * 2 + 2]) {
                    line.rest(n);
                }
                self.since[stem] = self.since[stem].saturating_add(n);
                rested += 1;
                continue;
            }
            // The stem as it goes into its tools, as late as the module.
            let (raw_l, raw_r) = self.raw.split_at_mut(mb);
            let (raw_l, raw_r) = (&mut raw_l[..n], &mut raw_r[..n]);
            raw_l.copy_from_slice(l);
            raw_r.copy_from_slice(r);
            if silent {
                self.raws[stem * 2].process_silent(raw_l, latency, step);
                self.raws[stem * 2 + 1].process_silent(raw_r, latency, step);
            } else {
                self.raws[stem * 2].process(raw_l, latency, step);
                self.raws[stem * 2 + 1].process(raw_r, latency, step);
            }
            // How late the stem is where the next tool runs: the latency of the tools before it.
            let mut before = 0;
            for index in &self.chain {
                let Some(tool) = self.tools.get_mut(*index).filter(|tool| tool.live && !tool.send && tool.stem == stem) else { continue };
                let Some(module) = &mut tool.module else { continue };
                let (key_l, key_r) = self.key.split_at_mut(mb);
                let (key_l, key_r) = (&mut key_l[..n], &mut key_r[..n]);
                // A tool's external key is as late as its stem is at the tool, so the two are in step.
                let key = match tool.key {
                    _ if !tool.keyed => false,
                    // The plugin's sidechain. Without one the tool goes by its own detector, as a
                    // module of the chain goes by its own input: most tools do that themselves
                    // when they are given no key, and one that takes its key as given is handed
                    // its own stem.
                    0 if !sidechain || before + n > side_mask => {
                        if tool.own_key {
                            key_l.copy_from_slice(l);
                            key_r.copy_from_slice(r);
                        }
                        tool.own_key
                    }
                    other if other > 0 && tool.not_by_itself && other - 1 == stem => false,
                    0 => {
                        let first = self.side_at.wrapping_sub(n + before);
                        for i in 0..n {
                            let at = first.wrapping_add(i) & side_mask;
                            (key_l[i], key_r[i]) = (self.side[0][at], self.side[1][at]);
                        }
                        true
                    }
                    // A stem as it was separated, before its own tools and level.
                    // Not one the gate does not let in: stems that are not the input's are no key.
                    other => {
                        // Not from a page that is only lent: what it is of is not known yet.
                        read_stem(&self.pages, Some(&self.lent), (other - 1).min(STEMS - 1), from.map(|from| from - before as i64), key_l, key_r);
                        if gate < 1.0 {
                            key_l.iter_mut().chain(key_r.iter_mut()).for_each(|v| *v *= gate);
                        }
                        true
                    }
                };
                #[cfg(feature = "probe")]
                let begun = Instant::now();
                if key {
                    module.process_keyed(l, r, key_l, key_r);
                } else {
                    module.process(l, r);
                }
                #[cfg(feature = "probe")]
                probe::add(begun);
                tool.clean = false;
                before += module.latency();
            }
            // A tool that changed its latency while it ran (a setting of its own, taken up after
            // its own fade) has moved the stem's time under the padding: the stem leaves its
            // chain from this block on.
            if before != own {
                self.phase[stem] = match self.phase[stem] {
                    Phase::Steady => Phase::Leaving(0.0),
                    Phase::Entering(far) => Phase::Leaving(1.0 - far),
                    other => other,
                };
            }
            // A stem that leaves its chain keeps that chain's time until it is out of it.
            if !matches!(self.phase[stem], Phase::Leaving(_)) {
                self.pad[stem] = latency.saturating_sub(own);
            }
            if silent && bare {
                self.delays[stem * 2].process_silent(l, self.pad[stem], step);
                self.delays[stem * 2 + 1].process_silent(r, self.pad[stem], step);
            } else {
                self.delays[stem * 2].process(l, self.pad[stem], step);
                self.delays[stem * 2 + 1].process(r, self.pad[stem], step);
            }
            self.since[stem] = self.since[stem].saturating_add(n);
            self.phase[stem] = match self.phase[stem] {
                Phase::Steady => Phase::Steady,
                Phase::Leaving(mut far) => {
                    for i in 0..n {
                        far = (far + step).min(1.0);
                        l[i] += (raw_l[i] - l[i]) * far;
                        r[i] += (raw_r[i] - r[i]) * far;
                    }
                    Phase::Leaving(far)
                }
                Phase::Warming => {
                    l.copy_from_slice(raw_l);
                    r.copy_from_slice(raw_r);
                    Phase::Warming
                }
                Phase::Entering(mut far) => {
                    for i in 0..n {
                        far = (far + step).min(1.0);
                        l[i] = raw_l[i] + (l[i] - raw_l[i]) * far;
                        r[i] = raw_r[i] + (r[i] - raw_r[i]) * far;
                    }
                    if far >= 1.0 { Phase::Steady } else { Phase::Entering(far) }
                }
            };
            fade(l, self.gains[stem], target, step);
            self.gains[stem] = fade(r, self.gains[stem], target, step);
        }
        let (residual_l, residual_r) = self.residual.split_at_mut(mb);
        let (residual_l, residual_r) = (&mut residual_l[..n], &mut residual_r[..n]);
        self.delays[STEMS * 2].process(residual_l, latency, step);
        self.delays[STEMS * 2 + 1].process(residual_r, latency, step);
        fade(residual_l, self.gains[STEMS], targets[STEMS], step);
        self.gains[STEMS] = fade(residual_r, self.gains[STEMS], targets[STEMS], step);

        // The same order of additions as in the residual, so untouched stems cancel exactly.
        for (c, out) in [&mut *left, &mut *right].into_iter().enumerate() {
            let s = |stem: usize| &self.stems[(stem * 2 + c) * mb..][..n];
            let (s0, s1, s2, s3, residual) = (s(0), s(1), s(2), s(3), &self.residual[c * mb..][..n]);
            if rested == STEMS {
                // The four stems are +0, and so is their sum.
                for (out, residual) in out[..n].iter_mut().zip(residual) {
                    *out = 0.0 + *residual;
                }
                continue;
            }
            sum(&mut out[..n], s0, s1, s2, s3, residual);
        }
        // The sends: what a stem gives out, after its tools, its padding and its level, goes into
        // the send, and what the send returns is added to the sum. A send that is off is not run
        // and adds nothing, so the sum is then what it was, bit for bit.
        for tool in self.tools.iter_mut().filter(|tool| tool.send) {
            let to = f32::from(u8::from(tool.live));
            let Some(module) = tool.module.as_mut().filter(|_| to > 0.0 || tool.back > 0.0) else { continue };
            let (send_l, send_r) = self.key.split_at_mut(mb);
            let (send_l, send_r) = (&mut send_l[..n], &mut send_r[..n]);
            send_l.copy_from_slice(&self.stems[tool.stem * 2 * mb..][..n]);
            send_r.copy_from_slice(&self.stems[(tool.stem * 2 + 1) * mb..][..n]);
            #[cfg(feature = "probe")]
            let begun = Instant::now();
            module.process(send_l, send_r);
            #[cfg(feature = "probe")]
            probe::add(begun);
            tool.clean = false;
            if tool.back == 1.0 && to == 1.0 {
                // Settled: `to - back` is +0, so `back` stays 1.
                for (out, send) in left[..n].iter_mut().zip(&*send_l).chain(right[..n].iter_mut().zip(&*send_r)) {
                    *out = send_add(*out, *send * 1.0);
                }
            } else {
                for i in 0..n {
                    tool.back += (to - tool.back).clamp(-step, step);
                    left[i] = send_add(left[i], send_l[i] * tool.back);
                    right[i] = send_add(right[i], send_r[i] * tool.back);
                }
            }
            // Switched off and faded out: what was still ringing in it is dropped.
            if to == 0.0 && tool.back == 0.0 {
                module.reset();
                tool.clean = true;
            }
        }
        // How much of the stems went through their tools: nothing of a stem that is heard unprocessed.
        let heard = |phase: &Phase| match *phase {
            Phase::Steady => 1.0,
            Phase::Leaving(far) => 1.0 - far,
            Phase::Warming => 0.0,
            Phase::Entering(far) => far,
        };
        self.active *= self.phase.iter().map(heard).fold(1.0, f32::min);
        if self.playing {
            self.position = self.position.saturating_add(n as i64);
        }
        self.running = true;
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
            self.lent = self.pages.iter().map(|_| None).collect();
            self.starts = vec![0; self.pages.len()];
            (self.trash, self.mix_scrap) = (None, None);
            self.chunk = Some(Chunk { position: 0, len: 0, frames: [[0.0; 2]; CHUNK] });
            // The stems this instance has on disk are read here, before the first block, so that
            // a new object for an instance that was analysed starts with its stems in place:
            // within a budget of bytes and of time, and what is left the worker reads. Each
            // page comes with the audio it was made from and is lent, not trusted (`lent`).
            let seen = self.shelf.version.load(Acquire);
            let place = self.place();
            if !self.checked.is_empty() {
                self.model = checked_path(self.checked);
            }
            let mut disk = store::Disk::open_for(&place, rate.round() as u32, self.model.as_deref(), installed_paths(self.checked), self.pages.len());
            let lent = disk.as_mut().map(|disk| disk.restore(0, store::PREPARE_BYTES, store::PREPARE_TIME)).unwrap_or_default();
            let mut restored = Vec::with_capacity(lent.len());
            for store::Lent { index, page, mix, .. } in lent {
                if let (Some(slot), Some(proof)) = (self.pages.get_mut(index), self.lent.get_mut(index)) {
                    let audio: Box<[[f32; 2]]> = mix.clone();
                    restored.push((index, audio));
                    (*slot, *proof) = (Some(page), Some(mix));
                }
            }
            (self.ready_pages, self.restored_pages) = (restored.len(), restored.len());
            if let Some(disk) = &disk {
                let mut hold = self.shelf.lock();
                // A load since this place was looked at named one: the worker opens that.
                if hold.place.identifier.is_none() {
                    hold.place.identifier = Some(disk.identifier);
                }
                hold.write();
            }
            self.worker = Worker::start(f64::from(rate), self.pages.len(), (self.model.clone(), self.checked), Arc::clone(&self.plan), disk, restored, (Arc::clone(&self.shelf), seen));
            self.door.open(self.worker.as_ref());
        }
        self.rate = rate;
        self.max_block = max_block.max(1);
        self.stems = vec![0.0; STEMS * 2 * self.max_block];
        self.residual = vec![0.0; 2 * self.max_block];
        self.key = vec![0.0; 2 * self.max_block];
        self.raw = vec![0.0; 2 * self.max_block];
        self.proof = vec![f32::NAN; 2 * self.max_block];
        let delay = ((MAX_DELAY_S * rate) as usize).max(MIN_DELAY).next_power_of_two();
        for line in self.delays.iter_mut().chain(&mut self.raws) {
            *line = Delay { buffer: vec![0.0; delay], ..Delay::default() };
        }
        self.side = [vec![0.0; delay], vec![0.0; delay]];
        // The tools are made anew for this rate and block size: those that are switched on, here
        // and now, so they are in from the first sample. A tool the worker is still making for
        // an earlier `prepare` is not taken in.
        self.generation = self.generation.wrapping_add(1);
        self.plan.block.store(self.max_block, Release);
        self.scrap = None;
        for (index, tool) in self.tools.iter_mut().enumerate() {
            (tool.ordered, tool.stale, tool.clean) = (false, false, true);
            if self.plan.tools.get(index).is_some_and(|plan| plan.make.is_some()) {
                tool.module = if tool.on || !TOOLS_ON_DEMAND { self.plan.make(index, rate) } else { None };
            } else if let Some(module) = &mut tool.module {
                module.prepare(rate, self.max_block);
            }
        }
        self.reset();
    }

    /// Reads the instance's record (`Record`): the identifier and the folder it names are the
    /// place from now on; a session without one gets this instance's once it has an identifier.
    /// The session's loads are listened to from now on (`Storage`).
    fn set_session(&mut self, session: Arc<dyn olm_api::SessionData>) {
        let before = self.shelf.lock().place.clone();
        self.shelf.attach(Arc::clone(&session));
        let moved = self.shelf.lock().place != before;
        self.on_load = Some(session.on_load(session::listener(&self.shelf)));
        // Prepared before the session came (VST3, the Audio Unit and AAX do that with a new
        // object): the stems of the instance it names are read now, as `prepare` reads them.
        if moved && self.worker.is_some() {
            self.worker = None;
            self.prepare(self.rate, self.max_block);
        }
    }

    /// Clears the audio state. The captured timeline and its stems stay.
    fn reset(&mut self) {
        for line in self.delays.iter_mut().chain(&mut self.raws) {
            line.clear();
        }
        self.side.iter_mut().for_each(|line| line.fill(0.0));
        (self.gate, self.active, self.err, self.reference, self.same) = (0.0, 0.0, 0.0, 0.0, 0);
        // Nothing is heard now: every tool that is made takes its place at once.
        self.settle();
        self.running = false;
        self.gains = self.gain_targets();
        for (index, tool) in self.tools.iter_mut().enumerate() {
            // A tool with a filter thread that is in no chain is left as it is (`RUN_IN_S`).
            let spared = !tool.live && self.plan.tools.get(index).is_some_and(|plan| plan.warm);
            if let (false, Some(module)) = (spared, &mut tool.module) {
                module.reset();
                tool.clean = true;
            }
        }
    }

    fn set_param(&mut self, index: usize, value: f32) {
        let (Some(desc), Some(target)) = (self.table.get(index), self.targets.get(index)) else { return };
        if value.is_nan() {
            return;
        }
        let value = value.clamp(desc.min, desc.max);
        let on = value >= 0.5;
        let value = match *target {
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
            // A tool that is switched on for the first time is asked of the worker; it comes into
            // its chain, and leaves it, in `rearrange`.
            Target::ToolOn(tool) => {
                self.tools[tool].on = on;
                self.tools[tool].take_up();
                self.order();
                f32::from(u8::from(on))
            }
            Target::ToolStem(tool) => {
                let choice = value.round();
                self.tools[tool].want = self.tools[tool].moves.get(choice as usize).copied().unwrap_or(self.tools[tool].want);
                choice
            }
            Target::ToolKey(tool) => {
                self.tools[tool].key = (value.round() as usize).min(STEMS);
                value.round()
            }
            Target::Tool(tool, own) => {
                let tool = &mut self.tools[tool];
                match &mut tool.module {
                    Some(module) => module.set_param(own, value),
                    None => tool.stale = tool.ordered,
                }
                tool.take_up();
                value
            }
        };
        self.values[index] = value;
        // The worker makes a tool with the values it finds here.
        if let Some(mirror) = self.plan.values.get(index) {
            mirror.store(value.to_bits(), Release);
        }
        // While nothing is heard a switch or a stem applies at once. Otherwise `latency()` tells
        // it at once and `rearrange` brings the chain there.
        if !self.running && matches!(target, Target::ToolOn(_) | Target::ToolStem(_)) {
            self.settle();
        }
    }

    /// The longest chain of the tools that are switched on (and made), each on the stem its
    /// parameter names: what the switches ask for, told in the block in which they are written.
    /// Every stem and the residual are padded to it; a chain that is still on its way there is
    /// not heard meanwhile.
    fn latency(&self) -> usize {
        let chain = |stem: usize| self.tools.iter().filter(|tool| tool.on && !tool.send && tool.want == stem).filter_map(|tool| tool.module.as_ref()).map(|module| module.latency()).sum();
        (0..STEMS).map(chain).max().unwrap_or(0)
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.run(left, right, None);
    }

    /// With the plugin's sidechain: a tool whose Ext Key is Sidechain gets it, in step with its stem.
    fn process_keyed(&mut self, left: &mut [f32], right: &mut [f32], key_left: &[f32], key_right: &[f32]) {
        self.run(left, right, Some((key_left, key_right)));
    }

    fn set_transport(&mut self, playing: bool, sample_pos: i64) {
        if !playing || !self.playing || self.position != sample_pos {
            self.same = 0;
        }
        // A render begins: its one bound for waiting.
        if playing && !self.playing {
            (self.wait_left, self.most_left) = (OFFLINE_BUDGET, OFFLINE_MOST);
            (self.waits, self.render_begun) = (worker::Waits::default(), self.offline.then(Instant::now));
        }
        self.playing = playing;
        self.position = sample_pos;
    }

    fn set_offline(&mut self, offline: bool) {
        if offline && !self.offline {
            (self.wait_left, self.most_left) = (OFFLINE_BUDGET, OFFLINE_MOST);
            (self.waits, self.render_begun) = (worker::Waits::default(), self.playing.then(Instant::now));
        }
        self.offline = offline;
        self.plan.offline.store(offline, Release);
        for module in self.tools.iter_mut().filter_map(|tool| tool.module.as_mut()) {
            module.set_offline(offline);
        }
    }

    fn set_zero_latency(&mut self, on: bool) {
        self.zero_latency = on;
        self.plan.zero_latency.store(on, Release);
        for module in self.tools.iter_mut().filter_map(|tool| tool.module.as_mut()) {
            module.set_zero_latency(on);
        }
    }

    fn view(&self, out: &mut [f32]) -> usize {
        let mut values = [0.0; VIEW_LEN];
        let seconds = |samples: u64| (samples as f64 / f64::from(self.rate.max(1.0))) as f32;
        if let Some(worker) = &self.worker {
            values[VIEW_STATE] = crate::worker::reported_state(&worker.shared) as f32;
            values[VIEW_PROGRESS] = f32::from_bits(worker.shared.progress.load(Acquire));
            values[VIEW_CAPTURED_S] = seconds(worker.shared.captured.load(Acquire));
            values[VIEW_ERROR] = worker.shared.error.load(Acquire) as f32;
        }
        values[VIEW_READY_S] = seconds((self.ready_pages * PAGE) as u64);
        values[VIEW_ACTIVE] = self.active;
        values[VIEW_SIDECHAIN] = f32::from(u8::from(self.sidechained));
        let found = self.worker.as_ref().map_or(0, |worker| worker.shared.found.load(Acquire) as usize);
        values[VIEW_RESTORED_S] = seconds(((self.restored_pages + found) * PAGE) as u64);
        let missed = self.worker.as_ref().map_or(0, |worker| worker.shared.missed.load(Acquire) as usize);
        values[VIEW_MISSED_S] = seconds((missed * PAGE) as u64);
        values[VIEW_KEPT] = self.worker.as_ref().map_or(KEPT_NOTHING, |worker| worker.shared.kept.load(Acquire)) as f32;
        let len = out.len().min(VIEW_LEN);
        out[..len].copy_from_slice(&values[..len]);
        len
    }
}

/// The model picked for this session and its file, where the models folder cannot be written (the
/// installer's `InPlace`, or an installed one the user switched to): every instance of this
/// process uses it.
static IN_PLACE: Mutex<Option<(model_install::Model, PathBuf)>> = Mutex::new(None);

/// Use this model at this path for this session, ahead of the one in use in the models folder;
/// `None` goes back to that one. It is checked like the installed one before every load.
pub fn use_model_in_place(picked: Option<(model_install::Model, PathBuf)>) {
    if let Ok(mut in_place) = IN_PLACE.lock() {
        *in_place = picked;
    }
}

fn in_place() -> Option<(model_install::Model, PathBuf)> {
    IN_PLACE.lock().ok()?.clone()
}

fn installed_path(model: &model_install::Model) -> Option<PathBuf> {
    model_install::models_dir().zip(model.file_name()).map(|(dir, name)| dir.join(name))
}

/// Where each of `models` is once it is installed.
pub(crate) fn installed_paths(models: &[model_install::Model]) -> Vec<PathBuf> {
    models.iter().filter_map(installed_path).collect()
}

/// Where the model in use is: picked for this session, else installed. Not checked here: the load
/// checks it.
pub(crate) fn checked_path(models: &[model_install::Model]) -> Option<PathBuf> {
    let picked = in_place().filter(|(model, path)| models.contains(model) && path.is_file());
    picked.map(|(_, path)| path).or_else(|| installed_path(&model_install::in_use(models)?))
}

/// Which of `models` a path that `checked_path` gave is.
pub(crate) fn model_at(models: &[model_install::Model], path: &Path) -> Option<usize> {
    let picked = in_place().filter(|(_, at)| at == path).map(|(model, _)| model);
    models.iter().position(|model| picked == Some(*model) || installed_path(model).as_deref() == Some(path))
}

/// The checked model at `path`: read once, checked by size and SHA-256, and those very bytes
/// loaded. Off the audio thread (the job's thread).
pub(crate) fn load_checked(models: &[model_install::Model], path: &Path) -> Result<stems::Model, stems::Error> {
    let refused = |why: &dyn std::fmt::Debug| stems::Error::Model(format!("{}: {why:?}", path.display()));
    let model = &models[model_at(models, path).ok_or_else(|| refused(&"no longer the model in use"))?];
    let bytes = if installed_path(model).as_deref() == Some(path) { model_install::load_installed(model) } else { model_install::load_file(model, path) };
    stems::Model::load_bytes(bytes.map_err(|e| refused(&e))?)
}

#[cfg(test)]
mod delay_tests {
    use super::Delay;

    /// The delay line as it was, one sample at a time (813660a).
    fn reference(line: &mut Delay, samples: &mut [f32], delay: usize, step: f32) {
        let mask = line.buffer.len().wrapping_sub(1);
        if line.buffer.is_empty() || delay > mask {
            return;
        }
        match line.now {
            Some(now) if now != delay && line.blend >= 1.0 => (line.from, line.blend, line.now) = (now, 0.0, Some(delay)),
            Some(_) => {}
            None => (line.blend, line.now) = (1.0, Some(delay)),
        }
        let now = line.now.unwrap_or(delay);
        for sample in samples {
            line.buffer[line.write & mask] = *sample;
            let late = line.buffer[line.write.wrapping_sub(now) & mask];
            *sample = if line.blend < 1.0 {
                line.blend = (line.blend + step).min(1.0);
                let old = line.buffer[line.write.wrapping_sub(line.from) & mask];
                super::cross(old, late, line.blend)
            } else {
                late
            };
            line.write = line.write.wrapping_add(1);
        }
    }

    /// Random delays, crossfades, blocks longer than the ring leaves room for, clears and
    /// hostile values: the block form gives the per-sample form's bits and state.
    #[test]
    fn block_form_matches_the_per_sample_line() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for len in [64usize, 1 << 15] {
            let (mut a, mut b) = (Delay { buffer: vec![0.0; len], ..Delay::default() }, Delay { buffer: vec![0.0; len], ..Delay::default() });
            for _ in 0..3000 {
                let n = match next() % 4 {
                    0 => (next() % 4) as usize,
                    1 => (next() % 70) as usize,
                    2 => (next() % 600) as usize,
                    _ => (next() % 5000) as usize,
                };
                let delay = match next() % 5 {
                    0 => 0,
                    1 => (next() % 8) as usize,
                    2 => len - 1 - (next() % 3) as usize,
                    3 => len + (next() % 3) as usize,
                    _ => (next() % len as u64) as usize,
                };
                let step = [1.0 / 240.0, 0.37, 2.0, 1.0e-3][(next() % 4) as usize];
                let x: Vec<f32> = (0..n).map(|_| match next() % 50 {
                    0 => f32::from_bits(0x7f80_0001 | (next() as u32 & 0x803f_ffff)),
                    1 => f32::INFINITY,
                    2 => -0.0,
                    3 => 1.0e-42,
                    _ => (next() % 2001) as f32 / 1000.0 - 1.0,
                }).collect();
                let (mut ya, mut yb) = (x.clone(), x);
                a.process(&mut ya, delay, step);
                reference(&mut b, &mut yb, delay, step);
                assert!(ya.iter().zip(&yb).all(|(p, q)| p.to_bits() == q.to_bits()), "len {len} n {n} delay {delay}");
                assert_eq!((a.write, a.now, a.from, a.blend.to_bits()), (b.write, b.now, b.from, b.blend.to_bits()));
                assert!(a.buffer.iter().zip(&b.buffer).all(|(p, q)| p.to_bits() == q.to_bits()));
                if next() % 97 == 0 {
                    a.clear();
                    b.clear();
                }
            }
        }
    }
}

#[cfg(test)]
mod stem_maths_tests {
    use super::StemMaster;
    use olm_api::Module;

    /// A block with no stems and no proof: `no_stems` leaves what `stem_maths` leaves, bit for
    /// bit (gate, averages, run of the same audio, Active, stems and residual), from random states
    /// and inputs with NaNs, infinities, -0 and huge samples.
    #[test]
    fn no_stems_is_the_stem_maths_of_silent_stems() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let (mut a, mut b) = (StemMaster::with_tools(Vec::new()), StemMaster::with_tools(Vec::new()));
        for m in [&mut a, &mut b] {
            m.prepare(48_000.0, 700);
        }
        for _ in 0..2000 {
            let n = (next() % 701) as usize;
            let x: Vec<f32> = (0..2 * n).map(|_| match next() % 40 {
                0 => f32::from_bits(0x7f80_0001 | (next() as u32 & 0x803f_ffff)),
                1 => f32::NEG_INFINITY,
                2 => -0.0,
                3 => f32::MAX,
                4 => 1.0e-42,
                _ => (next() % 2001) as f32 / 1000.0 - 1.0,
            }).collect();
            let (left, right) = x.split_at(n);
            let gate = [0.0, 1.0, 0.5, (next() % 1000) as f32 / 999.0][(next() % 4) as usize];
            let err = [0.0, 1.0e-12, 0.3][(next() % 3) as usize];
            let reference = [0.0, 1.0e-12, 0.3][(next() % 3) as usize];
            let step = [1.0 / 240.0, 0.37, 1.0e-4][(next() % 3) as usize];
            let same = (next() % 100) as usize;
            for m in [&mut a, &mut b] {
                (m.gate, m.err, m.reference, m.same, m.active) = (gate, err, reference, same, 0.0);
                m.stems.fill(0.0);
                m.proof.fill(f32::NAN);
                m.residual.fill(7.0);
            }
            a.no_stems(left, right, step);
            b.stem_maths(left, right, step, 1.0 / 480.0);
            let bits = |m: &StemMaster| (m.gate.to_bits(), m.err.to_bits(), m.reference.to_bits(), m.same, m.active.to_bits());
            assert_eq!(bits(&a), bits(&b), "n {n} gate {gate} err {err} reference {reference}");
            assert!(a.stems.iter().zip(&b.stems).all(|(p, q)| p.to_bits() == q.to_bits()));
            assert!(a.residual.iter().zip(&b.residual).all(|(p, q)| p.to_bits() == q.to_bits()));
        }
    }
}

#[cfg(test)]
mod rest_tests {
    use super::Delay;

    /// A line that rests where it can and knows its silent blocks against one that only runs
    /// `process`: the same samples out and the same state, bit for bit, through delay changes,
    /// crossfades, loud and silent blocks, blocks longer than the ring and clears.
    #[test]
    fn resting_is_processing_silence() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut rested = 0;
        for len in [64usize, 1 << 12] {
            let mut a = Delay { buffer: vec![0.0; len], ..Delay::default() };
            let mut b = Delay { buffer: vec![0.0; len], ..Delay::default() };
            let mut delay = 0;
            for _ in 0..4000 {
                match next() % 20 {
                    0 => delay = (next() as usize) % (len + 2),
                    1 => {
                        a.clear();
                        b.clear();
                    }
                    _ => {}
                }
                let n = match next() % 8 {
                    0 => (next() as usize) % (2 * len + 3),
                    _ => (next() as usize) % 300,
                };
                let silent = next() % 3 != 0;
                let x: Vec<f32> = (0..n)
                    .map(|_| match next() % 9 {
                        _ if silent => 0.0,
                        0 => f32::from_bits(0x7fc0_0001 | (next() as u32 & 0x803f_ffff)),
                        1 => -0.0,
                        2 => f32::INFINITY,
                        3 => 1.0e-42,
                        _ => (next() % 2001) as f32 / 1000.0 - 1.0,
                    })
                    .collect();
                let step = [1.0 / 240.0, 0.31][(next() % 2) as usize];
                let (mut ya, mut yb) = (x.clone(), x.clone());
                if silent && a.rests(delay) {
                    a.rest(n);
                    rested += 1;
                } else if silent {
                    a.process_silent(&mut ya, delay, step);
                } else {
                    a.process(&mut ya, delay, step);
                }
                b.process(&mut yb, delay, step);
                assert!(ya.iter().zip(&yb).all(|(p, q)| p.to_bits() == q.to_bits()), "len {len} delay {delay} n {n}");
                assert!(a.buffer.iter().zip(&b.buffer).all(|(p, q)| p.to_bits() == q.to_bits()));
                assert_eq!((a.write, a.now, a.from, a.blend.to_bits()), (b.write, b.now, b.from, b.blend.to_bits()));
            }
        }
        assert!(rested > 1000, "rested {rested} times");
    }
}
