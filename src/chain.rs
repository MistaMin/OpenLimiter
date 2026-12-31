//! The module chain: every processing module, in the order the user chose.
//!
//! Each slot owns one module, an on switch and a position. The audio runs through the
//! switched-on slots in order of position (ties go to the earlier slot, so any combination
//! of position values is a valid order). Slots are only ever appended, so the index of a
//! host parameter never changes between versions.

use olm_api::{Kind, Module, ParamDesc};
use openplugin::prelude::*;

use crate::shared::WATCHES;

pub struct Slot {
    /// Prefix of the slot's parameter ids. Empty for the first slot, whose ids stay bare.
    pub key: &'static str,
    pub label: &'static str,
    module: Box<dyn Module>,
    /// Index of the slot's first host parameter, and how many the module has.
    pub base: usize,
    pub count: usize,
    on: bool,
    position: f32,
    /// The module's latency as last asked, kept while nothing has changed the module.
    /// `latency` reads only the module's own fields, and they change only in calls that take
    /// it `&mut`, each of which goes through the chain and clears this.
    known_latency: Option<usize>,
}

impl Slot {
    pub fn on_index(&self) -> usize {
        self.base + self.count
    }

    pub fn position_index(&self) -> usize {
        self.base + self.count + 1
    }

    /// Whether the slot is switched on (in the audio path).
    pub fn is_on(&self) -> bool {
        self.on
    }
}

pub struct Chain {
    /// The top of every slot's position parameter.
    position_max: usize,
    slots: Vec<Slot>,
    /// The one slot that exists for the audio, when the plugin runs a single module: the others
    /// keep their parameter indices, but are never prepared, switched on or asked for anything.
    only: Option<usize>,
    /// Slot indices in processing order.
    order: Vec<usize>,
    /// The right channel of a mono stream.
    scratch: Vec<f32>,
    max_block: usize,
    /// The sidechain key, kept long enough that each module reads it delayed by the
    /// latency of the modules before it, so key and main stay aligned along the chain.
    key_ring: [Vec<f32>; 2],
    key_pos: usize,
    /// Frames written since the last reset, capped at the ring length.
    key_valid: usize,
    /// The delayed key handed to one module.
    key_buf: [Vec<f32>; 2],
    /// Per watch channel (the editor, page windows): the slot it watches, that slot's input and
    /// output of the last block, and its read-out.
    watch: [Option<usize>; WATCHES],
    tap: [[Vec<f32>; 4]; WATCHES],
    tap_len: [usize; WATCHES],
    view: [Vec<f32>; WATCHES],
    view_len: [usize; WATCHES],
    /// The host transport for the next block: playing, and the timeline position of its first sample.
    playing: bool,
    position: i64,
}

/// Budget both the rack and the parallel stem chains. Some tools use 48 kHz
/// at very low rates, and the EQ and suppressor also have fixed sample delays.
fn key_history_capacity(sample_rate: f32, max_block: usize) -> usize {
    let rate = if sample_rate.is_finite() {
        sample_rate.clamp(48_000.0, openplugin::core::MAX_SAMPLE_RATE)
    } else {
        48_000.0
    };
    let delay_budget = 2 * rate.ceil() as usize + (1 << 15);
    (delay_budget + max_block).next_power_of_two()
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The host group for a module: '/' separates nested groups, so "Compressor / De-esser" becomes "Compressor & De-esser".
fn host_group(label: &'static str) -> &'static str {
    if label.contains('/') { leak(label.replace(" / ", " & ").replace('/', "&")) } else { label }
}

/// The module's name at the start of its host parameter names. Pro Tools cuts a name at 31
/// characters, so the two modules whose names would then be the same get a shorter one
/// ("Compressor / De-esser Auto Release Time 1" and "... 2" both ended in "Auto Rele").
/// The editor shows `label` itself; ids do not change.
fn host_prefix(label: &'static str) -> &'static str {
    match label {
        "Compressor / De-esser" => "Comp De-ess",
        "Harmonic Compressor" => "Harmonic Comp",
        "OpenMultiband" => "OMB",
        "Stem Mastering" => "Stems",
        other => other,
    }
}

pub(crate) fn info_for(key: &'static str, label: &'static str, d: &ParamDesc) -> ParamInfo {
    let unit = match d.kind {
        Kind::Db => Unit::Db,
        Kind::Ms => Unit::Ms,
        Kind::Hz => Unit::Hz,
        Kind::Percent => Unit::Percent,
        Kind::Ratio => Unit::Ratio,
        Kind::Plain => Unit::None,
        Kind::Toggle => Unit::Toggle,
        Kind::Choice(_) => Unit::Choice,
    };
    let (id, name) = if key.is_empty() { (d.id, d.name) } else { (leak(format!("{key}.{}", d.id)), leak(format!("{} {}", host_prefix(label), d.name))) };
    let mut info = ParamInfo::new(id, name, d.min, d.max, d.default, unit).with_steps(d.steps);
    if d.log {
        info = info.with_taper(Taper::Log);
    }
    if let Kind::Choice(labels) = d.kind {
        info = info.with_choices(labels);
    }
    if !key.is_empty() {
        info = info.with_group(host_group(label));
    }
    info
}

impl Chain {
    /// `modules` is `(key, label, module)` per slot, in the order of their host parameters.
    pub fn new(modules: Vec<(&'static str, &'static str, Box<dyn Module>)>) -> Self {
        let mut base = 0;
        let slots: Vec<Slot> = modules
            .into_iter()
            .enumerate()
            .map(|(i, (key, label, module))| {
                let count = module.params().len();
                let slot = Slot { key, label, module, base, count, on: i == 0, position: (i + 1) as f32, known_latency: None };
                base += count + 2;
                slot
            })
            .collect();
        let order = (0..slots.len()).collect();
        let position_max = slots.len().max(2);
        Self { position_max, slots, only: None, order, scratch: Vec::new(), max_block: 0, key_ring: [Vec::new(), Vec::new()], key_pos: 0, key_valid: 0, key_buf: [Vec::new(), Vec::new()], watch: [None; WATCHES], tap: Default::default(), tap_len: [0; WATCHES], view: Default::default(), view_len: [0; WATCHES], playing: false, position: 0 }
    }

    /// Runs slot `slot` alone, switched on.
    pub fn alone(mut self, slot: usize) -> Self {
        self.only = Some(slot);
        for (i, s) in self.slots.iter_mut().enumerate() {
            s.on = i == slot;
        }
        self
    }

    /// Whether slot `slot` can take part in the audio.
    fn runs(&self, slot: usize) -> bool {
        self.only.is_none_or(|only| only == slot)
    }

    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }

    /// Leaves `len` host parameter indices free in front of slot `slot`, for parameters that
    /// are not the chain's and must keep the indices they had before that slot was added.
    pub fn with_gap(mut self, slot: usize, len: usize) -> Self {
        for s in self.slots.iter_mut().skip(slot) {
            s.base += len;
        }
        self
    }

    /// Fixes the top of every position parameter, so that adding a slot later does not change
    /// what a host's stored 0..1 value means.
    pub fn with_position_max(mut self, max: usize) -> Self {
        self.position_max = max.max(self.slots.len()).max(2);
        self
    }

    /// Every host parameter: per slot the module's own, then its on switch and its position.
    pub fn param_infos(&self) -> Vec<ParamInfo> {
        let n = self.position_max;
        let mut out = Vec::new();
        for (i, slot) in self.slots.iter().enumerate() {
            out.extend(slot.module.params().iter().map(|d| info_for(slot.key, slot.label, d)));
            let key = if slot.key.is_empty() { "chain0" } else { slot.key };
            out.push(ParamInfo::new(leak(format!("{key}.on")), leak(format!("{} On", host_prefix(slot.label))), 0.0, 1.0, if i == 0 { 1.0 } else { 0.0 }, Unit::Toggle).with_group(host_group(slot.label)));
            out.push(ParamInfo::new(leak(format!("{key}.position")), leak(format!("{} Position", host_prefix(slot.label))), 1.0, n as f32, (i + 1) as f32, Unit::None).with_steps(n as u32).with_group(host_group(slot.label)));
        }
        out
    }

    /// Sets host parameter `index` to a plain, already clamped value. No allocation.
    pub fn set(&mut self, index: usize, value: f32) -> bool {
        let Some(i) = self.slots.iter().position(|s| index >= s.base && index < s.base + s.count + 2) else { return false };
        if !self.runs(i) {
            return true;
        }
        let slot = &mut self.slots[i];
        slot.known_latency = None;
        match index - slot.base {
            local if local < slot.count => slot.module.set_param(local, value),
            local if local == slot.count => {
                let on = value >= 0.5;
                if on && !slot.on {
                    // A module that was out of the path starts from silence, not from old audio.
                    slot.module.reset();
                }
                slot.on = on;
            }
            _ => {
                slot.position = value;
                let slots = &self.slots;
                self.order.sort_unstable_by(|&a, &b| slots[a].position.total_cmp(&slots[b].position).then(a.cmp(&b)));
            }
        }
        true
    }

    pub fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        self.max_block = max_block.max(1);
        self.scratch = vec![0.0; self.max_block];
        let key_capacity = key_history_capacity(sample_rate, self.max_block);
        self.key_ring = [vec![0.0; key_capacity], vec![0.0; key_capacity]];
        self.key_buf = [vec![0.0; self.max_block], vec![0.0; self.max_block]];
        self.key_pos = 0;
        self.key_valid = 0;
        self.tap = std::array::from_fn(|_| std::array::from_fn(|_| vec![0.0; self.max_block]));
        self.view = std::array::from_fn(|_| vec![0.0; crate::shared::VIEW_LEN]);
        let only = self.only;
        for (_, slot) in self.slots.iter_mut().enumerate().filter(|(i, _)| only.is_none_or(|o| o == *i)) {
            slot.known_latency = None;
            slot.module.prepare(sample_rate, self.max_block);
        }
    }

    pub fn reset(&mut self) {
        // Invalidate the history without touching its entire backing buffer.
        self.key_pos = 0;
        self.key_valid = 0;
        let only = self.only;
        for (_, slot) in self.slots.iter_mut().enumerate().filter(|(i, _)| only.is_none_or(|o| o == *i)) {
            slot.known_latency = None;
            slot.module.reset();
        }
    }

    /// The plugin's loudness meter was reset: every module that measures loudness starts again.
    /// Audio thread: no module may allocate here.
    pub fn reset_loudness(&mut self) {
        let only = self.only;
        for (_, slot) in self.slots.iter_mut().enumerate().filter(|(i, _)| only.is_none_or(|o| o == *i)) {
            slot.known_latency = None;
            slot.module.reset_loudness();
        }
    }

    /// Which slot's audio and read-out watch channel `ch` captures (`None`: none). Out of range: none.
    pub fn set_watch(&mut self, ch: usize, slot: Option<usize>) {
        if let Some(w) = self.watch.get_mut(ch) {
            *w = slot.filter(|&s| s < self.slots.len());
        }
    }

    /// Channel `ch`'s watched slot's input and output of the last processed sub-block
    /// (pre L, pre R, post L, post R), empty when it did not run.
    pub fn taps(&self, ch: usize) -> [&[f32]; 4] {
        let (t, n) = (&self.tap[ch], self.tap_len[ch]);
        [&t[0][..n], &t[1][..n], &t[2][..n], &t[3][..n]]
    }

    /// Channel `ch`'s watched slot's read-out after the last block.
    pub fn view(&self, ch: usize) -> &[f32] {
        &self.view[ch][..self.view_len[ch]]
    }

    /// The latency of a slot that is off (`None` when it is on or out of range). Asks the module
    /// only when something changed it since the last time.
    pub fn off_latency(&mut self, slot: usize) -> Option<usize> {
        if !self.runs(slot) {
            return None;
        }
        let s = self.slots.get_mut(slot).filter(|s| !s.on)?;
        Some(*s.known_latency.get_or_insert_with(|| s.module.latency()))
    }

    /// One slot's meters and latency.
    pub fn slot_meters(&self, slot: usize) -> Option<(olm_api::Meters, usize, bool)> {
        self.slots.get(slot).map(|s| (s.module.meters(), s.module.latency(), s.on))
    }

    /// Tells every module whether the host renders offline.
    /// The host's session for the modules' bytes: every module gets the same handle.
    pub fn set_session(&mut self, session: std::sync::Arc<dyn olm_api::SessionData>) {
        for slot in &mut self.slots {
            slot.known_latency = None;
            slot.module.set_session(std::sync::Arc::clone(&session));
        }
    }

    pub fn set_offline(&mut self, offline: bool) {
        for slot in &mut self.slots {
            slot.known_latency = None;
            slot.module.set_offline(offline);
        }
    }

    /// Where the host is, before each block: `sample_pos` is the timeline position of the block's
    /// first sample. Each module is told its own position, behind the latency of those in front.
    pub fn set_transport(&mut self, playing: bool, sample_pos: i64) {
        self.playing = playing;
        self.position = sample_pos;
    }

    /// One slot's added gain in the last block, dB (0 when it is off).
    pub fn slot_lift(&self, slot: usize) -> f32 {
        self.slots.get(slot).filter(|s| s.on).map_or(0.0, |s| s.module.lift_db().max(0.0))
    }

    /// The deepest reduction of the last block: the switched-on modules' reductions added, in dB.
    pub fn reduction_db(&self) -> f32 {
        self.slots.iter().filter(|s| s.on).map(|s| s.module.meters().reduction_db.max(0.0)).sum()
    }

    /// The latencies of the switched-on modules add up.
    pub fn latency(&self) -> usize {
        self.slots.iter().filter(|s| s.on).map(|s| s.module.latency()).sum()
    }

    /// Processes in place. `right` is `None` for a mono stream.
    #[cfg(test)]
    pub fn process(&mut self, left: &mut [f32], right: Option<&mut [f32]>) {
        self.process_keyed(left, right, None);
    }

    /// Processes in place with an optional sidechain key (left, right; equal lengths, at
    /// least `left.len()`). Without a key, modules fall back to their own input.
    pub fn process_keyed(&mut self, left: &mut [f32], mut right: Option<&mut [f32]>, key: Option<[&[f32]; 2]>) {
        if self.max_block == 0 {
            return;
        }
        let capacity = self.key_ring[0].len();
        let mask = capacity - 1;
        let key = key.filter(|k| k[0].len() >= left.len() && k[1].len() >= left.len());
        let mut start = 0;
        while start < left.len() {
            let end = (start + self.max_block).min(left.len());
            let n = end - start;
            let l = &mut left[start..end];
            let r: &mut [f32] = match right.as_deref_mut() {
                Some(r) => &mut r[start..end],
                None => {
                    let r = &mut self.scratch[..n];
                    r.copy_from_slice(l);
                    r
                }
            };
            let first = n.min(capacity - self.key_pos);
            for (channel, ring) in self.key_ring.iter_mut().enumerate() {
                let (head, tail) = ring.split_at_mut(self.key_pos);
                let (to_end, wrapped) = (&mut tail[..first], &mut head[..n - first]);
                if let Some(key) = key {
                    to_end.copy_from_slice(&key[channel][start..start + first]);
                    wrapped.copy_from_slice(&key[channel][start + first..end]);
                } else {
                    to_end.fill(0.0);
                    wrapped.fill(0.0);
                }
            }
            self.key_valid = (self.key_valid + n).min(capacity);
            let mut delay = 0usize;
            self.tap_len = [0; WATCHES];
            self.view_len = [0; WATCHES];
            for &i in &self.order {
                let slot = &mut self.slots[i];
                if !slot.on {
                    continue;
                }
                for (ch, tap) in self.tap.iter_mut().enumerate() {
                    if self.watch[ch] == Some(i) && tap[0].len() >= n {
                        tap[0][..n].copy_from_slice(l);
                        tap[1][..n].copy_from_slice(r);
                    }
                }
                slot.known_latency = None;
                slot.module.set_transport(self.playing, self.position.saturating_sub(delay as i64));
                // A delay that cannot fit would read overwritten input. Treat it as no key.
                if key.is_some() && delay <= capacity - n {
                    let missing = (delay + n).saturating_sub(self.key_valid).min(n);
                    let first_key = self.key_pos.wrapping_sub(delay);
                    // The ring from `first_key + missing` on, in up to two runs (it may wrap).
                    let from = first_key.wrapping_add(missing) & mask;
                    let len = n - missing;
                    let first = len.min(capacity - from);
                    for (ring, buf) in self.key_ring.iter().zip(self.key_buf.iter_mut()) {
                        let buf = &mut buf[..n];
                        buf[..missing].fill(0.0);
                        buf[missing..missing + first].copy_from_slice(&ring[from..from + first]);
                        buf[missing + first..].copy_from_slice(&ring[..len - first]);
                    }
                    let [kl, kr] = &self.key_buf;
                    slot.module.process_keyed(l, r, &kl[..n], &kr[..n]);
                } else {
                    slot.module.process(l, r);
                }
                delay = delay.saturating_add(slot.module.latency());
                for (ch, tap) in self.tap.iter_mut().enumerate() {
                    if self.watch[ch] == Some(i) && tap[0].len() >= n {
                        tap[2][..n].copy_from_slice(l);
                        tap[3][..n].copy_from_slice(r);
                        self.tap_len[ch] = n;
                        self.view_len[ch] = slot.module.view(&mut self.view[ch]);
                    }
                }
            }
            self.key_pos = (self.key_pos + n) & mask;
            if self.playing {
                self.position = self.position.saturating_add(n as i64);
            }
            start = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Multiplies by a gain, then adds an offset: order-sensitive, so the chain order shows.
    struct Affine {
        gain: f32,
        offset: f32,
        delay: usize,
    }

    static AFFINE: [ParamDesc; 1] = [ParamDesc::new("gain", "Gain", 0.0, 10.0, 1.0, Kind::Plain)];

    impl Module for Affine {
        fn params(&self) -> &'static [ParamDesc] {
            &AFFINE
        }
        fn prepare(&mut self, _: f32, _: usize) {}
        fn reset(&mut self) {}
        fn set_param(&mut self, index: usize, value: f32) {
            if index == 0 {
                self.gain = value;
            }
        }
        fn latency(&self) -> usize {
            self.delay
        }
        fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
            for s in left.iter_mut().chain(right) {
                *s = *s * self.gain + self.offset;
            }
        }
    }

    /// Bytes in memory, as a format would keep them.
    struct Memory(std::sync::Mutex<Vec<u8>>);

    impl olm_api::SessionData for Memory {
        fn get(&self) -> std::sync::Arc<[u8]> {
            self.0.lock().unwrap().as_slice().into()
        }
        fn set(&self, bytes: &[u8]) -> bool {
            *self.0.lock().unwrap() = bytes.to_vec();
            true
        }
        fn on_load(&self, _listener: Box<dyn Fn(&[u8]) + Send + Sync>) -> Box<dyn std::any::Any + Send> {
            Box::new(())
        }
        fn generation(&self) -> u64 {
            0
        }
    }

    /// Keeps the session it is handed.
    struct Keeps(Option<std::sync::Arc<dyn olm_api::SessionData>>);

    impl Module for Keeps {
        fn params(&self) -> &'static [ParamDesc] {
            &AFFINE
        }
        fn prepare(&mut self, _: f32, _: usize) {}
        fn reset(&mut self) {}
        fn set_param(&mut self, _: usize, _: f32) {}
        fn latency(&self) -> usize {
            0
        }
        fn process(&mut self, _: &mut [f32], _: &mut [f32]) {}
        fn set_session(&mut self, session: std::sync::Arc<dyn olm_api::SessionData>) {
            session.set(b"kept");
            self.0 = Some(session);
        }
    }

    #[test]
    fn every_module_gets_the_same_session() {
        let modules: Vec<(&'static str, &'static str, Box<dyn Module>)> = vec![
            ("", "First", Box::new(Keeps(None))),
            ("b", "Plain", Box::new(Affine { gain: 1.0, offset: 0.0, delay: 0 })),
            ("c", "Third", Box::new(Keeps(None))),
        ];
        let mut c = Chain::new(modules);
        let memory: std::sync::Arc<dyn olm_api::SessionData> = std::sync::Arc::new(Memory(std::sync::Mutex::new(Vec::new())));
        c.set_session(std::sync::Arc::clone(&memory));
        // Both modules that keep it hold the plugin's handle (the plain one ignores it), and wrote through it.
        assert_eq!(std::sync::Arc::strong_count(&memory), 3);
        assert_eq!(&*memory.get(), b"kept");
    }

    fn chain() -> Chain {
        let mut c = Chain::new(vec![
            ("", "First", Box::new(Affine { gain: 2.0, offset: 0.0, delay: 5 })),
            ("b", "Second", Box::new(Affine { gain: 1.0, offset: 1.0, delay: 7 })),
        ]);
        c.prepare(48_000.0, 4);
        c
    }

    fn run(c: &mut Chain) -> f32 {
        let (mut l, mut r) = ([1.0f32; 9], [1.0f32; 9]);
        c.process(&mut l, Some(&mut r));
        assert_eq!(l, r);
        l[8]
    }

    /// Delays both channels by `delay` samples and reports it as latency.
    struct Delay {
        delay: usize,
        line: Vec<f32>,
        pos: usize,
    }

    impl Module for Delay {
        fn params(&self) -> &'static [ParamDesc] {
            &AFFINE
        }
        fn prepare(&mut self, _: f32, _: usize) {
            self.line = vec![0.0; 2 * self.delay.max(1)];
        }
        fn reset(&mut self) {}
        fn set_param(&mut self, _: usize, _: f32) {}
        fn latency(&self) -> usize {
            self.delay
        }
        fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
            let len = self.line.len() / 2;
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                let (dl, dr) = (self.line[2 * self.pos], self.line[2 * self.pos + 1]);
                self.line[2 * self.pos] = *l;
                self.line[2 * self.pos + 1] = *r;
                self.pos = (self.pos + 1) % len;
                *l = dl;
                *r = dr;
            }
        }
    }

    /// Puts the key into the right channel, so a test can compare key and main.
    struct KeyToRight;

    impl Module for KeyToRight {
        fn params(&self) -> &'static [ParamDesc] {
            &AFFINE
        }
        fn prepare(&mut self, _: f32, _: usize) {}
        fn reset(&mut self) {}
        fn set_param(&mut self, _: usize, _: f32) {}
        fn latency(&self) -> usize {
            0
        }
        fn process(&mut self, _: &mut [f32], right: &mut [f32]) {
            right.fill(-1.0);
        }
        fn process_keyed(&mut self, _: &mut [f32], right: &mut [f32], key_left: &[f32], _: &[f32]) {
            right.copy_from_slice(key_left);
        }
    }

    #[test]
    fn the_key_reaches_each_module_aligned_with_the_main_signal() {
        let mut c = Chain::new(vec![
            ("", "Delay", Box::new(Delay { delay: 5, line: Vec::new(), pos: 0 })),
            ("k", "Key", Box::new(KeyToRight)),
            ("d", "Delay 2", Box::new(Delay { delay: 9, line: Vec::new(), pos: 0 })),
        ]);
        let key_on = c.slots()[1].on_index();
        let order = [(0, 0.0), (2, 1.0), (1, 2.0)];
        assert!(c.set(key_on, 1.0));
        let delay2_on = c.slots()[2].on_index();
        assert!(c.set(delay2_on, 1.0));
        for (slot, place) in order {
            let i = c.slots()[slot].position_index();
            assert!(c.set(i, place));
        }
        c.prepare(48_000.0, 4);
        // Order: delay 5, delay 9, key. The key must arrive 14 samples late, like the main signal.
        let ramp: Vec<f32> = (0..37).map(|i| i as f32 + 1.0).collect();
        let (mut l, mut r) = (ramp.clone(), ramp.clone());
        c.process_keyed(&mut l, Some(&mut r), Some([&ramp, &ramp]));
        assert_eq!(l, r, "key and main differ");
        assert_eq!(l[14], 1.0);
        // Without a key the module falls back to its own input.
        let (mut l, mut r) = (ramp.clone(), ramp.clone());
        c.process(&mut l, Some(&mut r));
        assert!(r.iter().all(|&x| x == -1.0));
    }

    fn keyed_chain(delay: usize, rate: f32, block: usize) -> Chain {
        let mut chain = Chain::new(vec![
            ("", "Delay", Box::new(Delay { delay, line: Vec::new(), pos: 0 })),
            ("k", "Key", Box::new(KeyToRight)),
        ]);
        chain.set(chain.slots()[1].on_index(), 1.0);
        chain.prepare(rate, block);
        chain
    }

    fn received_key(chain: &mut Chain, key: Option<&[f32; 4]>) -> [f32; 4] {
        let mut right = [0.0; 4];
        chain.process_keyed(&mut [0.0; 4], Some(&mut right), key.map(|k| [&k[..], &k[..]]));
        right
    }

    #[test]
    fn a_key_gap_advances_the_history_with_silence() {
        let mut chain = keyed_chain(4, 48_000.0, 4);
        let pulse = [1.0, 0.0, 0.0, 0.0];
        let silent = [0.0; 4];
        received_key(&mut chain, Some(&pulse));
        for _ in 0..3 {
            assert_eq!(received_key(&mut chain, None), [-1.0; 4]);
        }
        assert_eq!(received_key(&mut chain, Some(&silent)), silent);
    }

    #[test]
    fn reset_discards_the_key_history() {
        let mut chain = keyed_chain(4, 48_000.0, 4);
        let pulse = [1.0, 0.0, 0.0, 0.0];
        let silent = [0.0; 4];
        received_key(&mut chain, Some(&pulse));
        chain.reset();
        assert_eq!(received_key(&mut chain, Some(&silent)), silent);
        received_key(&mut chain, Some(&pulse));
        assert_eq!(received_key(&mut chain, Some(&silent)), pulse);
    }

    #[test]
    fn an_alternating_key_keeps_its_sample_spacing() {
        let mut chain = keyed_chain(6, 48_000.0, 4);
        let first = [1.0, 2.0, 3.0, 4.0];
        let next = [5.0, 6.0, 7.0, 8.0];
        assert_eq!(received_key(&mut chain, Some(&first)), [0.0; 4]);
        assert_eq!(received_key(&mut chain, None), [-1.0; 4]);
        assert_eq!(received_key(&mut chain, Some(&next)), [3.0, 4.0, 0.0, 0.0]);
        assert_eq!(received_key(&mut chain, None), [-1.0; 4]);
        assert_eq!(received_key(&mut chain, Some(&[0.0; 4])), [7.0, 8.0, 0.0, 0.0]);
    }

    #[test]
    fn a_long_key_delay_does_not_read_overwritten_history() {
        let old_capacity = 1 << 16;
        let delay = old_capacity - 1;
        let mut chain = keyed_chain(delay, 384_000.0, 8);
        let mut key = vec![0.0; old_capacity + 8];
        key[1] = 1.0;
        let mut left = vec![0.0; key.len()];
        let mut right = left.clone();
        chain.process_keyed(&mut left, Some(&mut right), Some([&key, &key]));
        assert_eq!(right[old_capacity], 1.0);
        assert_eq!(right.iter().filter(|&&sample| sample != 0.0).count(), 1);
    }

    #[test]
    fn a_delay_beyond_the_history_uses_the_unkeyed_path() {
        let mut chain = keyed_chain(key_history_capacity(48_000.0, 4) - 3, 48_000.0, 4);
        assert_eq!(received_key(&mut chain, Some(&[1.0; 4])), [-1.0; 4]);
    }

    #[test]
    fn a_continuous_key_matches_the_original_ring_bit_for_bit() {
        let old_capacity = 1 << 16;
        let mask = old_capacity - 1;
        let block = 63;
        let delay = old_capacity - block - 2;
        let mut chain = keyed_chain(delay, 48_000.0, block);
        let mut old_ring = vec![0.0f32; old_capacity];
        let mut old_pos = 0;
        let sizes = [1, 200, 61, 1024, 39];
        let mut sample_index = 0usize;
        for frames in sizes.into_iter().cycle().take(570) {
            let key: Vec<f32> = (0..frames)
                .map(|j| {
                    let value = sample_index + j;
                    if value.is_multiple_of(512) { -0.0 } else { value as f32 / 262_144.0 }
                })
                .collect();
            sample_index += frames;
            let mut left = vec![0.0; frames];
            let mut right = left.clone();
            chain.process_keyed(&mut left, Some(&mut right), Some([&key, &key]));
            // The original write-before-read ring, cursor and delay arithmetic.
            for (input, output) in key.chunks(block).zip(right.chunks(block)) {
                for (j, &sample) in input.iter().enumerate() {
                    old_ring[(old_pos + j) & mask] = sample;
                }
                for (j, &sample) in output.iter().enumerate() {
                    let expected = old_ring[(old_pos + j + old_capacity - delay) & mask];
                    assert_eq!(sample.to_bits(), expected.to_bits());
                }
                old_pos = (old_pos + input.len()) & mask;
            }
        }
        assert!(sample_index > 2 * old_capacity);
    }

    /// Writes its own timeline position into the left channel, and -1 while the host is stopped.
    struct Where(bool, i64);
    impl Module for Where {
        fn params(&self) -> &'static [ParamDesc] {
            &[]
        }
        fn prepare(&mut self, _: f32, _: usize) {}
        fn reset(&mut self) {}
        fn set_param(&mut self, _: usize, _: f32) {}
        fn latency(&self) -> usize {
            0
        }
        fn set_transport(&mut self, playing: bool, sample_pos: i64) {
            (self.0, self.1) = (playing, sample_pos);
        }
        fn process(&mut self, left: &mut [f32], _: &mut [f32]) {
            for (i, v) in left.iter_mut().enumerate() {
                *v = if self.0 { (self.1 + i as i64) as f32 } else { -1.0 };
            }
        }
    }

    #[test]
    fn the_timeline_position_reaches_each_module() {
        let mut c = Chain::new(vec![
            ("", "Delay", Box::new(Delay { delay: 5, line: Vec::new(), pos: 0 })),
            ("w", "Where", Box::new(Where(false, 0))),
        ]);
        let on = c.slots()[1].on_index();
        assert!(c.set(on, 1.0));
        c.prepare(48_000.0, 4);
        // Eleven samples in sub-blocks of four: the position runs on across them, and the module
        // behind five samples of latency is five samples earlier on the timeline.
        let (mut l, mut r) = ([0.0f32; 11], [0.0f32; 11]);
        c.set_transport(true, 1000);
        c.process(&mut l, Some(&mut r));
        assert_eq!(l.to_vec(), (995..1006).map(|p| p as f32).collect::<Vec<_>>());
        // No new call from the host side: the chain went on counting.
        c.process(&mut l, Some(&mut r));
        assert_eq!(l[0], 1006.0);
        // A jump, then a stopped host: the position stands still.
        c.set_transport(true, 20);
        c.process(&mut l[..2], Some(&mut r[..2]));
        assert_eq!(l[..2], [15.0, 16.0]);
        c.set_transport(false, 20);
        c.process(&mut l, Some(&mut r));
        assert_eq!(l, [-1.0; 11]);
        // With the delay switched off there is nothing in front.
        assert!(c.set(c.slots()[0].on_index(), 0.0));
        c.set_transport(true, 7);
        c.process(&mut l[..1], Some(&mut r[..1]));
        assert_eq!(l[0], 7.0);
    }

    #[test]
    fn parameters_are_laid_out_per_slot_and_named() {
        let c = chain();
        let p = c.param_infos();
        let ids: Vec<&str> = p.iter().map(|p| p.id).collect();
        assert_eq!(ids, ["gain", "chain0.on", "chain0.position", "b.gain", "b.on", "b.position"]);
        assert_eq!(p[3].name, "Second Gain");
        assert_eq!((c.slots()[1].base, c.slots()[1].on_index(), c.slots()[1].position_index()), (3, 4, 5));
    }

    #[test]
    fn only_switched_on_modules_run_and_count_towards_latency() {
        let mut c = chain();
        assert_eq!((run(&mut c), c.latency()), (2.0, 5));
        assert!(c.set(4, 1.0));
        assert_eq!((run(&mut c), c.latency()), (3.0, 12));
        assert!(c.set(1, 0.0));
        assert_eq!((run(&mut c), c.latency()), (2.0, 7));
    }

    #[test]
    fn position_decides_the_order_and_any_values_are_valid() {
        let mut c = chain();
        c.set(4, 1.0);
        assert_eq!(run(&mut c), 3.0, "x2 then +1");
        c.set(2, 2.0); // first slot to position 2: a tie, the earlier slot still leads
        assert_eq!(run(&mut c), 3.0);
        c.set(5, 1.0); // second slot to position 1
        assert_eq!(run(&mut c), 4.0, "+1 then x2");
        assert!(!c.set(6, 0.0), "no such parameter");
    }

    #[test]
    fn a_mono_stream_runs_and_long_blocks_are_split() {
        let mut c = chain();
        let mut l = [1.0f32; 11];
        c.process(&mut l, None);
        assert_eq!(l, [2.0; 11]);
    }
}
