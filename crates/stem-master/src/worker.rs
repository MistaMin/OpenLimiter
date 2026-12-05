//! The thread behind the module: it keeps the captured input by timeline position, runs the
//! stem engine on what was captured and hands finished pages of stems to the audio thread. It
//! also makes the tools: a tool exists only once it is switched on, and making one allocates.
//! Everything here may allocate and wait; the audio thread only pushes and pops on the rings.

use crate::{ring, Page, PAGE, STEMS, STEM_NAMES};
use olm_api::Module;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::Ordering::{Acquire, Release};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Frames per capture message.
pub(crate) const CHUNK: usize = 256;
/// Analysis starts when no input has been captured for this long (playback stopped or moved on).
const IDLE: Duration = Duration::from_millis(300);
/// Without input for this long, and with nothing to analyse or hand over, the worker slows down.
const RESTING: Duration = Duration::from_secs(2);
/// In an offline render the audio thread may wait this long for room in the capture ring.
const OFFLINE_BUDGET: Duration = Duration::from_secs(2);
/// Input counts as the captured input while the difference stays 60 dB under it ...
pub(crate) const MATCH: f32 = 1.0e-6;
/// ... or under -100 dBFS (mean square per sample).
pub(crate) const FLOOR: f32 = 1.0e-10;

/// 0 is a module that was never prepared.
pub const STATE_EMPTY: u32 = 1;
/// Audio is captured and waits for the analysis.
pub const STATE_CAPTURED: u32 = 2;
pub const STATE_ANALYSING: u32 = 3;
/// Every captured page has its stems.
pub const STATE_READY: u32 = 4;
pub const STATE_ERROR: u32 = 5;

pub const ERROR_NONE: u32 = 0;
/// No model file was given with `set_model`.
pub const ERROR_NO_MODEL: u32 = 1;
/// The engine refused the model file or the audio.
pub const ERROR_ENGINE: u32 = 2;
/// The model does not give vocals, drums, bass and other.
pub const ERROR_STEM_NAMES: u32 = 3;

pub(crate) type Make = fn() -> Box<dyn Module>;

/// How one tool is made.
pub(crate) struct ToolPlan {
    /// `None` for a tool that was given whole and is never made again.
    pub(crate) make: Option<Make>,
    /// Values other than the tool's own defaults, by the tool's parameter id.
    pub(crate) preset: &'static [(&'static str, f32)],
    /// The tool's parameters the module offers: the module's index, the tool's own index.
    pub(crate) params: Vec<(usize, usize)>,
    /// The tool designs filters on a thread of its own: it is asked for them when it is made, is
    /// never cleared on its way into a chain, and runs in there for `WARM_S` (`RUN_IN_S`).
    pub(crate) warm: bool,
}

/// How long a tool with a filter thread runs in before it is heard, in audio time: longer than
/// the half second the PrecisionEQ waits for its filter before it gives up waiting. A tool made
/// on demand is run on silence for as long when it is made.
pub(crate) const WARM_S: f32 = 0.75;

/// What it takes to make any tool as the parameters have it now, on the main thread or here.
pub(crate) struct Plan {
    pub(crate) tools: Vec<ToolPlan>,
    /// The module's parameter values as f32 bits, kept up to date by `set_param`.
    pub(crate) values: Vec<AtomicU32>,
    pub(crate) block: AtomicUsize,
    pub(crate) offline: AtomicBool,
    pub(crate) zero_latency: AtomicBool,
}

impl Plan {
    /// A tool ready to run: its preset, then the values its parameters have now, prepared for
    /// this rate. Allocates.
    pub(crate) fn make(&self, tool: usize, rate: f32) -> Option<Box<dyn Module>> {
        let plan = self.tools.get(tool)?;
        let mut module = (plan.make?)();
        for (id, value) in plan.preset {
            if let Some(index) = module.params().iter().position(|desc| desc.id == *id) {
                module.set_param(index, *value);
            }
        }
        for (index, own) in &plan.params {
            if let Some(value) = self.values.get(*index) {
                module.set_param(*own, f32::from_bits(value.load(Acquire)));
            }
        }
        module.set_offline(self.offline.load(Acquire));
        module.set_zero_latency(self.zero_latency.load(Acquire));
        let block = self.block.load(Acquire).max(1);
        module.prepare(rate, block);
        if plan.warm {
            // Made on demand, the tool goes into a chain as soon as it is handed over, so it is
            // run on silence here until its thread has delivered. Made in `prepare`, it is only
            // asked for its filter, with one block: the thread designs it while the tool waits
            // to be switched on, and the tool takes it with its first block. Running it on
            // 0.75 s of silence in every `prepare` cost 0.15 s and more of each.
            let rounds = if crate::TOOLS_ON_DEMAND { (WARM_S * rate) as usize / block + 1 } else { 1 };
            let (mut left, mut right) = (vec![0.0f32; block], vec![0.0f32; block]);
            for round in 0..rounds {
                module.process(&mut left, &mut right);
                left.fill(0.0);
                right.fill(0.0);
                if round + 1 < rounds {
                    thread::sleep(Duration::from_micros(500));
                }
            }
        }
        Some(module)
    }
}

/// A tool the worker made, for the `prepare` that was the last one when it was asked for.
pub(crate) struct Arrival {
    pub(crate) tool: usize,
    pub(crate) generation: u32,
    pub(crate) module: Box<dyn Module>,
}

/// Input frames from the audio thread, with the timeline position of the first one.
#[derive(Clone, Copy)]
pub(crate) struct Chunk {
    pub(crate) position: u64,
    pub(crate) len: usize,
    pub(crate) frames: [[f32; 2]; CHUNK],
}

/// What the audio thread does to its page table.
pub(crate) enum Update {
    Put(usize, Page),
    Drop(usize),
}

pub(crate) struct Shared {
    stop: AtomicBool,
    pub(crate) state: AtomicU32,
    pub(crate) error: AtomicU32,
    /// f32 bits, 0..=1, of the running analysis.
    pub(crate) progress: AtomicU32,
    /// Samples in fully captured pages.
    pub(crate) captured: AtomicU64,
    /// Main thread and worker only; the audio thread never touches it.
    pub(crate) model: Mutex<Option<PathBuf>>,
    pub(crate) model_version: AtomicU32,
    /// Stretches of the song handed over whole (`StemMaster::supply`), with their timeline
    /// position. Main thread and worker only.
    pub(crate) supplied: Mutex<Vec<(u64, Vec<[f32; 2]>)>>,
}

pub(crate) struct Worker {
    pub(crate) shared: Arc<Shared>,
    capture: ring::Producer<Chunk>,
    pub(crate) updates: ring::Consumer<Update>,
    pub(crate) trash: ring::Producer<Page>,
    /// Tools to make: the tool and the count of `prepare`s it is asked for.
    pub(crate) orders: ring::Producer<(usize, u32)>,
    pub(crate) arrivals: ring::Consumer<Arrival>,
    /// Tools the audio thread cannot use, back to where they can be freed.
    pub(crate) scrap: ring::Producer<Box<dyn Module>>,
    thread: Option<JoinHandle<()>>,
}

/// The worker's ends of the rings.
struct Ends {
    capture: ring::Consumer<Chunk>,
    updates: ring::Producer<Update>,
    trash: ring::Consumer<Page>,
    orders: ring::Consumer<(usize, u32)>,
    arrivals: ring::Producer<Arrival>,
    scrap: ring::Consumer<Box<dyn Module>>,
}

impl Worker {
    pub(crate) fn start(rate: f64, max_pages: usize, model: Option<PathBuf>, plan: Arc<Plan>) -> Option<Self> {
        // Two seconds of input may wait for the worker; a page update is two words.
        let (capture, capture_rx) = ring::channel((2.0 * rate) as usize / CHUNK + 8);
        let (updates_tx, updates) = ring::channel(1024);
        let (trash, trash_rx) = ring::channel(1024);
        let tools = plan.tools.len() + 8;
        let (orders, orders_rx) = ring::channel(tools);
        let (arrivals_tx, arrivals) = ring::channel(tools);
        let (scrap, scrap_rx) = ring::channel(tools);
        let ends = Ends { capture: capture_rx, updates: updates_tx, trash: trash_rx, orders: orders_rx, arrivals: arrivals_tx, scrap: scrap_rx };
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            state: AtomicU32::new(STATE_EMPTY),
            error: AtomicU32::new(ERROR_NONE),
            progress: AtomicU32::new(0),
            captured: AtomicU64::new(0),
            model: Mutex::new(model),
            model_version: AtomicU32::new(0),
            supplied: Mutex::new(Vec::new()),
        });
        let state = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("stem-master".into())
            .spawn(move || run(rate, max_pages, &state, &plan, ends))
            .ok()?;
        Some(Self { shared, capture, updates, trash, orders, arrivals, scrap, thread: Some(thread) })
    }

    /// Hands captured input to the worker. A full ring loses the chunk (that stretch is not
    /// captured this time); only an offline render waits for room.
    pub(crate) fn send(&mut self, mut chunk: Chunk, offline: bool) {
        let deadline = Instant::now() + OFFLINE_BUDGET;
        while let Err(back) = self.capture.push(chunk) {
            if !offline || Instant::now() >= deadline {
                return;
            }
            thread::sleep(Duration::from_micros(200));
            chunk = back;
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.shared.stop.store(true, Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// One page of captured input.
struct Captured {
    audio: Box<[[f32; 2]]>,
    covered: [u64; PAGE / 64],
    count: usize,
    /// Its stems are with the audio thread.
    analysed: bool,
}

impl Captured {
    fn has(&self, offset: usize) -> bool {
        self.covered[offset / 64] & (1 << (offset % 64)) != 0
    }
}

struct Store {
    pages: BTreeMap<usize, Captured>,
    max_pages: usize,
    outbox: VecDeque<Update>,
    full: u64,
    analysed: u64,
    /// The pages the running analysis reads, and whether one of them changed under it.
    job: std::ops::Range<usize>,
    stale: bool,
    /// Something new was captured since the last failed analysis.
    fresh: bool,
}

impl Store {
    fn invalidate(&mut self, index: usize) {
        if let Some(page) = self.pages.get_mut(&index) {
            if page.analysed {
                page.analysed = false;
                self.analysed -= 1;
                self.outbox.push_back(Update::Drop(index));
            }
        }
        self.stale |= self.job.contains(&index);
    }

    /// The one way audio enters the timeline, whether the module captured it from its input or
    /// was handed it whole: `frames` belong at timeline `position`.
    fn write(&mut self, position: u64, frames: &[[f32; 2]]) {
        let at = |i: usize| ((position as usize + i) / PAGE, (position as usize + i) % PAGE);
        // Is this the audio already stored for these positions? Not sample for sample: a chain with
        // a little noise in front of the module repeats only approximately.
        let (mut err, mut reference) = (0.0f32, 0.0f32);
        for (i, new) in frames.iter().enumerate() {
            let (index, offset) = at(i);
            if let Some(old) = self.pages.get(&index).filter(|page| page.has(offset)).map(|page| page.audio[offset]) {
                err += (new[0] - old[0]).powi(2) + (new[1] - old[1]).powi(2);
                reference += old[0] * old[0] + old[1] * old[1];
            }
        }
        // A NaN in the input makes `err` NaN, which counts as changed.
        let changed = err.is_nan() || err > MATCH * reference + FLOOR * frames.len() as f32;
        for (i, new) in frames.iter().enumerate() {
            let (index, offset) = at(i);
            if index >= self.max_pages {
                break;
            }
            let page = self.pages.entry(index).or_insert_with(|| Captured {
                audio: vec![[0.0; 2]; PAGE].into_boxed_slice(),
                covered: [0; PAGE / 64],
                count: 0,
                analysed: false,
            });
            let had = page.has(offset);
            if had && !changed {
                continue;
            }
            if new[0].is_finite() && new[1].is_finite() {
                page.audio[offset] = *new;
                if !had {
                    page.covered[offset / 64] |= 1 << (offset % 64);
                    page.count += 1;
                    self.full += u64::from(page.count == PAGE);
                }
            } else if had {
                // A non-finite sample is not captured, and what was there is no longer the input.
                self.full -= u64::from(page.count == PAGE);
                page.covered[offset / 64] &= !(1 << (offset % 64));
                page.count -= 1;
            }
            self.fresh = true;
            if had {
                self.invalidate(index);
            }
        }
    }

    /// The first run of fully captured neighbouring pages in which a page has no stems yet.
    // shortcut: a page captured only in part (the edges of a captured region, up to PAGE samples) is
    // never analysed; keep stems per sample range if those edges matter.
    fn next_run(&self) -> Option<std::ops::Range<usize>> {
        let mut run: Option<(std::ops::Range<usize>, bool)> = None;
        for (&index, page) in &self.pages {
            let full = page.count == PAGE;
            match &mut run {
                Some((range, needs)) if full && index == range.end => {
                    range.end += 1;
                    *needs |= !page.analysed;
                }
                _ => {
                    if let Some((range, true)) = run {
                        return Some(range);
                    }
                    run = full.then(|| (index..index + 1, !page.analysed));
                }
            }
        }
        run.filter(|(_, needs)| *needs).map(|(range, _)| range)
    }

    fn channel(&self, range: &std::ops::Range<usize>, channel: usize) -> Vec<f32> {
        range.clone().flat_map(|index| self.pages[&index].audio.iter().map(move |frame| frame[channel])).collect()
    }

    /// Cuts the engine's result into pages for the audio thread.
    fn publish(&mut self, range: std::ops::Range<usize>, result: &stems::Stems) -> Result<(), u32> {
        let mut order = [0; STEMS];
        for (slot, name) in order.iter_mut().zip(STEM_NAMES) {
            *slot = result.names.iter().position(|n| n == name).ok_or(ERROR_STEM_NAMES)?;
        }
        for (k, index) in range.enumerate() {
            let mut page: Vec<f32> = Vec::with_capacity(STEMS * 2 * PAGE);
            for stem in order {
                for channel in &result.audio[stem] {
                    page.extend_from_slice(&channel[k * PAGE..(k + 1) * PAGE]);
                }
            }
            let Ok(page) = Page::try_from(page.into_boxed_slice()) else { return Err(ERROR_ENGINE) };
            self.outbox.push_back(Update::Put(index, page));
            if let Some(captured) = self.pages.get_mut(&index) {
                self.analysed += u64::from(!captured.analysed);
                captured.analysed = true;
            }
        }
        Ok(())
    }
}

fn run(rate: f64, max_pages: usize, shared: &Shared, plan: &Plan, ends: Ends) {
    let Ends { mut capture, mut updates, mut trash, mut orders, mut arrivals, mut scrap } = ends;
    let mut made: VecDeque<Arrival> = VecDeque::new();
    let mut store = Store { pages: BTreeMap::new(), max_pages, outbox: VecDeque::new(), full: 0, analysed: 0, job: 0..0, stale: false, fresh: false };
    let mut job: Option<stems::Job> = None;
    let mut last_capture = Instant::now();
    let mut error = ERROR_NONE;
    let mut model_version = shared.model_version.load(Acquire);
    while !shared.stop.load(Acquire) {
        let mut busy = false;
        while let Some(chunk) = capture.pop() {
            store.write(chunk.position, &chunk.frames[..chunk.len.min(CHUNK)]);
            last_capture = Instant::now();
            busy = true;
        }
        let supplied = shared.supplied.lock().map(|mut inbox| std::mem::take(&mut *inbox)).unwrap_or_default();
        for (position, frames) in supplied {
            // In pieces, so a change is judged over a short stretch, as with captured input.
            for (k, piece) in frames.chunks(CHUNK).enumerate() {
                store.write(position + (k * CHUNK) as u64, piece);
            }
            last_capture = Instant::now();
        }
        while trash.pop().is_some() {}
        // Tools that were switched on: made here, where allocating is allowed.
        while let Some((tool, generation)) = orders.pop() {
            if let Some(module) = plan.make(tool, rate as f32) {
                made.push_back(Arrival { tool, generation, module });
            }
            busy = true;
        }
        while let Some(arrival) = made.pop_front() {
            if let Err(back) = arrivals.push(arrival) {
                made.push_front(back);
                break;
            }
        }
        while scrap.pop().is_some() {}
        while let Some(update) = store.outbox.pop_front() {
            if let Err(back) = updates.push(update) {
                store.outbox.push_front(back);
                break;
            }
        }

        let version = shared.model_version.load(Acquire);
        if store.fresh || version != model_version {
            (store.fresh, model_version, error) = (false, version, ERROR_NONE);
        }
        if let Some(running) = &job {
            shared.progress.store(running.progress().to_bits(), Release);
            if store.stale {
                // The engine stops at its next check; its thread ends on its own.
                running.cancel();
                job = None;
            } else if running.is_finished() {
                let result = job.take().map(stems::Job::join);
                let range = std::mem::replace(&mut store.job, 0..0);
                match result {
                    Some(Ok(stems)) => error = store.publish(range, &stems).err().unwrap_or(ERROR_NONE),
                    Some(Err(stems::Error::Cancelled)) | None => {}
                    Some(Err(_)) => error = ERROR_ENGINE,
                }
            }
        } else if error == ERROR_NONE && last_capture.elapsed() >= IDLE {
            if let Some(range) = store.next_run() {
                // The lock is never held while the audio thread could want it: it never does.
                let model = shared.model.lock().map(|m| m.clone()).unwrap_or(None);
                match model {
                    Some(path) => {
                        shared.progress.store(0, Release);
                        job = Some(stems::Job::start(&path, store.channel(&range, 0), store.channel(&range, 1), rate));
                        (store.job, store.stale) = (range, false);
                    }
                    None => error = ERROR_NO_MODEL,
                }
            }
        }
        if job.is_none() {
            (store.job, store.stale) = (0..0, false);
        }

        shared.captured.store(store.full * PAGE as u64, Release);
        shared.error.store(error, Release);
        let state = match () {
            () if job.is_some() => STATE_ANALYSING,
            () if error != ERROR_NONE => STATE_ERROR,
            () if store.full == 0 => STATE_EMPTY,
            () if store.analysed == store.full && store.outbox.is_empty() => STATE_READY,
            () => STATE_CAPTURED,
        };
        shared.state.store(state, Release);
        // Nothing arriving and nothing to do (the module is switched off, or the song is analysed):
        // look ten times a second. The capture ring holds two seconds.
        let resting = job.is_none() && store.outbox.is_empty() && made.is_empty() && last_capture.elapsed() >= RESTING;
        thread::sleep(Duration::from_millis(if busy { 1 } else if resting { 100 } else { 10 }));
    }
    if let Some(running) = job {
        running.cancel();
    }
}
