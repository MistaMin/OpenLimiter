//! Latency-aligned streaming codec monitoring for a stereo module chain.

#![deny(unsafe_code)]

mod bands;
mod codec;
mod lanes;
mod loudness;
mod platform;
mod resample;
mod ring;
mod true_peak;
mod worker;

pub use bands::{band_frequency, BANDS as VIEW_BANDS};
pub use loudness::{Loudness, Readings};
pub use platform::{GainRule, Platform, PLATFORMS, PLATFORM_LABELS};
pub use codec::{probe_acquire, probe_release, ProbeReport, ProbeStage};
#[cfg(any(test, feature = "test-codec"))]
pub use codec::{test_forget, test_opens, test_refusal, test_windows_shape};

/// How the last selected cell's probe went: time to known, its stage and the first cell's
/// start-up time. Used by the probe report; not part of the audio path.
pub fn probe_report() -> Option<ProbeReport> {
    codec::probe_report()
}
use olm_api::{Module, ParamDesc};
use std::sync::atomic::Ordering::Release;
use std::time::{Duration, Instant};
use worker::{Input, Worker, CHUNK};

type Stereo = [f32; 2];

pub const P_CODEC: usize = 0;
pub const P_BITRATE: usize = 1;
pub const P_MONITOR: usize = 2;
pub const P_PLATFORM: usize = 3;
pub const P_PLATFORM_LEVEL: usize = 4;
pub const P_LEVEL_MATCH: usize = 5;
pub const CODECS: [&str; 4] = ["Opus", "Vorbis", "MP3", "AAC"];
pub const BITRATES_KBPS: [u32; 8] = [48, 64, 96, 128, 160, 192, 256, 320];
const BITRATE_LABELS: [&str; 8] = ["48 kb/s", "64 kb/s", "96 kb/s", "128 kb/s", "160 kb/s", "192 kb/s", "256 kb/s", "320 kb/s"];
pub const MONITORS: [&str; 3] = ["Codec", "Difference", "Original"];
pub const PARAMS: [ParamDesc; 6] = [
    ParamDesc::choice("codec", "Codec", &CODECS, 0),
    ParamDesc::choice(
        "bitrate",
        "Bitrate",
        &BITRATE_LABELS,
        3,
    ),
    ParamDesc::choice("monitor", "Monitor", &MONITORS, 0),
    ParamDesc::choice("platform", "Platform", &PLATFORM_LABELS, 0),
    ParamDesc::toggle("platform_level", "Platform level", false),
    ParamDesc::toggle("level_match", "Equal loudness", false),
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
/// Eight binary availability slots for the selected codec, in [`BITRATES_KBPS`] order. Appended
/// after the existing slots so their places do not move.
pub const VIEW_RATE_AVAILABILITY: usize = VIEW_SIGNAL_DB + VIEW_BANDS;
/// The codec the rate row above belongs to, plus one; 0 until the probe has answered. The page
/// never shows a previous codec's row.
pub const VIEW_RATE_CODEC: usize = VIEW_RATE_AVAILABILITY + BITRATES_KBPS.len();
/// 1 when the current stream failed at run time, separate from capability.
pub const VIEW_STREAM_FAILED: usize = VIEW_RATE_CODEC + 1;
/// One slot per codec: whether the process-wide probe has answered for it at all.
pub const VIEW_CODEC_KNOWN: usize = VIEW_STREAM_FAILED + 1;
/// Eight slots for the selected codec: whether each rate has been probed yet.
pub const VIEW_RATE_KNOWN: usize = VIEW_CODEC_KNOWN + CODECS.len();
/// Codec*8 + rate index + 1 when the failed stream belongs to this selection, else 0.
pub const VIEW_STREAM_CELL: usize = VIEW_RATE_KNOWN + BITRATES_KBPS.len();
/// The platform entry in force, plus one: 1 is Custom, 2..14 are the table.
pub const VIEW_PLATFORM: usize = VIEW_STREAM_CELL + 1;
/// The codec and rate in force, plus one.
pub const VIEW_PLATFORM_CODEC: usize = VIEW_PLATFORM + 1;
pub const VIEW_PLATFORM_RATE: usize = VIEW_PLATFORM_CODEC + 1;
/// The platform level: target, measured integrated and seconds measured, dB/LUFS.
pub const VIEW_PLATFORM_TARGET_DB: usize = VIEW_PLATFORM_RATE + 1;
pub const VIEW_PLATFORM_MEASURED_DB: usize = VIEW_PLATFORM_TARGET_DB + 1;
pub const VIEW_PLATFORM_ELAPSED_S: usize = VIEW_PLATFORM_MEASURED_DB + 1;
pub const VIEW_PLATFORM_GAIN_DB: usize = VIEW_PLATFORM_ELAPSED_S + 1;
/// Bit 0: target is from the service; bit 1: codec assumed; bit 2: no level published;
/// bit 3: Platform level on; bit 4: Equal loudness on; bit 5: offline (levels bypassed).
pub const VIEW_PLATFORM_FLAGS: usize = VIEW_PLATFORM_GAIN_DB + 1;
pub const VIEW_EQUAL_TRIM_DB: usize = VIEW_PLATFORM_FLAGS + 1;
pub const VIEW_LEN: usize = VIEW_EQUAL_TRIM_DB + 1;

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
    settings: [usize; 6],
    /// The platform and Equal loudness meters; allocated in `prepare`, run only when switched on.
    meters: Option<platform::Engines>,
    gain: platform::Slew,
    trim: platform::Trim,
    /// The gain currently applied, dB; the target before the slow follow.
    gain_db: f32,
    trim_db: f32,
    /// Set once the first gain after the 10 s wait has started, so it ramps over 50 ms.
    primed: bool,
    offline: bool,
    offline_missed_frames: u64,
    /// A bounce that has missed its one deadline for this cell/generation passes dry thereafter.
    offline_given_up: Option<(usize, u32, u64)>,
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
            settings: [0, 3, 0, 0, 0, 0],
            meters: None,
            gain: platform::Slew::new(48_000.0),
            trim: platform::Trim::new(48_000.0),
            gain_db: 0.0,
            trim_db: 0.0,
            primed: false,
            offline: false,
            offline_missed_frames: 0,
            offline_given_up: None,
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

    /// The codec and rate actually in force: the platform entry overrides Codec/Bitrate.
    pub fn effective_codec_rate(&self) -> (usize, u32) {
        match self.settings[P_PLATFORM].checked_sub(1).and_then(|i| PLATFORMS.get(i)) {
            Some(entry) => (entry.codec, entry.bitrate),
            None => (
                self.settings[P_CODEC],
                BITRATES_KBPS[self.settings[P_BITRATE].min(BITRATES_KBPS.len() - 1)],
            ),
        }
    }

    fn platform_entry(&self) -> Option<&'static Platform> {
        self.settings[P_PLATFORM].checked_sub(1).and_then(|i| PLATFORMS.get(i))
    }

    fn restart_stream(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.generation_start = self.position;
        self.input_len = 0;
        self.readout = Readout::default();
        self.bank.clear();
        self.offline_given_up = None;
        let (codec, bitrate) = self.effective_codec_rate();
        if self.worker.as_ref().is_some_and(Worker::live) {
            codec::request(codec, bitrate);
        }
        if let Some(worker) = &mut self.worker {
            worker.shared.generation.store(self.generation, Release);
        }
    }
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], deadline: Option<Instant>) {
        self.readout.peak = 0.0;
        self.readout.late = false;
        let monitor = self.settings[P_MONITOR].min(2);
        let original = monitor == 2;
        let latency = self.latency();
        if latency == 0 {
            if self.offline && !self.zero_latency {
                let frames = left.len().min(right.len());
                self.offline_missed_frames =
                    self.offline_missed_frames.saturating_add(frames as u64);
                if !original {
                    left[..frames].fill(0.0);
                    right[..frames].fill(0.0);
                    return;
                }
            }
            for sample in left.iter_mut().chain(right.iter_mut()) {
                *sample = finite(*sample);
            }
            return;
        }

        let (codec, bitrate) = self.effective_codec_rate();
        let difference = monitor == 1;
        let generation = self.generation;
        let entry = self.platform_entry();
        let level_on = !self.offline
            && self.settings[P_PLATFORM_LEVEL] != 0
            && entry.is_some_and(|e| e.target.is_some());
        let equal_on = !self.offline && self.settings[P_LEVEL_MATCH] != 0;
        if level_on && !self.primed {
            if let Some(m) = &self.meters {
                if m.elapsed >= 10.0 && m.measured > -119.0 {
                    self.primed = true;
                    self.gain.fast();
                }
            }
        }
        let gain_target = if level_on && self.primed {
            entry.map_or(0.0, |e| e.gain_db(self.meters.as_ref().map_or(-200.0, |m| m.measured), self.meters.as_ref().map_or(-200.0, |m| m.true_peak)))
        } else {
            0.0
        };
        let trim_target = if equal_on { self.meters.as_ref().map_or(0.0, |m| m.trim_target) } else { 0.0 };
        // Custom with both switches off, or an entry with both off, runs today's path exactly and
        // starts no meter. A transition (gain or trim still ramping to 0) finishes first.
        let meter_path = !self.offline
            && (level_on || equal_on || self.gain.current.abs() > 1.0e-6 || self.trim.current.abs() > 1.0e-6);
        let frames = left.len().min(right.len());
        let fast = self.gain.is_fast() || self.trim.is_fast();
        let (block_gain, block_trim) = if meter_path && !fast {
            let g = self.gain.next_block(gain_target, frames);
            let t = self.trim.next_block(trim_target, frames);
            (10f32.powf(g / 20.0), 10f32.powf(t / 20.0))
        } else {
            (1.0, 1.0)
        };
        let enhanced = meter_path
            && (level_on || equal_on || self.gain.current.abs() > 1.0e-6 || self.trim.current.abs() > 1.0e-6);
        // A cold bounce waits for the capability answer before it can decide that a rate is
        // unavailable; otherwise it could write silence and count a miss for a cell that is
        // merely still being probed. The wait is the existing offline budget.
        let latched = self.offline && self.offline_given_up == Some((codec, bitrate, generation));
        let capability_known = !latched && (!self.offline || codec::wait_cell(codec, bitrate, deadline));
        if self.offline && !latched && !capability_known {
            self.offline_given_up = Some((codec, bitrate, generation));
        }
        if self.offline
            && self
                .worker
                .as_ref()
                .is_some_and(|w| w.stream_failed(codec, generation))
        {
            self.offline_given_up = Some((codec, bitrate, generation));
        }
        let mut worker = capability_known
            .then(|| {
                self.worker.as_mut().and_then(|worker| {
                    worker.discard_stale(generation);
                    worker.expects_output(codec, bitrate, generation).then_some(worker)
                })
            })
            .flatten();
        let mut budget = worker
            .as_ref()
            .map_or(0, |w| w.capacity)
            .saturating_add(left.len().min(right.len()).div_ceil(CHUNK));
        let mut send_stalled = false;
        // The probe's bit of this block's codec and rate, and the delay line's slot of the
        // first sample (`position % latency`), followed sample by sample.
        let bit = codec::cell_bit(codec, bitrate);
        let mut slot = (self.position % latency as u64) as usize;
        // The meters' frames, run through them FEED at a time: no meter is read before the end
        // of the block, and each sees its frames in the same order.
        let feed_input = level_on && self.meters.is_some();
        let feed_equal = enhanced && equal_on && self.meters.is_some();
        let mut feed = Feed::default();
        // Block form, the same bits: a call in which no position can be served by the codec (no
        // worker, or every target `position - latency` before `generation_start`) and no meter or
        // trim runs, not a bounce. Per sample the loop would only make the input finite, feed the
        // worker's chunk and swap it through the delay line, with the delayed input as output
        // (zeros before the line is full): here each over a run up to the next chunk or wrap.
        if !meter_path
            && !self.offline
            && (worker.is_none() || self.position + frames as u64 <= self.generation_start + latency as u64)
        {
            let mut done = 0;
            let mut buf = [[0.0f32; 2]; CHUNK];
            while done < frames {
                let mut n = (frames - done).min(latency - slot).min(CHUNK);
                if worker.is_some() {
                    n = n.min(CHUNK - self.input_len);
                }
                let (l, r) = (&mut left[done..done + n], &mut right[done..done + n]);
                for ((b, &x), &y) in buf[..n].iter_mut().zip(l.iter()).zip(r.iter()) {
                    *b = [finite(x), finite(y)];
                }
                if let Some(worker) = &mut worker {
                    if self.input_len == 0 {
                        self.input.position = self.position;
                        self.input.generation = self.generation;
                        self.input.codec = codec;
                        self.input.bitrate = bitrate;
                    }
                    self.input.frames[self.input_len..self.input_len + n].copy_from_slice(&buf[..n]);
                    self.input_len += n;
                    if self.input_len == CHUNK {
                        if worker.send(self.input, deadline) {
                            self.readout.late = true;
                        }
                        self.input_len = 0;
                    }
                }
                let zeros = (latency as u64).saturating_sub(self.position).min(n as u64) as usize;
                let dry = &mut self.dry[slot..slot + n];
                l[..zeros].fill(0.0);
                r[..zeros].fill(0.0);
                dry[..zeros].copy_from_slice(&buf[..zeros]);
                for (((d, &b), l), r) in dry[zeros..].iter_mut().zip(&buf[zeros..n]).zip(&mut l[zeros..]).zip(&mut r[zeros..]) {
                    *l = d[0];
                    *r = d[1];
                    *d = b;
                }
                self.position += n as u64;
                slot += n;
                if slot == latency {
                    slot = 0;
                }
                done += n;
            }
            return;
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let frame = [finite(*l), finite(*r)];
            let (gain, trim) = if !meter_path {
                (1.0, 1.0)
            } else if fast {
                (10f32.powf(self.gain.next(gain_target) / 20.0), 10f32.powf(self.trim.next(trim_target) / 20.0))
            } else {
                (block_gain, block_trim)
            };
            if feed_input {
                feed.input[feed.len] = frame;
            }
            let ago = self.position.checked_sub(latency as u64);
            let dry = if ago.is_some() {
                self.dry[slot]
            } else {
                [0.0; 2]
            };
            self.dry[slot] = frame;
            let mut output = dry;
            let mut codec_frame = dry;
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
                        send_stalled = true;
                    }
                    self.input_len = 0;
                }
            }
            if let Some(target) = ago {
                let decoded = worker
                    .as_mut()
                    .filter(|_| target >= self.generation_start)
                    .and_then(|worker| {
                        worker.read(generation, target, codec, bit, deadline, &mut budget)
                    });
                if let Some(decoded) = decoded {
                    codec_frame = decoded.frame;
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
                    // Once the block is late, asking again changes nothing.
                    let expected = self.offline
                        && worker
                            .as_ref()
                            .is_some_and(|w| w.expects(codec, bit, generation));
                    if !self.readout.late
                        && target >= self.generation_start
                        && worker
                            .as_ref()
                            .is_some_and(|w| w.owes(bit, generation))
                    {
                        self.readout.late = true;
                    }
                    if self.offline && expected {
                        // This position must never enter a bounce as an unreported dry frame.
                        self.offline_missed_frames = self.offline_missed_frames.saturating_add(1);
                        self.offline_given_up = Some((codec, bitrate, generation));
                        output = [0.0; 2];
                    }
                }
            }
            if enhanced {
                let cg = [codec_frame[0] * gain, codec_frame[1] * gain];
                let dg = [dry[0] * gain, dry[1] * gain];
                let orig = [dg[0] * trim, dg[1] * trim];
                output = match monitor {
                    1 => [finite(codec_frame[0] - dry[0]), finite(codec_frame[1] - dry[1])],
                    2 => orig,
                    _ => cg,
                };
                if feed_equal {
                    feed.codec[feed.len] = cg;
                    feed.original[feed.len] = dg;
                }
            } else if original {
                output = dry;
            }
            *l = output[0];
            *r = output[1];
            if feed_input || feed_equal {
                feed.len += 1;
                if feed.len == FEED {
                    feed.flush(&mut self.meters, feed_input, feed_equal);
                }
            }
            self.position += 1;
            slot += 1;
            if slot == latency {
                slot = 0;
            }
        }
        feed.flush(&mut self.meters, feed_input, feed_equal);
        if meter_path {
            if let Some(m) = &mut self.meters {
                m.read(level_on, equal_on);
            }
            self.gain_db = self.gain.current;
            self.trim_db = self.trim.current;
        }
        if self.offline && send_stalled {
            self.offline_given_up = Some((codec, bitrate, generation));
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
        self.meters = Some(platform::Engines::new(rate));
        self.gain = platform::Slew::new(rate as f32);
        self.trim = platform::Trim::new(rate as f32);
        self.gain_db = 0.0;
        self.trim_db = 0.0;
        self.primed = false;
        let (codec, bitrate) = self.effective_codec_rate();
        codec::request(codec, bitrate);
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
                    let was_platform = self.settings[P_PLATFORM];
                    self.settings[index] = setting;
                    match index {
                        P_MONITOR => {}
                        P_CODEC | P_BITRATE if was_platform != 0 => {
                            // A click on Codec or Bitrate while a platform entry is active takes
                            // that click, drops to Custom, and keeps the other stored parameter.
                            self.settings[P_PLATFORM] = 0;
                            self.restart_stream();
                        }
                        P_PLATFORM => {
                            self.restart_stream();
                            self.primed = false;
                            self.gain.fast();
                        }
                        P_PLATFORM_LEVEL => {
                            if setting != 0 {
                                if let Some(m) = &mut self.meters {
                                    m.reset_input();
                                }
                                self.primed = false;
                            }
                            self.gain.fast();
                        }
                        P_LEVEL_MATCH => self.trim.fast(),
                        _ => self.restart_stream(),
                    }
                }
            }
        }
    }

    fn set_offline(&mut self, offline: bool) {
        if offline && !self.offline {
            self.offline_missed_frames = 0;
            // A bounce bypasses both level gains, so it starts with today's path exactly.
            self.gain.snap_to_zero();
            self.trim.reset();
            self.primed = false;
        } else if !offline && self.offline {
            if let Some(m) = &mut self.meters {
                m.reset();
            }
            self.primed = false;
            self.gain.snap_to_zero();
            self.trim.reset();
        }
        self.offline = offline;
    }

    fn reset_loudness(&mut self) {
        if let Some(m) = &mut self.meters {
            m.reset();
        }
        self.primed = false;
        self.gain.fast();
        self.trim.fast();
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
        let (selected, bitrate) = self.effective_codec_rate();
        let bitrate_index = bitrate_index(bitrate);
        let mut values = [0.0; VIEW_LEN];
        for codec in 0..CODECS.len() {
            values[VIEW_AVAILABILITY + codec] = u8::from(codec::available_codec(codec)) as f32;
            values[VIEW_CODEC_KNOWN + codec] = u8::from(codec::all_rates_known(codec)) as f32;
        }
        let known = codec::known_rates(selected);
        let rates = codec::available_rates(selected);
        for index in 0..BITRATES_KBPS.len() {
            values[VIEW_RATE_AVAILABILITY + index] = u8::from(rates & (1 << index) != 0) as f32;
            values[VIEW_RATE_KNOWN + index] = u8::from(known & (1 << index) != 0) as f32;
        }
        // 0 until the selected cell has been probed; then the row's codec plus one, so the page
        // can distinguish "not ready" from a real codec 0 with no rates.
        values[VIEW_RATE_CODEC] = if codec::known_cell(selected, bitrate) { selected as f32 + 1.0 } else { 0.0 };
        let stream_failed = self.worker.as_ref().is_some_and(|w| {
            w.stream_failed(selected, self.generation)
        });
        values[VIEW_STREAM_FAILED] = u8::from(stream_failed) as f32;
        values[VIEW_STREAM_CELL] = if stream_failed {
            (selected * BITRATES_KBPS.len() + bitrate_index + 1) as f32
        } else {
            0.0
        };
        let entry = self.platform_entry();
        values[VIEW_PLATFORM] = (self.settings[P_PLATFORM] + 1) as f32;
        values[VIEW_PLATFORM_CODEC] = selected as f32 + 1.0;
        values[VIEW_PLATFORM_RATE] = bitrate_index as f32 + 1.0;
        values[VIEW_PLATFORM_TARGET_DB] = entry.and_then(|e| e.target).unwrap_or(-200.0);
        let level_on = self.settings[P_PLATFORM_LEVEL] != 0 && entry.is_some_and(|e| e.target.is_some()) && !self.offline;
        let (measured, elapsed) = if level_on {
            self.meters.as_ref().map_or((-200.0, 0.0), |m| (m.measured, m.elapsed))
        } else {
            (-200.0, 0.0)
        };
        values[VIEW_PLATFORM_MEASURED_DB] = measured;
        values[VIEW_PLATFORM_ELAPSED_S] = elapsed;
        values[VIEW_PLATFORM_GAIN_DB] = self.gain.current;
        let mut flags = 0u8;
        if entry.is_some_and(|e| e.target_primary) { flags |= 1; }
        if entry.is_some_and(|e| e.codec_assumed) { flags |= 2; }
        if entry.is_some_and(|e| e.target.is_none()) { flags |= 4; }
        if self.settings[P_PLATFORM_LEVEL] != 0 { flags |= 8; }
        if self.settings[P_LEVEL_MATCH] != 0 { flags |= 16; }
        if self.offline { flags |= 32; }
        values[VIEW_PLATFORM_FLAGS] = f32::from(flags);
        values[VIEW_EQUAL_TRIM_DB] = self.trim.current;
        values[VIEW_TRUE_PEAK_DB] = (20.0 * self.readout.peak.max(1.0e-6).log10()).max(SILENCE_DB);
        values[VIEW_OVER_ZERO] = self.readout.over_zero as f32;
        values[VIEW_OVER_MINUS_ONE] = self.readout.over_minus_one as f32;
        values[VIEW_WORKER_LATE] = u8::from(self.readout.late) as f32;
        values[VIEW_OFFLINE_INEXACT] = u8::from(self.offline_missed_frames != 0 || self.offline_given_up.is_some()) as f32;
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

/// How AAC rates are read back on this platform, for the probe report.
pub fn aac_rate_readback() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "converter brat"
    }
    #[cfg(target_os = "windows")]
    {
        "negotiated output type"
    }
    #[cfg(target_os = "linux")]
    {
        match codec::aac_fdk_readback() {
            1 => "library getter",
            2 => "skipped (no getter)",
            3 => "no library",
            _ => "unknown (AAC not opened)",
        }
    }
}

/// Index of a bitrate in [`BITRATES_KBPS`], or the default 128 kb/s when it is not one of them.
pub(crate) fn bitrate_index(kbps: u32) -> usize {
    BITRATES_KBPS.iter().position(|&rate| rate == kbps).unwrap_or(3)
}

/// Frames of the block waiting for the meters.
const FEED: usize = 64;

struct Feed {
    input: [[f32; 2]; FEED],
    codec: [[f32; 2]; FEED],
    original: [[f32; 2]; FEED],
    len: usize,
}

impl Default for Feed {
    fn default() -> Self {
        Feed { input: [[0.0; 2]; FEED], codec: [[0.0; 2]; FEED], original: [[0.0; 2]; FEED], len: 0 }
    }
}

impl Feed {
    fn flush(&mut self, meters: &mut Option<platform::Engines>, input: bool, equal: bool) {
        if let Some(m) = meters {
            let n = self.len;
            if input {
                m.input.run(&self.input[..n]);
            }
            if equal {
                m.codec.run(&self.codec[..n]);
                m.original.run(&self.original[..n]);
            }
        }
        self.len = 0;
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


    fn assert_original_is_delayed_input(offline: bool, levels_on: bool) {
        const RATE: f32 = 48_000.0;
        const BITRATE: u32 = 256;
        let mut module = CodecPreview::default();
        module.set_param(P_BITRATE, bitrate_index(BITRATE) as f32);
        module.set_param(P_MONITOR, 2.0);
        if levels_on {
            module.set_param(P_PLATFORM, 7.0); // Opus at 256 kb/s with a level target.
            module.set_param(P_PLATFORM_LEVEL, 1.0);
            module.set_param(P_LEVEL_MATCH, 1.0);
        }
        module.prepare(RATE, CHUNK);
        module.set_offline(offline);
        assert_eq!(module.effective_codec_rate(), (0, BITRATE));
        assert!(codec::wait_cell(0, BITRATE, Some(Instant::now() + OFFLINE_BUDGET)));
        assert!(codec::available_cell(0, BITRATE));

        let latency = module.latency();
        assert_eq!(latency, 5760);
        let input = [0.23, -0.37].map(|amplitude| {
            (0..latency + 32 * CHUNK)
                .map(|i| amplitude * (std::f32::consts::TAU * 523.0 * i as f32 / RATE).sin())
                .collect::<Vec<_>>()
        });
        let [mut left, mut right] = input.clone();
        let mut view = [0.0; VIEW_LEN];
        let mut saw_decoded_audio = false;
        for (block, (l, r)) in left.chunks_mut(CHUNK).zip(right.chunks_mut(CHUNK)).enumerate() {
            if !offline {
                if let Some(target) = (block * CHUNK).checked_sub(latency) {
                    // Wait outside process, as a host would between callbacks. Reading the
                    // first frame leaves the packet pending for the module to consume.
                    let worker = module.worker.as_mut().expect("codec worker was not started");
                    let mut budget = worker.capacity;
                    assert!(
                        worker.read(
                            module.generation,
                            target as u64,
                            0,
                            codec::cell_bit(0, BITRATE),
                            Some(Instant::now() + OFFLINE_BUDGET),
                            &mut budget,
                        ).is_some(),
                        "codec worker did not decode frame {target}"
                    );
                }
            }
            module.process(l, r);
            module.view(&mut view);
            saw_decoded_audio |= view[VIEW_TRUE_PEAK_DB] > -40.0;
            assert_eq!(view[VIEW_WORKER_LATE], 0.0);
            assert_eq!(view[VIEW_OFFLINE_INEXACT], 0.0);
        }
        assert!(saw_decoded_audio, "Original was never monitored with decoded audio ready");
        for (channel, (actual, input)) in [left, right].into_iter().zip(input).enumerate() {
            let expected = std::iter::repeat_n(0.0_f32, latency).chain(input);
            for (i, (actual, expected)) in actual.into_iter().zip(expected).enumerate() {
                assert_eq!(
                    actual.to_bits(),
                    expected.to_bits(),
                    "Original differs from delayed input at channel {channel}, frame {i}"
                );
            }
        }
    }

    #[test]
    fn original_realtime_with_level_switches_off_is_delayed_input() {
        assert_original_is_delayed_input(false, false);
    }

    #[test]
    fn original_offline_with_level_switches_off_is_delayed_input() {
        assert_original_is_delayed_input(true, false);
    }

    #[test]
    fn original_offline_with_level_switches_on_is_delayed_input() {
        assert_original_is_delayed_input(true, true);
    }

    #[test]
    fn original_offline_before_prepare_passes_input_and_reports_the_codec_miss() {
        let mut module = CodecPreview::default();
        module.set_param(P_MONITOR, 2.0);
        module.set_offline(true);
        assert_eq!(module.latency(), 0);
        let mut left = [0.2];
        let mut right = [-0.3];
        module.process(&mut left, &mut right);
        let mut view = [0.0; VIEW_LEN];
        module.view(&mut view);
        assert_eq!(view[VIEW_OFFLINE_INEXACT], 1.0);
        assert_eq!(view[VIEW_OFFLINE_MISSED_FRAMES], 1.0);
        assert_eq!((left, right), ([0.2], [-0.3]), "Original was silenced before prepare");
    }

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
            let (difference, signal) = (&view[VIEW_DIFFERENCE_DB..VIEW_SIGNAL_DB], &view[VIEW_SIGNAL_DB..VIEW_SIGNAL_DB + VIEW_BANDS]);
            // The 440 Hz tone: 0.25^2 / 2 is -15 dB, in the band nearest to it.
            let nearest = (0..VIEW_BANDS).min_by(|a, b| (band_frequency(*a) - 440.0).abs().total_cmp(&(band_frequency(*b) - 440.0).abs())).unwrap();
            let loudest = (0..VIEW_BANDS).max_by(|a, b| signal[*a].total_cmp(&signal[*b])).unwrap();
            assert_eq!(loudest, nearest);
            assert!((signal[nearest] + 15.0).abs() < 1.5, "{}", signal[nearest]);
            assert!(difference.iter().all(|db| (-120.0..0.0).contains(db)) && difference.iter().any(|db| *db > -100.0), "{difference:?}");
            assert!(difference[nearest] < signal[nearest] - 20.0);
            difference.iter().map(|db| 10f32.powf(db / 10.0)).sum::<f32>()
        };
        let (low, high) = (total(2.0), total(6.0));
        println!("difference power, 96 kb/s against 256 kb/s: {:.1} dB", 10.0 * (low / high).log10());
        assert!(low > 2.0 * high);
    }

    /// The first ten slots are where they were.
    #[test]
    fn every_platform_entry_sets_its_codec_rate_and_gain_rule() {
        for (i, entry) in PLATFORMS.iter().enumerate() {
            let mut module = CodecPreview::default();
            module.set_param(P_PLATFORM, (i + 1) as f32);
            assert_eq!(module.effective_codec_rate(), (entry.codec, entry.bitrate), "{}", entry.label);
            if let Some(target) = entry.target {
                let up = entry.gain_db(target - 6.0, -8.0);
                let down = entry.gain_db(target + 4.0, -8.0);
                match entry.rule {
                    GainRule::Spotify => {
                        assert!(up > 0.0 && up <= 6.0);
                        assert!(down < 0.0);
                    }
                    GainRule::Both => {
                        assert!((up - 6.0).abs() < 1.0e-4);
                        assert!((down + 4.0).abs() < 1.0e-4);
                    }
                    GainRule::Down => {
                        assert_eq!(up, 0.0);
                        assert!((down + 4.0).abs() < 1.0e-4);
                    }
                }
            } else {
                assert_eq!(entry.gain_db(-20.0, -3.0), 0.0);
            }
        }
    }

    #[test]
    fn spotify_positive_gain_stops_at_one_db_true_peak_headroom() {
        let entry = PLATFORMS[2]; // Spotify Very High
        assert!((entry.gain_db(-23.0, -2.0) - 1.0).abs() < 1.0e-4);
        assert!((entry.gain_db(-23.0, -10.0) - 9.0).abs() < 1.0e-4);
        assert!((entry.gain_db(-10.0, -10.0) + 4.0).abs() < 1.0e-4);
    }

    #[test]
    fn equal_loudness_trims_the_original_within_a_tenth_db() {
        let mut e = platform::Engines::new(48_000.0);
        let codec_amp = 10f32.powf(-20.0 / 20.0);
        let orig_amp = 10f32.powf(-26.0 / 20.0);
        for i in 0..(48_000 * 5) {
            let t = i as f32 / 48_000.0;
            let c = codec_amp * (std::f32::consts::TAU * 1_000.0 * t).sin();
            let o = orig_amp * (std::f32::consts::TAU * 1_000.0 * t).sin();
            e.codec.process(c, c, true);
            e.original.process(o, o, true);
        }
        e.read(false, true);
        assert!((e.trim_target - 6.0).abs() < 0.1, "trim {}", e.trim_target);
        let mut trim = platform::Trim::new(48_000.0);
        for _ in 0..(48_000 * 6 / 257) { trim.next_block(e.trim_target, 257); }
        assert!((trim.current - 6.0).abs() < 0.1, "smoothed trim {}", trim.current);
    }

    #[test]
    fn a_platform_entry_and_switches_are_reported_and_offline_bypasses_them() {
        let mut module = CodecPreview::default();
        module.prepare(48_000.0, 257);
        module.set_param(P_PLATFORM, 5.0); // Apple Music, AAC 256
        module.set_param(P_PLATFORM_LEVEL, 1.0);
        module.set_param(P_LEVEL_MATCH, 1.0);
        let mut view = [0.0; VIEW_LEN];
        module.view(&mut view);
        assert_eq!(view[VIEW_PLATFORM], 6.0);
        assert_eq!(view[VIEW_PLATFORM_CODEC], 4.0);
        assert_eq!(view[VIEW_PLATFORM_RATE], 7.0);
        assert_eq!(view[VIEW_PLATFORM_TARGET_DB], -16.0);
        assert_eq!(view[VIEW_PLATFORM_FLAGS] as u8 & 8, 8);
        assert_eq!(view[VIEW_PLATFORM_FLAGS] as u8 & 16, 16);
        module.set_offline(true);
        module.view(&mut view);
        assert_eq!(view[VIEW_PLATFORM_FLAGS] as u8 & 32, 32);
        assert_eq!(view[VIEW_PLATFORM_GAIN_DB], 0.0);
    }

    #[test]
    fn a_codec_or_bitrate_click_leaves_the_platform_and_keeps_the_other_stored_value() {
        let mut module = CodecPreview::default();
        module.set_param(P_PLATFORM, 5.0); // Apple AAC 256
        module.set_param(P_BITRATE, 0.0); // 48 stored, but not in force
        module.set_param(P_CODEC, 0.0); // click Opus while Apple is active
        assert_eq!(module.param(P_PLATFORM), Some(0.0));
        assert_eq!(module.param(P_CODEC), Some(0.0));
        assert_eq!(module.param(P_BITRATE), Some(0.0));
        assert_eq!(module.effective_codec_rate(), (0, 48));
    }

    #[test]
    fn a_switch_ramp_never_steps_more_than_a_small_fraction_of_a_db() {
        let mut slew = platform::Slew::new(48_000.0);
        slew.fast();
        let mut last = 0.0;
        let mut worst: f32 = 0.0;
        for _ in 0..2_400 {
            let now = slew.next(6.0);
            worst = worst.max((now - last).abs());
            last = now;
        }
        assert!(worst < 0.02, "per-sample gain step {worst}");
        let mut trim = platform::Trim::new(48_000.0);
        trim.fast();
        last = 0.0;
        worst = 0.0;
        for _ in 0..2_400 {
            let now = trim.next(-6.0);
            worst = worst.max((now - last).abs());
            last = now;
        }
        assert!(worst < 0.02, "per-sample trim step {worst}");
    }

    #[test]
    fn reset_loudness_starts_the_measurement_again_and_prepare_does_too() {
        let mut module = CodecPreview::default();
        module.prepare(48_000.0, 257);
        module.set_param(P_PLATFORM, 3.0);
        module.set_param(P_PLATFORM_LEVEL, 1.0);
        let mut l = [0.1f32; 257];
        let mut r = [0.1f32; 257];
        for _ in 0..200 { module.process(&mut l, &mut r); }
        let mut view = [0.0; VIEW_LEN];
        module.view(&mut view);
        assert!(view[VIEW_PLATFORM_ELAPSED_S] > 0.0);
        module.reset_loudness();
        module.view(&mut view);
        assert_eq!(view[VIEW_PLATFORM_ELAPSED_S], 0.0);
        assert_eq!(view[VIEW_PLATFORM_MEASURED_DB], -200.0);
        for _ in 0..5 { module.process(&mut l, &mut r); }
        module.prepare(48_000.0, 257);
        module.view(&mut view);
        assert_eq!(view[VIEW_PLATFORM_ELAPSED_S], 0.0);
    }

    #[test]
    fn the_output_meter_tap_is_after_this_module_and_offline_bypasses_levels() {
        let mut module = CodecPreview::default();
        module.prepare(48_000.0, 257);
        module.set_param(P_PLATFORM, 5.0); // Apple AAC 256
        module.set_param(P_PLATFORM_LEVEL, 1.0);
        module.set_param(P_LEVEL_MATCH, 1.0);
        let mut view = [0.0; VIEW_LEN];
        module.view(&mut view);
        let flags = view[VIEW_PLATFORM_FLAGS] as u8;
        assert_eq!(flags & 8, 8);
        assert_eq!(flags & 16, 16);
        assert_eq!(flags & 32, 0);
        module.set_offline(true);
        module.view(&mut view);
        assert_eq!(view[VIEW_PLATFORM_FLAGS] as u8 & 32, 32);
        assert_eq!(view[VIEW_PLATFORM_GAIN_DB], 0.0);
        assert_eq!(view[VIEW_EQUAL_TRIM_DB], 0.0);
    }

    #[test]
    fn earlier_view_slots_keep_their_places() {
        assert_eq!((VIEW_AVAILABILITY, VIEW_TRUE_PEAK_DB, VIEW_OVER_ZERO, VIEW_OVER_MINUS_ONE), (0, 4, 5, 6));
        assert_eq!((VIEW_WORKER_LATE, VIEW_OFFLINE_INEXACT, VIEW_OFFLINE_MISSED_FRAMES, VIEW_DIFFERENCE_DB, VIEW_LEN), (7, 8, 9, 10, 74));
        let mut short = [1.0; 10];
        assert_eq!(CodecPreview::default().view(&mut short), 10);
    }

    /// A codec's row is known exactly when every rate in it has answered: a row with no answer
    /// is not known, a full row is, and one missing rate keeps the row unknown. The old mask was
    /// `(1 << BITRATES_KBPS.len()) - 1` in a u8, which is `1u8 << 8`; once the shift wraps it is
    /// 0, so an empty row read as known and a full row as unknown.
    #[test]
    fn a_codec_row_is_known_exactly_when_every_rate_in_it_has_answered() {
        const ROW: usize = 2;
        const OTHER: usize = 1;
        // The crate's own test hooks feed a single probe answer at a time.
        for &rate in BITRATES_KBPS.iter() {
            codec::test_unknown(ROW, rate);
            codec::test_unknown(OTHER, rate);
        }
        assert!(!codec::all_rates_known(ROW), "a row with no answer must not be known");
        assert!(!codec::all_rates_known(OTHER), "a row with no answer must not be known");
        for &rate in BITRATES_KBPS.iter() {
            codec::test_mark(ROW, rate, true);
        }
        assert!(codec::all_rates_known(ROW), "a row with every rate answered must be known");
        assert!(!codec::all_rates_known(OTHER), "the other row must not be known");
        let missing = BITRATES_KBPS[BITRATES_KBPS.len() / 2];
        codec::test_unknown(ROW, missing);
        assert!(!codec::all_rates_known(ROW), "one missing rate must leave the row unknown");
        for &rate in BITRATES_KBPS.iter() {
            codec::test_unknown(ROW, rate);
        }
    }
}
