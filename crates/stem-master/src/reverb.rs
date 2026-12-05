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
}

impl Default for VocalReverb {
    fn default() -> Self {
        let mut reverb = Self { engine: Engine::new(MODES[0]), values: PARAMS.map(|desc| desc.default), gain: 0.0, awake: false, wet: [Vec::new(), Vec::new()] };
        reverb.voice();
        reverb.gain = reverb.send();
        reverb
    }
}

impl VocalReverb {
    fn send(&self) -> f32 {
        let db = self.values[P_SEND];
        if db <= SEND_OFF_DB { 0.0 } else { 10.0f32.powf(db / 20.0) }
    }

    /// One of the send's settings, as the engine takes it.
    fn tell(&mut self, index: usize) {
        let value = self.values[index];
        match index {
            P_PRE_DELAY => self.engine.set_param(ParamId::Predelay, value / 1000.0),
            P_TIME => self.engine.set_param(ParamId::ReverbTime, value / 1000.0),
            P_DAMPING => self.engine.set_param(ParamId::HfDamp, value),
            P_WIDTH => self.engine.set_param(ParamId::Width, value / 100.0),
            _ => {}
        }
    }

    /// A voicing with its own defaults, giving out the reverb alone, and on top the send's settings.
    fn voice(&mut self) {
        let mode = MODES[(self.values[P_TYPE] as usize).min(MODES.len() - 1)];
        self.engine.load_defaults(mode);
        self.engine.set_param(ParamId::Mix, 1.0);
        [P_PRE_DELAY, P_TIME, P_DAMPING, P_WIDTH].into_iter().for_each(|index| self.tell(index));
    }
}

impl Module for VocalReverb {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        self.engine.activate(sample_rate);
        self.wet = [vec![0.0; max_block.max(1)], vec![0.0; max_block.max(1)]];
        (self.gain, self.awake) = (self.send(), false);
    }

    fn reset(&mut self) {
        self.engine.reset();
        (self.gain, self.awake) = (self.send(), false);
    }

    fn set_param(&mut self, index: usize, value: f32) {
        let Some(desc) = PARAMS.get(index) else { return };
        if value.is_nan() {
            return;
        }
        let value = value.clamp(desc.min, desc.max);
        self.values[index] = if desc.steps >= 2 { value.round() } else { value };
        if index == P_TYPE {
            self.voice();
        } else {
            self.tell(index);
        }
    }

    fn latency(&self) -> usize {
        0
    }

    /// What comes in at the send level through the reverb; what goes out is the reverb alone.
    /// With the send at its bottom nothing goes in and the engine is not run: what goes out is
    /// silence, exactly. (The engine keeps a constant of 1e-20 in its loop against denormals, so
    /// run on silence it gives that, not zero.) Pulled to the bottom while it rings, what rings
    /// is faded out over one block.
    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let [wet_l, wet_r] = &mut self.wet;
        let n = left.len().min(right.len()).min(wet_l.len());
        let (left, right, wet_l, wet_r) = (&mut left[..n], &mut right[..n], &mut wet_l[..n], &mut wet_r[..n]);
        let to = if self.values[P_SEND] <= SEND_OFF_DB { 0.0 } else { 10.0f32.powf(self.values[P_SEND] / 20.0) };
        let closed = to == 0.0 && self.gain == 0.0;
        if closed && !self.awake {
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        let step = (to - self.gain) / n.max(1) as f32;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.gain += step;
            (*l, *r) = (*l * self.gain, *r * self.gain);
        }
        self.gain = to;
        self.engine.process(left, right, wet_l, wet_r);
        left.copy_from_slice(wet_l);
        right.copy_from_slice(wet_r);
        self.awake = true;
        if closed {
            for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
                let fade = 1.0 - (i + 1) as f32 / n as f32;
                (*l, *r) = (*l * fade, *r * fade);
            }
            self.engine.reset();
            self.awake = false;
        }
    }
}
