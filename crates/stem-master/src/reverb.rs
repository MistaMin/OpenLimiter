//! The reverb send of the vocals: the reverb engine vendored in `crates/sp9ce-engine`, unchanged,
//! behind the module contract. It gives out the reverb alone, at the send level: the vocals
//! themselves never pass through it, their path stays what it is.

use olm_api::{Kind, Module, ParamDesc};
use sp9ce_engine::{Engine, Mode, ParamId};

const P_SEND: usize = 0;
const P_PRE_DELAY: usize = 1;
const P_TYPE: usize = 2;
const P_TIME: usize = 3;
const P_DAMPING: usize = 4;
const P_WIDTH: usize = 5;

/// At the bottom of its range the send is off: nothing goes into the reverb.
const SEND_OFF_DB: f32 = -60.0;
/// The voicings of the engine a vocal send offers, of its nine.
const TYPES: [&str; 5] = ["Plate", "Chamber", "Hall", "Room", "Ambience"];
const MODES: [Mode; 5] = [Mode::Plate, Mode::Chamber, Mode::Hall, Mode::Room, Mode::Ambience];
/// A Type or Pre-Delay write moves over this long, so the change is a ramp and not a step.
const FADE_S: f32 = 0.005;
/// Below this the engine's output is silence for the send-stop cure.
const SILENCE_FLOOR: f32 = 1.0e-5;

/// Gentle as it comes: 18 dB under the vocals, 40 ms behind them, a plate of 1.4 s.
static PARAMS: [ParamDesc; 6] = [
    ParamDesc::new("send", "Send", SEND_OFF_DB, 0.0, -18.0, Kind::Db),
    ParamDesc::new("preDelay", "Pre-Delay", 0.0, 200.0, 40.0, Kind::Ms),
    ParamDesc::choice("type", "Type", &TYPES, 0),
    ParamDesc::new("time", "Time", 200.0, 6000.0, 1400.0, Kind::Ms).log(),
    ParamDesc::new("damping", "HF Damping", 500.0, 20_000.0, 6000.0, Kind::Hz).log(),
    ParamDesc::new("width", "Width", 0.0, 200.0, 100.0, Kind::Percent),
];

pub(crate) struct VocalReverb {
    engine: Engine,
    values: [f32; 6],
    /// The send level in use, as a factor; it moves to the one the parameter asks for over a block.
    gain: f32,
    /// The engine has taken sound in since it was last cleared.
    awake: bool,
    wet: [Vec<f32>; 2],
    /// The wrapper's own pre-delay line: input in, delayed input into the engine out. The engine's
    /// own pre-delay is kept at 0, so the whole reverb (the Hall's early reflections included)
    /// follows this one.
    pre: [Vec<f32>; 2],
    pre_pos: usize,
    pre_sr: f32,
    pre_current: usize,
    pre_old: usize,
    pre_target: usize,
    pre_fade: f32,
    pre_step: f32,
    pre_fading: bool,
    /// Type: 0 idle, 1 fading the old voicing out, 2 fading the new one in.
    type_phase: u8,
    type_fade: f32,
    type_step: f32,
}

impl Default for VocalReverb {
    fn default() -> Self {
        let mut reverb = Self {
            engine: Engine::new(MODES[0]),
            values: PARAMS.map(|desc| desc.default),
            gain: 0.0,
            awake: false,
            wet: [Vec::new(), Vec::new()],
            pre: [Vec::new(), Vec::new()],
            pre_pos: 0,
            pre_sr: 48_000.0,
            pre_current: 0,
            pre_old: 0,
            pre_target: 0,
            pre_fade: 1.0,
            pre_step: 1.0 / (FADE_S * 48_000.0),
            pre_fading: false,
            type_phase: 0,
            type_fade: 1.0,
            type_step: 1.0 / (FADE_S * 48_000.0),
        };
        reverb.voice();
        reverb.gain = reverb.send();
        reverb
    }
}

fn delay_samples(ms: f32, sr: f32) -> usize {
    ((ms.max(0.0) * 0.001 * sr).round() as usize).min((0.200 * sr).round() as usize)
}

impl VocalReverb {
    fn send(&self) -> f32 {
        let db = self.values[P_SEND];
        if db <= SEND_OFF_DB { 0.0 } else { 10.0f32.powf(db / 20.0) }
    }

    /// One of the send's settings, as the engine takes it. Pre-Delay is the wrapper's now.
    fn tell(&mut self, index: usize) {
        let value = self.values[index];
        match index {
            P_TIME => self.engine.set_param(ParamId::ReverbTime, value / 1000.0),
            P_DAMPING => self.engine.set_param(ParamId::HfDamp, value),
            P_WIDTH => self.engine.set_param(ParamId::Width, value / 100.0),
            _ => {}
        }
    }

    /// A voicing with its own defaults, giving out the reverb alone, and on top the send's settings.
    /// The engine's own pre-delay stays at zero: the wrapper has already delayed the input.
    fn voice(&mut self) {
        let mode = MODES[(self.values[P_TYPE] as usize).min(MODES.len() - 1)];
        self.engine.load_defaults(mode);
        self.engine.set_param(ParamId::Mix, 1.0);
        self.engine.set_param(ParamId::Predelay, 0.0);
        [P_TIME, P_DAMPING, P_WIDTH].into_iter().for_each(|index| self.tell(index));
    }

    fn read_pre(line: &[f32], pos: usize, delay: usize) -> f32 {
        if line.is_empty() {
            return 0.0;
        }
        let delay = delay.min(line.len() - 1);
        line[(pos + line.len() - delay) % line.len()]
    }

    fn clear_pre(&mut self) {
        for channel in &mut self.pre {
            channel.fill(0.0);
        }
        self.pre_pos = 0;
    }
}

impl Module for VocalReverb {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        let sr = sample_rate.clamp(*sp9ce_engine::engine::SAMPLE_RATES.start(), *sp9ce_engine::engine::SAMPLE_RATES.end());
        self.engine.activate(sr);
        self.wet = [vec![0.0; max_block.max(1)], vec![0.0; max_block.max(1)]];
        let max = delay_samples(200.0, sr);
        self.pre = [vec![0.0; max + 2], vec![0.0; max + 2]];
        self.pre_pos = 0;
        self.pre_sr = sr;
        self.pre_current = delay_samples(self.values[P_PRE_DELAY], sr);
        self.pre_old = self.pre_current;
        self.pre_target = self.pre_current;
        self.pre_fade = 1.0;
        self.pre_fading = false;
        self.pre_step = 1.0 / (FADE_S * sr);
        self.type_phase = 0;
        self.type_fade = 1.0;
        self.type_step = 1.0 / (FADE_S * sr);
        (self.gain, self.awake) = (self.send(), false);
        self.voice();
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.clear_pre();
        self.pre_current = delay_samples(self.values[P_PRE_DELAY], self.pre_sr);
        self.pre_old = self.pre_current;
        self.pre_target = self.pre_current;
        self.pre_fade = 1.0;
        self.pre_fading = false;
        self.type_phase = 0;
        self.type_fade = 1.0;
        (self.gain, self.awake) = (self.send(), false);
        self.voice();
    }

    fn set_param(&mut self, index: usize, value: f32) {
        let Some(desc) = PARAMS.get(index) else { return };
        if value.is_nan() {
            return;
        }
        let value = value.clamp(desc.min, desc.max);
        let value = if desc.steps >= 2 { value.round() } else { value };
        if self.values[index] == value {
            return;
        }
        self.values[index] = value;
        match index {
            P_TYPE => {
                if !self.awake {
                    // No tail to hide: the new voicing can start at once.
                    self.type_phase = 0;
                    self.type_fade = 1.0;
                    self.voice();
                } else if self.type_phase == 2 {
                    // Already coming up: go back down from the level it is at.
                    self.type_phase = 1;
                } else if self.type_phase == 0 {
                    self.type_phase = 1;
                    self.type_fade = 1.0;
                }
            }
            P_PRE_DELAY => {
                let target = delay_samples(value, self.pre_sr);
                if target != self.pre_target {
                    if !self.pre_fading {
                        self.pre_old = self.pre_current;
                        self.pre_fade = 0.0;
                    }
                    self.pre_target = target;
                    self.pre_fading = true;
                }
            }
            _ => self.tell(index),
        }
    }

    fn latency(&self) -> usize {
        0
    }

    /// What comes in at the send level through the reverb; what goes out is the reverb alone.
    /// With the send at its bottom and nothing ringing, the engine is not run and what goes out is
    /// silence. Pulled to the bottom while it rings, the input stops at once (over one block) and the
    /// tail rings out; the engine is stopped and cleared only after a whole block under -100 dBFS.
    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len()).min(self.wet[0].len());
        if n == 0 {
            return;
        }
        let (left, right) = (&mut left[..n], &mut right[..n]);
        let to = self.send();
        let closed = to == 0.0;
        if closed && !self.awake {
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        let step = (to - self.gain) / n.max(1) as f32;
        let pre_len = self.pre[0].len();
        let pre_on = pre_len > 0 && self.pre[1].len() == pre_len;
        for i in 0..n {
            self.gain += step;
            let in_l = left[i] * self.gain;
            let in_r = right[i] * self.gain;
            if pre_on {
                let pos = self.pre_pos;
                self.pre[0][pos] = in_l;
                self.pre[1][pos] = in_r;
                if self.pre_fading {
                    self.pre_fade += self.pre_step;
                    if self.pre_fade >= 1.0 {
                        self.pre_fade = 1.0;
                        self.pre_current = self.pre_target;
                        self.pre_fading = false;
                    }
                }
                let (old, new, mix) = if self.pre_fading {
                    (self.pre_old, self.pre_target, self.pre_fade)
                } else {
                    (self.pre_current, self.pre_current, 0.0)
                };
                let old_l = Self::read_pre(&self.pre[0], pos, old);
                let old_r = Self::read_pre(&self.pre[1], pos, old);
                let new_l = Self::read_pre(&self.pre[0], pos, new);
                let new_r = Self::read_pre(&self.pre[1], pos, new);
                left[i] = old_l + (new_l - old_l) * mix;
                right[i] = old_r + (new_r - old_r) * mix;
                self.pre_pos = (pos + 1) % pre_len;
            } else {
                left[i] = in_l;
                right[i] = in_r;
            }
        }
        self.gain = to;
        {
            let [wet_l, wet_r] = &mut self.wet;
            self.engine.process(left, right, &mut wet_l[..n], &mut wet_r[..n]);
        }
        let wet_peak = self.wet[0][..n].iter().chain(&self.wet[1][..n]).fold(0.0f32, |m, x| m.max(x.abs()));
        let mut reached_zero = false;
        let mut reached_one = false;
        {
            let (wl, wr) = (&self.wet[0][..n], &self.wet[1][..n]);
            if self.type_phase == 1 {
                let start = self.type_fade;
                let end = (start - n as f32 * self.type_step).max(0.0);
                for i in 0..n {
                    let fade = (start - (i + 1) as f32 * self.type_step).max(0.0);
                    left[i] = wl[i] * fade;
                    right[i] = wr[i] * fade;
                }
                self.type_fade = end;
                reached_zero = end <= 0.0;
            } else if self.type_phase == 2 {
                let start = self.type_fade;
                let end = (start + n as f32 * self.type_step).min(1.0);
                for i in 0..n {
                    let fade = (start + (i + 1) as f32 * self.type_step).min(1.0);
                    left[i] = wl[i] * fade;
                    right[i] = wr[i] * fade;
                }
                self.type_fade = end;
                reached_one = end >= 1.0;
            } else {
                left.copy_from_slice(wl);
                right.copy_from_slice(wr);
            }
        }
        if reached_zero {
            self.voice();
            self.type_phase = 2;
            self.type_fade = 0.0;
        } else if reached_one {
            self.type_phase = 0;
            self.type_fade = 1.0;
        }
        self.gain = to;
        self.awake = true;
        if closed && wet_peak < SILENCE_FLOOR {
            self.engine.reset();
            self.awake = false;
        }
    }
}
