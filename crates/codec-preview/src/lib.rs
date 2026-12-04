//! Latency-aligned streaming codec monitoring for a stereo module chain.

mod bands;
mod codec;
mod resample;
mod ring;
mod true_peak;
mod worker;

pub use bands::{band_frequency, BANDS as VIEW_BANDS};
use olm_api::{Module, ParamDesc};
use std::sync::atomic::Ordering::Release;
use std::time::{Duration, Instant};
use worker::{Input, Worker, CHUNK};

type Stereo = [f32; 2];

pub const P_CODEC: usize = 0;
pub const P_BITRATE: usize = 1;
pub const P_MONITOR: usize = 2;
pub const CODECS: [&str; 4] = ["Opus", "Vorbis", "MP3", "AAC"];
pub const BITRATES_KBPS: [u32; 4] = [96, 128, 192, 256];
pub const PARAMS: [ParamDesc; 3] = [
    ParamDesc::choice("codec", "Codec", &CODECS, 0),
    ParamDesc::choice(
        "bitrate",
        "Bitrate",
        &["96 kb/s", "128 kb/s", "192 kb/s", "256 kb/s"],
        1,
    ),
    ParamDesc::choice("monitor", "Monitor", &["Codec", "Difference"], 0),
];

/// Four binary availability slots in the order of [`CODECS`].
pub const VIEW_AVAILABILITY: usize = 0;
/// Decoded peak for the preceding block, with a -120 dBTP floor.
pub const VIEW_TRUE_PEAK_DB: usize = 4;
/// Cumulative stereo frames since reset or codec change, with either side above 0 dBTP.
pub const VIEW_OVER_ZERO: usize = 5;
/// Cumulative stereo frames since reset or codec change, with either side above -1 dBTP.
pub const VIEW_OVER_MINUS_ONE: usize = 6;
/// 1 when the preceding block needed decoded audio that was late, otherwise 0.
pub const VIEW_WORKER_LATE: usize = 7;
/// Sticky failure indicator for the current or most recent offline render.
pub const VIEW_OFFLINE_INEXACT: usize = 8;
/// Number of output frames with missing decoded audio in that render.
pub const VIEW_OFFLINE_MISSED_FRAMES: usize = 9;
/// The codec's difference (decoded minus the aligned dry signal) in [`VIEW_BANDS`] bands, low to
/// high: dB re full scale, the mean power of the two channels over the last 50 ms, with a
/// -120 dB floor. [`band_frequency`] gives a band's centre.
pub const VIEW_DIFFERENCE_DB: usize = 10;
/// The aligned dry signal in the same bands and the same measure.
pub const VIEW_SIGNAL_DB: usize = VIEW_DIFFERENCE_DB + VIEW_BANDS;
pub const VIEW_LEN: usize = VIEW_SIGNAL_DB + VIEW_BANDS;

const OFFLINE_BUDGET: Duration = Duration::from_secs(5);
const SILENCE_DB: f32 = -120.0;

#[derive(Default)]
struct Readout {
    peak: f32,
    over_zero: u64,
    over_minus_one: u64,
    late: bool,
}

pub struct CodecPreview {
    worker: Option<Worker>,
    dry: Vec<Stereo>,
    position: u64,
    generation: u64,
    generation_start: u64,
    input: Input,
    input_len: usize,
    settings: [usize; 3],
    offline: bool,
    offline_missed_frames: u64,
    zero_latency: bool,
    readout: Readout,
    /// Band levels for the editor; never part of the audio.
    bank: bands::Bank,
}

impl Default for CodecPreview {
    fn default() -> Self {
        Self {
            worker: None,
            dry: Vec::new(),
            position: 0,
            generation: 1,
            generation_start: 0,
            input: Input::default(),
            input_len: 0,
            settings: [0, 1, 0],
            offline: false,
            offline_missed_frames: 0,
            zero_latency: false,
            readout: Readout::default(),
            bank: bands::Bank::default(),
        }
    }
}

impl CodecPreview {
    pub fn param(&self, index: usize) -> Option<f32> {
        self.settings.get(index).map(|&setting| setting as f32)
    }

    fn restart_stream(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.generation_start = self.position;
        self.input_len = 0;
        self.readout = Readout::default();
        self.bank.clear();
        if let Some(worker) = &mut self.worker {
            worker.shared.generation.store(self.generation, Release);
        }
    }
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], deadline: Option<Instant>) {
        self.readout.peak = 0.0;
        self.readout.late = false;
        let latency = self.latency();
        if latency == 0 {
            if self.offline && !self.zero_latency {
                let frames = left.len().min(right.len());
                self.offline_missed_frames =
                    self.offline_missed_frames.saturating_add(frames as u64);
                left[..frames].fill(0.0);
                right[..frames].fill(0.0);
                return;
            }
            for sample in left.iter_mut().chain(right.iter_mut()) {
                *sample = finite(*sample);
            }
            return;
        }

        let codec = self.settings[P_CODEC];
        let bitrate = BITRATES_KBPS[self.settings[P_BITRATE]];
        let difference = self.settings[P_MONITOR] != 0;
        let generation = self.generation;
        let mut worker = self.worker.as_mut().and_then(|worker| {
            worker.discard_stale(generation);
            worker.expects_output(codec, generation).then_some(worker)
        });
        let mut budget = worker
            .as_ref()
            .map_or(0, |w| w.capacity)
            .saturating_add(left.len().min(right.len()).div_ceil(CHUNK));
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let frame = [finite(*l), finite(*r)];
            let slot = (self.position % latency as u64) as usize;
            let ago = self.position.checked_sub(latency as u64);
            let dry = if ago.is_some() {
                self.dry[slot]
            } else {
                [0.0; 2]
            };
            self.dry[slot] = frame;
            let mut output = dry;
            if let Some(worker) = &mut worker {
                if self.input_len == 0 {
                    self.input.position = self.position;
                    self.input.generation = self.generation;
                    self.input.codec = codec;
                    self.input.bitrate = bitrate;
                }
                self.input.frames[self.input_len] = frame;
                self.input_len += 1;
                if self.input_len == CHUNK {
                    if worker.send(self.input, deadline) {
                        self.readout.late = true;
                    }
                    self.input_len = 0;
                }
            }
            if let Some(target) = ago {
                let decoded = worker
                    .as_mut()
                    .filter(|_| target >= self.generation_start)
                    .and_then(|worker| {
                        worker.read(generation, target, codec, deadline, &mut budget)
                    });
                if let Some(decoded) = decoded {
                    self.readout.peak = self.readout.peak.max(decoded.peak);
                    self.readout.over_zero = self
                        .readout
                        .over_zero
                        .saturating_add(u64::from(decoded.peak > 1.0));
                    self.readout.over_minus_one = self
                        .readout
                        .over_minus_one
                        .saturating_add(u64::from(decoded.peak > 0.891_250_9));
                    self.bank.push(decoded.frame, dry);
                    output = decoded.frame;
                    if difference {
                        output = [finite(output[0] - dry[0]), finite(output[1] - dry[1])];
                    }
                } else {
                    // Whether the codec owes a frame here. A codec that is not available on this
                    // machine owes none: the delayed input passes then, in a bounce as in real time.
                    let expected = worker
                        .as_ref()
                        .is_some_and(|w| w.expects_output(codec, generation));
                    if target >= self.generation_start
                        && worker
                            .as_ref()
                            .is_some_and(|w| w.owes_output(codec, generation))
                    {
                        self.readout.late = true;
                    }
                    if self.offline && expected {
                        // This position must never enter a bounce as an unreported dry frame.
                        self.offline_missed_frames = self.offline_missed_frames.saturating_add(1);
                        output = [0.0; 2];
                    }
                }
            }
            *l = output[0];
            *r = output[1];
            self.position += 1;
        }
    }
}

impl Module for CodecPreview {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, _max_block: usize) {
        let rate = if sample_rate.is_finite() && sample_rate > 0.0 {
            f64::from(sample_rate.clamp(8_000.0, 768_000.0))
        } else {
            48_000.0
        };
        let latency = (rate * 0.120).round().max(1.0) as usize;
        self.worker = None;
        self.dry = vec![[0.0; 2]; latency];
        self.bank.prepare(rate);
        self.reset();
        self.worker = Worker::start(rate, latency, self.generation);
    }

    fn reset(&mut self) {
        self.position = 0;
        self.restart_stream();
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(desc) = PARAMS.get(index) {
            if !value.is_nan() {
                let setting = value.clamp(desc.min, desc.max).round() as usize;
                if self.settings[index] != setting {
                    self.settings[index] = setting;
                    if index != P_MONITOR {
                        self.restart_stream();
                    }
                }
            }
        }
    }

    fn set_offline(&mut self, offline: bool) {
        if offline && !self.offline {
            self.offline_missed_frames = 0;
        }
        self.offline = offline;
    }

    fn set_zero_latency(&mut self, on: bool) {
        if on != self.zero_latency {
            self.zero_latency = on;
            self.reset();
        }
    }

    fn latency(&self) -> usize {
        if self.zero_latency {
            0
        } else {
            self.dry.len()
        }
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let deadline = self.offline.then(|| Instant::now() + OFFLINE_BUDGET);
        self.process_block(left, right, deadline);
    }

    fn view(&self, out: &mut [f32]) -> usize {
        let availability = self.worker.as_ref().map_or(0, |w| {
            w.availability(self.settings[P_CODEC], self.generation)
        });
        let mut values = [0.0; VIEW_LEN];
        for (codec, value) in values[..CODECS.len()].iter_mut().enumerate() {
            *value = u8::from(availability & (1 << codec) != 0) as f32;
        }
        values[VIEW_TRUE_PEAK_DB] = (20.0 * self.readout.peak.max(1.0e-6).log10()).max(SILENCE_DB);
        values[VIEW_OVER_ZERO] = self.readout.over_zero as f32;
        values[VIEW_OVER_MINUS_ONE] = self.readout.over_minus_one as f32;
        values[VIEW_WORKER_LATE] = u8::from(self.readout.late) as f32;
        values[VIEW_OFFLINE_INEXACT] = u8::from(self.offline_missed_frames != 0) as f32;
        values[VIEW_OFFLINE_MISSED_FRAMES] = self.offline_missed_frames as f32;
        for band in 0..VIEW_BANDS {
            values[VIEW_DIFFERENCE_DB + band] = self.bank.db(band, false);
            values[VIEW_SIGNAL_DB + band] = self.bank.db(band, true);
        }
        let len = out.len().min(values.len());
        out[..len].copy_from_slice(&values[..len]);
        len
    }
}

fn finite(sample: f32) -> f32 {
    if sample.is_finite() {
        sample
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The band read-out through the module, with a real codec: the dry signal's levels are the
    /// input's, the difference is under the signal, and a higher bitrate changes less.
    #[test]
    fn view_reports_the_difference_and_the_signal_by_band() {
        let rate = 48_000.0f32;
        let total = |bitrate: f32| {
            let mut module = CodecPreview::default();
            module.set_param(P_CODEC, 0.0);
            module.set_param(P_BITRATE, bitrate);
            module.prepare(rate, 512);
            module.set_offline(true);
            let mut noise = 0x1234_5678u32;
            let mut view = [0.0; VIEW_LEN];
            for block in 0..200 {
                let mut left: Vec<f32> = (0..512)
                    .map(|i| {
                        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let t = (block * 512 + i) as f32 / rate;
                        0.25 * (std::f32::consts::TAU * 440.0 * t).sin() + 0.1 * (noise as f32 / u32::MAX as f32 - 0.5)
                    })
                    .collect();
                let mut right = left.clone();
                module.process(&mut left, &mut right);
                assert_eq!(module.view(&mut view), VIEW_LEN);
            }
            assert_eq!((view[VIEW_WORKER_LATE], view[VIEW_OFFLINE_INEXACT]), (0.0, 0.0));
            let (difference, signal) = (&view[VIEW_DIFFERENCE_DB..VIEW_SIGNAL_DB], &view[VIEW_SIGNAL_DB..VIEW_LEN]);
            // The 440 Hz tone: 0.25^2 / 2 is -15 dB, in the band nearest to it.
            let nearest = (0..VIEW_BANDS).min_by(|a, b| (band_frequency(*a) - 440.0).abs().total_cmp(&(band_frequency(*b) - 440.0).abs())).unwrap();
            let loudest = (0..VIEW_BANDS).max_by(|a, b| signal[*a].total_cmp(&signal[*b])).unwrap();
            assert_eq!(loudest, nearest);
            assert!((signal[nearest] + 15.0).abs() < 1.5, "{}", signal[nearest]);
            assert!(difference.iter().all(|db| (-120.0..0.0).contains(db)) && difference.iter().any(|db| *db > -100.0), "{difference:?}");
            assert!(difference[nearest] < signal[nearest] - 20.0);
            difference.iter().map(|db| 10f32.powf(db / 10.0)).sum::<f32>()
        };
        let (low, high) = (total(0.0), total(3.0));
        println!("difference power, 96 kb/s against 256 kb/s: {:.1} dB", 10.0 * (low / high).log10());
        assert!(low > 2.0 * high);
    }

    /// The first ten slots are where they were.
    #[test]
    fn earlier_view_slots_keep_their_places() {
        assert_eq!((VIEW_AVAILABILITY, VIEW_TRUE_PEAK_DB, VIEW_OVER_ZERO, VIEW_OVER_MINUS_ONE), (0, 4, 5, 6));
        assert_eq!((VIEW_WORKER_LATE, VIEW_OFFLINE_INEXACT, VIEW_OFFLINE_MISSED_FRAMES, VIEW_DIFFERENCE_DB, VIEW_LEN), (7, 8, 9, 10, 42));
        let mut short = [1.0; 10];
        assert_eq!(CodecPreview::default().view(&mut short), 10);
    }
}
