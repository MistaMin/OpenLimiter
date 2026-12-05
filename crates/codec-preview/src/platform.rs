//! The platform choices, their gain rules, and the loudness engines behind the two switches.

use crate::loudness::Loudness;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GainRule {
    /// Spotify: target − measured; quiet tracks up only as far as 1 dB true-peak headroom.
    Spotify,
    /// Up and down, as Apple Music and (secondary) SoundCloud.
    Both,
    /// Down only: YouTube Music, Amazon Music, TIDAL, Deezer.
    Down,
}

#[derive(Clone, Copy)]
pub struct Platform {
    pub label: &'static str,
    pub codec: usize,
    pub bitrate: u32,
    pub target: Option<f32>,
    pub rule: GainRule,
    /// The target is from the service itself (Spotify only); otherwise the page says unconfirmed.
    pub target_primary: bool,
    /// The sheet does not assign this tier's codec; the page says assumed.
    pub codec_assumed: bool,
}

pub const PLATFORMS: [Platform; 13] = [
    Platform { label: "Spotify Normal", codec: 1, bitrate: 96, target: Some(-14.0), rule: GainRule::Spotify, target_primary: true, codec_assumed: true },
    Platform { label: "Spotify High", codec: 1, bitrate: 160, target: Some(-14.0), rule: GainRule::Spotify, target_primary: true, codec_assumed: true },
    Platform { label: "Spotify Very High", codec: 1, bitrate: 320, target: Some(-14.0), rule: GainRule::Spotify, target_primary: true, codec_assumed: true },
    Platform { label: "Spotify Web Player", codec: 3, bitrate: 256, target: None, rule: GainRule::Spotify, target_primary: true, codec_assumed: false },
    Platform { label: "Apple Music", codec: 3, bitrate: 256, target: Some(-16.0), rule: GainRule::Both, target_primary: false, codec_assumed: false },
    Platform { label: "YouTube Music Normal", codec: 0, bitrate: 128, target: Some(-7.0), rule: GainRule::Down, target_primary: false, codec_assumed: true },
    Platform { label: "YouTube Music High", codec: 0, bitrate: 256, target: Some(-7.0), rule: GainRule::Down, target_primary: false, codec_assumed: true },
    Platform { label: "Amazon Music", codec: 0, bitrate: 192, target: Some(-14.0), rule: GainRule::Down, target_primary: false, codec_assumed: false },
    Platform { label: "TIDAL Low", codec: 3, bitrate: 320, target: Some(-14.0), rule: GainRule::Down, target_primary: false, codec_assumed: true },
    Platform { label: "Deezer Standard", codec: 2, bitrate: 128, target: Some(-15.0), rule: GainRule::Down, target_primary: false, codec_assumed: false },
    Platform { label: "Deezer High Quality", codec: 2, bitrate: 320, target: Some(-15.0), rule: GainRule::Down, target_primary: false, codec_assumed: false },
    Platform { label: "SoundCloud", codec: 3, bitrate: 160, target: Some(-14.0), rule: GainRule::Both, target_primary: false, codec_assumed: true },
    Platform { label: "Bandcamp", codec: 2, bitrate: 128, target: None, rule: GainRule::Down, target_primary: false, codec_assumed: false },
];

pub const PLATFORM_LABELS: [&str; 14] = [
    "Custom", "Spotify Normal", "Spotify High", "Spotify Very High", "Spotify Web Player",
    "Apple Music", "YouTube Music Normal", "YouTube Music High", "Amazon Music", "TIDAL Low",
    "Deezer Standard", "Deezer High Quality", "SoundCloud", "Bandcamp",
];

impl Platform {
    pub fn bitrate_index(self) -> usize {
        crate::bitrate_index(self.bitrate)
    }

    /// The gain this platform asks for at this measured loudness and true peak, dB.
    pub fn gain_db(self, measured: f32, true_peak: f32) -> f32 {
        let Some(target) = self.target else { return 0.0 };
        if !measured.is_finite() || measured <= -119.0 {
            return 0.0;
        }
        let wanted = target - measured;
        match self.rule {
            GainRule::Spotify if wanted > 0.0 => {
                let headroom = -1.0 - true_peak;
                wanted.min(headroom.max(0.0))
            }
            GainRule::Spotify | GainRule::Both => wanted,
            GainRule::Down => wanted.min(0.0),
        }
    }
}

/// The three meters: the input (integrated + true peak) and the two Equal loudness short terms.
pub struct Engines {
    pub input: Loudness,
    pub codec: Loudness,
    pub original: Loudness,
    pub measured: f32,
    pub elapsed: f32,
    pub true_peak: f32,
    pub trim_target: f32,
    pub trim: f32,
}

impl Engines {
    pub fn new(sr: f64) -> Self {
        let mut codec = Loudness::new(sr);
        let mut original = Loudness::new(sr);
        codec.set_true_peak(false);
        original.set_true_peak(false);
        Self { input: Loudness::new(sr), codec, original, measured: crate::loudness::FLOOR, elapsed: 0.0, true_peak: crate::loudness::FLOOR, trim_target: 0.0, trim: 0.0 }
    }

    pub fn reset(&mut self) {
        self.input.reset();
        self.codec.reset();
        self.original.reset();
        self.measured = crate::loudness::FLOOR;
        self.elapsed = 0.0;
        self.true_peak = crate::loudness::FLOOR;
        self.trim_target = 0.0;
        self.trim = 0.0;
    }

    pub fn reset_input(&mut self) {
        self.input.reset();
        self.measured = crate::loudness::FLOOR;
        self.elapsed = 0.0;
        self.true_peak = crate::loudness::FLOOR;
    }

    /// Reads the integrated input and the Equal loudness trim target after a block.
    pub fn read(&mut self, level_on: bool, equal_on: bool) {
        if level_on {
            let r = self.input.readings();
            self.measured = r.integrated;
            self.elapsed = r.elapsed;
            self.true_peak = r.true_peak;
        } else {
            self.measured = crate::loudness::FLOOR;
            self.elapsed = 0.0;
            self.true_peak = crate::loudness::FLOOR;
        }
        if equal_on {
            let c = self.codec.readings().short_term;
            let o = self.original.readings().short_term;
            self.trim_target = if c > -70.0 && o > -70.0 { (c - o).clamp(-24.0, 24.0) } else { 0.0 };
        } else {
            self.trim_target = 0.0;
        }
    }
}

/// A sample-accurate gain ramp. Measurement moves are 0.5 dB/s; a switch uses a 50 ms one-pole.
pub struct Slew {
    sr: f32,
    pub current: f32,
    fast: usize,
}

impl Slew {
    pub fn new(sr: f32) -> Self {
        Self { sr, current: 0.0, fast: 0 }
    }

    pub fn snap_to_zero(&mut self) {
        self.current = 0.0;
        self.fast = 0;
    }

    /// A switch or entry change ramps over 50 ms, then the normal 0.5 dB/s follows measurement.
    pub fn fast(&mut self) {
        self.fast = (0.05 * self.sr).round().max(1.0) as usize;
    }

    pub fn is_fast(&self) -> bool {
        self.fast > 0
    }

    /// Per sample, only during a switch: the 50 ms one-pole that cannot click.
    pub fn next(&mut self, target: f32) -> f32 {
        if self.fast > 0 {
            self.fast -= 1;
            let a = 1.0 - (-1.0 / (0.05 * self.sr)).exp();
            self.current += (target - self.current) * a;
        } else {
            let step = 0.5 / self.sr;
            self.current += (target - self.current).clamp(-step, step);
        }
        self.current
    }

    /// One block: the switch ramp and the slow measurement follow, no per-sample `powf`.
    pub fn next_block(&mut self, target: f32, frames: usize) -> f32 {
        if self.fast > 0 {
            self.fast = self.fast.saturating_sub(frames);
            let a = 1.0 - (-(frames as f32) / (0.05 * self.sr)).exp();
            self.current += (target - self.current) * a;
        } else {
            let step = 0.5 * frames as f32 / self.sr;
            self.current += (target - self.current).clamp(-step, step);
        }
        self.current
    }
}

/// The Equal loudness trim, one-pole 1 s, with a 50 ms switch ramp.
pub struct Trim {
    sr: f32,
    pub current: f32,
    fast: usize,
}

impl Trim {
    pub fn new(sr: f32) -> Self {
        Self { sr, current: 0.0, fast: 0 }
    }

    pub fn reset(&mut self) {
        self.current = 0.0;
        self.fast = 0;
    }

    pub fn fast(&mut self) {
        self.fast = (0.05 * self.sr).round().max(1.0) as usize;
    }

    pub fn is_fast(&self) -> bool {
        self.fast > 0
    }

    pub fn next(&mut self, target: f32) -> f32 {
        if self.fast > 0 {
            self.fast -= 1;
            let a = 1.0 - (-1.0 / (0.05 * self.sr)).exp();
            self.current += (target - self.current) * a;
        } else {
            let a = 1.0 - (-1.0 / self.sr).exp();
            self.current += (target - self.current) * a;
        }
        self.current
    }

    pub fn next_block(&mut self, target: f32, frames: usize) -> f32 {
        if self.fast > 0 {
            self.fast = self.fast.saturating_sub(frames);
            let a = 1.0 - (-(frames as f32) / (0.05 * self.sr)).exp();
            self.current += (target - self.current) * a;
        } else {
            let a = 1.0 - (-(frames as f32) / self.sr).exp();
            self.current += (target - self.current) * a;
        }
        self.current
    }
}
