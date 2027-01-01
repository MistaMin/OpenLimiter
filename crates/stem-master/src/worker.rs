//! The thread behind the module: it keeps the captured input by timeline position, runs the
//! stem engine on what was captured and hands finished pages of stems to the audio thread. It
//! also makes the tools: a tool exists only once it is switched on, and making one allocates.
//! Everything here may allocate and wait; the audio thread only pushes and pops on the rings.

use crate::store::{self, Disk, Fresh, Lent, Mix};
use crate::session::{self, Order, Shelf};
use crate::{ring, Page, PAGE, STEMS, STEM_NAMES};
use olm_api::Module;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Release};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Frames per capture message.
pub(crate) const CHUNK: usize = 256;
/// Analysis starts when no input has been captured for this long (playback stopped or moved on).
const IDLE: Duration = Duration::from_millis(300);
/// Chunks of captured input the worker writes before it looks at everything else again.
const BATCH: usize = 256;
/// The most pages one analysis is for, and the pages it reads besides on each side. So an
/// analysis is bounded in memory whatever the length of the take, and one page that is appended
/// or changed does not send the whole take through the engine again. In pages, so the bound is
/// in bytes at any sample rate: 704 pages are 23 MB of input and about 0.2 GB with the result
/// and the pages made of it. At 44.1 kHz that is 47 s with 9 s on each side.
const MOST: usize = store::FILE_PAGES;
const CONTEXT: usize = 96;
/// Without input for this long, and with nothing to analyse or hand over, the worker slows down.
const RESTING: Duration = Duration::from_secs(2);
/// How long a Remove waits for a worker let go to end (its holds would keep the list), at most.
const REMOVE_WAIT: Duration = Duration::from_secs(10);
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
/// The model file cannot be opened or read (missing, moved, no permission, its drive gone), or
/// the engine finds it damaged.
pub const ERROR_MODEL_UNUSABLE: u32 = 4;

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
/// the half second the PrecisionEQ waits for its filter before it gives up waiting.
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
            // The tool is asked for its filter here, with one block of silence: its thread
            // designs it while the tool waits to be switched on or runs in unheard in its chain
            // (`RUN_IN_S`), and the tool takes it with a block of its own. It is not run on
            // silence until the filter has come: that took 0.15 s and more of every `prepare`,
            // seconds in a debug build, and 18 s with a prepared block of one sample.
            let (mut left, mut right) = (vec![0.0f32; block], vec![0.0f32; block]);
            module.process(&mut left, &mut right);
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
    /// A page from disk with the audio it was made from: its stems are let in only where what
    /// plays is that audio to the bit, until it is trusted.
    Lend(usize, Page, Mix),
    /// The audio of a lent page was captured whole and is what the page was made from: it is a
    /// page like one that was analysed here.
    Trust(usize),
}

impl Shared {
    fn opened_now(&self, opened: bool) {
        if let (true, Ok(mut at)) = (opened, self.opened.lock()) {
            *at = Some(Instant::now());
        }
    }
}

/// Pages that were read from disk while the module was prepared: each one's place on the
/// timeline and the audio it was made from.
pub(crate) type Restored = Vec<(usize, Box<[[f32; 2]]>)>;

pub(crate) struct Shared {
    stop: AtomicBool,
    /// Which worker this is (`Hold::worker`): one let go ends after a newer one started.
    generation: AtomicU64,
    pub(crate) state: AtomicU32,
    pub(crate) error: AtomicU32,
    /// f32 bits, 0..=1, of the running analysis.
    pub(crate) progress: AtomicU32,
    /// Samples in fully captured pages.
    pub(crate) captured: AtomicU64,
    /// Main thread and worker only; the audio thread never touches it.
    pub(crate) model: Mutex<Option<PathBuf>>,
    /// When the worker last opened its store (tests read it: `StemMaster::render_waits`).
    pub(crate) opened: Mutex<Option<Instant>>,
    pub(crate) model_version: AtomicU32,
    /// The installed models: the one in use is looked for, and loaded checked. Empty: `model` is a
    /// file of the caller's.
    pub(crate) checked: &'static [model_install::Model],
    /// Stretches of the song handed over whole (`StemMaster::supply`), with their timeline
    /// position. Main thread and worker only.
    pub(crate) supplied: Mutex<Vec<(u64, Vec<[f32; 2]>)>>,
    /// Stretches handed over so far (counted as they go into `supplied`), and how many of them the
    /// stored `state` accounts for: see `reported_state`.
    pub(crate) supplies: AtomicU64,
    pub(crate) supplies_seen: AtomicU64,
    /// A feed is handing an edit over (`Door::handing`).
    pub(crate) handing: AtomicBool,
    /// Analyses started, and pages whose stems the worker took from disk: for the read-out.
    pub(crate) analyses: AtomicU32,
    pub(crate) found: AtomicU32,
    /// Of those, the pages found by their content: their audio had gone by without them.
    pub(crate) missed: AtomicU32,
    /// Pages of the instance's list that are still to be read from disk.
    pub(crate) loading: AtomicU32,
    /// Whether what was analysed is on disk (`store::KEPT_*`).
    pub(crate) kept: AtomicU32,
    /// Asks answered: what they found is in the updates before this count goes up.
    pub(crate) answers: AtomicU64,
    /// Tests only: the worker stops this many milliseconds once, as on a disk that does not answer.
    pub(crate) stall_ms: AtomicU64,
    /// Tests only: the worker waits this many milliseconds once, after it looked whether the
    /// place changed and before it takes the page's orders.
    pub(crate) pause_ms: AtomicU64,
    /// Tests only: the worker's next look at the folders takes this many milliseconds longer,
    /// as on a share that hangs.
    pub(crate) look_hold_ms: AtomicU64,
    /// Tests only: held copies tried again quickly (`StemMaster::quick_retries_for_test`).
    pub(crate) quick: AtomicBool,
    /// Tests only: every pass of the worker takes this many milliseconds longer, as on a machine
    /// too busy to give it time.
    pub(crate) slow_ms: AtomicU64,
    /// Tests only: each tool takes this many milliseconds longer to make, as a large tool on a
    /// busy machine.
    pub(crate) make_ms: AtomicU64,
    /// Tests only: how much longer each load of an installed model takes (`slow_load`).
    pub(crate) load_ms: AtomicU64,
    /// Passes the worker has ended, and the steps of a long pass (each tool made, each lookup
    /// answered, each stem file indexed): an offline render tells a slow worker from one that
    /// hangs. A single call that does not return (a disk that does not answer) shows no step.
    pub(crate) passes: AtomicU64,
}

thread_local! {
    /// Tests only: the next worker started on this thread stops this many milliseconds before
    /// its first pass (`StemMaster::stall_next_worker`).
    pub(crate) static STALL_FIRST: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Tests only: the next worker started on this thread cannot be (`StemMaster::fail_next_worker`).
    pub(crate) static SPAWN_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) struct Worker {
    pub(crate) shared: Arc<Shared>,
    capture: ring::Producer<Chunk>,
    pub(crate) updates: ring::Consumer<(u32, Update)>,
    pub(crate) trash: ring::Producer<Page>,
    /// The audio of lent pages the audio thread is done with, back to where it can be freed.
    pub(crate) mixes: ring::Producer<Mix>,
    /// Tools to make: the tool and the count of `prepare`s it is asked for.
    pub(crate) orders: ring::Producer<(usize, u32)>,
    pub(crate) arrivals: ring::Consumer<Arrival>,
    /// Tools the audio thread cannot use, back to where they can be freed.
    pub(crate) scrap: ring::Producer<Box<dyn Module>>,
    asks: ring::Producer<Ask>,
    /// Asks sent; the worker counts those it answered in `Shared::answers`.
    pub(crate) asked: u64,
    thread: Option<JoinHandle<()>>,
}

/// An offline render's question, before it plays a page that has no stems for its audio: which
/// stored page begins as this audio does (`len` frames, `store::PREFIX` at least).
#[derive(Clone, Copy)]
pub(crate) struct Ask {
    pub(crate) index: usize,
    pub(crate) len: usize,
    pub(crate) frames: [[f32; 2]; ASK],
}

/// The most frames an `Ask` carries: enough to tell versions apart that begin alike.
pub(crate) const ASK: usize = 64;
/// Pages lent ahead after one found by how it begins: the next ones in its file.
const AHEAD: usize = 4;

/// The worker's ends of the rings.
struct Ends {
    asks: ring::Consumer<Ask>,
    capture: ring::Consumer<Chunk>,
    updates: ring::Producer<(u32, Update)>,
    trash: ring::Consumer<Page>,
    mixes: ring::Consumer<Mix>,
    orders: ring::Consumer<(usize, u32)>,
    arrivals: ring::Producer<Arrival>,
    scrap: ring::Consumer<Box<dyn Module>>,
}

impl Worker {
    /// `disk`: where the instance's stems are kept, and `restored` the pages that were read from
    /// there already, each with its place on the timeline and the audio it was made from.
    /// `shelf`: where the place may change from, with the change it was opened at.
    pub(crate) fn start(rate: f64, max_pages: usize, (model, checked): (Option<PathBuf>, &'static [model_install::Model]), plan: Arc<Plan>, disk: Option<Disk>, restored: Restored, shelf: (Arc<Shelf>, u32)) -> Option<Self> {
        // Two seconds of input may wait for the worker; a page update is two words.
        let (capture, capture_rx) = ring::channel((2.0 * rate) as usize / CHUNK + 8);
        let (updates_tx, updates) = ring::channel(1024);
        let (trash, trash_rx) = ring::channel(1024);
        let (mixes, mixes_rx) = ring::channel(1024);
        let tools = plan.tools.len() + 8;
        let (orders, orders_rx) = ring::channel(tools);
        let (arrivals_tx, arrivals) = ring::channel(tools);
        let (scrap, scrap_rx) = ring::channel(tools);
        let (asks, asks_rx) = ring::channel(16);
        let ends = Ends { asks: asks_rx, capture: capture_rx, updates: updates_tx, trash: trash_rx, mixes: mixes_rx, orders: orders_rx, arrivals: arrivals_tx, scrap: scrap_rx };
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            state: AtomicU32::new(STATE_EMPTY),
            error: AtomicU32::new(ERROR_NONE),
            progress: AtomicU32::new(0),
            captured: AtomicU64::new(0),
            model: Mutex::new(model),
            opened: Mutex::new(disk.is_some().then(Instant::now)),
            model_version: AtomicU32::new(0),
            checked,
            supplied: Mutex::new(Vec::new()),
            supplies: AtomicU64::new(0),
            supplies_seen: AtomicU64::new(0),
            handing: AtomicBool::new(false),
            analyses: AtomicU32::new(0),
            found: AtomicU32::new(0),
            missed: AtomicU32::new(0),
            loading: AtomicU32::new(disk.as_ref().map_or(0, Disk::pending)),
            kept: AtomicU32::new(store::KEPT_NOTHING),
            answers: AtomicU64::new(0),
            stall_ms: AtomicU64::new(STALL_FIRST.take()),
            pause_ms: AtomicU64::new(0),
            look_hold_ms: AtomicU64::new(0),
            quick: AtomicBool::new(false),
            slow_ms: AtomicU64::new(0),
            make_ms: AtomicU64::new(0),
            load_ms: AtomicU64::new(0),
            passes: AtomicU64::new(0),
            generation: AtomicU64::new(0),
        });
        let state = Arc::clone(&shared);
        // An answer given before the worker's first pass is a move too, when there are stems
        // on disk: known from the start, not from that pass.
        let (mover, shelf_here, shelf_end) = (disk.is_some(), Arc::clone(&shelf.0), Arc::clone(&shelf.0));
        let generation = {
            let mut hold = shelf_here.lock();
            hold.worker += 1;
            hold.running += 1;
            hold.worker
        };
        shared.generation.store(generation, Release);
        let builder = thread::Builder::new().name("stem-master".into());
        let thread = if SPAWN_FAILS.take() {
            Err(std::io::Error::other("refused: a test"))
        } else {
            builder.spawn(move || {
                run(rate, max_pages, &state, &plan, ends, disk, restored, shelf);
                // Ended: an answer from now on waits for the next worker, which knows whether
                // there are stems to move (taken at once, it could name a place without them).
                let mut hold = shelf_end.lock();
                hold.running -= 1;
                if hold.worker == generation {
                    (hold.mover, hold.started) = (false, false);
                }
            })
        };
        let Ok(thread) = thread else {
            // None runs: an answer waits for the next one, as before the first start (a worker
            // let go earlier ends without changing this: it is not the newest).
            let mut hold = shelf_here.lock();
            (hold.mover, hold.started) = (false, false);
            // The one let go is the newest again: no other owns the list, so it writes it at its end.
            hold.running -= 1;
            if hold.worker == generation {
                hold.worker -= 1;
            }
            let note = format!("start of {generation} failed: shelf's worker {}, running {}", hold.worker, hold.running);
            hold.ended(note);
            return None;
        };
        {
            let mut hold = shelf_here.lock();
            (hold.mover, hold.started) = (mover, true);
            // An answer held before it started, with stems on disk: this worker moves them now.
            if let Some(folder) = hold.moving.clone().filter(|_| mover) {
                hold.note = Some(session::moving_note(&folder));
            }
        }
        Some(Self { shared, capture, updates, trash, mixes, orders, arrivals, scrap, asks, asked: 0, thread: Some(thread) })
    }

    /// Asks for a stored page by how it begins (offline renders only), and wakes the worker. False
    /// when the ring is full: the page is not asked for.
    /// Wakes the worker from its rest.
    pub(crate) fn wake(&self) {
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }

    pub(crate) fn ask(&mut self, ask: Ask) -> bool {
        let sent = self.asks.push(ask).is_ok();
        if sent {
            self.asked += 1;
            if let Some(thread) = &self.thread {
                thread.thread().unpark();
            }
        }
        sent
    }

    /// Hands captured input to the worker. A full ring loses the chunk (that stretch is not
    /// captured this time); only an offline render waits for room, within what is left of its
    /// bounds (`wait_offline`). In real time they are zero: one try and no look at the clock.
    /// Returns what of the wait counts against each.
    pub(crate) fn send(&mut self, chunk: Chunk, (hung_most, most): (Duration, Duration), tally: &mut Waits) -> (Duration, Duration) {
        let Err(chunk) = self.capture.push(chunk) else { return (Duration::ZERO, Duration::ZERO) };
        if hung_most.is_zero() || most.is_zero() {
            return (Duration::ZERO, Duration::ZERO);
        }
        let (capture, shared, mut chunk) = (&mut self.capture, &self.shared, Some(chunk));
        wait_offline(hung_most, most, tally, || {
            let waiting = chunk.take()?;
            match capture.push(waiting) {
                Ok(()) => None,
                Err(back) => {
                    chunk = Some(back);
                    Some(shared.passes.load(Acquire))
                }
            }
        })
    }
}

/// How long the end of an object waits for its worker. One that is still in a call that does not
/// return (a disk that hangs) is left to end on its own, in code that stays loaded (`pin`).
const END_WAIT: Duration = Duration::from_secs(1);

impl Drop for Worker {
    fn drop(&mut self) {
        self.shared.stop.store(true, Release);
        if let Some(thread) = self.thread.take() {
            // It rests for up to a tenth of a second between two looks: woken, it ends at once.
            thread.thread().unpark();
            let begun = Instant::now();
            while !thread.is_finished() && begun.elapsed() < END_WAIT {
                thread::sleep(Duration::from_millis(1));
            }
            // Still running: let go of it only where its code cannot be unloaded under it.
            if thread.is_finished() || !crate::pin::pin() {
                let _ = thread.join();
            }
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
    /// It was looked for on disk as it is now, by its content.
    looked: bool,
    /// It came from disk and is not trusted yet: the frames of it that were captured again and
    /// were the audio it was made from. When that is all of them, it is trusted.
    lent: Option<Box<[u64; PAGE / 64]>>,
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
    /// Places holding a page found by how it begins (`lend_over`): not the instance's list's.
    borrowed: BTreeSet<usize>,
    /// Drops in the outbox of such pages: they leave the instance's list as it is.
    spared: BTreeSet<usize>,
}

impl Store {
    fn invalidate(&mut self, index: usize) {
        let mut dropped = false;
        if let Some(page) = self.pages.get_mut(&index) {
            if page.analysed {
                page.analysed = false;
                self.analysed -= 1;
                dropped = true;
            }
            (page.looked, page.lent) = (false, None);
        }
        if dropped {
            self.drop_page(index);
        }
        self.stale |= self.job.contains(&index);
    }

    /// The one way audio enters the timeline, whether the module captured it from its input or
    /// was handed it whole: `frames` belong at timeline `position`.
    fn write(&mut self, position: u64, frames: &[[f32; 2]]) {
        // A position past the end of the timeline is no page's; it must not wrap round to one.
        let at = |i: usize| {
            let at = usize::try_from(position.saturating_add(i as u64)).unwrap_or(usize::MAX);
            (at / PAGE, at % PAGE)
        };
        // Is this the audio already stored for these positions? Not sample for sample: a chain with
        // a little noise in front of the module repeats only approximately.
        // In f64: the square of any finite sample is finite there.
        let (mut err, mut reference) = (0.0f64, 0.0f64);
        for (i, new) in frames.iter().enumerate() {
            let (index, offset) = at(i);
            if let Some(old) = self.pages.get(&index).filter(|page| page.has(offset)).map(|page| page.audio[offset]) {
                err += (f64::from(new[0]) - f64::from(old[0])).powi(2) + (f64::from(new[1]) - f64::from(old[1])).powi(2);
                reference += f64::from(old[0]).powi(2) + f64::from(old[1]).powi(2);
            }
        }
        // A NaN in the input makes `err` NaN, which counts as changed.
        let changed = err.is_nan() || err > f64::from(MATCH) * reference + f64::from(FLOOR) * frames.len() as f64;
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
                looked: false,
                lent: None,
            });
            let had = page.has(offset);
            if had && !changed {
                // A lent page whose audio has now all been captured, unchanged, is trusted.
                if let Some(seen) = &mut page.lent {
                    seen[offset / 64] |= 1 << (offset % 64);
                    if seen.iter().all(|word| *word == u64::MAX) {
                        page.lent = None;
                        self.outbox.push_back(Update::Trust(index));
                    }
                }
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

    /// The next stretch for the engine: the first fully captured page without stems and the
    /// fully captured pages that follow it without a gap, `MOST` at most, with up to `CONTEXT`
    /// such pages before and after, so the engine hears what leads in and out. `publish` hands
    /// on only the pages without stems among those `MOST`: what was there as context stays.
    // shortcut: a page captured only in part (the edges of a captured region, up to PAGE samples) is
    // never analysed; keep stems per sample range if those edges matter.
    fn next_run(&self) -> Option<std::ops::Range<usize>> {
        let full = |index: usize| self.pages.get(&index).is_some_and(|page| page.count == PAGE);
        let first = *self.pages.iter().find(|(_, page)| page.count == PAGE && !page.analysed)?.0;
        let reach = |from: usize, most: usize, step: fn(usize) -> Option<usize>| {
            let mut at = from;
            for _ in 0..most {
                match step(at).filter(|next| full(*next)) {
                    Some(next) => at = next,
                    None => break,
                }
            }
            at
        };
        let last = reach(first, MOST - 1, |index| index.checked_add(1));
        Some(reach(first, CONTEXT, |index| index.checked_sub(1))..reach(last, CONTEXT, |index| index.checked_add(1)) + 1)
    }

    fn channel(&self, range: &std::ops::Range<usize>, channel: usize) -> Vec<f32> {
        range.clone().flat_map(|index| self.pages[&index].audio.iter().map(move |frame| frame[channel])).collect()
    }

    /// Cuts the engine's result for the pages of `range` into pages for the audio thread: the
    /// pages without stems among the `MOST` from the first of them (`next_run`). A result with a
    /// sample that is not a number is refused whole, before any page of it is handed on: the
    /// audio thread multiplies and adds what it is given, and nothing there would stop it.
    fn publish(&mut self, range: std::ops::Range<usize>, result: &stems::Stems) -> Result<(), u32> {
        let mut order = [0; STEMS];
        for (slot, name) in order.iter_mut().zip(STEM_NAMES) {
            *slot = result.names.iter().position(|n| n == name).ok_or(ERROR_STEM_NAMES)?;
        }
        let frames = range.len() * PAGE;
        let whole = |stem: &usize| result.audio.get(*stem).is_some_and(|channels| channels.iter().all(|channel| channel.len() >= frames && channel[..frames].iter().all(|v| v.is_finite())));
        if !order.iter().all(whole) {
            return Err(ERROR_ENGINE);
        }
        let waiting = |pages: &BTreeMap<usize, Captured>, index: &usize| pages.get(index).is_some_and(|page| !page.analysed);
        let Some(first) = range.clone().find(|index| waiting(&self.pages, index)) else { return Ok(()) };
        for (k, index) in range.enumerate().filter(|(_, index)| *index >= first && *index - first < MOST) {
            if !waiting(&self.pages, &index) {
                continue;
            }
            let mut page: Vec<f32> = Vec::with_capacity(STEMS * 2 * PAGE);
            for stem in order {
                for channel in &result.audio[stem] {
                    page.extend_from_slice(&channel[k * PAGE..(k + 1) * PAGE]);
                }
            }
            let Ok(page) = Page::try_from(page.into_boxed_slice()) else { return Err(ERROR_ENGINE) };
            self.outbox.push_back(Update::Put(index, page));
            self.borrowed.remove(&index);
            if let Some(captured) = self.pages.get_mut(&index) {
                (captured.analysed, self.analysed) = (true, self.analysed + 1);
            }
        }
        Ok(())
    }

    /// Takes a page out of the store altogether, as if its place had never been captured.
    /// A page found by how it begins, for an offline render: lent at `index`, over what is lent
    /// there (stems of another version of the song), never over audio captured there. The audio
    /// thread's slot takes it in place of the one it had; the instance's list is left as it is.
    fn lend_over(&mut self, index: usize, page: Page, mix: Mix) -> bool {
        match self.pages.get(&index) {
            _ if index >= self.max_pages => return false,
            // Audio captured here is replaced only when it is not what plays there now (which
            // `by_start` proved the borrowed page's start is): another version, captured before.
            Some(there) if there.lent.is_none() && there.audio[..store::PREFIX] == mix[..store::PREFIX] => return false,
            Some(there) => {
                (self.full, self.analysed) = (self.full + u64::from(there.count != PAGE), self.analysed + u64::from(!there.analysed));
                self.stale |= self.job.contains(&index);
            }
            None => (self.full, self.analysed) = (self.full + 1, self.analysed + 1),
        }
        let audio: Box<[[f32; 2]]> = mix.clone();
        self.pages.insert(index, Captured { audio, covered: [u64::MAX; PAGE / 64], count: PAGE, analysed: true, looked: true, lent: Some(Box::new([0; PAGE / 64])) });
        self.outbox.push_back(Update::Lend(index, page, mix));
        self.borrowed.insert(index);
        true
    }

    /// Takes the page at `index` back from the audio thread. One the instance's list has there is
    /// no longer the instance's; a borrowed one (`lend_over`) never was, and the list keeps what
    /// it names there.
    fn drop_page(&mut self, index: usize) {
        if self.borrowed.remove(&index) {
            self.spared.insert(index);
        }
        self.outbox.push_back(Update::Drop(index));
    }

    fn remove(&mut self, index: usize) {
        if let Some(page) = self.pages.remove(&index) {
            self.full -= u64::from(page.count == PAGE);
            if page.analysed {
                self.analysed -= 1;
                self.drop_page(index);
            }
        }
        self.stale |= self.job.contains(&index);
    }

    /// Keeps on disk the pages that `publish` just put into the outbox (those from `from` on),
    /// before the audio thread gets them: they are made what the file holds, so this object and
    /// every object that reads the file later play the very same stems.
    fn keep(&mut self, disk: &mut Disk, from: usize) {
        let (mut pages, mut others) = (Vec::new(), Vec::new());
        for update in self.outbox.drain(from.min(self.outbox.len())..) {
            match update {
                Update::Put(index, page) if self.pages.contains_key(&index) => pages.push((index, page)),
                other => others.push(other),
            }
        }
        let (rate, model) = (disk.list.rate, disk.list.model);
        let mut fresh: Vec<Fresh> = pages.iter_mut().filter_map(|(index, page)| self.pages.get(index).map(|captured| Fresh { index: *index, key: store::page_key(&captured.audio, rate, &model), page, mix: &captured.audio })).collect();
        disk.keep(&mut fresh);
        drop(fresh);
        self.outbox.extend(others);
        self.outbox.extend(pages.into_iter().map(|(index, page)| Update::Put(index, page)));
    }

    /// Looks fully captured pages without stems up on disk by their content: those that another
    /// instance made from the very same audio wait to be read from now on. Up to `most` a call.
    /// True when one was found.
    fn find_on_disk(&mut self, disk: &mut Disk, most: usize) -> bool {
        let (rate, model) = (disk.list.rate, disk.list.model);
        let keys: Vec<(usize, store::Key)> = self.pages.iter_mut().filter(|(_, page)| page.count == PAGE && !page.analysed && !page.looked).take(most).map(|(index, page)| {
            page.looked = true;
            (*index, store::page_key(&page.audio, rate, &model))
        }).collect();
        !keys.is_empty() && disk.find(&keys) > 0
    }

    /// Takes in pages that were read from disk. One that is proven (found by the key of the
    /// audio that is captured at its place) is a page like any that was analysed; one from the
    /// instance's list is lent, with the audio it was made from, where nothing was captured yet.
    fn take_in(&mut self, disk: &mut Disk, lent: Vec<Lent>, found: &AtomicU32, missed: &AtomicU32) {
        for Lent { index, page, mix, proven } in lent {
            if index >= self.max_pages {
                continue;
            }
            match (self.pages.get_mut(&index), proven) {
                (Some(captured), true) if captured.count == PAGE && !captured.analysed && captured.looked => {
                    (captured.analysed, self.analysed) = (true, self.analysed + 1);
                    self.outbox.push_back(Update::Put(index, page));
                    disk.adopt();
                    missed.fetch_add(1, Release);
                }
                (None, false) => {
                    let audio: Box<[[f32; 2]]> = mix.clone();
                    self.pages.insert(index, Captured { audio, covered: [u64::MAX; PAGE / 64], count: PAGE, analysed: true, looked: true, lent: Some(Box::new([0; PAGE / 64])) });
                    (self.full, self.analysed) = (self.full + 1, self.analysed + 1);
                    self.outbox.push_back(Update::Lend(index, page, mix));
                }
                // Audio was captured there meanwhile, or changed since it was looked up: the
                // page is not taken; it is looked up again, or analysed.
                _ => {
                    disk.forget(index);
                    continue;
                }
            }
            found.fetch_add(1, Release);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run(rate: f64, max_pages: usize, shared: &Shared, plan: &Plan, ends: Ends, disk: Option<Disk>, restored: Restored, shelf: (Arc<Shelf>, u32)) {
    let (shelf, mut seen) = shelf;
    let Ends { mut asks, mut capture, mut updates, mut trash, mut mixes, mut orders, mut arrivals, mut scrap } = ends;
    // Asks answered; told once what they found is on its way to the audio thread.
    let mut answered = 0u64;
    let mut made: VecDeque<Arrival> = VecDeque::new();
    let mut store = Store { pages: BTreeMap::new(), max_pages, outbox: VecDeque::new(), full: 0, analysed: 0, job: 0..0, stale: false, fresh: false, borrowed: BTreeSet::new(), spared: BTreeSet::new() };
    let mut disk = disk;
    // Pages whose stems were read from disk: the audio thread has them already, and the audio
    // they were made from is here to tell whether the same audio plays.
    for (index, audio) in restored {
        store.pages.insert(index, Captured { audio, covered: [u64::MAX; PAGE / 64], count: PAGE, analysed: true, looked: true, lent: Some(Box::new([0; PAGE / 64])) });
        (store.full, store.analysed) = (store.full + 1, store.analysed + 1);
    }
    if let Some(disk) = &disk {
        disk.sweep();
    }
    // The page the capture was at last: what is still to be read from disk is read from there on.
    let mut playhead = 0usize;
    // A list that was taken without an identifier is some instance's, not surely this one's.
    // The first of its pages that audio plays over decides: the same audio, and the list is
    // this instance's; other audio, and none of the list stays (in a session with several
    // instances each would otherwise hold another one's song in memory).
    let mut job: Option<stems::Job> = None;
    // An analysis that was cancelled and has not ended: the next one waits for it, so there is
    // never more than one in the engine, and never two songs' worth of memory.
    let mut ending: Option<stems::Job> = None;
    let mut last_capture = Instant::now();
    let mut error = ERROR_NONE;
    let mut model_version = 0;
    let mut active_model = shared.model.lock().ok().and_then(|model| model.clone());
    // A move of the stems under way: where to (a folder, or this computer), and the files it put there.
    let mut moving: Option<(Option<PathBuf>, Vec<PathBuf>)> = None;
    // Updates at the front of the outbox that were made for a list this object no longer has:
    // their drops leave no list (a page lent from the old one is not the new one's to forget).
    let mut unscoped = 0usize;
    // The model could not be identified on the last pass: its file cannot be opened or read.
    let mut unreadable = false;
    // When the worker last looked whether a missing session folder came back, and what it last
    // told the page of a folder that refused a write.
    let (mut looked_back, mut fell_back) = (Instant::now(), false);
    // When the worker last looked which installed model is in use (installed or switched to by any
    // instance, or picked for this session).
    let mut looked_model = Instant::now();
    let used = |path: &Option<PathBuf>| path.as_ref().and_then(|path| crate::model_at(shared.checked, path)).map_or(0, |index| index as u32 + 1);
    shelf.model.store(used(&active_model), Release);
    // When its file was written: a damaged one may be installed again at the same place.
    let written = |path: &Option<PathBuf>| std::fs::metadata(path.as_ref()?).ok()?.modified().ok();
    let mut active_written = written(&active_model);
    // When the worker last looked at the folders for the page (`session::look`); `None`: now.
    let mut looked: Option<Instant> = None;
    // Since when a Remove waits for a worker let go.
    let mut removing: Option<Instant> = None;
    // What a test reads of this worker's end (`Hold::ended`).
    let (mut stalled, mut rounds) = (0, 0u64);
    'work: while !shared.stop.load(Acquire) {
        rounds += 1;
        let stall = shared.stall_ms.swap(0, AcqRel);
        stalled += stall;
        if stall > 0 {
            // Like a read from a disk that does not answer: deaf to the stop.
            thread::sleep(Duration::from_millis(stall));
        }
        let slow = shared.slow_ms.load(Acquire);
        if slow > 0 {
            thread::sleep(Duration::from_millis(slow));
        }
        // Let go while it was deaf (the end waits a second for it, then lets it go): a newer
        // worker has the shelf. So below, wherever a pass that went on regardless would touch it.
        if shared.stop.load(Acquire) {
            break 'work;
        }
        let mut busy = false;
        if !shared.checked.is_empty() && looked_model.elapsed() >= Duration::from_secs(1) {
            looked_model = Instant::now();
            let (path, was) = (crate::checked_path(shared.checked), active_written);
            shelf.model.store(used(&path), Release);
            active_written = written(&path);
            if active_model.is_none() {
                if let (Some(_), Ok(mut model)) = (&path, shared.model.lock()) {
                    *model = path;
                    // Nothing was analysed or lent without a model: the change clears nothing that counts.
                    shared.model_version.fetch_add(1, Release);
                }
            } else if path.is_some() && (path != active_model || active_written != was) {
                // The user took another of the installed models, or this one is installed again. The
                // stems there are stay, in memory and on disk; what has none yet, a running analysis
                // included, is the new one's.
                if let (Some(disk), Some(path)) = (&mut disk, &path) {
                    disk.remodel(path);
                }
                store.pages.values_mut().for_each(|page| page.looked &= page.analysed);
                store.stale |= job.is_some();
                error = ERROR_NONE;
                active_model = path;
            }
        }
        if shared.model_version.load(Acquire) != model_version {
            if let Ok(model) = shared.model.lock() {
                active_model = model.clone();
                model_version = shared.model_version.load(Acquire);
            }
            // The main thread has cleared its page table. Preserve captured input for the
            // new analysis and discard old publications before they can change its list.
            let lent: Vec<usize> = store.pages.iter().filter(|(_, page)| page.lent.is_some()).map(|(index, _)| *index).collect();
            lent.into_iter().for_each(|index| store.remove(index));
            let old: Vec<usize> = store.pages.iter().filter(|(_, page)| page.analysed).map(|(index, _)| *index).collect();
            old.into_iter().for_each(|index| store.invalidate(index));
            store.outbox.clear();
            store.spared.clear();
            unscoped = 0;
            store.pages.values_mut().for_each(|page| page.looked = false);
            store.stale |= job.is_some();
            match (&mut disk, &active_model) {
                (Some(disk), Some(model)) => disk.remodel(model),
                // The model came after the start: its stems are kept where the place says, as if
                // it had been there (`prepare`).
                (None, Some(model)) => {
                    // Opened without the lock: the page reads the place meanwhile.
                    let place = shelf.lock().place.clone();
                    disk = Disk::open_for(&place, rate.round() as u32, Some(model), crate::installed_paths(shared.checked), max_pages);
                    shared.opened_now(disk.is_some());
                    let mut hold = shelf.lock();
                    // Let go while it opened: the identifier is the newer worker's to give.
                    if shared.stop.load(Acquire) {
                        break 'work;
                    }
                    if let (Some(open), None) = (&disk, hold.place.identifier) {
                        hold.place.identifier = Some(open.identifier);
                        hold.write();
                    }
                }
                _ => {}
            }
            shared.found.store(0, Release);
            shared.missed.store(0, Release);
            error = ERROR_NONE;
        }
        // The user chose a folder, or a load named another instance: the same identifier keeps
        // its pages and brings its files; another one gives back what was lent and opens its own.
        if let Some(place) = session::changed(&shelf, &mut seen) {
            looked = None;
            match &mut disk {
                // The same instance in another folder that holds its own list (a load of a copy
                // of the project): that list is the instance's now, opened as below; what this
                // object holds is never flushed into it.
                Some(open) if Some(open.identifier) == place.identifier && !open.another_list_in(place.folder.as_deref()) => open.set_folder(place.folder),
                _ => {
                    if let Some(open) = &mut disk {
                        open.flush();
                        if let Some((to, placed)) = moving.take() {
                            open.take_back(&to.clone().unwrap_or_else(|| open.home().to_path_buf()), &placed);
                            if !shared.stop.load(Acquire) {
                                shelf.not_moved(to, "the session named another instance meanwhile");
                            }
                        }
                    }
                    let lent: Vec<usize> = store.pages.iter().filter(|(_, page)| page.lent.is_some()).map(|(index, _)| *index).collect();
                    lent.into_iter().for_each(|index| store.remove(index));
                    unscoped = store.outbox.len();
                    disk = Disk::open_for(&place, rate.round() as u32, active_model.as_deref(), crate::installed_paths(shared.checked), max_pages);
                    shared.opened_now(disk.is_some());
                }
            }
            busy = true;
        }
        let pause = shared.pause_ms.swap(0, AcqRel);
        if pause > 0 {
            thread::sleep(Duration::from_millis(pause));
        }
        let (asked, wanted) = {
            let mut hold = shelf.lock();
            // Mover, the answer held and the orders are the newer worker's.
            if shared.stop.load(Acquire) {
                break 'work;
            }
            let mover = disk.is_some();
            hold.mover = mover;
            // An answer held for this worker (given before it started) with nothing on disk to
            // move: taken as it is.
            if let Some(folder) = hold.moving.take_if(|_| !mover) {
                (hold.answer, hold.owns, hold.note) = (if folder.is_some() { crate::record::Answer::Folder } else { crate::record::Answer::KeepHere }, true, None);
                hold.place.folder = folder;
                hold.write();
                shelf.moved();
            }
            // Orders given after a change of place not taken in yet wait for the next pass: each
            // is checked against the place it was given for.
            let asked = if shelf.version.load(Acquire) == seen { std::mem::take(&mut hold.orders) } else { Vec::new() };
            (asked, hold.moving.clone())
        };
        let mut asked = asked.into_iter();
        while let Some(order) = asked.next() {
            if matches!(order, Order::Remove { .. }) {
                // A worker let go still runs (deaf a while): its holds would keep the list, so the
                // Remove waits for its end, for the next pass, within REMOVE_WAIT; the orders after
                // it wait with it, in their order, before any given since.
                let waits = shelf.lock().running > 1 && removing.get_or_insert_with(Instant::now).elapsed() < REMOVE_WAIT;
                if waits {
                    let rest: Vec<Order> = std::iter::once(order).chain(asked.by_ref()).collect();
                    shelf.lock().orders.splice(0..0, rest);
                    break;
                }
                removing = None;
            }
            let shown = |folder: &Option<PathBuf>, open: &Disk| folder.as_deref() == open.named_folder();
            let note = match (order, &mut disk) {
                (Order::Choose { folder }, _) => session::choose(&shelf, folder),
                (Order::Approve { folder, identifier }, _) => session::approve(&shelf, folder, identifier),
                (Order::Forget { folder }, _) => session::forget(&shelf, &folder),
                (Order::Reapprove { folder, seen }, _) => session::reapprove(&shelf, &folder, &seen),
                (Order::Remove { folder, identifier }, Some(open)) if identifier == Some(open.identifier) && shown(&folder, open) => Some(session::removal_note(open.remove(), &store::unreachable_approved(open.home()))),
                (Order::RemoveUnused { folder }, Some(open)) if folder.is_some() && shown(&folder, open) => Some(session::removal_note(open.remove_unused(), &store::unreachable_approved(open.home()))),
                _ => Some(session::PLACE_CHANGED.to_string()),
            };
            if let Some(note) = note {
                shelf.lock().note = Some(note);
            }
            looked = None;
        }
        // What the page shows of the folders is looked at here, never on the host's thread: once a
        // second, and at once after a change of place or an order. The shelf is not held meanwhile.
        if looked.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
            looked = Some(Instant::now());
            let (home, folder) = {
                let hold = shelf.lock();
                (hold.place.home.clone(), hold.place.folder.clone())
            };
            let hold_ms = shared.look_hold_ms.swap(0, AcqRel);
            if hold_ms > 0 {
                thread::sleep(Duration::from_millis(hold_ms));
            }
            let look = session::look(home.as_deref(), folder);
            let mut hold = shelf.lock();
            if shared.stop.load(Acquire) {
                break 'work;
            }
            hold.look = Some(look);
        }
        if let Some(open) = &mut disk {
            // Another answer while a move is under way: what it put there goes, and the new one starts.
            if moving.as_ref().map(|(to, _)| to) != wanted.as_ref() {
                if let Some((to, placed)) = moving.take() {
                    open.take_back(&to.unwrap_or_else(|| open.home().to_path_buf()), &placed);
                }
                moving = wanted.map(|to| (to, Vec::new()));
            }
            if let Some((to, placed)) = &mut moving {
                let dir = to.clone().unwrap_or_else(|| open.home().to_path_buf());
                let step = open.move_step(&dir, placed);
                // Let go during the step: the move is taken back at the end, and the record is
                // the newer worker's to write.
                if shared.stop.load(Acquire) {
                    break 'work;
                }
                match step {
                    Ok(true) => busy = true,
                    // All there: the record names the new place only if the move is still wanted by
                    // this instance; else what it put there goes again.
                    Ok(false) => {
                        // A folder is approved once the stems are all there (Approve moves them
                        // first); Choose folder approved it already.
                        let still = shelf.lock().moving.as_ref() == Some(&*to);
                        let approved = match to.as_deref() {
                            Some(folder) if still => store::approve(open.home(), folder).map(|_| ()).map_err(|error| error.to_string()),
                            _ => Ok(()),
                        };
                        // Let go while the approval waited for its lock: the move is taken back at
                        // the end, and the record is the newer worker's to write.
                        if shared.stop.load(Acquire) {
                            break 'work;
                        }
                        match approved {
                            Err(why) => {
                                open.take_back(&dir, placed);
                                shelf.not_moved(to.clone(), &why);
                            }
                            Ok(()) if shelf.arrived(to.clone(), open.identifier) => {
                                if !open.list_written() {
                                    // Nothing moved: the folder, which cannot be written, held them all.
                                    shelf.lock().note = Some(format!("The folder {} is used: it holds every stem file already, and cannot be written", session::place_name(to)));
                                }
                                open.arrive(to.clone());
                            }
                            Ok(()) => open.take_back(&dir, placed),
                        }
                        (moving, busy) = (None, true);
                    }
                    Err(why) => {
                        open.take_back(&dir, placed);
                        shelf.not_moved(to.clone(), &why);
                        moving = None;
                    }
                }
            }
        }
        // The old places of moves are cleared once the session holds the record of the new one, and
        // never while a move is under way: one back to a place whose clearing waits would lose
        // what it placed there. Its arrival takes its destination out of what is cleared
        // (`arrive`); a move called off takes back what it placed.
        if let Some(open) = disk.as_mut().filter(|open| moving.is_none() && open.leaving()) {
            if shelf.saved() && !shared.stop.load(Acquire) {
                open.leave();
                busy = true;
            }
        }
        if let Some(open) = &mut disk {
            open.quick = shared.quick.load(Acquire);
        }
        // Copies a take-back found held are tried again, never while a move is under way.
        if let Some(open) = disk.as_mut().filter(|open| moving.is_none() && open.taking_back()) {
            open.take_back_held();
            busy = true;
        }
        // An offline render asks for stored pages by how they begin, before it plays them.
        while let Some(ask) = asks.pop() {
            if let Some(disk) = &mut disk {
                for Lent { index, page, mix, .. } in disk.by_start(ask.index, &ask.frames[..ask.len.min(ASK)], AHEAD, &shared.passes) {
                    if store.lend_over(index, page, mix) {
                        shared.found.fetch_add(1, Release);
                    }
                }
            }
            answered += 1;
            shared.passes.fetch_add(1, Release);
            busy = true;
        }
        // In batches: a render that is faster than the worker must not keep it from the tools,
        // the pages and the end of its thread.
        for _ in 0..BATCH {
            let Some(chunk) = capture.pop() else { break };
            let index = usize::try_from(chunk.position / PAGE as u64).unwrap_or(usize::MAX);
            playhead = index;
            store.write(chunk.position, &chunk.frames[..chunk.len.min(CHUNK)]);
            last_capture = Instant::now();
            busy = true;
        }
        let (supplied, seen) = shared.supplied.lock().map_or_else(|_| (Vec::new(), shared.supplies_seen.load(Acquire)), |mut inbox| (std::mem::take(&mut *inbox), shared.supplies.load(Acquire)));
        for (position, frames) in supplied {
            // In pieces, so a change is judged over a short stretch, as with captured input.
            for (k, piece) in frames.chunks(CHUNK).enumerate() {
                // A whole song takes a while: the module may be dropped meanwhile.
                if k % BATCH == 0 && shared.stop.load(Acquire) {
                    break 'work;
                }
                store.write(position.saturating_add((k * CHUNK) as u64), piece);
            }
            last_capture = Instant::now();
        }
        while trash.pop().is_some() {}
        while mixes.pop().is_some() {}
        // Tools that were switched on: made here, where allocating is allowed.
        while let Some((tool, generation)) = orders.pop() {
            let slow = shared.make_ms.load(Acquire);
            if slow > 0 {
                thread::sleep(Duration::from_millis(slow));
            }
            if let Some(module) = plan.make(tool, rate as f32) {
                made.push_back(Arrival { tool, generation, module });
            }
            shared.passes.fetch_add(1, Release);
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
            // A page that is taken back is no longer in the instance's list on disk.
            if let Update::Drop(index) = &update {
                let spared = store.spared.remove(index);
                if let (Some(disk), 0, false) = (&mut disk, unscoped, spared) {
                    disk.forget(*index);
                }
            }
            if let Err(back) = updates.push((model_version, update)) {
                store.outbox.push_front(back.1);
                break;
            }
            unscoped = unscoped.saturating_sub(1);
        }
        if store.outbox.is_empty() {
            shared.answers.store(answered, Release);
        }

        // What is on disk for this instance: the model's identity first (a large model is hashed
        // here, once), then the pages its list names, a stem file's worth a pass, from where the
        // capture is.
        let mut readable = true;
        if let Some(disk) = &mut disk {
            readable = disk.identify(true);
            if readable && disk.waiting() > 0 {
                let lent = disk.restore(playhead, (8 << 20) as u64, Duration::from_millis(20));
                store.take_in(disk, lent, &shared.found, &shared.missed);
                busy = true;
            }
            // A model that cannot be read: no page of it can come, so no block waits for one.
            shared.loading.store(if readable { disk.pending() } else { 0 }, Release);
            shared.kept.store(disk.kept, Release);
            if disk.fell_back != fell_back && !shared.stop.load(Acquire) {
                fell_back = disk.fell_back;
                shelf.lock().fell_back = fell_back;
            }
            if looked_back.elapsed() >= Duration::from_secs(1) {
                looked_back = Instant::now();
                busy |= disk.relocate();
            }
        }
        if ending.as_ref().is_some_and(stems::Job::is_finished) {
            ending = None;
        }
        if store.fresh {
            (store.fresh, error) = (false, ERROR_NONE);
        }
        // Known at once, and no analysis is started with it; a file that is back clears it.
        if !readable {
            error = ERROR_MODEL_UNUSABLE;
        } else if unreadable && error == ERROR_MODEL_UNUSABLE {
            error = ERROR_NONE;
        }
        unreadable = !readable;
        if let Some(running) = &job {
            shared.progress.store(running.progress().to_bits(), Release);
            if store.stale {
                // The engine stops at its next check; its thread ends on its own.
                running.cancel();
                ending = job.take();
            } else if running.is_finished() {
                let result = job.take().map(stems::Job::join);
                let range = std::mem::replace(&mut store.job, 0..0);
                match result {
                    Some(Ok(stems)) => {
                        let before = store.outbox.len();
                        error = store.publish(range, &stems).err().unwrap_or(ERROR_NONE);
                        if let Some(disk) = &mut disk {
                            store.keep(disk, before);
                        }
                    }
                    Some(Err(stems::Error::Cancelled)) | None => {}
                    Some(Err(stems::Error::Model(_))) => error = ERROR_MODEL_UNUSABLE,
                    Some(Err(_)) => error = ERROR_ENGINE,
                }
            }
        } else if error == ERROR_NONE && ending.is_none() && last_capture.elapsed() >= IDLE && !disk.as_mut().is_some_and(|disk| disk.waiting() > 0 || store.find_on_disk(disk, MOST)) {
            if let Some(range) = store.next_run() {
                match &active_model {
                    Some(path) => {
                        shared.progress.store(0, Release);
                        shared.analyses.fetch_add(1, Release);
                        if !shared.stop.load(Acquire) {
                            shelf.lock().owns = true;
                        }
                        let (left, right) = (store.channel(&range, 0), store.channel(&range, 1));
                        job = Some(match shared.checked {
                            [] => stems::Job::start(path, left, right, rate),
                            checked => {
                                let (path, slow) = (path.clone(), shared.load_ms.load(Acquire));
                                let load = move || {
                                    thread::sleep(Duration::from_millis(slow));
                                    crate::load_checked(checked, &path)
                                };
                                stems::Job::start_with(load, left, right, rate)
                            }
                        });
                        (store.job, store.stale) = (range, false);
                    }
                    None => error = ERROR_NO_MODEL,
                }
            }
        }
        if job.is_none() {
            (store.job, store.stale) = (0..0, false);
            if let Some(disk) = &mut disk {
                disk.flush();
            }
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
        shared.supplies_seen.store(seen, Release);
        shared.passes.fetch_add(1, Release);
        // Nothing arriving and nothing to do (the module is switched off, or the song is analysed):
        // look ten times a second. The capture ring holds two seconds.
        let resting = job.is_none() && store.outbox.is_empty() && made.is_empty() && last_capture.elapsed() >= RESTING;
        // Copies left held after their tries (`retry_stranded`): only while nothing else waits on
        // the worker (no move, no lookup, no offline render), and only in folders its look reached.
        if let Some(open) = disk.as_mut().filter(|open| resting && !busy && moving.is_none() && !plan.offline.load(Acquire) && open.stranding()) {
            // Not under the shelf's lock: the tries read lists and stem files.
            let reach = shelf.lock().look.as_ref().map(session::Look::reach);
            if let Some((unreachable, all)) = reach {
                open.retry_stranded(&unreachable, all);
            }
        }
        // Parked, not asleep: dropping the module wakes it.
        thread::park_timeout(Duration::from_millis(if busy { 1 } else if resting { 100 } else { 10 }));
    }
    if let Some(running) = job {
        running.cancel();
    }
    if let Some(disk) = &mut disk {
        // A move under way goes no further: what it placed goes again. The record names the old
        // place, so nothing would ever clear those copies; the answer waits for the next worker.
        if let Some((to, placed)) = moving.take() {
            let dir = to.unwrap_or_else(|| disk.home().to_path_buf());
            disk.take_back(&dir, &placed);
        }
        // Let go (a newer worker started meanwhile): the list is the newer worker's, which may be
        // at another rate (`write_list` would replace it). What this one kept and did not list
        // stays for the sweep or Clean up, or is found again by its audio.
        let (newest, own) = (shelf.lock().worker, shared.generation.load(Acquire));
        let before = disk.end_state();
        if newest == own {
            disk.flush_at_end();
        }
        let note = format!("worker {own} ended (shelf's {newest}, stalled {stalled} ms, {rounds} passes): {}; before {before}; after {}", if newest == own { "flushed" } else { "not flushed" }, disk.end_state());
        shelf.lock().ended(note);
    } else {
        let note = format!("worker {} ended without a store (stalled {stalled} ms, {rounds} passes)", shared.generation.load(Acquire));
        shelf.lock().ended(note);
    }
}

/// The state as the page and the door report it: while a stretch handed over waits for the worker
/// (more were handed over than the stored state accounts for), or a feed is still handing an edit
/// over, "ready" is "captured": the stems are not yet those of what was handed over.
pub(crate) fn reported_state(shared: &Shared) -> u32 {
    let seen = shared.supplies_seen.load(Acquire);
    let state = shared.state.load(Acquire);
    if state == STATE_READY && (shared.handing.load(Acquire) || shared.supplies.load(Acquire) != seen) {
        STATE_CAPTURED
    } else {
        state
    }
}

/// An offline render's wait for the worker, a look every 0.2 ms: `look` says whether it still
/// waits, and if so how many passes the worker has ended (`Shared::passes`). Returns what of the
/// wait counts against the render's bound for a worker that hangs (time in which the worker had
/// ended no pass for longer than `HUNG`), and how long it took in all. It ends when the counted
/// time reaches `hung_most`, or the whole time `most` (a worker that works but does not deliver).
pub(crate) fn wait_offline(hung_most: Duration, most: Duration, tally: &mut Waits, mut look: impl FnMut() -> Option<u64>) -> (Duration, Duration) {
    let begun = Instant::now();
    let Some(mut seen) = look() else { return (Duration::ZERO, Duration::ZERO) };
    let (mut since, mut tick, mut hung) = (begun, begun, Duration::ZERO);
    while hung < hung_most && begun.elapsed() < most {
        // rt-lint: allow(RT-4) offline render only: waiting is what makes the render repeatable
        thread::sleep(Duration::from_micros(200));
        let Some(ended) = look() else { break };
        let now = Instant::now();
        if ended != seen {
            tally.steps += ended.wrapping_sub(seen);
            (seen, since) = (ended, now);
        } else if now - since > HUNG {
            hung += now - tick;
        }
        tally.longest_gap = tally.longest_gap.max(now - since);
        tick = now;
    }
    (tally.hung, tally.waited) = (tally.hung + hung, tally.waited + begun.elapsed());
    (hung, begun.elapsed())
}

/// What an offline render's waits for the worker came to (`wait_offline`), for a test to say why
/// a render played without its stems.
#[derive(Clone, Copy, Default)]
pub(crate) struct Waits {
    /// Waited in all, and of that what counted against the bound (no step for over `HUNG`).
    pub(crate) waited: Duration,
    pub(crate) hung: Duration,
    /// The longest time without a step of the worker, and the steps seen.
    pub(crate) longest_gap: Duration,
    pub(crate) steps: u64,
}

/// A worker that has ended no pass for longer than this is taken as hung (a disk that does not
/// answer): an offline render's wait for it counts against the render's bound from then on. One
/// that ends passes, however slowly (a busy machine), is waited for.
const HUNG: Duration = Duration::from_secs(1);

/// The reviewer's two tests of the store, from the review of 5be55ff, where each failed.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_keeps_the_waiting_page_after_analysed_context() {
        let mut store = Store {
            pages: BTreeMap::new(),
            max_pages: 4,
            outbox: VecDeque::new(),
            full: 0,
            analysed: 0,
            job: 0..0,
            stale: false,
            fresh: false,
            borrowed: BTreeSet::new(),
            spared: BTreeSet::new(),
        };
        store.write((2 * PAGE) as u64, &[[0.25, 0.25]; 2 * PAGE]);
        store.pages.get_mut(&2).unwrap().analysed = true;
        store.analysed = 1;

        let channel = [vec![0.125; PAGE], vec![0.25; PAGE]].concat();
        let result = stems::Stems {
            names: STEM_NAMES.iter().map(|name| (*name).to_owned()).collect(),
            audio: vec![[channel.clone(), channel]; STEMS],
        };
        store.publish(2..4, &result).unwrap();
        let Some(Update::Put(3, page)) = store.outbox.pop_front() else {
            panic!("the waiting page was not published");
        };
        assert!(page.iter().all(|&sample| sample == 0.25));
        assert!(store.outbox.is_empty());
        assert_eq!(store.analysed, 2);
    }

    /// Second look, item 2: a page found by how it begins, taken back because the audio there is
    /// not its audio, does not take the instance's own entry at that place out of its list.
    #[test]
    fn a_borrowed_page_taken_back_spares_the_lists_entry() {
        let mut store = Store {
            pages: BTreeMap::new(),
            max_pages: 2,
            outbox: VecDeque::new(),
            full: 0,
            analysed: 0,
            job: 0..0,
            stale: false,
            fresh: false,
            borrowed: BTreeSet::new(),
            spared: BTreeSet::new(),
        };
        let mix = Mix::try_from(vec![[0.25f32; 2]; PAGE].into_boxed_slice()).unwrap();
        let page = Page::try_from(vec![0.0f32; PAGE * STEMS * 2].into_boxed_slice()).unwrap();
        // Something must be lent there first: `lend_over` replaces only lent pages.
        store.pages.insert(0, Captured { audio: mix.clone(), covered: [u64::MAX; PAGE / 64], count: PAGE, analysed: true, looked: true, lent: Some(Box::new([0; PAGE / 64])) });
        (store.full, store.analysed) = (1, 1);
        assert!(store.lend_over(0, page, mix));
        store.outbox.clear();
        store.write(0, &[[0.5, -0.5]; 512]);
        assert!(matches!(store.outbox.pop_front(), Some(Update::Drop(0))));
        assert!(store.spared.contains(&0), "the flush leaves the list's entry at 0");
    }

    // Review section: Worker, model and capture budget.
    // Give the worker a complete, correctly named model result with one NaN.
    // The worker must reject the result or withhold the non-finite value from the audio thread.
    // Include this as a test-only child module of worker.rs to use its private store.
    #[test]
    fn model_results_never_publish_nonfinite_samples() {
        let mut store = Store {
            pages: BTreeMap::new(),
            max_pages: 1,
            outbox: VecDeque::new(),
            full: 0,
            analysed: 0,
            job: 0..0,
            stale: false,
            fresh: false,
            borrowed: BTreeSet::new(),
            spared: BTreeSet::new(),
        };
        store.write(0, &[[0.25, 0.25]; PAGE]);
        let mut result = stems::Stems {
            names: STEM_NAMES.iter().map(|name| (*name).to_owned()).collect(),
            audio: vec![[vec![0.0625; PAGE], vec![0.0625; PAGE]]; STEMS],
        };
        result.audio[0][0][17] = f32::NAN;

        if store.publish(0..1, &result).is_err() {
            assert!(store.outbox.is_empty(), "a rejected result still staged pages");
        } else {
            let Some(Update::Put(0, page)) = store.outbox.pop_front() else {
                panic!("a successful page publish did not stage the expected update");
            };
            assert!(page[17].is_finite(), "published stem sample 17 is {}", page[17]);
        }
    }

    // Review section: Worker, model and capture budget.
    // Append one page to a long contiguous recording that already has stems.
    // The next analysis must reach the new page. Bounded prior context is allowed.
    // Include this as a test-only child module of worker.rs to use its private store.
    #[test]
    fn append_does_not_schedule_the_entire_ready_take() {
        const READY: usize = 256;
        let mut store = Store {
            pages: BTreeMap::new(),
            max_pages: READY + 1,
            outbox: VecDeque::new(),
            full: 0,
            analysed: 0,
            job: 0..0,
            stale: false,
            fresh: false,
            borrowed: BTreeSet::new(),
            spared: BTreeSet::new(),
        };
        let samples = [[0.25, 0.25]; PAGE];
        for index in 0..READY {
            store.write((index * PAGE) as u64, &samples);
            store.pages.get_mut(&index).unwrap().analysed = true;
            store.analysed += 1;
        }
        assert_eq!(store.next_run(), None);

        store.write((READY * PAGE) as u64, &samples);
        let range = store.next_run().expect("no analysis scheduled for the appended page");
        assert!(range.contains(&READY), "range {range:?} missed the appended page");
        assert!(range.start > 0, "range {range:?} rescheduled the entire ready take");
    }
}
