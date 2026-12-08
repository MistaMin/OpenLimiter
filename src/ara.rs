//! ARA 2: Stem Mastering has its stems before anything plays.
//!
//! A host binds OpenLimiter (built with the ARA SDK, `scripts/build.sh`) to an ARA document and
//! makes the instance the playback renderer of some regions; the format entry then plays those
//! regions into the plugin's input (OpenPluginSDK `native/ara/ara_glue.cpp`, `Renderer::render`).
//! This feed hands Stem Mastering that same input ahead of time through its [`Door`], so the
//! worker analyses it without a playback pass. While the host plays, the module records its
//! input as always; it finds it equal to what it was handed and keeps the stems.
//!
//! The rule (an owner decision, kept here and nowhere else): **ARA feeds Stem Mastering only
//! while it is the first module of the chain**, that is switched on with no switched-on slot
//! before it. Only then is its input the regions themselves (times the plugin's input gain,
//! which this feed applies as the plugin does). In any other place it records its input while
//! the host plays, as without ARA. What the user sees:
//! - first in the chain: the stems are analysed as soon as the clips are there, moved, trimmed,
//!   split or changed, with nothing played;
//! - moved behind another module (or one is switched on in front of it): what it was handed is no
//!   longer its input, so it passes the audio through (its tools do nothing) until the host has
//!   played the song once through it; then the stems are those of its input, as without ARA;
//! - moved back to the front: the clips are handed over again at once and analysed again.
//!
//! Threads: the document listener runs on the ARA model thread (the host's main thread) and only
//! reads the sources, each once per content; the feed's own thread cuts the regions out, mixes
//! them as the format entry does and hands them over, and looks at the chain ten times a second.
//! Nothing here runs on the audio thread.

use crate::shared::Shared;
use crate::{SlotInfo, LAYOUT};
use openplugin::core::ara::{sample_at, Event, Link, Role, SourceKey};
use stem_master::{Door, Record};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::{Acquire, Relaxed, Release}};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

/// The chain slot of Stem Mastering (`modules` in `lib.rs`).
const STEMS: &str = "stems";

/// How long the feed's thread waits for news before it looks at the chain again.
const LOOK: Duration = Duration::from_millis(100);

/// One source's samples as the host has them: one `Vec` per channel.
struct Audio {
    key: SourceKey,
    content: u64,
    rate: f64,
    channels: Vec<Vec<f32>>,
}

/// One region this instance plays: its place in ARA's seconds, as the SDK's `Region` has it.
#[derive(Clone)]
struct Play {
    song: (f64, f64),
    source: (f64, f64),
    audio: Arc<Audio>,
}

/// A stretch of one region in song samples: song sample `t` in `from..to` plays source sample
/// `t + offset`.
struct Part {
    play: usize,
    from: i64,
    to: i64,
    offset: i64,
}

/// Neighbouring parts and the silence around them, out to whole pages of the module.
struct Island {
    start: i64,
    end: i64,
    /// Indices into the parts, in the order the format entry adds them up (the document's).
    parts: Vec<usize>,
}

/// What an island was made of, to see whether it changed since it was handed over.
#[derive(Clone, PartialEq, Debug)]
struct Mark {
    parts: Vec<(u64, u64, i64, i64, i64)>,
    gains: [u32; 2],
    channels: usize,
}

struct Inner {
    stop: bool,
    /// The plugin's last `prepare`: sample rate and main channels.
    format: Option<(f64, usize)>,
    /// What the instance plays as the playback renderer, and how often that changed.
    plays: Arc<Vec<Play>>,
    changes: u64,
    /// Every source read so far, by key, with the content it was read at.
    read: HashMap<SourceKey, Arc<Audio>>,
    /// Stretches handed to Stem Mastering so far.
    handed: u64,
}

struct State {
    inner: Mutex<Inner>,
    wake: Condvar,
    /// The plugin's parameter values and Stem Mastering's door.
    plugin: Arc<Shared>,
}

/// The ARA feed of one plugin object. Made with it; a thread only once the host binds it.
pub(crate) struct Feed {
    state: Arc<State>,
    thread: Option<JoinHandle<()>>,
}

fn lock(state: &State) -> MutexGuard<'_, Inner> {
    state.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Feed {
    pub(crate) fn new(plugin: Arc<Shared>) -> Self {
        let inner = Inner { stop: false, format: None, plays: Arc::new(Vec::new()), changes: 0, read: HashMap::new(), handed: 0 };
        Self { state: Arc::new(State { inner: Mutex::new(inner), wake: Condvar::new(), plugin }), thread: None }
    }

    /// The plugin was prepared. Main thread.
    pub(crate) fn prepared(&self, sample_rate: f32, channels: usize) {
        lock(&self.state).format = Some((f64::from(sample_rate), channels));
        self.state.wake.notify_all();
    }

    /// The host bound the instance (`Plugin::set_ara`): follow its document. Main thread.
    /// Returns the modules' session in the document's archive (`AraSession`).
    pub(crate) fn bind(&mut self, link: &Link) -> Arc<AraSession> {
        if self.thread.is_none() {
            let state = Arc::clone(&self.state);
            self.thread = std::thread::Builder::new().name("openlimiter-ara".into()).spawn(move || run(&state)).ok();
        }
        // The listener lives in the SDK as long as the link; it must not keep the plugin's state.
        let state = Arc::downgrade(&self.state);
        let session = AraSession::new(link);
        let heard = Arc::downgrade(&session);
        link.set_listener(move |link, event| {
            if !matches!(event, Event::EditBegan) {
                if let Some(state) = Weak::upgrade(&state) {
                    refresh(&state, link);
                }
                if let Some(session) = Weak::upgrade(&heard) {
                    session.heard();
                    session.catch_up();
                }
            }
        });
        refresh(&self.state, link);
        session
    }

    /// The host bound the instance to an ARA document.
    pub(crate) fn bound(&self) -> bool {
        self.thread.is_some()
    }
}

/// What `SessionData::on_load` keeps.
type Listener = Arc<dyn Fn(&[u8]) + Send + Sync>;

/// The modules' session (`olm_api::SessionData`) when the instance is bound to ARA: Stem
/// Mastering's record kept in the host's ARA archive, whole, in the data of each source this
/// instance plays. The document's data is shared by every instance of the document, so nothing
/// of one instance goes there. A source that holds another instance's record is never written:
/// the first instance to name a source keeps it. The module reads and writes one record, as
/// without ARA; a restore of the archive reaches it as a load. A write the host refuses (not on
/// the ARA model thread) is written again on the model thread at the next event, after the module
/// has heard any load; until then the session does not hold the module's record, and its page
/// says so.
// shortcut: one record (one list) for all the sources this instance plays; a list per source, as
// the design has it, comes when the store can hold several (the plan's step 5).
pub(crate) struct AraSession {
    me: Weak<AraSession>,
    link: Link,
    listeners: Mutex<Vec<(u64, Listener)>>,
    next: AtomicU64,
    /// What the archive said when last looked at, and a count of its changes.
    last: Mutex<Vec<u8>>,
    generation: AtomicU64,
    /// A write of the module's own is under way: the events it causes are not loads (the module
    /// may hold its own lock while it writes).
    writing: AtomicBool,
    /// The module's record as it last set it, and whether that write is still to be done.
    own: Mutex<Option<Vec<u8>>>,
    pending: AtomicBool,
}

/// Takes a listener off when it is dropped.
struct Off(Weak<AraSession>, u64);

impl Drop for Off {
    fn drop(&mut self) {
        if let Some(session) = self.0.upgrade() {
            session.listeners.lock().unwrap_or_else(PoisonError::into_inner).retain(|(id, _)| *id != self.1);
        }
    }
}

impl AraSession {
    pub(crate) fn new(link: &Link) -> Arc<Self> {
        let session = Arc::new_cyclic(|me| Self { me: me.clone(), link: link.clone(), listeners: Mutex::new(Vec::new()), next: AtomicU64::new(0), last: Mutex::new(Vec::new()), generation: AtomicU64::new(0), writing: AtomicBool::new(false), own: Mutex::new(None), pending: AtomicBool::new(false) });
        *session.last.lock().unwrap_or_else(PoisonError::into_inner) = session.compose();
        session
    }

    /// The sources this instance plays.
    fn sources(&self) -> Vec<SourceKey> {
        let mut keys: Vec<SourceKey> = self.link.regions(Role::PlaybackRenderer).iter().map(|region| region.source).collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    /// The record the archive holds for this instance: of the sources it plays (by key), the first
    /// whose record names the module's identifier; else one that every source it plays holds, with
    /// one identifier (a restored instance: it named them all). Sources that disagree, or some not
    /// named, may be another instance's: then empty, and the module keeps its own identifier.
    fn compose(&self) -> Vec<u8> {
        let Some(doc) = self.link.document() else { return Vec::new() };
        let mine = self.own.lock().unwrap_or_else(PoisonError::into_inner).as_deref().and_then(Record::decode).and_then(|record| record.identifier);
        let records: Vec<Option<Record>> = self.sources().into_iter().map(|source| doc.source_data(source).and_then(Record::decode)).collect();
        if let Some(own) = records.iter().flatten().find(|record| mine.is_some() && record.identifier == mine) {
            return own.encode().unwrap_or_default();
        }
        let first = records.first().cloned().flatten();
        let all = first.as_ref().is_some_and(|first| records.iter().all(|record| record.as_ref().is_some_and(|record| record.identifier == first.identifier)));
        first.filter(|_| all).and_then(|record| record.encode()).unwrap_or_default()
    }

    /// Writes `bytes` (the module's record) into each source this instance plays that holds no
    /// record, one without an identifier, or this very identifier's; never over another
    /// instance's. False when the archive refused a write (not on the ARA model thread, the
    /// document gone) or no source could take it.
    fn write_own(&self, bytes: &[u8]) -> bool {
        let (Some(record), Some(doc)) = (Record::decode(bytes), self.link.document()) else { return false };
        self.writing.store(true, Release);
        let (mut written, mut taken) = (true, false);
        for source in self.sources() {
            let there = doc.source_data(source).and_then(Record::decode);
            if there.is_some_and(|there| there.identifier.is_some() && there.identifier != record.identifier) {
                continue;
            }
            taken = true;
            if doc.source_data(source) != Some(bytes) {
                written &= self.link.set_source_data(source, bytes.to_vec());
            }
        }
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = self.compose();
        self.writing.store(false, Release);
        written && taken
    }

    /// The archive may have changed (a restore, another instance's write): the modules hear it
    /// as a load. ARA model thread, from the feed's listener.
    pub(crate) fn heard(&self) {
        if self.writing.load(Acquire) {
            return;
        }
        let now = self.compose();
        {
            let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
            if *last == now {
                return;
            }
            last.clone_from(&now);
        }
        self.generation.fetch_add(1, Release);
        let listeners: Vec<Listener> = self.listeners.lock().unwrap_or_else(PoisonError::into_inner).iter().map(|(_, listener)| Arc::clone(listener)).collect();
        listeners.iter().for_each(|listener| listener(&now));
    }

    /// On the model thread, after the module heard any load: a write that was refused is done now,
    /// and a source assigned since, that holds no record, gets the module's.
    pub(crate) fn catch_up(&self) {
        if self.writing.load(Acquire) {
            return;
        }
        let Some(own) = self.own.lock().unwrap_or_else(PoisonError::into_inner).clone() else { return };
        let unnamed = self.link.document().is_some_and(|doc| self.sources().into_iter().any(|source| doc.source_data(source).is_none()));
        if self.pending.load(Acquire) || unnamed {
            self.pending.store(!self.write_own(&own), Release);
        }
    }
}

impl olm_api::SessionData for AraSession {
    fn get(&self) -> Arc<[u8]> {
        Arc::from(self.compose())
    }

    /// The record into each source this instance plays that is free for it (`write_own`). False
    /// when that could not be done now; it is tried again on the model thread (`catch_up`).
    fn set(&self, bytes: &[u8]) -> bool {
        if Record::decode(bytes).is_none() {
            return false;
        }
        *self.own.lock().unwrap_or_else(PoisonError::into_inner) = Some(bytes.to_vec());
        let written = self.write_own(bytes);
        self.pending.store(!written, Release);
        self.generation.fetch_add(1, Release);
        written
    }

    fn on_load(&self, listener: Box<dyn Fn(&[u8]) + Send + Sync>) -> Box<dyn std::any::Any + Send> {
        let id = self.next.fetch_add(1, Relaxed);
        self.listeners.lock().unwrap_or_else(PoisonError::into_inner).push((id, Arc::from(listener)));
        Box::new(Off(self.me.clone(), id))
    }

    fn generation(&self) -> u64 {
        self.generation.load(Acquire)
    }
}

impl crate::OpenLimiter {
    /// Where Stem Mastering keeps its stems, as its page shows it. For tests.
    #[doc(hidden)]
    pub fn stems_storage(&self) -> Option<stem_master::Storage> {
        self.shared.stems_storage.get().cloned()
    }

    /// Stem Mastering's analysis state (`stem_master::STATE_*`); `None` before `prepare`. For tests.
    #[doc(hidden)]
    pub fn stems_state(&self) -> Option<u32> {
        self.shared.stems_door.get()?.state()
    }

    /// How many stretches the ARA feed has handed Stem Mastering so far. For tests.
    #[doc(hidden)]
    pub fn ara_handed(&self) -> u64 {
        lock(&self.ara.state).handed
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        lock(&self.state).stop = true;
        self.state.wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The document as it is now: what the instance plays, each source read once per content.
/// ARA model thread.
fn refresh(state: &State, link: &Link) {
    let doc = link.document();
    if doc.as_ref().is_some_and(|doc| doc.is_editing()) {
        return; // the host is in the middle of an edit: its end comes as `EditEnded`
    }
    let regions = if doc.is_some() { link.regions(Role::PlaybackRenderer) } else { Vec::new() };
    let mut inner = lock(state);
    let mut plays = Vec::new();
    for region in &regions {
        let Some(source) = doc.as_ref().and_then(|doc| doc.source(region.source)) else { continue };
        if !source.samples_readable || source.sample_count == 0 {
            continue; // the format entry plays silence for it
        }
        let audio = match inner.read.get(&source.key) {
            Some(audio) if audio.content == source.content => Arc::clone(audio),
            _ => {
                let Ok(frames) = usize::try_from(source.sample_count) else { continue };
                let mut channels = vec![vec![0.0f32; frames]; source.channels.max(1) as usize];
                let mut out: Vec<&mut [f32]> = channels.iter_mut().map(Vec::as_mut_slice).collect();
                if !link.read_audio(source.key, 0, &mut out) {
                    continue;
                }
                let audio = Arc::new(Audio { key: source.key, content: source.content, rate: source.sample_rate, channels });
                inner.read.insert(source.key, Arc::clone(&audio));
                audio
            }
        };
        plays.push(Play { song: (region.start_in_song, region.end_in_song()), source: (region.start_in_source, region.end_in_source()), audio });
    }
    // A source no region of this instance plays any more is not kept.
    inner.read.retain(|key, _| plays.iter().any(|play| play.audio.key == *key));
    inner.plays = Arc::new(plays);
    inner.changes += 1;
    state.wake.notify_all();
}

/// The feed's thread: hands over what changed whenever the document, the chain or the module's
/// timeline does.
fn run(state: &State) {
    let mut fed: HashMap<(i64, i64), Mark> = HashMap::new();
    let mut first = false;
    let mut generation = 0;
    let mut seen = u64::MAX;
    let mut inner = lock(state);
    while !inner.stop {
        if inner.changes == seen {
            inner = state.wake.wait_timeout(inner, LOOK).map_or_else(|poisoned| poisoned.into_inner().0, |(inner, _)| inner);
            if inner.stop {
                break;
            }
        }
        seen = inner.changes;
        let (plays, format) = (Arc::clone(&inner.plays), inner.format);
        drop(inner);
        feed(state, &plays, format, &mut fed, &mut first, &mut generation);
        inner = lock(state);
    }
}

fn feed(state: &State, plays: &[Play], format: Option<(f64, usize)>, fed: &mut HashMap<(i64, i64), Mark>, first: &mut bool, generation: &mut u64) {
    let plugin = &state.plugin;
    let (Some(door), Some((rate, channels))) = (plugin.stems_door.get(), format) else { return };
    if !stems_first(plugin) {
        *first = false;
        return;
    }
    if door.state().is_none() {
        return; // not prepared yet
    }
    // Back in front, or a new timeline (a new sample rate): everything is handed over again.
    if !*first || door.generation() != *generation {
        fed.clear();
    }
    (*first, *generation) = (true, door.generation());
    let gains = LAYOUT.input_gain.map(|index| 10f32.powf(plugin.value(index).unwrap_or(0.0) / 20.0));
    let (parts, islands) = islands(plays, rate);
    let marked = islands.iter().map(|island| {
        let mark = Mark {
            parts: island.parts.iter().map(|&p| (parts[p].from, parts[p].to, parts[p].offset, &plays[parts[p].play])).map(|(from, to, offset, play)| (play.audio.key.0, play.audio.content, from, to, offset)).collect(),
            gains: gains.map(f32::to_bits),
            channels,
        };
        (island, mark)
    });
    let todo: Vec<(&Island, Mark)> = marked.filter(|(island, mark)| fed.get(&(island.start, island.end)) != Some(mark)).collect();
    // The module does not report ready until the whole edit is handed over, however it is cut.
    struct Handing<'a>(&'a Door);
    impl Drop for Handing<'_> {
        fn drop(&mut self) {
            self.0.handing(false);
        }
    }
    let _handing = (!todo.is_empty()).then(|| {
        door.handing(true);
        Handing(door)
    });
    for (island, mark) in todo {
        if lock(state).stop {
            return;
        }
        let [left, right] = render(island, &parts, plays, channels, gains);
        if door.supply(island.start as u64, &left, &right) {
            fed.insert((island.start, island.end), mark);
            lock(state).handed += 1;
        }
    }
    fed.retain(|span, _| islands.iter().any(|island| (island.start, island.end) == *span));
}

/// Whether Stem Mastering is switched on and runs first: the chain's own order (`Chain::set`),
/// read from the parameter values the plugin shares.
fn stems_first(plugin: &Shared) -> bool {
    let slots = &LAYOUT.slots;
    let Some(me) = slots.iter().position(|slot| slot.key == STEMS) else { return false };
    let on = |slot: &SlotInfo| plugin.value(slot.on).is_some_and(|v| v >= 0.5);
    let at = |slot: &SlotInfo| plugin.value(slot.position).unwrap_or(f32::MAX);
    on(&slots[me]) && !slots.iter().enumerate().any(|(i, slot)| i != me && on(slot) && at(slot).total_cmp(&at(&slots[me])).then(i.cmp(&me)).is_lt())
}

/// The parts the format entry plays at `rate` and the islands they form. As
/// `Renderer::render`: a source at another rate is not played, and only where the region and
/// its source both have samples; the module's timeline starts at 0.
fn islands(plays: &[Play], rate: f64) -> (Vec<Part>, Vec<Island>) {
    let page = Door::PAGE as i64;
    let mut parts = Vec::new();
    for (index, play) in plays.iter().enumerate() {
        let frames = play.audio.channels.first().map_or(0, Vec::len) as i64;
        if play.audio.rate != rate || frames == 0 {
            continue;
        }
        let song = sample_at(play.song.0, rate)..sample_at(play.song.1, rate);
        let source = sample_at(play.source.0, play.audio.rate)..sample_at(play.source.1, play.audio.rate);
        let offset = source.start - song.start;
        let from = song.start.max(source.start.max(0) - offset).max(0);
        let to = song.end.min(source.end.min(frames) - offset);
        if from < to {
            parts.push(Part { play: index, from, to, offset });
        }
    }
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by_key(|&p| parts[p].from);
    let mut islands: Vec<Island> = Vec::new();
    for p in order {
        let (start, end) = (parts[p].from / page * page, (parts[p].to + page - 1) / page * page);
        match islands.last_mut() {
            Some(island) if start <= island.end => {
                island.end = island.end.max(end);
                island.parts.push(p);
            }
            _ => islands.push(Island { start, end, parts: vec![p] }),
        }
    }
    for island in &mut islands {
        island.parts.sort_unstable();
    }
    (parts, islands)
}

/// The module's input over an island: the parts added up as the format entry plays them into a
/// stream of `channels` (one: mono, else stereo), then as `OpenLimiter::run` takes it: a mono
/// stream as two equal channels, anything not normal as 0, the input gain.
fn render(island: &Island, parts: &[Part], plays: &[Play], channels: usize, gains: [f32; 2]) -> [Vec<f32>; 2] {
    let len = (island.end - island.start) as usize;
    let width = channels.clamp(1, 2);
    let mut out = [vec![0.0f32; len], vec![0.0f32; len]];
    for part in island.parts.iter().map(|&p| &parts[p]) {
        let source = &plays[part.play].audio.channels;
        for t in part.from..part.to {
            let (i, s) = ((t - island.start) as usize, (t + part.offset) as usize);
            if source.len() == width {
                for (c, channel) in source.iter().enumerate() {
                    out[c][i] += channel[s];
                }
            } else {
                let mono = source.iter().fold(0.0f32, |sum, channel| sum + channel[s]) / source.len() as f32;
                for channel in out.iter_mut().take(width) {
                    channel[i] += mono;
                }
            }
        }
    }
    if width == 1 {
        let [left, right] = &mut out;
        right.copy_from_slice(left);
    }
    for (channel, gain) in out.iter_mut().zip(gains) {
        for x in channel.iter_mut() {
            if !x.is_normal() {
                *x = 0.0;
            }
            if gain != 1.0 {
                *x *= gain;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Step 1 of the ARA plan copies the modules in front of Stem Mastering and renders the song
    /// through the copies; their stems are found again by a key over that audio only if a copy
    /// gives the very samples the live chain gives. So: for every module that can sit in front,
    /// at its defaults, is its output the same to the bit (1) in blocks of random sizes as in
    /// fixed blocks, and (2) after a stretch of silence as from a fresh object, and if not, after how
    /// long a silence (up to a minute) it is? A measurement: it
    /// prints the table and fails only on output that is not a number.
    #[test]
    fn every_module_in_front_measured_for_bit_exactness() {
        const BLOCK: usize = 512;
        const MOST: usize = 2048;
        let rate = 48_000.0f32;
        let n = (4.0 * rate) as usize;
        let silence = (1.5 * rate) as usize;
        // Music-like: noise through a slow level, with a burst every 0.3 s.
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
        };
        let input: Vec<[f32; 2]> = (0..n).map(|i| {
            let t = i as f32 / rate;
            let level = 0.25 * (1.0 + 0.8 * (t * 0.7).sin()) * if (t % 0.3) < 0.02 { 3.0 } else { 1.0 };
            [next() * level, next() * level]
        }).collect();
        let run = |key: &str, lead: usize, sizes: &mut dyn FnMut() -> usize| -> Vec<[f32; 2]> {
            let (_, _, mut module) = crate::modules(None).into_iter().find(|m| m.0 == key).unwrap();
            module.prepare(rate, MOST);
            let mut padded = vec![[0.0f32; 2]; lead];
            padded.extend_from_slice(&input);
            let (mut l, mut r): (Vec<f32>, Vec<f32>) = padded.iter().map(|s| (s[0], s[1])).unzip();
            let mut at = 0;
            while at < l.len() {
                let len = sizes().clamp(1, MOST).min(l.len() - at);
                module.process(&mut l[at..at + len], &mut r[at..at + len]);
                at += len;
            }
            l.iter().zip(&r).skip(lead).map(|(a, b)| [*a, *b]).collect()
        };
        let compare = |a: &[[f32; 2]], b: &[[f32; 2]]| -> (usize, f32) {
            let differ = a.iter().zip(b).filter(|(x, y)| x[0].to_bits() != y[0].to_bits() || x[1].to_bits() != y[1].to_bits()).count();
            let most = a.iter().zip(b).map(|(x, y)| (x[0] - y[0]).abs().max((x[1] - y[1]).abs())).fold(0.0f32, f32::max);
            (differ, if most > 0.0 { 20.0 * most.log10() } else { f32::NEG_INFINITY })
        };
        let mut lcg = 12345u32;
        let mut random = move || {
            lcg = lcg.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            1 + (lcg >> 16) as usize % MOST
        };
        println!("module                    random blocks vs {BLOCK}: samples differing, largest difference | after {silence} samples of silence vs fresh: the same");
        for (key, name, _) in crate::modules(None) {
            if key == "stems" {
                continue;
            }
            let fixed = run(key, 0, &mut || BLOCK);
            assert!(fixed.iter().all(|s| s[0].is_finite() && s[1].is_finite()), "{name}");
            let (blocks, blocks_db) = compare(&fixed, &run(key, 0, &mut random));
            let (late, late_db) = compare(&fixed, &run(key, silence, &mut || BLOCK));
            println!("{name:<26}{blocks:>9} of {n}, {blocks_db:>7.1} dB | {late:>9} of {n}, {late_db:>7.1} dB");
            if late > 0 {
                // How long a silence makes it as new, if any length up to a minute does.
                let settled = [3.0f32, 6.0, 12.0, 30.0, 60.0].into_iter().find(|s| compare(&fixed, &run(key, (s * rate) as usize, &mut || BLOCK)).0 == 0);
                match settled {
                    Some(s) => println!("{name:<26}as new after {s} s of silence"),
                    None => println!("{name:<26}not as new after 60 s of silence"),
                }
            }
        }
    }

    const RATE: f64 = 48_000.0;
    const PAGE: i64 = Door::PAGE as i64;

    fn audio(key: u64, channels: Vec<Vec<f32>>) -> Arc<Audio> {
        Arc::new(Audio { key: SourceKey(key), content: 1, rate: RATE, channels })
    }

    fn play(audio: &Arc<Audio>, song: f64, from: f64, length: f64) -> Play {
        Play { song: (song, song + length), source: (from, from + length), audio: Arc::clone(audio) }
    }

    #[test]
    fn islands_are_the_regions_out_to_whole_pages() {
        let a = audio(1, vec![(0..96_000).map(|i| i as f32).collect()]);
        // 0.5 s into the source, at 1 s; the same source again a page after its end; one at 30 s.
        let plays = [play(&a, 1.0, 0.5, 0.5), play(&a, 1.5 + 4097.0 / RATE, 0.0, 0.25), play(&a, 30.0, 0.0, 0.1)];
        let (parts, found) = islands(&plays, RATE);
        assert_eq!(parts.len(), 3);
        assert_eq!((parts[0].from, parts[0].to, parts[0].offset), (48_000, 72_000, 24_000 - 48_000));
        assert_eq!(found.len(), 2, "the first two are within a page of each other");
        assert_eq!((found[0].start, found[0].end), (48_000 / PAGE * PAGE, (72_000 + 4097 + 12_000 + PAGE - 1) / PAGE * PAGE));
        assert_eq!(found[0].parts, [0, 1]);
        assert_eq!((found[1].start % PAGE, found[1].end % PAGE), (0, 0));
    }

    #[test]
    fn only_what_the_format_entry_plays() {
        let a = audio(1, vec![vec![1.0; 48_000]]);
        let other = Arc::new(Audio { key: SourceKey(2), content: 1, rate: 44_100.0, channels: vec![vec![1.0; 44_100]] });
        // Before 0 on the song, before the source's start, past its end, at another rate.
        let plays = [play(&a, -0.5, 0.0, 1.0), play(&a, 2.0, -0.25, 0.5), play(&a, 4.0, 0.75, 0.5), play(&other, 6.0, 0.0, 0.5)];
        let (parts, _) = islands(&plays, RATE);
        let spans: Vec<(i64, i64)> = parts.iter().map(|p| (p.from, p.to)).collect();
        assert_eq!(spans, [(0, 24_000), (108_000, 120_000), (192_000, 204_000)]);
    }

    #[test]
    fn the_input_as_the_plugin_takes_it() {
        let stereo = audio(1, vec![vec![0.5; 8], vec![-0.25; 8]]);
        let surround = audio(2, vec![vec![0.3; 8], vec![0.6; 8], vec![0.9; 8]]);
        let tiny = audio(3, vec![vec![f32::MIN_POSITIVE / 2.0; 8], vec![0.0; 8]]);
        let at = |a: &Arc<Audio>| play(a, 0.0, 0.0, 8.0 / RATE);
        let plays = [at(&stereo), at(&surround), at(&tiny)];
        let (parts, found) = islands(&plays, RATE);
        let gains = [10f32.powf(-6.0 / 20.0), 1.0];
        // Stereo: per channel; three channels: their mean on both; the overlap adds up.
        let [l, r] = render(&found[0], &parts, &plays, 2, gains);
        let mean = (0.3f32 + 0.6 + 0.9) / 3.0;
        assert_eq!((l[0], r[0]), ((0.5 + mean + f32::MIN_POSITIVE / 2.0) * gains[0], -0.25 + mean));
        assert_eq!(l.len() as i64, PAGE, "silence out to the page");
        assert!(l[8..].iter().all(|x| *x == 0.0));
        // A mono stream: every source as its mean, then the same on both channels before the gain.
        let [l, r] = render(&found[0], &parts, &plays, 1, [1.0, 0.5]);
        let mono = (0.5f32 + -0.25) / 2.0 + mean + f32::MIN_POSITIVE / 4.0;
        assert_eq!((l[0], r[0]), (mono, mono * 0.5));
        // Not normal: 0, as `zero_abnormal`.
        let plays = [at(&tiny)];
        let (parts, found) = islands(&plays, RATE);
        assert_eq!(render(&found[0], &parts, &plays, 2, [1.0, 1.0])[0][0], 0.0);
    }

    #[test]
    fn first_follows_the_chain_order() {
        let plugin = Shared::default();
        let slots = &LAYOUT.slots;
        let me = slots.iter().position(|s| s.key == STEMS).unwrap();
        let set = |slot: usize, on: bool, at: f32| {
            plugin.set_value(slots[slot].on, if on { 1.0 } else { 0.0 });
            plugin.set_value(slots[slot].position, at);
        };
        for slot in 0..slots.len() {
            set(slot, false, (slot + 1) as f32);
        }
        assert!(!stems_first(&plugin), "switched off");
        set(me, true, (me + 1) as f32);
        assert!(stems_first(&plugin), "alone");
        set(0, true, 1.0);
        assert!(!stems_first(&plugin), "the limiter runs before it");
        set(me, true, 1.0);
        assert!(!stems_first(&plugin), "a tie goes to the earlier slot");
        set(0, true, 2.0);
        assert!(stems_first(&plugin), "moved in front");
    }
}
