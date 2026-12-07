//! Shared by the test files: test signals, two test tools, and helpers that capture, wait for the
//! analysis and play back. The model is the toy graph of `crates/stems` (four stems, each a scaled
//! copy of the mix), so the real engine runs in milliseconds.
#![allow(dead_code)]

use olm_api::{Kind, Module, ParamDesc};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use stem_master::*;

pub const RATE: f32 = 44_100.0;
pub const PAGE: usize = 4096;
pub const BLOCK: usize = 512;

pub fn model() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../stems/tests/fixtures/toy_demucs.onnx")
}

/// Noise plus two tones, different in each channel and for each seed.
pub fn music(n: usize, seed: u64) -> (Vec<f32>, Vec<f32>) {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut noise = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f32 / (1u64 << 24) as f32 - 0.5
    };
    let tone = |i: usize, hz: f64| (std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin() as f32;
    let left = (0..n).map(|i| 0.2 * noise() + 0.3 * tone(i, 220.0) + 0.1 * tone(i, 3_100.0)).collect();
    let right = (0..n).map(|i| 0.2 * noise() + 0.2 * tone(i, 220.0) - 0.1 * tone(i, 1_700.0)).collect();
    (left, right)
}

/// A tool that only delays.
pub struct DelayTool {
    pub samples: usize,
    lines: [Vec<f32>; 2],
    at: usize,
}

impl DelayTool {
    pub fn boxed(samples: usize) -> Box<dyn Module> {
        Box::new(Self { samples, lines: [vec![0.0; samples.max(1)], vec![0.0; samples.max(1)]], at: 0 })
    }
}

impl Module for DelayTool {
    fn params(&self) -> &'static [ParamDesc] {
        &[]
    }
    fn prepare(&mut self, _: f32, _: usize) {
        self.reset();
    }
    fn reset(&mut self) {
        self.lines.iter_mut().for_each(|line| line.fill(0.0));
    }
    fn set_param(&mut self, _: usize, _: f32) {}
    fn latency(&self) -> usize {
        self.samples
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.samples == 0 {
            return;
        }
        for (l, r) in left.iter_mut().zip(right) {
            std::mem::swap(l, &mut self.lines[0][self.at]);
            std::mem::swap(r, &mut self.lines[1][self.at]);
            self.at = (self.at + 1) % self.samples;
        }
    }
}

/// A tool that only delays, and whose delay is a parameter that it takes up the way the real
/// tools take up a setting that moves their latency while they run: it fades out over 5 ms,
/// switches in silence at the start of a block, stays silent for the new delay and fades back
/// in. `early` tells the new latency when the parameter is written, before the audio has it (the
/// equalisers do); otherwise it is told in `process`, at the switch (the clipper does).
pub struct Shifter {
    early: bool,
    want: usize,
    now: usize,
    pending: bool,
    gain: f32,
    mute: usize,
    lines: [Vec<f32>; 2],
    at: usize,
}

impl Shifter {
    pub fn boxed(early: bool, samples: usize) -> Box<dyn Module> {
        Box::new(Self { early, want: samples, now: samples, pending: false, gain: 1.0, mute: 0, lines: [vec![0.0; 8192], vec![0.0; 8192]], at: 0 })
    }
}

impl Module for Shifter {
    fn params(&self) -> &'static [ParamDesc] {
        const PARAMS: [ParamDesc; 1] = [ParamDesc::new("delay", "Delay", 0.0, 4096.0, 0.0, Kind::Plain)];
        &PARAMS
    }
    fn prepare(&mut self, _: f32, _: usize) {
        self.reset();
    }
    fn reset(&mut self) {
        self.lines.iter_mut().for_each(|line| line.fill(0.0));
        (self.now, self.pending, self.gain, self.mute) = (self.want, false, 1.0, 0);
    }
    fn set_param(&mut self, _: usize, value: f32) {
        self.want = value as usize;
    }
    fn latency(&self) -> usize {
        if self.early { self.want } else { self.now }
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.pending && self.gain <= 0.0 {
            (self.now, self.pending, self.mute) = (self.want, false, self.want);
        } else if self.want != self.now {
            self.pending = true;
        }
        let step = 1.0 / (0.005 * RATE);
        for (l, r) in left.iter_mut().zip(right) {
            (self.lines[0][self.at], self.lines[1][self.at]) = (*l, *r);
            let from = (self.at + 8192 - self.now) % 8192;
            if self.pending {
                self.gain = (self.gain - step).max(0.0);
            } else if self.mute > 0 {
                self.mute -= 1;
            } else {
                self.gain = (self.gain + step).min(1.0);
            }
            (*l, *r) = (self.lines[0][from] * self.gain, self.lines[1][from] * self.gain);
            self.at = (self.at + 1) % 8192;
        }
    }
}

/// A tool that only changes the level, so a stem that is in use shows in the output.
pub struct GainTool(pub f32);

impl GainTool {
    pub fn boxed(gain: f32) -> Box<dyn Module> {
        Box::new(Self(gain))
    }
}

impl Module for GainTool {
    fn params(&self) -> &'static [ParamDesc] {
        &[]
    }
    fn prepare(&mut self, _: f32, _: usize) {}
    fn reset(&mut self) {}
    fn set_param(&mut self, _: usize, _: f32) {}
    fn latency(&self) -> usize {
        0
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.iter_mut().chain(right).for_each(|v| *v *= self.0);
    }
}

/// A tool that puts its key in the place of its left channel, so a test sees which key it was
/// given and when. Without a key it leaves its input alone.
pub struct KeyProbe;

impl Module for KeyProbe {
    fn params(&self) -> &'static [ParamDesc] {
        &[]
    }
    fn prepare(&mut self, _: f32, _: usize) {}
    fn reset(&mut self) {}
    fn set_param(&mut self, _: usize, _: f32) {}
    fn latency(&self) -> usize {
        0
    }
    fn process(&mut self, _: &mut [f32], _: &mut [f32]) {}
    fn process_keyed(&mut self, left: &mut [f32], _: &mut [f32], key_left: &[f32], _: &[f32]) {
        left.copy_from_slice(key_left);
    }
}

/// A tool that halves its input at every sample at which its key is louder than its threshold.
pub struct Ducker(pub f32);

impl Module for Ducker {
    fn params(&self) -> &'static [ParamDesc] {
        const PARAMS: [ParamDesc; 1] = [ParamDesc::new("threshold", "Threshold", 0.0, 10.0, 10.0, Kind::Plain)];
        &PARAMS
    }
    fn prepare(&mut self, _: f32, _: usize) {}
    fn reset(&mut self) {}
    fn set_param(&mut self, _: usize, value: f32) {
        self.0 = value;
    }
    fn latency(&self) -> usize {
        0
    }
    fn process(&mut self, _: &mut [f32], _: &mut [f32]) {}
    fn process_keyed(&mut self, left: &mut [f32], right: &mut [f32], key_left: &[f32], key_right: &[f32]) {
        for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
            if key_left[i].abs().max(key_right[i].abs()) > self.0 {
                (*l, *r) = (*l * 0.5, *r * 0.5);
            }
        }
    }
}

pub fn view(m: &StemMaster) -> [f32; VIEW_LEN] {
    let mut out = [0.0; VIEW_LEN];
    assert_eq!(m.view(&mut out), VIEW_LEN);
    out
}

/// Prepares a module with the toy model. Offline, so a test that plays faster than real time
/// still captures every sample.
pub fn start(mut m: StemMaster, rate: f32) -> StemMaster {
    m.set_model(&model());
    m.prepare(rate, BLOCK);
    m.set_offline(true);
    m
}

/// The module as the plugin has it: the fixed tools, all off.
pub fn module(rate: f32) -> StemMaster {
    start(StemMaster::default(), rate)
}

/// How many tools the module has.
pub fn tool_count(m: &StemMaster) -> usize {
    (0..).take_while(|tool| m.tool_on(*tool).is_some()).count()
}

/// Switches a tool on or off (tools count in the order of the parameters) and has it take
/// effect at once: a tool that is switched on for the first time is waited for (the worker makes
/// it), and the audio state is cleared, which is when a chain changes without a fade.
pub fn switch(m: &mut StemMaster, tool: usize, on: bool) {
    let index = m.tool_on(tool).expect("no such tool");
    m.set_param(index, f32::from(u8::from(on)));
    let start = Instant::now();
    while on && !m.tool_state(tool).0 {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        assert!(start.elapsed() < Duration::from_secs(30), "tool {tool} was not made");
        std::thread::sleep(Duration::from_millis(1));
    }
    m.reset();
    assert_eq!(m.tool_state(tool).1, on);
}

/// Sets a stem's level in dB. After `reset` the new level applies from the first sample.
pub fn level(m: &mut StemMaster, stem: usize, db: f32) {
    m.set_param(stem_param(stem, P_LEVEL), db);
}

/// Plays `left`/`right` from timeline position `start` in blocks of the given sizes (cycled).
pub fn play_blocks(m: &mut StemMaster, left: &[f32], right: &[f32], start: i64, sizes: &[usize]) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (left.to_vec(), right.to_vec());
    let (mut i, mut k) = (0, 0);
    while i < l.len() {
        let n = sizes[k % sizes.len()].min(l.len() - i);
        m.set_transport(true, start.saturating_add(i as i64));
        m.process(&mut l[i..i + n], &mut r[i..i + n]);
        i += n;
        k += 1;
    }
    (l, r)
}

/// The same with the plugin's sidechain: `key` is given with every block.
pub fn play_keyed(m: &mut StemMaster, left: &[f32], right: &[f32], key: (&[f32], &[f32]), start: i64) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (left.to_vec(), right.to_vec());
    for (k, (x, y)) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)).enumerate() {
        let at = k * BLOCK;
        m.set_transport(true, start + at as i64);
        m.process_keyed(x, y, &key.0[at..at + x.len()], &key.1[at..at + x.len()]);
    }
    (l, r)
}

pub fn play(m: &mut StemMaster, left: &[f32], right: &[f32], start: i64) -> (Vec<f32>, Vec<f32>) {
    play_blocks(m, left, right, start, &[BLOCK])
}

/// The host stopped: blocks keep coming, so the module takes its finished pages. Returns when
/// the analysis is done and the audio side holds stems for `pages` pages, or panics after 30 s.
pub fn wait_ready(m: &mut StemMaster, rate: f32, pages: usize) {
    let start = Instant::now();
    let want = (pages * PAGE) as f32 / rate;
    loop {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        let v = view(m);
        if v[VIEW_STATE] == STATE_READY as f32 && (v[VIEW_READY_S] - want).abs() < 1e-3 {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "analysis did not finish: view {v:?}, want {want} s");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A module whose timeline holds analysed stems for `pages` pages of `music(.., seed)` from position 0.
pub fn ready(pages: usize, seed: u64) -> (StemMaster, Vec<f32>, Vec<f32>) {
    ready_with(StemMaster::default(), pages, seed)
}

/// The same with test tools: `StemMaster::with_tools(..)`, every tool off.
pub fn ready_with(m: StemMaster, pages: usize, seed: u64) -> (StemMaster, Vec<f32>, Vec<f32>) {
    let mut m = start(m, RATE);
    let (l, r) = music(pages * PAGE, seed);
    play(&mut m, &l, &r, 0);
    wait_ready(&mut m, RATE, pages);
    m.reset();
    (m, l, r)
}

/// The power of `x[from..to]` within a narrow band around `hz` (20 Hz wide at 44.1 kHz), in dB.
/// The difference of two of these, of a signal and of the same signal filtered, is the filter's
/// gain there.
pub fn level_at(x: &[f32], hz: f64, from: usize, to: usize) -> f64 {
    let mut power = 0.0;
    for step in -4..=4 {
        let w = std::f64::consts::TAU * (hz + f64::from(step) * 2.5) / f64::from(RATE);
        let (c, s) = (w.cos(), w.sin());
        let (mut re, mut im, mut pr, mut pi) = (0.0, 0.0, 1.0, 0.0);
        for v in &x[from..to] {
            re += f64::from(*v) * pr;
            im += f64::from(*v) * pi;
            (pr, pi) = (pr * c - pi * s, pr * s + pi * c);
        }
        power += re * re + im * im;
    }
    10.0 * (power + 1e-30).log10()
}

/// Error energy over reference energy, in dB.
pub fn db(got: &[f32], want: &[f32]) -> f64 {
    assert_eq!(got.len(), want.len());
    let err: f64 = got.iter().zip(want).map(|(g, w)| (f64::from(*g) - f64::from(*w)).powi(2)).sum();
    let reference: f64 = want.iter().map(|w| f64::from(*w).powi(2)).sum();
    10.0 * (err / reference).log10()
}
