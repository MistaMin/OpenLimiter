//! What the engine shows its editor: per-channel peaks and a level history.
//!
//! One writer (the audio thread) and one reader (the editor, main thread).
//! Everything is an atomic, so the audio thread never blocks or allocates.

use std::sync::atomic::{AtomicU32, AtomicU8, AtomicUsize, Ordering};
use std::sync::Mutex;

use openplugin::core::Gesture;

/// History entries kept. One entry covers `1 / HIST_RATE` seconds.
pub const HIST: usize = 4096;
/// History entries per second.
pub const HIST_RATE: f32 = 200.0;
/// Loudness entries kept, and how many arrive per second.
pub const LOUD_HIST: usize = 1024;
pub const LOUD_RATE: f32 = 20.0;
/// At or below this a loudness reading means silence.
pub const LOUD_FLOOR: f32 = -70.0;

/// Loudness readings, in LUFS (LU for the range, dBTP for the true peak).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loud {
    pub momentary_in: f32,
    pub momentary_out: f32,
    pub short_in: f32,
    pub short_out: f32,
    /// Of the output, since the last reset.
    pub integrated: f32,
    /// Of the input, since the last reset.
    pub integrated_in: f32,
    pub range: f32,
    pub true_peak: f32,
}

impl Loud {
    pub const SILENT: Loud = Loud { momentary_in: -200.0, momentary_out: -200.0, short_in: -200.0, short_out: -200.0, integrated: -200.0, integrated_in: -200.0, range: 0.0, true_peak: -200.0 };
}

/// One history entry: peak in, peak out (linear), and the lowest gain (linear, 1 = no reduction).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub input: f32,
    pub output: f32,
    pub gain: f32,
    /// Mean square of the output (after the dither) over the entry, left and right.
    pub ms: [f32; 2],
}

pub struct Shared {
    hist_in: Box<[AtomicU32]>,
    hist_out: Box<[AtomicU32]>,
    hist_gain: Box<[AtomicU32]>,
    hist_ms: [Box<[AtomicU32]>; 2],
    /// Entries written so far.
    head: AtomicUsize,
    in_peak: [AtomicU32; 2],
    out_peak: [AtomicU32; 2],
    latency: AtomicU32,
    /// The gain Autogain applies now, dB, as f32 bits.
    autogain_db: AtomicU32,
    sample_rate: AtomicU32,
    /// Set when a soft clipper worked since the editor last looked.
    soft_clip: AtomicU32,
    /// Sidechain key: whether the host feeds one, and its peak since the editor last looked.
    key_present: AtomicU32,
    loud_in: Box<[AtomicU32]>,
    loud_out: Box<[AtomicU32]>,
    loud_head: AtomicUsize,
    /// Short-term in, short-term out, integrated, range, true peak, integrated in.
    loud_now: [AtomicU32; 8],
    loud_reset: AtomicU32,
    /// The editor's theme and loudness target, for pop-out windows that outlive it.
    look: AtomicU32,
    slot_latency: Box<[AtomicU32]>,
    /// Who looks at a module: channel 0 is the plug-in editor, the others are module pages in
    /// windows of their own. Each has its own watched slot, read-out, taps and meters.
    watches: Box<[Watch]>,
    /// Plug-in editors open on this instance and the page windows' gestures for them. Editor
    /// threads only (a Linux page window runs on a thread of its own), never the audio thread.
    page_edits: Mutex<PageEdits>,
    /// The chain's output, L and R averaged, for the history's spectrum: every reader reads it.
    out: Box<[AtomicU32]>,
    out_head: AtomicUsize,
    /// Every host parameter's plain value, so a new editor starts from the real state.
    values: Box<[AtomicU32]>,
    /// Stem Mastering's door, for the ARA feed (`ara.rs`); set when the chain is made.
    pub stems_door: std::sync::OnceLock<stem_master::Door>,
    /// Where Stem Mastering keeps its stems, for the editor's page.
    pub stems_storage: std::sync::OnceLock<stem_master::Storage>,
    /// The stem model's installer, for the first-run screen; set when Stem Mastering uses the
    /// installed model.
    pub model_screen: std::sync::OnceLock<crate::model_screen::ModelScreen>,
}

/// One lock, so the last plug-in editor closing and a page window's gesture never cross.
#[derive(Default)]
struct PageEdits {
    /// Plug-in editors open on this instance; a page window's controls need one.
    editors: usize,
    /// Gestures for a plug-in editor to hand to the host, oldest first.
    gestures: Vec<Gesture>,
    /// Parameters whose Begin is queued or handed on and whose End is not yet queued.
    held: Vec<u32>,
    /// How often the last plug-in editor closed, so a page window notices a close and a reopen
    /// between two of its ticks.
    closes: u32,
}

fn zeros(len: usize) -> Box<[AtomicU32]> {
    (0..len).map(|_| AtomicU32::new(0)).collect()
}

fn raise(slot: &AtomicU32, v: f32) {
    if v > f32::from_bits(slot.load(Ordering::Relaxed)) {
        slot.store(v.to_bits(), Ordering::Relaxed);
    }
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            hist_in: zeros(HIST),
            hist_out: zeros(HIST),
            hist_gain: zeros(HIST),
            hist_ms: [zeros(HIST), zeros(HIST)],
            head: AtomicUsize::new(0),
            in_peak: [AtomicU32::new(0), AtomicU32::new(0)],
            out_peak: [AtomicU32::new(0), AtomicU32::new(0)],
            latency: AtomicU32::new(0),
            autogain_db: AtomicU32::new(0),
            sample_rate: AtomicU32::new(48_000f32.to_bits()),
            soft_clip: AtomicU32::new(0),
            key_present: AtomicU32::new(0),
            loud_in: zeros(LOUD_HIST),
            loud_out: zeros(LOUD_HIST),
            loud_head: AtomicUsize::new(0),
            loud_now: [Loud::SILENT.short_in, Loud::SILENT.short_out, Loud::SILENT.integrated, 0.0, Loud::SILENT.true_peak, Loud::SILENT.integrated_in, Loud::SILENT.momentary_in, Loud::SILENT.momentary_out].map(|v| AtomicU32::new(v.to_bits())),
            loud_reset: AtomicU32::new(0),
            look: AtomicU32::new(u32::MAX),
            slot_latency: zeros(MAX_SLOTS),
            watches: (0..WATCHES).map(Watch::new).collect(),
            page_edits: Mutex::default(),
            out: zeros(OUT_LEN),
            out_head: AtomicUsize::new(0),
            values: crate::INFO.params.iter().map(|p| AtomicU32::new(p.default.to_bits())).collect(),
            stems_door: std::sync::OnceLock::new(),
            stems_storage: std::sync::OnceLock::new(),
            model_screen: std::sync::OnceLock::new(),
        }
    }
}

/// Chain slots the shared state has room for.
pub const MAX_SLOTS: usize = 32;
/// Values a module's read-out may publish.
pub const VIEW_LEN: usize = 1024;
/// Samples kept per tap channel, a power of two.
pub const TAP_LEN: usize = 8192;
/// Samples of the output ring, a power of two.
pub const OUT_LEN: usize = 8192;
/// Watch channels: the plug-in editor and up to eight module pages in windows of their own.
pub const WATCHES: usize = 9;

/// One looker's view of one slot: what it watches, its read-out and taps, and the meters it
/// takes since it last looked. Channel 0 is the plug-in editor's.
pub struct Watch {
    slot: AtomicU32,
    view: Box<[AtomicU32]>,
    view_len: AtomicU32,
    view_slot: AtomicU32,
    /// Per read-out value: 0 newest wins, 1 largest, 2 smallest, until the editor reads.
    view_rule: Box<[AtomicU8]>,
    /// The editor has read the read-out: the next block starts afresh.
    view_fresh: AtomicU32,
    /// Audio around the watched slot: pre L, pre R, post L, post R, key L, key R. Made when a
    /// page window first takes the channel (channel 0 has it from the start).
    taps: std::sync::OnceLock<Box<[AtomicU32]>>,
    tap_head: AtomicUsize,
    /// Per chain slot: deepest reduction since the looker last looked (dB).
    slot_gr: Box<[AtomicU32]>,
    /// Per chain slot: largest added gain since the looker last looked (dB).
    slot_lift: Box<[AtomicU32]>,
    key_peak: AtomicU32,
    /// A page window holds this channel.
    taken: std::sync::atomic::AtomicBool,
}

impl Watch {
    fn new(channel: usize) -> Self {
        let taps = std::sync::OnceLock::new();
        if channel == 0 {
            let _ = taps.set(zeros(6 * TAP_LEN));
        }
        Self {
            slot: AtomicU32::new(u32::MAX),
            view: zeros(VIEW_LEN),
            view_len: AtomicU32::new(0),
            view_slot: AtomicU32::new(u32::MAX),
            view_rule: (0..VIEW_LEN).map(|_| AtomicU8::new(0)).collect(),
            view_fresh: AtomicU32::new(1),
            taps,
            tap_head: AtomicUsize::new(0),
            slot_gr: zeros(MAX_SLOTS),
            slot_lift: zeros(MAX_SLOTS),
            key_peak: AtomicU32::new(0),
            taken: std::sync::atomic::AtomicBool::new(channel == 0),
        }
    }
}

impl Shared {
    // ---- audio thread ----

    pub fn raise_slot_gr(&self, slot: usize, db: f32) {
        for w in self.watches.iter() {
            if let Some(a) = w.slot_gr.get(slot) {
                raise(a, db);
            }
        }
    }

    pub fn raise_slot_lift(&self, slot: usize, db: f32) {
        for w in self.watches.iter() {
            if let Some(a) = w.slot_lift.get(slot) {
                raise(a, db);
            }
        }
    }

    /// The largest added gain of a slot since watch channel `ch` last looked, dB.
    pub fn take_slot_lift_on(&self, ch: usize, slot: usize) -> f32 {
        self.watches.get(ch).and_then(|w| w.slot_lift.get(slot)).map_or(0.0, |a| f32::from_bits(a.swap(0, Ordering::Relaxed)))
    }

    pub fn set_slot_latency(&self, slot: usize, samples: usize) {
        if let Some(a) = self.slot_latency.get(slot) {
            a.store(samples as u32, Ordering::Relaxed);
        }
    }

    /// The slot whose read-out and audio the editor wants, if any.
    // The plug-in editor's channel, as the tests (and the pages' tests) drive it.
    #[cfg(test)]
    pub fn watched(&self) -> Option<usize> {
        self.watched_on(0)
    }

    /// The slot watch channel `ch` wants, if any.
    pub fn watched_on(&self, ch: usize) -> Option<usize> {
        let w = self.watches.get(ch)?.slot.load(Ordering::Relaxed);
        (w != u32::MAX).then_some(w as usize)
    }

    /// Publishes a module's read-out. `values` longer than `VIEW_LEN` are cut. Between two
    /// reads by the editor, values merge by the rule the editor set for them.
    // The plug-in editor's channel, as the tests (and the pages' tests) drive it.
    #[cfg(test)]
    pub fn set_view(&self, slot: usize, values: &[f32]) {
        self.set_view_on(0, slot, values);
    }

    /// [`Self::set_view`] for watch channel `ch`.
    pub fn set_view_on(&self, ch: usize, slot: usize, values: &[f32]) {
        let Some(w) = self.watches.get(ch) else { return };
        let n = values.len().min(VIEW_LEN);
        let same = w.view_slot.load(Ordering::Relaxed) == slot as u32 && w.view_len.load(Ordering::Relaxed) as usize == n;
        let fresh = !same || w.view_fresh.swap(0, Ordering::Relaxed) != 0;
        for ((a, v), rule) in w.view.iter().zip(&values[..n]).zip(w.view_rule.iter()) {
            let merged = match (fresh, rule.load(Ordering::Relaxed)) {
                (true, _) | (false, 0) => *v,
                (false, 1) => v.max(f32::from_bits(a.load(Ordering::Relaxed))),
                (false, _) => v.min(f32::from_bits(a.load(Ordering::Relaxed))),
            };
            a.store(merged.to_bits(), Ordering::Relaxed);
        }
        w.view_len.store(n as u32, Ordering::Relaxed);
        w.view_slot.store(slot as u32, Ordering::Relaxed);
    }

    /// Appends one block of audio around the watched slot. Missing key: zeros.
    // The plug-in editor's channel, as the tests (and the pages' tests) drive it.
    #[cfg(test)]
    pub fn push_taps(&self, pre: [&[f32]; 2], post: [&[f32]; 2], key: Option<[&[f32]; 2]>) {
        self.push_taps_on(0, pre, post, key);
    }

    /// [`Self::push_taps`] for watch channel `ch`; nothing until a page window took the channel.
    pub fn push_taps_on(&self, ch: usize, pre: [&[f32]; 2], post: [&[f32]; 2], key: Option<[&[f32]; 2]>) {
        let Some(w) = self.watches.get(ch) else { return };
        let Some(taps) = w.taps.get() else { return };
        let head = w.tap_head.load(Ordering::Relaxed);
        let n = pre[0].len();
        let chans: [Option<&[f32]>; 6] = [Some(pre[0]), Some(pre[1]), Some(post[0]), Some(post[1]), key.map(|k| k[0]), key.map(|k| k[1])];
        for (c, src) in chans.iter().enumerate() {
            let base = c * TAP_LEN;
            for j in 0..n {
                let v = src.and_then(|s| s.get(j)).copied().unwrap_or(0.0);
                taps[base + ((head + j) & (TAP_LEN - 1))].store(v.to_bits(), Ordering::Relaxed);
            }
        }
        w.tap_head.store(head.wrapping_add(n), Ordering::Release);
    }

    /// Appends one block of the chain's output.
    pub fn push_out(&self, l: &[f32], r: &[f32]) {
        let head = self.out_head.load(Ordering::Relaxed);
        for (j, (a, b)) in l.iter().zip(r).enumerate() {
            self.out[(head + j) & (OUT_LEN - 1)].store((0.5 * (a + b)).to_bits(), Ordering::Relaxed);
        }
        self.out_head.store(head.wrapping_add(l.len().min(r.len())), Ordering::Release);
    }

    /// Samples written to the output ring so far.
    pub fn out_head(&self) -> usize {
        self.out_head.load(Ordering::Acquire)
    }

    /// The newest `out.len()` output samples, oldest first.
    pub fn out_latest(&self, out: &mut [f32]) {
        let head = self.out_head();
        let n = out.len().min(OUT_LEN);
        for (j, v) in out[..n].iter_mut().enumerate() {
            *v = f32::from_bits(self.out[(head.wrapping_sub(n) + j) & (OUT_LEN - 1)].load(Ordering::Relaxed));
        }
    }

    /// Theme index and target index, as the editor last showed them.
    pub fn set_look(&self, theme: usize, target: usize) {
        self.look.store((theme as u32) << 16 | target as u32 & 0xffff, Ordering::Relaxed);
    }

    /// `None` before an editor set it.
    pub fn look(&self) -> Option<(usize, usize)> {
        let v = self.look.load(Ordering::Relaxed);
        (v != u32::MAX).then_some(((v >> 16) as usize, (v & 0xffff) as usize))
    }

    pub fn push(&self, e: Entry) {
        let head = self.head.load(Ordering::Relaxed);
        let i = head % HIST;
        self.hist_in[i].store(e.input.to_bits(), Ordering::Relaxed);
        self.hist_out[i].store(e.output.to_bits(), Ordering::Relaxed);
        self.hist_gain[i].store(e.gain.to_bits(), Ordering::Relaxed);
        for c in 0..2 {
            self.hist_ms[c][i].store(e.ms[c].to_bits(), Ordering::Relaxed);
        }
        self.head.store(head.wrapping_add(1), Ordering::Release);
    }

    pub fn raise_peaks(&self, channel: usize, input: f32, output: f32) {
        raise(&self.in_peak[channel & 1], input);
        raise(&self.out_peak[channel & 1], output);
    }

    pub fn set_key_present(&self, present: bool) {
        self.key_present.store(present as u32, Ordering::Relaxed);
    }

    pub fn raise_key(&self, peak: f32) {
        for w in self.watches.iter() {
            raise(&w.key_peak, peak);
        }
    }

    /// `(key bus present, key peak since the last call)`.
    // The plug-in editor's channel, as the tests (and the pages' tests) drive it.
    #[cfg(test)]
    pub fn take_key(&self) -> (bool, f32) {
        self.take_key_on(0)
    }

    /// [`Self::take_key`] for watch channel `ch`.
    pub fn take_key_on(&self, ch: usize) -> (bool, f32) {
        let peak = self.watches.get(ch).map_or(0.0, |w| f32::from_bits(w.key_peak.swap(0, Ordering::Relaxed)));
        (self.key_present.load(Ordering::Relaxed) != 0, peak)
    }

    pub fn mark_soft_clip(&self) {
        self.soft_clip.store(1, Ordering::Relaxed);
    }

    pub fn set_timing(&self, latency_samples: usize, sample_rate: f32) {
        self.latency.store(latency_samples as u32, Ordering::Relaxed);
        self.sample_rate.store(sample_rate.to_bits(), Ordering::Relaxed);
    }

    pub fn push_loud(&self, l: Loud) {
        let head = self.loud_head.load(Ordering::Relaxed);
        let i = head % LOUD_HIST;
        // The radar's history is short-term: momentary swings with every hit and draws a zig-zag.
        self.loud_in[i].store(l.short_in.to_bits(), Ordering::Relaxed);
        self.loud_out[i].store(l.short_out.to_bits(), Ordering::Relaxed);
        for (slot, v) in self.loud_now.iter().zip([l.short_in, l.short_out, l.integrated, l.range, l.true_peak, l.integrated_in, l.momentary_in, l.momentary_out]) {
            slot.store(v.to_bits(), Ordering::Relaxed);
        }
        self.loud_head.store(head.wrapping_add(1), Ordering::Release);
    }

    /// Whether the editor asked for the loudness measurement to start again.
    pub fn take_loud_reset(&self) -> bool {
        self.loud_reset.swap(0, Ordering::Relaxed) != 0
    }

    pub fn set_value(&self, index: usize, value: f32) {
        if let Some(slot) = self.values.get(index) {
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
    }

    // ---- editor ----

    pub fn value(&self, index: usize) -> Option<f32> {
        self.values.get(index).map(|v| f32::from_bits(v.load(Ordering::Relaxed)))
    }

    pub fn loud_head(&self) -> usize {
        self.loud_head.load(Ordering::Acquire)
    }

    /// Momentary loudness of entry `index`: `(input, output)`.
    pub fn loud_entry(&self, index: usize) -> (f32, f32) {
        let i = index % LOUD_HIST;
        (f32::from_bits(self.loud_in[i].load(Ordering::Relaxed)), f32::from_bits(self.loud_out[i].load(Ordering::Relaxed)))
    }

    /// The newest readings.
    pub fn loud(&self) -> Loud {
        let v = |i: usize| f32::from_bits(self.loud_now[i].load(Ordering::Relaxed));
        Loud { momentary_in: v(6), momentary_out: v(7), short_in: v(0), short_out: v(1), integrated: v(2), integrated_in: v(5), range: v(3), true_peak: v(4) }
    }

    pub fn request_loud_reset(&self) {
        self.loud_reset.store(1, Ordering::Relaxed);
    }

    /// Entries written so far. The editor keeps its own read position.
    pub fn head(&self) -> usize {
        self.head.load(Ordering::Acquire)
    }

    pub fn entry(&self, index: usize) -> Entry {
        let i = index % HIST;
        Entry {
            input: f32::from_bits(self.hist_in[i].load(Ordering::Relaxed)),
            output: f32::from_bits(self.hist_out[i].load(Ordering::Relaxed)),
            gain: f32::from_bits(self.hist_gain[i].load(Ordering::Relaxed)),
            ms: [0, 1].map(|c| f32::from_bits(self.hist_ms[c][i].load(Ordering::Relaxed))),
        }
    }

    /// Peaks since the last call: `([in L, in R], [out L, out R])`, linear.
    pub fn take_peaks(&self) -> ([f32; 2], [f32; 2]) {
        let take = |s: &AtomicU32| f32::from_bits(s.swap(0, Ordering::Relaxed));
        ([take(&self.in_peak[0]), take(&self.in_peak[1])], [take(&self.out_peak[0]), take(&self.out_peak[1])])
    }

    // ---- editor: chain slots ----

    /// Asks the audio thread for one slot's read-out and taps (`None` stops them).
    // The plug-in editor's channel, as the tests (and the pages' tests) drive it.
    #[cfg(test)]
    pub fn watch(&self, slot: Option<usize>) {
        self.watch_on(0, slot);
    }

    /// [`Self::watch`] for watch channel `ch`.
    pub fn watch_on(&self, ch: usize, slot: Option<usize>) {
        if let Some(w) = self.watches.get(ch) {
            w.slot.store(slot.map_or(u32::MAX, |s| s as u32), Ordering::Relaxed);
        }
    }

    /// `(deepest reduction since the last call, latency in samples)` of a slot.
    // The plug-in editor's channel, as the tests (and the pages' tests) drive it.
    #[cfg(test)]
    pub fn take_slot(&self, slot: usize) -> (f32, u32) {
        self.take_slot_on(0, slot)
    }

    /// [`Self::take_slot`] for watch channel `ch`.
    pub fn take_slot_on(&self, ch: usize, slot: usize) -> (f32, u32) {
        let gr = self.watches.get(ch).and_then(|w| w.slot_gr.get(slot)).map_or(0.0, |a| f32::from_bits(a.swap(0, Ordering::Relaxed)));
        (gr, self.slot_latency.get(slot).map_or(0, |a| a.load(Ordering::Relaxed)))
    }

    /// How each read-out value of watch channel `ch` merges between reads: 0 newest, 1 largest,
    /// 2 smallest.
    pub fn set_view_rules_on(&self, ch: usize, rules: &[u8]) {
        let Some(w) = self.watches.get(ch) else { return };
        for (i, a) in w.view_rule.iter().enumerate() {
            a.store(rules.get(i).copied().unwrap_or(0), Ordering::Relaxed);
        }
    }

    /// Copies watch channel `ch`'s latest read-out into `out` if it belongs to `slot`; returns how
    /// many values. The audio thread then starts merging afresh.
    pub fn view_on(&self, ch: usize, slot: usize, out: &mut [f32]) -> usize {
        let Some(w) = self.watches.get(ch) else { return 0 };
        if w.view_slot.load(Ordering::Relaxed) != slot as u32 {
            return 0;
        }
        let n = (w.view_len.load(Ordering::Relaxed) as usize).min(out.len());
        for (o, a) in out[..n].iter_mut().zip(w.view.iter()) {
            *o = f32::from_bits(a.load(Ordering::Relaxed));
        }
        w.view_fresh.store(1, Ordering::Relaxed);
        n
    }

    /// The newest `out.len()` samples (at most `TAP_LEN`) of tap channel `channel`
    /// (0 pre L, 1 pre R, 2 post L, 3 post R, 4 key L, 5 key R), oldest first.
    // The plug-in editor's channel, as the tests (and the pages' tests) drive it.
    #[cfg(test)]
    pub fn read_tap(&self, channel: usize, out: &mut [f32]) {
        self.read_tap_on(0, channel, out);
    }

    /// [`Self::read_tap`] for watch channel `ch`: zeros while it has no taps.
    pub fn read_tap_on(&self, ch: usize, channel: usize, out: &mut [f32]) {
        let Some((w, taps)) = self.watches.get(ch).and_then(|w| Some((w, w.taps.get()?))) else {
            out.fill(0.0);
            return;
        };
        let head = w.tap_head.load(Ordering::Acquire);
        let n = out.len().min(TAP_LEN);
        let base = (channel % 6) * TAP_LEN;
        for (j, o) in out[..n].iter_mut().enumerate() {
            let i = head.wrapping_sub(n).wrapping_add(j) & (TAP_LEN - 1);
            *o = f32::from_bits(taps[base + i].load(Ordering::Relaxed));
        }
    }

    /// Takes a free watch channel for a page window, with its taps; `None` when all are taken.
    /// Editor threads only (it may allocate the taps).
    pub fn take_watch(&self) -> Option<usize> {
        let ch = (1..WATCHES).find(|&ch| self.watches[ch].taken.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok())?;
        let w = &self.watches[ch];
        // Nothing of the window that held it before: its slot is none, so the audio thread
        // writes no taps here, and its peaks start again from nothing.
        for a in w.taps.get_or_init(|| zeros(6 * TAP_LEN)).iter().chain(w.slot_gr.iter()).chain(w.slot_lift.iter()) {
            a.store(0, Ordering::Relaxed);
        }
        w.key_peak.store(0, Ordering::Relaxed);
        w.view_slot.store(u32::MAX, Ordering::Relaxed);
        Some(ch)
    }

    /// The page window that held channel `ch` is gone.
    pub fn give_back_watch(&self, ch: usize) {
        if ch > 0 && ch < WATCHES {
            self.watch_on(ch, None);
            self.watches[ch].taken.store(false, Ordering::Release);
        }
    }

    fn page_edits(&self) -> std::sync::MutexGuard<'_, PageEdits> {
        self.page_edits.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A plug-in editor of this instance opened.
    pub fn editor_opened(&self) {
        self.page_edits().editors += 1;
    }

    /// A plug-in editor of this instance closes. When it is the last, what it must still hand to
    /// the host while its host context lives: the queue, then an End for every page gesture the
    /// host would otherwise be left holding.
    pub fn editor_closed(&self) -> Vec<Gesture> {
        let mut e = self.page_edits();
        e.editors = e.editors.saturating_sub(1);
        if e.editors > 0 {
            return Vec::new();
        }
        e.closes = e.closes.wrapping_add(1);
        let mut last = std::mem::take(&mut e.gestures);
        last.extend(e.held.drain(..).map(Gesture::End));
        last
    }

    /// A page window's gesture, for the plug-in editor to hand to the host. Dropped while no
    /// editor is open, when it continues a gesture begun before the last one closed, and (a
    /// value) when too many wait: Begin and End stay paired. A value kept is the plugin's copy at
    /// once, as a plug-in editor's change is (the ARA feed reads it while a stopped host passes
    /// nothing on); a dropped one never is, as the host never gets it.
    pub fn push_page_gesture(&self, g: Gesture) {
        let mut guard = self.page_edits();
        let e = &mut *guard;
        if e.editors == 0 {
            return;
        }
        let keep = match g {
            Gesture::Begin(i) if !e.held.contains(&i) => {
                e.held.push(i);
                true
            }
            Gesture::Perform(i, _) => e.held.contains(&i) && e.gestures.len() < 4096,
            Gesture::End(i) => e.held.iter().position(|&h| h == i).map(|at| e.held.swap_remove(at)).is_some(),
            _ => false,
        };
        if keep {
            e.gestures.push(g);
            if let Gesture::Perform(i, v) = g {
                if let Some(info) = crate::INFO.params.get(i as usize) {
                    self.set_value(i as usize, info.clamp(v));
                }
            }
        }
    }

    /// The page windows' gestures since the last call, oldest first.
    pub fn take_page_gestures(&self) -> Vec<Gesture> {
        std::mem::take(&mut self.page_edits().gestures)
    }

    /// Whether a plug-in editor of this instance is open, to take the page windows' changes,
    /// and how often the last one closed.
    pub fn editors(&self) -> (bool, u32) {
        let e = self.page_edits();
        (e.editors > 0, e.closes)
    }

    #[cfg(test)]
    pub fn has_editor(&self) -> bool {
        self.editors().0
    }

    /// Whether a soft clipper worked since the last call.
    pub fn take_soft_clip(&self) -> bool {
        self.soft_clip.swap(0, Ordering::Relaxed) != 0
    }

    /// `(latency in samples, sample rate)`.
    pub fn set_autogain_db(&self, db: f32) {
        self.autogain_db.store(db.to_bits(), Ordering::Relaxed);
    }

    pub fn autogain_db(&self) -> f32 {
        f32::from_bits(self.autogain_db.load(Ordering::Relaxed))
    }

    pub fn timing(&self) -> (u32, f32) {
        (self.latency.load(Ordering::Relaxed), f32::from_bits(self.sample_rate.load(Ordering::Relaxed)))
    }
}
