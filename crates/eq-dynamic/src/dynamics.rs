//! Per-band dynamic gain (OpenEQ `DynamicsEngine`).
//!
//! Detect: a band-pass of the signal measured as linked stereo energy (no L+R cancellation), or
//! left, right, mid or side. Relative: the level is compared against a reference, the broadband
//! level or its own band-pass ("Relative Free"). Gain: the Below and Above sections (shared
//! threshold, each with range and ratio), or the single-action path (action + range) when both
//! sections are off. The envelope advances one sample at a time, so the host block size does not
//! change the result.

use eq_core::jfilt::band_pass;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mix {
    Energy,
    Left,
    Right,
    Mid,
    Side,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub threshold_db: f32,
    pub knee_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub transient_percent: f32,
    pub automatic: bool,
    pub relative_percent: f32,
    pub relative_free: bool,
    pub modern: bool,
    pub below_on: bool,
    pub below_range_db: f32,
    pub below_ratio: f32,
    pub above_on: bool,
    pub above_range_db: f32,
    pub above_ratio: f32,
    pub action: u8,
    pub range_db: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            threshold_db: -24.0,
            knee_db: 0.0,
            attack_ms: 15.0,
            release_ms: 150.0,
            transient_percent: 0.0,
            automatic: false,
            relative_percent: 0.0,
            relative_free: false,
            modern: false,
            below_on: false,
            below_range_db: 6.0,
            below_ratio: 1.0,
            above_on: false,
            above_range_db: -6.0,
            above_ratio: 1.0,
            action: 0,
            range_db: 6.0,
        }
    }
}

pub const MAX_SLICE: usize = 512;

#[inline]
fn snap(x: f32) -> f32 {
    if !(x < -1.0e-8 || x > 1.0e-8) {
        0.0
    } else {
        x
    }
}

/// Single-precision band-pass biquad (transposed direct form II), as the original detector.
#[derive(Clone, Copy, Default)]
struct Bp {
    c: [f32; 5],
    z: [f32; 2],
}

impl Bp {
    fn set(&mut self, sr: f64, f: f32, q: f32) {
        let r = band_pass(sr, f as f64, q as f64);
        let inv = 1.0 / r[3];
        self.c = [(r[0] * inv) as f32, (r[1] * inv) as f32, (r[2] * inv) as f32, (r[4] * inv) as f32, (r[5] * inv) as f32];
    }
}

/// A `Bp` running one sample at a time: the same recursion as a block through the filter, with
/// the state snapped when the block ends (`end`).
#[derive(Clone, Copy, Default)]
pub(crate) struct Live {
    pub(crate) c: [f32; 5],
    pub(crate) s1: f32,
    pub(crate) s2: f32,
}

impl Live {
    #[inline(always)]
    fn of(b: &Bp) -> Self {
        Live { c: b.c, s1: b.z[0], s2: b.z[1] }
    }
    #[inline(always)]
    fn tick(&mut self, i: f32) -> f32 {
        let [b0, b1, b2, a1, a2] = self.c;
        let o = i * b0 + self.s1;
        self.s1 = i * b1 - o * a1 + self.s2;
        self.s2 = i * b2 - o * a2;
        o
    }
    #[inline(always)]
    fn end(&self, b: &mut Bp) {
        b.z = [snap(self.s1), snap(self.s2)];
    }
}

/// The inputs of a bank's two filters for a mix (the second runs only for `Energy`).
#[inline(always)]
pub(crate) fn filter_inputs(mix: Mix, l: f32, r: f32) -> (f32, f32) {
    match mix {
        Mix::Mid => (0.5 * (l + r), 0.0),
        Mix::Side => (0.5 * (l - r), 0.0),
        Mix::Left => (l, 0.0),
        Mix::Right => (r, 0.0),
        Mix::Energy => (l, r),
    }
}

/// How a band's detector reads its signals.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Modes {
    pub(crate) mix: Mix,
    pub(crate) rel_mix: Mix,
    pub(crate) rel_free: bool,
}

impl Default for Modes {
    fn default() -> Self {
        Modes { mix: Mix::Energy, rel_mix: Mix::Energy, rel_free: false }
    }
}

impl Modes {
    pub(crate) fn energy(&self) -> bool {
        self.mix == Mix::Energy
    }
    pub(crate) fn rel_energy(&self) -> bool {
        self.rel_mix == Mix::Energy
    }
}

/// A sample's detector inputs: the trigger filters' two, then the relative filters' two or,
/// without a free relative band, the broadband level and 0.
#[inline(always)]
pub(crate) fn inputs(m: &Modes, l: f32, r: f32, rl: f32, rr: f32) -> [f32; 4] {
    let (x0, x1) = filter_inputs(m.mix, l, r);
    let (x2, x3) = if m.rel_free { filter_inputs(m.rel_mix, rl, rr) } else { (broadband_level(m.rel_mix, rl, rr), 0.0) };
    [x0, x1, x2, x3]
}

/// A band's followers and detector filters while a slice runs (`Dynamics::start` to `finish`).
#[derive(Clone, Copy, Default)]
pub(crate) struct Follow {
    pub(crate) trig: [Live; 2],
    pub(crate) rel: [Live; 2],
    pub(crate) env: f32,
    pub(crate) fast: f32,
    pub(crate) reference: f32,
    pub(crate) ac: f32,
    pub(crate) rc: f32,
    pub(crate) fac: f32,
    pub(crate) refc: f32,
}

impl Follow {
    /// One sample (`inputs`): the band-passes, the level, the main and fast followers and the
    /// reference. A filter a mode does not use does not run.
    #[inline(always)]
    fn step(&mut self, m: &Modes, x: [f32; 4]) {
        let a = self.trig[0].tick(x[0]);
        let b = if m.energy() { self.trig[1].tick(x[1]) } else { 0.0 };
        let level = level_of(m.mix, a, b);
        let follow = if level > self.env { self.ac } else { self.rc };
        self.env = level + follow * (self.env - level);
        let ff = if level > self.fast { self.fac } else { self.rc };
        self.fast = level + ff * (self.fast - level);
        let rlv = if m.rel_free {
            let ra = self.rel[0].tick(x[2]);
            let rb = if m.rel_energy() { self.rel[1].tick(x[3]) } else { 0.0 };
            level_of(m.rel_mix, ra, rb)
        } else {
            x[2]
        };
        self.reference = rlv + self.refc * (self.reference - rlv);
    }
}

#[derive(Clone, Copy)]
struct Bank {
    f: [Bp; 2],
    freq: f32,
    q: f32,
    ready: bool,
}

impl Default for Bank {
    fn default() -> Self {
        Bank { f: [Bp::default(); 2], freq: -1.0, q: -1.0, ready: false }
    }
}

impl Bank {
    fn set(&mut self, sr: f64, f: f32, q: f32) {
        if self.ready && f.to_bits() == self.freq.to_bits() && q.to_bits() == self.q.to_bits() {
            return;
        }
        for b in self.f.iter_mut() {
            b.set(sr, f, q);
            b.z = [0.0; 2];
        }
        self.freq = f;
        self.q = q;
        self.ready = true;
    }

    fn live(&self) -> [Live; 2] {
        [Live::of(&self.f[0]), Live::of(&self.f[1])]
    }

    /// Ends a block run sample by sample: the filters that ran for `mix` keep their state.
    fn end(&mut self, mix: Mix, f: &[Live; 2]) {
        f[0].end(&mut self.f[0]);
        if mix == Mix::Energy {
            f[1].end(&mut self.f[1]);
        }
    }
}

#[inline]
fn level_of(mix: Mix, a: f32, b: f32) -> f32 {
    if mix == Mix::Energy {
        (0.5 * (a * a + b * b)).sqrt()
    } else {
        a.abs()
    }
}

#[inline(always)]
pub(crate) fn broadband_level(mix: Mix, l: f32, r: f32) -> f32 {
    match mix {
        Mix::Left => l.abs(),
        Mix::Right => r.abs(),
        Mix::Mid => (0.5 * (l + r)).abs(),
        Mix::Side => (0.5 * (l - r)).abs(),
        Mix::Energy => (0.5 * (l * l + r * r)).sqrt(),
    }
}

#[inline]
fn gain_to_db(g: f32) -> f32 {
    if g > 0.0 {
        (20.0 * g.log10()).max(-100.0)
    } else {
        -100.0
    }
}

fn soft_knee(region: f32, knee_db: f32) -> f32 {
    let knee = knee_db.max(0.0);
    if knee <= 0.05 {
        return region.max(0.0);
    }
    let half = 0.5 * knee;
    if region <= -half {
        return 0.0;
    }
    if region >= half {
        return region;
    }
    let t = (region + half) / knee;
    t * t * half
}

fn limited_offset(depth: f32, range: f32) -> f32 {
    let m = depth.max(0.0).min(range.abs());
    if range < 0.0 {
        -m
    } else {
        m
    }
}

#[derive(Clone, Copy)]
pub struct Dynamics {
    sample_rate: f64,
    envelope: f32,
    fast_envelope: f32,
    gain_level: f32,
    last_threshold_db: f32,
    reference: f32,
    trigger: Bank,
    relative: Bank,
    /// Follower coefficients: the last `(rate, time)` asked for and its answer, per use.
    coeff_cache: [(u64, u32, f32); 2],
    /// The fixed 1 ms and 80 ms followers at the prepared rate.
    fixed: [f32; 2],
}

impl Default for Dynamics {
    fn default() -> Self {
        Dynamics {
            sample_rate: 44100.0,
            envelope: 0.0,
            fast_envelope: 0.0,
            gain_level: 0.0,
            last_threshold_db: -24.0,
            reference: 0.0,
            trigger: Bank::default(),
            relative: Bank::default(),
            coeff_cache: [(u64::MAX, 0, 0.0); 2],
            fixed: [coeff(44100.0, 1.0), coeff(44100.0, 80.0)],
        }
    }
}

/// The one-pole follower coefficient for a time in ms.
fn coeff(sample_rate: f64, ms: f32) -> f32 {
    let samples = (sample_rate as f32 * ms.max(0.05) / 1000.0).max(1.0);
    (-1.0 / samples).exp()
}

impl Dynamics {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sample_rate = sample_rate;
        self.trigger = Bank::default();
        self.relative = Bank::default();
        self.trigger.set(sample_rate, 1000.0, 0.7);
        self.relative.set(sample_rate, 1000.0, 0.7);
        self.coeff_cache = [(u64::MAX, 0, 0.0); 2];
        self.fixed = [coeff(sample_rate, 1.0), coeff(sample_rate, 80.0)];
        self.reset();
    }

    pub fn reset(&mut self) {
        self.envelope = 0.0;
        self.fast_envelope = 0.0;
        self.gain_level = 0.0;
        self.reference = 0.0;
        for b in self.trigger.f.iter_mut().chain(self.relative.f.iter_mut()) {
            b.z = [0.0; 2];
        }
    }

    pub fn set_trigger_filter(&mut self, f: f32, q: f32) {
        self.trigger.set(self.sample_rate, f, q);
    }

    pub fn set_relative_filter(&mut self, f: f32, q: f32) {
        self.relative.set(self.sample_rate, f, q);
    }

    /// `coeff(rate, ms)`, remembered for the last `(rate, ms)` of use `slot` (the same bits
    /// give the same answer).
    fn coeff_for_ms(&mut self, slot: usize, ms: f32) -> f32 {
        let key = (self.sample_rate.to_bits(), ms.to_bits());
        let c = &mut self.coeff_cache[slot];
        if (c.0, c.1) != key {
            *c = (key.0, key.1, coeff(self.sample_rate, ms));
        }
        c.2
    }

    pub fn envelope_db(&self) -> f32 {
        gain_to_db(self.envelope)
    }

    pub fn reference_db(&self) -> f32 {
        gain_to_db(self.reference).max(-80.0)
    }

    pub fn last_threshold_db(&self) -> f32 {
        self.last_threshold_db
    }

    /// Advances by the slice (at most `MAX_SLICE` samples) and returns the gain offset in dB.
    /// `rel` is the relative path's own input (External); `None` uses the detector input.
    #[allow(clippy::too_many_arguments)]
    pub fn advance(&mut self, l: &[f32], r: &[f32], mix: Mix, rel: Option<(&[f32], &[f32])>, rel_mix: Mix, s: &Settings) -> f32 {
        let n = l.len().min(r.len()).min(MAX_SLICE);
        if n == 0 || !self.runs() {
            self.gain_level = self.envelope;
            return self.settle(s);
        }
        let (rl, rr) = match rel {
            Some((a, b)) if a.len() >= n && b.len() >= n => (a, b),
            _ => (l, r),
        };
        let m = Modes { mix, rel_mix, rel_free: s.relative_free };
        // The detector band-passes run sample by sample inside the follower loop: the same
        // recursions as running each filter over the block first, without the scratch blocks.
        let mut f = self.start(s);
        for i in 0..n {
            f.step(&m, inputs(&m, l[i], r[i], rl[i], rr[i]));
        }
        self.finish(&f, &m, s)
    }

    /// Whether `advance` runs the followers over a non-empty slice (`start`, `finish`). A NaN
    /// rate runs them, as it always did: only a rate of zero or below is turned away.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub(crate) fn runs(&self) -> bool {
        !(self.sample_rate <= 0.0)
    }

    /// The followers as a slice starts.
    pub(crate) fn start(&mut self, s: &Settings) -> Follow {
        let (attack, release) = if s.automatic { (8.0, 140.0) } else { (s.attack_ms, s.release_ms) };
        let ac = self.coeff_for_ms(0, attack);
        let rc = self.coeff_for_ms(1, release);
        let [fac, refc] = self.fixed;
        Follow {
            trig: self.trigger.live(),
            rel: self.relative.live(),
            env: self.envelope,
            fast: self.fast_envelope,
            reference: self.reference,
            ac,
            rc,
            fac,
            refc,
        }
    }

    /// Keeps the followers after a slice and returns the band's gain offset in dB.
    pub(crate) fn finish(&mut self, f: &Follow, m: &Modes, s: &Settings) -> f32 {
        (self.envelope, self.fast_envelope, self.reference) = (f.env, f.fast, f.reference);
        self.trigger.end(m.mix, &f.trig);
        if s.relative_free {
            self.relative.end(m.rel_mix, &f.rel);
        }
        self.gain_level = self.envelope;
        if s.transient_percent > 0.05 {
            let blend = (s.transient_percent / 100.0).clamp(0.0, 1.0);
            self.gain_level = (self.envelope + blend * (self.fast_envelope - self.envelope)).max(0.0);
        }
        self.settle(s)
    }

    /// The threshold (automatic or set) and the gain offset at `gain_level`.
    fn settle(&mut self, s: &Settings) -> f32 {
        let mut threshold = s.threshold_db;
        if s.automatic {
            threshold = (self.reference_db() + 8.0).clamp(-60.0, 0.0);
        }
        self.last_threshold_db = threshold;
        self.gain_for(threshold, s)
    }

    fn gain_for(&self, threshold: f32, s: &Settings) -> f32 {
        let band_db = gain_to_db(self.gain_level);
        let raw_ref = gain_to_db(self.reference);
        // Silence floor: relative detection must not expand a quiet passage.
        if raw_ref < -70.0 && band_db < -70.0 {
            return 0.0;
        }
        let blend = (s.relative_percent / 100.0).clamp(0.0, 1.0);
        let relative_db = band_db - self.reference_db();
        let used = band_db + blend * (relative_db - band_db);
        if s.modern {
            let signed = soft_knee(used - threshold, s.knee_db) - soft_knee(threshold - used, s.knee_db);
            if signed > 0.0 {
                return if s.above_on { limited_offset(signed * s.above_ratio, s.above_range_db) } else { 0.0 };
            }
            if signed < 0.0 {
                return if s.below_on { limited_offset(-signed * s.below_ratio, s.below_range_db) } else { 0.0 };
            }
            return 0.0;
        }
        let region = if s.action == 0 { used - threshold } else { threshold - used };
        let depth = soft_knee(region, s.knee_db);
        if depth <= 0.0 {
            return 0.0;
        }
        if s.range_db >= 0.0 {
            depth.min(s.range_db)
        } else {
            (-depth).max(s.range_db)
        }
    }
}
