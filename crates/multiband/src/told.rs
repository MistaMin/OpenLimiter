//! The told figure. A Zero Latency write moves `latency()` in its own block, and from that block
//! the output is at the new figure: it fades over `LAT_FADE_MS` from what was heard into a stand-in
//! at the new figure, plays that stand-in while the source engine's own switch runs (the paths in
//! `paths`, untouched), and joins that switch on its own 10 ms cross-fade, so that from the end of
//! that fade the output is the source's again, bit for bit.
//!
//! A stand-in is one of: the paths' own output played later from their history (the old path, a
//! path fading in, the early path), or, when nothing processed is at hand, the gained input played
//! at the figure. Whatever is heard is a sum of such voices with weights that move only in linear
//! fades, so a second write, or a switch of the source's paths under a stand-in, is a fade, never a
//! jump.
use super::*;

/// The most voices heard at once: what was heard, two stand-ins on their way out, the one coming in.
const VOICES: usize = 6;

/// What the unit tests read of a run (test builds only): samples in which the unprocessed input
/// had weight, samples heard off the figure and the most they were off, fades that ended that.
#[cfg(test)]
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Trace {
    pub(crate) dry: u64,
    pub(crate) offset_samples: u64,
    pub(crate) offset_max: usize,
    pub(crate) offset_ends: u32,
    /// Of `offset_samples`, those on a bridge (see `retarget`).
    pub(crate) bridge_samples: u64,
}

#[cfg(test)]
thread_local! { pub(crate) static TRACE: std::cell::Cell<Trace> = const { std::cell::Cell::new(Trace { dry: 0, offset_samples: 0, offset_max: 0, offset_ends: 0, bridge_samples: 0 }) }; }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Src {
    /// What the paths give without a told figure (the output at 703dab6).
    #[default]
    Exact,
    /// A path's own output (its generation), from its history.
    Path(u64),
    /// The gained input.
    Dry,
}

#[derive(Clone, Copy, Default)]
struct Voice {
    src: Src,
    delay: usize,
    w: f32,
    w0: f32,
}

#[derive(Default)]
pub(crate) struct Told {
    pub(crate) active: bool,
    pub(crate) figure: usize,
    voices: [Voice; VOICES],
    count: usize,
    target: usize,
    /// Samples into the current fade, and its length; `len == 0`: no fade runs.
    k: usize,
    len: usize,
    /// The paths' cross-fade into a path at the figure carries the voices out.
    join: bool,
    /// The target is heard off the figure: nothing processed has been rendered at it yet (see
    /// `retarget`).
    offset: bool,
    /// The target is a bridge (test builds only, for the trace).
    #[cfg(test)]
    bridged: bool,
}

impl Told {
    pub(crate) fn clear(&mut self) {
        *self = Told::default();
    }
}

impl Multiband {
    /// The fade from what is heard into a stand-in, in samples at the prepared rate.
    pub(crate) fn lat_fade(&self) -> usize {
        lat_fade_samples(self.sample_rate)
    }

    /// The figure `latency()` gives with no told figure: the path heard most.
    pub(crate) fn exact_latency(&self) -> usize {
        self.paths[self.leading()].latency()
    }

    /// The latency of what the paths give now, when it has one (no cross-fade between two).
    fn exact_lat(&self) -> Option<usize> {
        let first = self.paths[0].latency();
        if self.used > 1 && self.mix > 0.0 && self.paths[1].latency() != first {
            None
        } else {
            Some(first)
        }
    }

    /// The box that holds generation `uid`, and whether it runs.
    fn holder(&self, uid: u64) -> Option<(&Path, bool, usize)> {
        if uid == 0 {
            return None;
        }
        for (index, path) in self.paths.iter().enumerate() {
            if path.uid == uid || path.prev_uid == uid {
                return Some((path, index < self.used && path.uid == uid, index));
            }
        }
        let early = &*self.early;
        if early.uid == uid || early.prev_uid == uid {
            return Some((early, self.early_on && early.uid == uid, PATHS));
        }
        None
    }

    /// Samples from `t` on during which a voice can still be read; `u64::MAX`: as long as needed.
    fn life(&self, src: Src, delay: usize, t: u64) -> u64 {
        self.life_as(src, delay, t, false)
    }

    /// Whether the target reads the early box (then `keep_leaving` cannot have it).
    fn early_targeted(&self) -> bool {
        let early = &self.early;
        matches!(self.told.voices[self.told.target].src, Src::Path(uid) if uid != 0 && (uid == early.uid || uid == early.prev_uid))
    }

    /// When a path kept by `keep_leaving` after `path` has come in stops.
    fn keep_until_for(&self, path: &Path) -> u64 {
        // Until `path` has history for the longest figure any write can ask for.
        let longest = path.linear.as_ref().map_or(0, |linear| linear.latency()) + max_latency_samples(self.sample_rate);
        path.ready + (longest + self.lat_fade()) as u64
    }

    /// `life`, or, with `as_target`, the life the voice would have as the target.
    fn life_as(&self, src: Src, delay: usize, t: u64, as_target: bool) -> u64 {
        match src {
            Src::Dry => u64::MAX,
            // Always computable; whether it is at the figure is the business of `choose`.
            Src::Exact => u64::MAX,
            Src::Path(uid) => {
                let Some((path, running, index)) = self.holder(uid) else { return 0 };
                let end = if running {
                    if index == 0 && self.used > 1 && self.mix > 0.0 {
                        // The leaving path stops at the end of the cross-fade, unless `keep_leaving`
                        // keeps it running: when the early box is not the target then (a fade out of
                        // the early box ends before it: `retarget`). Kept, it runs while it is heard.
                        let end = t + ((1.0 - self.mix) / self.fade_step).max(0.0) as u64;
                        if (as_target || !self.early_targeted()) && self.keep_until_for(&self.paths[1]) > end {
                            return u64::MAX;
                        }
                        end
                    } else {
                        return u64::MAX;
                    }
                } else if path.uid == uid {
                    path.written
                } else {
                    path.prev_end
                };
                (end + delay as u64).saturating_sub(t)
            }
        }
    }

    /// Whether a voice has programme at `t`.
    fn ready(&self, src: Src, delay: usize, t: u64) -> bool {
        let Some(at) = t.checked_sub(delay as u64) else { return false };
        match src {
            Src::Dry => at >= self.dry_from,
            Src::Exact => true,
            Src::Path(uid) => match self.holder(uid) {
                Some((path, _, _)) => at >= if path.uid == uid { path.ready } else { path.prev_ready },
                None => false,
            },
        }
    }

    /// The best stand-in at the told figure for sample time `t`, and its delay. Lasting and processed
    /// first; the gained input last.
    fn choose(&self, t: u64, need: u64) -> (Src, usize) {
        let figure = self.told.figure;
        let fading = self.used > 1 && self.mix > 0.0;
        let mut candidates: [Option<(Src, usize)>; 5] = [None; 5];
        if self.exact_lat() == Some(figure) {
            candidates[0] = Some((Src::Exact, 0));
        }
        let path_at = |path: &Path| path.latency() <= figure && path.uid != 0;
        if fading && path_at(&self.paths[1]) {
            candidates[1] = Some((Src::Path(self.paths[1].uid), figure - self.paths[1].latency()));
        }
        if path_at(&self.paths[0]) {
            candidates[2] = Some((Src::Path(self.paths[0].uid), figure - self.paths[0].latency()));
        }
        if self.early_on && path_at(&self.early) {
            candidates[3] = Some((Src::Path(self.early.uid), figure - self.early.latency()));
        }
        for pass in [need, 1] {
            for &(src, delay) in candidates.iter().flatten() {
                if self.ready(src, delay, t) && self.life_as(src, delay, t, true) >= pass {
                    return (src, delay);
                }
            }
        }
        (Src::Dry, figure)
    }

    /// Starts a fade from what is heard into the best stand-in at the told figure.
    fn retarget(&mut self, t: u64) {
        let need = self.lat_fade() as u64;
        let (mut src, mut delay) = self.choose(t, need);
        if (src == Src::Dry || self.life(src, delay, t) < need) && (!self.early_on || self.early_kept) && !self.early_heard() && !self.rendered {
            // Nothing processed lasts at the figure (the path that had it is being faded out by the
            // paths' own switch): the early path takes over from the path heard most, as on a write.
            self.start_early();
            (src, delay) = self.choose(t, need);
        }
        if src == Src::Dry && self.told.count > 0 {
            // Nothing processed has been rendered at the figure yet. This happens in one sequence:
            // Zero Latency on, then, less than F - F_on samples later, a write asking for a figure F
            // between the Zero Latency one (F_on) and the old path's (for example off and one band
            // less, where that band looked furthest ahead). The paths that could play at F started
            // at the first write, and the old path is later than F. The processed stand-in that is
            // heard stays where it is, so the audio is early by up to F - F_on samples (at most the
            // longest look-ahead chain, about 47 ms) until processed history reaches F, then one
            // fade takes it there (`output_told`). `latency()` states F from the write all the same.
            // The unprocessed input is never the stand-in while something processed is heard.
            let target = self.told.voices[self.told.target];
            if target.src != Src::Dry && self.life(target.src, target.delay, t) > 0 {
                self.told.offset = true;
                return;
            }
        }
        // Into the path the paths' cross-fade is taking out (`keep_leaving` keeps it, in the early
        // box): no voice may read the early box any more when that cross-fade ends. When a fade at
        // the usual rate into the path cannot end by then, the voices on the early box first fade
        // out, at that rate, into the voice heard most otherwise (the bridge, off the figure for at
        // most one `LAT_FADE_MS` fade); the path follows once it is kept. The bridge always fits: the
        // cross-fade is twice as long as a told fade.
        let mut bridge = false;
        let mut into_leaving = None;
        if self.used > 1 && self.mix > 0.0 && src == Src::Path(self.paths[0].uid) && self.early_heard() {
            // Samples before the rotation, less a margin for the rounding of `mix`.
            let left = (((1.0 - self.mix) / self.fade_step - 0.05).max(0.0) as u64).max(1);
            let early = &self.early;
            let on_early = |voice: &Voice| matches!(voice.src, Src::Path(uid) if uid != 0 && (uid == early.uid || uid == early.prev_uid));
            let rate = |w: f32| ((need as f32 * (1.0 - w)).ceil() as u64).clamp(1, need);
            let voices = &self.told.voices[..self.told.count];
            let w_src = voices.iter().filter(|voice| voice.src == src && voice.delay == delay).map(|voice| voice.w).sum::<f32>();
            if rate(w_src) > left {
                let other = voices.iter().filter(|voice| !on_early(voice)).max_by(|a, b| a.w.total_cmp(&b.w)).copied();
                match other {
                    Some(voice) if rate(voice.w) <= left => {
                        (src, delay) = (voice.src, voice.delay);
                        bridge = true;
                    }
                    // Nothing else is heard: the fade into the path is faster than usual.
                    _ => into_leaving = Some(left),
                }
            }
        }
        #[cfg(test)]
        if self.told.offset && src != Src::Dry && !bridge {
            TRACE.with(|x| x.set(Trace { offset_ends: x.get().offset_ends + 1, ..x.get() }));
        }
        self.told.offset = bridge;
        #[cfg(test)]
        {
            self.told.bridged = bridge;
        }
        let told = &self.told;
        if told.count > 0 && told.voices[told.target].src == src && told.voices[told.target].delay == delay {
            return;
        }
        let mut index = (0..told.count).find(|&v| told.voices[v].src == src && told.voices[v].delay == delay);
        if index.is_none() {
            if self.told.count == VOICES {
                // Make room: the quietest voice that is not the target leaves (it is near silent).
                let quietest = (0..VOICES).filter(|&v| v != self.told.target).min_by(|&a, &b| self.told.voices[a].w.total_cmp(&self.told.voices[b].w)).unwrap_or(0);
                self.drop_voice(quietest);
            }
            let told = &mut self.told;
            told.voices[told.count] = Voice { src, delay, w: 0.0, w0: 0.0 };
            index = Some(told.count);
            told.count += 1;
        }
        let target = index.unwrap_or(0);
        // Every fade moves at the rate of one `LAT_FADE_MS` fade: a voice that already has a share
        // needs only the rest (a second write that turns back spends no longer between two delays).
        let rest = 1.0 - self.told.voices[target].w;
        let mut len = ((need as f32 * rest).ceil() as u64).clamp(1, need);
        // The fade ends before any voice it fades out stops being readable.
        for v in 0..self.told.count {
            let voice = self.told.voices[v];
            if v != target && voice.w > 0.0 {
                len = len.min(self.life(voice.src, voice.delay, t).max(1));
            }
        }
        if let Some(left) = into_leaving {
            // No voice may still read the early box when the cross-fade ends (see above).
            len = len.min(left);
        }
        let told = &mut self.told;
        for voice in &mut told.voices[..told.count] {
            voice.w0 = voice.w;
        }
        told.target = target;
        told.k = 0;
        told.len = len as usize;
    }

    fn drop_voice(&mut self, v: usize) {
        let told = &mut self.told;
        told.voices.copy_within(v + 1..told.count, v);
        told.count -= 1;
        if told.target > v {
            told.target -= 1;
        }
    }

    /// Whether a voice reads the early path.
    pub(crate) fn early_heard(&self) -> bool {
        let early = &self.early;
        self.told.voices[..self.told.count]
            .iter()
            .any(|voice| matches!(voice.src, Src::Path(uid) if uid != 0 && (uid == early.uid || uid == early.prev_uid)))
    }

    /// Before a block is rendered: the path heard now stops in the paths' cross-fade when the path
    /// it brings in is later than the figure. If that fade runs, or begins within this block and a
    /// fade after it, the early path starts now, so that it has programme from the block's start
    /// (a stand-in chosen in the block reads it; started later, it would have none there).
    pub(crate) fn prestart_early(&mut self, n: usize) {
        if self.told.join || (self.early_on && !self.early_kept) || self.early_heard() || self.used < 2 {
            return;
        }
        let soon = self.mix > 0.0 || self.paths[1].unfilled(self.settle) < n + self.lat_fade();
        if soon && self.paths[1].latency() > self.told.figure {
            self.start_early();
        }
    }

    /// Starts the early path again, from the path heard most: a zero-latency topology that plays the
    /// shorter figure from the write's block. It takes over the crossover and, when the bands and
    /// slope stay, the linear-phase crossover's audio, so it is programme at once.
    fn start_early(&mut self) {
        let from = self.leading();
        let (bands, slope) = (self.paths[from].bands_active, self.paths[from].slope_active);
        self.early.follow(&self.paths[from], bands, slope);
        self.early.apply_topology(true, bands, slope);
        self.early.warm_from(&self.paths[from]);
        let ready = self.early.linear.as_ref().map_or(0, |linear| linear.unfilled()) as u64;
        let (uid, now) = (self.new_uid(), self.now);
        self.early.generation(uid, now, ready);
        self.early_on = true;
        self.early_kept = false;
    }

    /// The paths' cross-fade has just taken out the path now last in `paths`. Its history is deeper
    /// than the path heard now has: a write may ask for a figure only it can stand in at, until the
    /// path heard now has history for the longest figure. It goes on running in the early box until
    /// then (when the early box is not heard). Never allocates.
    pub(crate) fn keep_leaving(&mut self) {
        if self.early_heard() {
            return;
        }
        let until = self.keep_until_for(&self.paths[0]);
        if until <= self.now {
            return;
        }
        std::mem::swap(&mut self.paths[PATHS - 1], &mut self.early);
        self.early_on = true;
        self.early_kept = true;
        self.keep_until = until;
    }

    /// Stops the early box, whatever it holds.
    pub(crate) fn stop_early(&mut self) {
        self.early_on = false;
        self.early_kept = false;
    }

    pub(crate) fn new_uid(&mut self) -> u64 {
        self.next_uid += 1;
        self.next_uid
    }

    /// The figure of a topology: the latency of a path set up with it, or of a path the source does
    /// not run set up with it, or of the early path set up with it when it is not heard.
    fn figure_for(&mut self, zero: bool, bands: usize, slope: Slope) -> usize {
        // A section's latency follows its parameters and the Zero Latency setting it was given, in
        // every band whether active or not: any box set to `zero` gives the figure for any count.
        if let Some(path) = self.paths.iter().map(|path| &**path).chain(std::iter::once(&*self.early)).find(|path| path.zero == zero) {
            let bands = (0..bands.min(MAX_BANDS)).map(|band| path.bands[band].latency()).max().unwrap_or(0);
            return path.linear.as_ref().map_or(0, |linear| linear.latency()) + bands + path.limiter.module.latency();
        }
        if self.used < PATHS {
            // A path the source does not run gives the figure: the source's next switch sets it up
            // again from scratch (`follow`, `apply_topology`), and its history stays readable. The
            // early box keeps what it holds (a kept path may be the only history at the figure).
            let spare = &mut self.paths[PATHS - 1];
            spare.apply_topology(zero, bands, slope);
            return spare.latency();
        }
        if (!self.early_on || self.early_kept) && !self.early_heard() {
            // A kept path nothing reads is given up for this.
            self.stop_early();
            self.early.apply_topology(zero, bands, slope);
            let uid = self.new_uid();
            let now = self.now;
            self.early.generation(uid, now, u64::MAX / 2);
            return self.early.latency();
        }
        match self.paths.iter().find(|path| path.zero == zero) {
            Some(path) => path.latency(),
            None => self.exact_latency(),
        }
    }

    /// A Zero Latency write that changed the setting, after `prepare`: the figure moves now.
    pub(crate) fn zero_written(&mut self) {
        let t = self.now;
        let figure = self.figure_for(self.zero_want, self.bands_want, self.slope_want);
        if !self.told.active {
            if figure == self.exact_latency() {
                return;
            }
            self.told.clear();
            self.told.active = true;
            self.told.voices[0] = Voice { src: Src::Exact, delay: 0, w: 1.0, w0: 1.0 };
            self.told.count = 1;
        } else if self.told.join {
            // The write lands in the join: what is heard is the voices under the paths' fade and
            // the path fading in. Both go on as voices with the weights they have now.
            let m = self.mix;
            let uid = self.paths[1].uid;
            for voice in &mut self.told.voices[..self.told.count] {
                voice.w *= 1.0 - m;
            }
            if self.told.count == VOICES {
                let quietest = (0..VOICES).min_by(|&a, &b| self.told.voices[a].w.total_cmp(&self.told.voices[b].w)).unwrap_or(0);
                self.drop_voice(quietest);
            }
            let told = &mut self.told;
            told.voices[told.count] = Voice { src: Src::Path(uid), delay: 0, w: m, w0: m };
            told.count += 1;
            told.join = false;
            told.len = 0;
        }
        self.told.figure = figure;
        let served = |path: &Path| path.latency() <= figure;
        // A path the paths' cross-fade is taking away does not last: it serves no figure.
        let fading = self.used > 1 && self.mix > 0.0;
        let heard_exact = (!fading && served(&self.paths[0])) || (fading && served(&self.paths[1]));
        if !heard_exact && !(self.early_on && served(&self.early) && !self.early_kept) && !self.early_heard() {
            self.start_early();
        }
        self.retarget(t);
    }

    /// A band count or slope write while a figure is told, or with the linear-phase crossover (whose
    /// new path takes over 100 ms to fill): the figure is the wanted settings', now.
    pub(crate) fn topology_written(&mut self) {
        let figure = self.figure_for(self.zero_want, self.bands_want, self.slope_want);
        if figure != self.latency() {
            self.zero_written();
        }
    }

    /// With the linear-phase crossover, a band count or slope write the paths have not taken whose
    /// figure is not theirs. Called with `paths[0]` at the wanted Zero Latency setting, where
    /// `figure_for` changes no path.
    pub(crate) fn linear_figure_pending(&mut self) -> bool {
        self.paths[0].linear.is_some() && self.figure_for(self.zero_want, self.bands_want, self.slope_want) != self.paths[0].latency()
    }

    pub(crate) fn go_idle(&mut self) {
        self.told.clear();
        // A path kept after the paths' cross-fade runs on until its time is up.
        self.early_on = self.early_kept;
    }

    fn voice_value(&self, voice: &Voice, t: u64, exact: [f32; 2]) -> [f32; 2] {
        let len = self.dry[0].len() as u64;
        match voice.src {
            Src::Exact => exact,
            Src::Dry => match t.checked_sub(voice.delay as u64) {
                Some(at) if len > 0 && at >= self.dry_from && at + len > self.now => {
                    let at = (at % len) as usize;
                    [self.dry[0][at], self.dry[1][at]]
                }
                _ => [0.0; 2],
            },
            Src::Path(uid) => match (self.holder(uid), t.checked_sub(voice.delay as u64)) {
                (Some((path, _, _)), Some(at)) => path.read(uid, at),
                _ => [0.0; 2],
            },
        }
    }

    /// The output of a block while a figure is told: the paths switch exactly as they would, and
    /// what is heard is the voices, then the join.
    pub(crate) fn output_told(&mut self, left: &mut [f32], right: &mut [f32], n: usize) {
        let need = self.lat_fade() as u64;
        for i in 0..n {
            let t = self.now + i as u64;
            let mut started = false;
            let mut rotated = false;
            if self.used > 1 && (self.mix > 0.0 || i >= self.paths[1].wait) {
                started = self.mix == 0.0;
                self.mix += self.fade_step;
                if self.mix >= 1.0 {
                    self.paths.rotate_left(1);
                    self.used -= 1;
                    self.mix = 0.0;
                    rotated = true;
                }
            }
            let exact = {
                let [first, second, _] = &self.paths;
                let mut l = first.out[0][i];
                let mut r = first.out[1][i];
                if self.mix > 0.0 {
                    l += (second.out[0][i] - l) * self.mix;
                    r += (second.out[1][i] - r) * self.mix;
                }
                [l, r]
            };
            if !self.told.active || (self.told.join && rotated) {
                if self.told.active {
                    self.go_idle();
                }
                if rotated {
                    self.keep_leaving();
                }
                left[i] = exact[0];
                right[i] = exact[1];
                continue;
            }
            if rotated {
                let told = &mut self.told;
                if told.len > 0 && told.k + 1 >= told.len {
                    // The fade ends in this sample: it ends before the rotation's keep, with the same
                    // output, so that a voice it took off the early box no longer holds that box.
                    let target = told.voices[told.target];
                    told.voices[0] = Voice { w: 1.0, w0: 1.0, ..target };
                    told.count = 1;
                    told.target = 0;
                    told.len = 0;
                    told.k = 0;
                }
                self.keep_leaving();
            }
            if started && !self.told.join {
                if self.paths[1].latency() == self.told.figure {
                    self.told.join = true;
                    // The join is the one fade to the figure for a stand-in held off it.
                    #[cfg(test)]
                    if self.told.offset {
                        TRACE.with(|x| x.set(Trace { offset_ends: x.get().offset_ends + 1, ..x.get() }));
                    }
                    self.told.offset = false;
                } else if self.told.voices[self.told.target].src == Src::Exact {
                    self.retarget(t);
                }
            }
            if !self.told.join {
                let target = self.told.voices[self.told.target];
                let lost = target.src == Src::Exact && self.exact_lat() != Some(self.told.figure);
                if lost || self.life(target.src, target.delay, t) < need {
                    self.retarget(t);
                } else if (target.src == Src::Dry || self.told.offset) && self.choose(t, need).0 != Src::Dry {
                    // The input, or a stand-in off the figure, stays only until something processed
                    // can play at the figure: never longer.
                    self.retarget(t);
                }
                if self.told.len == 0 && self.exact_lat() != Some(self.told.figure) && self.used == 1 && !self.topology_pending() {
                    // The paths settled at another figure (a band count write changed it): the told
                    // figure follows them.
                    self.told.figure = self.paths[0].latency();
                    self.retarget(t);
                }
            }
            let told = &mut self.told;
            if told.len > 0 {
                told.k += 1;
                if told.k >= told.len {
                    let target = told.voices[told.target];
                    told.voices[0] = Voice { w: 1.0, w0: 1.0, ..target };
                    told.count = 1;
                    told.target = 0;
                    told.len = 0;
                    told.k = 0;
                } else {
                    let x = told.k as f32 / told.len as f32;
                    let target = told.target;
                    for (v, voice) in told.voices[..told.count].iter_mut().enumerate() {
                        let to = if v == target { 1.0 } else { 0.0 };
                        voice.w = voice.w0 + (to - voice.w0) * x;
                    }
                }
            }
            let mut sum = [0.0f32; 2];
            for v in 0..self.told.count {
                let voice = self.told.voices[v];
                if voice.w == 0.0 {
                    continue;
                }
                let value = self.voice_value(&voice, t, exact);
                sum[0] += value[0] * voice.w;
                sum[1] += value[1] * voice.w;
            }
            if self.told.join {
                let second = &self.paths[1];
                sum[0] += (second.out[0][i] - sum[0]) * self.mix;
                sum[1] += (second.out[1][i] - sum[1]) * self.mix;
            }
            #[cfg(test)]
            {
                let told = &self.told;
                let dry = told.voices[..told.count].iter().any(|voice| voice.src == Src::Dry && voice.w > 0.0);
                let target = told.voices[told.target];
                let off = match target.src {
                    Src::Path(uid) if told.offset => self.holder(uid).map_or(0, |(path, _, _)| told.figure.saturating_sub(path.latency() + target.delay)),
                    Src::Exact if told.offset => told.figure.abs_diff(self.exact_lat().unwrap_or(told.figure)),
                    _ => 0,
                };
                TRACE.with(|x| {
                    let mut trace = x.get();
                    trace.dry += u64::from(dry);
                    trace.offset_samples += u64::from(told.offset);
                    trace.bridge_samples += u64::from(told.offset && told.bridged);
                    trace.offset_max = trace.offset_max.max(off);
                    x.set(trace);
                });
            }
            left[i] = sum[0];
            right[i] = sum[1];
            // Settled on what the paths give, at the told figure: nothing is told any more.
            let told = &self.told;
            let alone = self.used == 1 || self.mix == 0.0;
            let settled = match told.voices[0].src {
                Src::Exact => true,
                Src::Path(uid) => uid == self.paths[0].uid && told.voices[0].delay == 0 && alone,
                Src::Dry => false,
            };
            if !told.join && told.len == 0 && told.count == 1 && settled && self.exact_lat() == Some(told.figure) {
                self.go_idle();
            }
        }
    }
}

/// Band count and slope writes with the linear-phase crossover, read inside (`TRACE`).
#[cfg(test)]
mod linear_topology {
    use super::*;

    fn param(id: &str) -> usize {
        PARAMS.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no parameter {id}"))
    }

    /// The programme of `tests/told_sequences.rs`.
    fn programme(n: usize, rate: f32, right: bool) -> Vec<f32> {
        const TONES: [f64; 8] = [137.0, 293.0, 521.0, 953.0, 1789.0, 3371.0, 6173.0, 9_777.0];
        (0..n)
            .map(|i| {
                let t = i as f64 / f64::from(rate);
                TONES.iter().enumerate().map(|(k, hz)| 0.06 * (std::f64::consts::TAU * hz * t + k as f64 * if right { 2.3 } else { 1.7 }).sin()).sum::<f64>() as f32
            })
            .collect()
    }

    /// Hard compression in every band (about 19 dB of gain reduction), three bands; with `unequal`
    /// band 4 looks 8 ms further ahead than the others.
    fn setup(unequal: bool) -> Vec<(usize, f32)> {
        let mut setup: Vec<(usize, f32)> = (1..=MAX_BANDS).flat_map(|band| [(param(&format!("b{band}.comp.threshold")), -40.0), (param(&format!("b{band}.comp.ratio")), 8.0)]).collect();
        setup.push((P_BAND_COUNT, 2.0));
        if unequal {
            setup.push((param("b4.comp.lookahead"), 8.0));
        }
        setup
    }

    fn module(setup: &[(usize, f32)], rate: f32, block: usize) -> Multiband {
        let mut m = Multiband::default();
        m.set_linear_phase(true);
        for &(index, value) in setup {
            m.set_param(index, value);
        }
        m.prepare(rate, block.max(256));
        m
    }

    /// Runs the programme at 48 kHz with writes (samples after 0.25 s) in blocks of `block`.
    /// Returns the trace, whether a figure was ever told, and the first write after which
    /// `latency()` was not that of a fresh module with the settings so far.
    fn run(block: usize, setup: &[(usize, f32)], writes: &[(usize, usize, f32)]) -> (Trace, bool, Option<usize>) {
        let rate = 48_000.0;
        let mut m = module(setup, rate, block);
        let at = (0.25 * rate) as usize;
        let n = at + (0.3 * rate) as usize;
        let mut left = programme(n, rate, false);
        let mut right = programme(n, rate, true);
        TRACE.with(|x| x.set(Trace::default()));
        let mut settings = setup.to_vec();
        let (mut start, mut next, mut told, mut wrong) = (0, 0, false, None);
        while start < n {
            while next < writes.len() && at + writes[next].0 <= start {
                m.set_param(writes[next].1, writes[next].2);
                settings.push((writes[next].1, writes[next].2));
                if wrong.is_none() && m.latency() != module(&settings, rate, block).latency() {
                    wrong = Some(next);
                }
                next += 1;
            }
            let mut end = (start + block).min(n);
            if next < writes.len() {
                end = end.min(at + writes[next].0);
            }
            told |= m.told.active;
            m.process(&mut left[start..end], &mut right[start..end]);
            start = end;
        }
        (TRACE.with(|x| x.get()), told, wrong)
    }

    /// Unequal look-aheads under hard compression: one band more, one band less, the slope with
    /// it, a reversal 0.5 to 60 ms into the switch and sweeps of eight writes 1 to 9 ms apart,
    /// blocks of 32 to 2048. The figure is told at each write, and the unprocessed input never has
    /// weight.
    #[test]
    fn linear_band_count_and_slope_writes_never_hear_the_input() {
        let ms = |x: f32| (x * 48.0) as usize;
        let mut sequences: Vec<Vec<(usize, usize, f32)>> = vec![
            vec![(0, P_BAND_COUNT, 3.0)],
            vec![(0, P_BAND_COUNT, 3.0), (0, P_XOVER_SLOPE, 2.0)],
            vec![(0, P_BAND_COUNT, 3.0), (ms(150.0), P_BAND_COUNT, 2.0)],
            vec![(0, P_BAND_COUNT, 3.0), (ms(150.0), P_BAND_COUNT, 2.0), (ms(170.0), P_XOVER_SLOPE, 2.0)],
        ];
        for back in [0.5f32, 3.0, 8.0, 20.0, 60.0] {
            sequences.push(vec![(0, P_BAND_COUNT, 3.0), (ms(back), P_BAND_COUNT, 2.0)]);
            sequences.push(vec![(0, P_BAND_COUNT, 3.0), (ms(150.0), P_BAND_COUNT, 2.0), (ms(150.0 + back), P_BAND_COUNT, 3.0)]);
        }
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        for _ in 0..if cfg!(debug_assertions) { 3 } else { 12 } {
            let mut t = 0;
            let mut sweep = Vec::new();
            for _ in 0..8 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let index = if seed.is_multiple_of(3) { P_XOVER_SLOPE } else { P_BAND_COUNT };
                let value = ((seed >> 8) % if index == P_BAND_COUNT { 6 } else { 3 }) as f32;
                sweep.push((t, index, value));
                t += ms(1.0 + ((seed >> 20) % 9) as f32);
            }
            sequences.push(sweep);
        }
        let mut told = 0;
        for block in [32usize, 64, 256, 2048] {
            for writes in &sequences {
                let (trace, active, wrong) = run(block, &setup(true), writes);
                assert_eq!(trace.dry, 0, "block {block}, {writes:?}: the unprocessed input had weight in {} samples", trace.dry);
                assert_eq!(wrong, None, "block {block}, {writes:?}: the figure after this write was not the settings'");
                told += usize::from(active);
            }
        }
        assert!(told > 0, "no write told a figure: the test sees nothing");
    }

    /// Equal look-aheads: band count and slope writes tell nothing (the paths switch as they always
    /// did) and never play the unprocessed input.
    #[test]
    fn linear_equal_figure_writes_tell_nothing() {
        for block in [32usize, 256, 2048] {
            for writes in [&[(0, P_BAND_COUNT, 3.0)][..], &[(0, P_XOVER_SLOPE, 2.0)], &[(0, P_BAND_COUNT, 0.0), (300, P_XOVER_SLOPE, 0.0), (700, P_BAND_COUNT, 5.0)]] {
                let (trace, active, wrong) = run(block, &setup(false), writes);
                assert!(!active, "block {block}, {writes:?}: a figure was told");
                assert_eq!((trace.dry, trace.offset_samples, wrong), (0, 0, None), "block {block}, {writes:?}");
            }
        }
    }
}
