use crate::{
    codec::{self, Pipeline},
    finite, ring,
    true_peak::{TruePeak, TP_DELAY},
    Stereo,
};
use std::sync::atomic::Ordering::{Acquire, Release};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub(crate) const CHUNK: usize = 128;
const POLL: Duration = Duration::from_micros(100);
const ACTIVE_POLL: Duration = Duration::from_micros(500);
const MAX_IDLE_POLL: Duration = Duration::from_millis(16);
const ACTIVE_MISSES: u8 = 16;

#[derive(Default)]
struct Backoff {
    misses: u8,
}

impl Backoff {
    fn pause(&mut self) {
        let shift = self.misses.saturating_sub(ACTIVE_MISSES).min(5);
        let delay = (ACTIVE_POLL * (1 << shift)).min(MAX_IDLE_POLL);
        thread::sleep(delay);
        self.misses = self.misses.saturating_add(1);
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Input {
    pub(crate) generation: u64,
    pub(crate) position: u64,
    pub(crate) codec: usize,
    pub(crate) bitrate: u32,
    pub(crate) frames: [Stereo; CHUNK],
}

impl Default for Input {
    fn default() -> Self {
        Self {
            generation: 0,
            position: 0,
            codec: 0,
            bitrate: 0,
            frames: [[0.0; 2]; CHUNK],
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Decoded {
    pub(crate) frame: Stereo,
    pub(crate) peak: f32,
}

struct Output {
    generation: u64,
    position: u64,
    frames: [Decoded; CHUNK],
}

pub(crate) struct Shared {
    pub(crate) generation: AtomicU64,
    failed: AtomicU64,
    stop: AtomicBool,
}

pub(crate) struct Worker {
    pub(crate) shared: Arc<Shared>,
    pub(crate) capacity: usize,
    input: ring::Producer<Input>,
    output: ring::Consumer<Output>,
    pending: Option<Output>,
    output_generation: u64,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub(crate) fn start(rate: f64, latency: usize, generation: u64) -> Option<Self> {
        let capacity = 2 * latency.div_ceil(CHUNK) + 8;
        let (input, rx) = ring::channel(capacity);
        let (tx, output) = ring::channel(capacity);
        let shared = Arc::new(Shared {
            generation: AtomicU64::new(generation),
            failed: AtomicU64::new(0),
            stop: AtomicBool::new(false),
        });
        let state = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("codec-preview".into())
            .spawn(move || run(rate, &state, rx, tx))
            .ok()?;
        Some(Self {
            shared,
            capacity,
            input,
            output,
            pending: None,
            output_generation: generation,
            thread: Some(thread),
        })
    }

    // True means the input ring was full through the deadline (if any).
    pub(crate) fn send(&mut self, mut input: Input, deadline: Option<Instant>) -> bool {
        while let Err(retry) = self.input.push(input) {
            if !wait(deadline) {
                return true;
            }
            input = retry;
        }
        false
    }

    /// A real worker thread exists (test fixtures have none, so they do not start the probe).
    pub(crate) fn live(&self) -> bool {
        self.thread.is_some()
    }

    /// The current stream failed; other rates and the next generation can still work.
    pub(crate) fn stream_failed(&self, _codec: usize, generation: u64) -> bool {
        self.shared.failed.load(Acquire) == generation
    }

    pub(crate) fn expects_output(&self, codec: usize, bitrate: u32, generation: u64) -> bool {
        self.expects(codec, codec::cell_bit(codec, bitrate), generation)
    }

    /// `expects_output` with the probe's bit of the codec and rate given (`codec::cell_bit`).
    pub(crate) fn expects(&self, codec: usize, bit: u32, generation: u64) -> bool {
        codec::supported(codec)
            && self.shared.failed.load(Acquire) != generation
            && codec::known_bit(bit)
            && codec::available_bit(bit)
    }

    /// The codec and rate are known to be on this machine and this stream has not failed: a
    /// frame that does not come is late. While the worker is still finding out what the machine
    /// has, nothing is late yet. `bit` is the probe's bit of the
    /// codec and rate (`codec::cell_bit`).
    pub(crate) fn owes(&self, bit: u32, generation: u64) -> bool {
        self.shared.failed.load(Acquire) != generation && codec::known_bit(bit) && codec::available_bit(bit)
    }

    pub(crate) fn discard_stale(&mut self, generation: u64) {
        if self.output_generation == generation {
            return;
        }
        self.output_generation = generation;
        self.pending = None;
        for _ in 0..self.capacity {
            let Some(packet) = self.output.pop() else {
                break;
            };
            if packet.generation == generation {
                self.pending = Some(packet);
                break;
            }
        }
    }

    pub(crate) fn read(
        &mut self,
        generation: u64,
        position: u64,
        codec: usize,
        bit: u32,
        deadline: Option<Instant>,
        budget: &mut usize,
    ) -> Option<Decoded> {
        loop {
            if let Some(packet) = &self.pending {
                if packet.generation == generation {
                    if position < packet.position {
                        return None;
                    }
                    let offset = position - packet.position;
                    if offset < CHUNK as u64 {
                        return packet.frames.get(offset as usize).copied();
                    }
                }
                self.pending = None;
            }
            if *budget == 0 {
                return None;
            }
            if let Some(packet) = self.output.pop() {
                *budget -= 1;
                self.pending = Some(packet);
            } else if deadline.is_none() || !self.expects(codec, bit, generation) || !wait(deadline) {
                // Without a deadline `wait` gives up at once: nothing is waited for whatever the
                // codec's state, so it is not read.
                return None;
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.shared.stop.store(true, Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn wait(deadline: Option<Instant>) -> bool {
    if let Some(deadline) = deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if !remaining.is_zero() {
            thread::sleep(POLL.min(remaining));
            return true;
        }
    }
    false
}

struct Session {
    pipeline: Pipeline,
    next_input: u64,
    peaks: [TruePeak; 2],
    peak_delay: [Stereo; TP_DELAY],
    measured: usize,
    packet: Output,
    used: usize,
}

impl Session {
    fn new(rate: f64, packet: &Input) -> Option<Self> {
        Some(Self {
            pipeline: Pipeline::new(codec::open(packet.codec, packet.bitrate)?, rate),
            next_input: packet.position,
            peaks: [TruePeak::new(), TruePeak::new()],
            peak_delay: [[0.0; 2]; TP_DELAY],
            measured: 0,
            packet: Output {
                generation: packet.generation,
                position: packet.position,
                frames: [Decoded::default(); CHUNK],
            },
            used: 0,
        })
    }

    fn push(&mut self, frame: Stereo) -> Option<Output> {
        let frame = frame.map(finite);
        let slot = self.measured % TP_DELAY;
        let delayed = std::mem::replace(&mut self.peak_delay[slot], frame);
        let (_, left) = self.peaks[0].push(frame[0]);
        let (_, right) = self.peaks[1].push(frame[1]);
        self.measured += 1;
        if self.measured <= TP_DELAY {
            return None;
        }
        let peak = left.into_iter().chain(right).fold(0.0_f32, f32::max);
        self.packet.frames[self.used] = Decoded {
            frame: delayed,
            peak,
        };
        self.used += 1;
        if self.used != CHUNK {
            return None;
        }
        self.used = 0;
        Some(Output {
            position: {
                let position = self.packet.position;
                self.packet.position += CHUNK as u64;
                position
            },
            ..self.packet
        })
    }
}

fn run(
    rate: f64,
    shared: &Shared,
    mut input: ring::Consumer<Input>,
    mut output: ring::Producer<Output>,
) {
    let mut session: Option<Session> = None;
    let mut frames = Vec::new();
    let mut idle = Backoff::default();
    while !shared.stop.load(Acquire) {
        let Some(packet) = input.pop() else {
            idle.pause();
            continue;
        };
        idle = Backoff::default();
        if packet.generation != shared.generation.load(Acquire)
            || shared.failed.load(Acquire) == packet.generation
            || !codec::known_cell(packet.codec, packet.bitrate)
            || !codec::available_cell(packet.codec, packet.bitrate)
        {
            continue;
        }
        if !session.as_ref().is_some_and(|s| {
            s.packet.generation == packet.generation && s.next_input == packet.position
        }) {
            session = Session::new(rate, &packet);
        }
        let Some(session) = &mut session else {
            shared.failed.store(packet.generation, Release);
            continue;
        };
        frames.clear();
        if session.pipeline.feed(&packet.frames, &mut frames).is_none() {
            shared.failed.store(packet.generation, Release);
            continue;
        }
        session.next_input += CHUNK as u64;
        for &frame in &frames {
            if let Some(packet) = session.push(frame) {
                publish(shared, &mut output, packet);
            }
        }
    }
}

fn publish(shared: &Shared, output: &mut ring::Producer<Output>, mut packet: Output) {
    let mut backoff = Backoff::default();
    while !shared.stop.load(Acquire) && packet.generation == shared.generation.load(Acquire) {
        match output.push(packet) {
            Ok(()) => return,
            Err(returned) => packet = returned,
        }
        backoff.pause();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CodecPreview, CODECS, VIEW_AVAILABILITY, VIEW_LEN, VIEW_RATE_AVAILABILITY, VIEW_STREAM_FAILED, VIEW_WORKER_LATE};
    use olm_api::Module;

    #[test]
    fn a_stream_failure_does_not_hide_capability() {
        crate::codec::test_mark(0, 128, true);
        let (mut module, _unread, _output) = stalled_module(8);
        module.worker.as_ref().unwrap().shared.failed.store(1, Release);
        let mut view = [0.0; VIEW_LEN];
        module.view(&mut view);
        assert_eq!(view[VIEW_AVAILABILITY], 1.0);
        assert_eq!(view[VIEW_RATE_AVAILABILITY + 3], 1.0);
        assert_eq!(view[VIEW_STREAM_FAILED], 1.0);
        // A new generation tries the same codec and rate again.
        module.restart_stream();
        module.view(&mut view);
        assert_eq!(view[VIEW_STREAM_FAILED], 0.0);
        assert_eq!(view[VIEW_AVAILABILITY], 1.0);
    }

    #[test]
    fn true_peak_magnitudes_follow_their_decoded_intervals() {
        let mut session = Session::new(
            48_000.0,
            &Input {
                bitrate: 128,
                ..Input::default()
            },
        )
        .unwrap();
        let burst = [0.777_817_4_f32, 0.777_817_4, -0.777_817_4, -0.777_817_4];
        let mut output = None;
        for i in 0..CHUNK + TP_DELAY {
            let frame = [burst[i % 4], 0.0];
            if let Some(packet) = session.push(frame) {
                output = Some(packet);
            }
        }
        let output = output.unwrap();
        for (i, decoded) in output.frames.iter().enumerate() {
            assert_eq!(decoded.frame, [burst[i % 4], 0.0]);
        }
        let peak = output.frames[32..96]
            .iter()
            .map(|sample| sample.peak)
            .fold(0.0_f32, f32::max);
        assert!((peak - 1.1).abs() < 0.015, "{peak}");
    }

    fn stalled_module(
        capacity: usize,
    ) -> (CodecPreview, ring::Consumer<Input>, ring::Producer<Output>) {
        let (input, unread) = ring::channel(capacity);
        let (producer, output) = ring::channel(capacity);
        let module = CodecPreview {
            dry: vec![[0.0; 2]; 1024],
            worker: Some(Worker {
                shared: Arc::new(Shared {
                    generation: AtomicU64::new(1),
                    failed: AtomicU64::new(0),
                    stop: AtomicBool::new(false),
                }),
                capacity,
                input,
                output,
                pending: None,
                output_generation: 1,
                thread: None,
            }),
            readout: crate::Readout::default(),
            ..CodecPreview::default()
        };
        (module, unread, producer)
    }

    #[test]
    fn late_or_unavailable_workers_use_delayed_dry_in_difference_mode() {
        let (mut module, _unread, _producer) = stalled_module(24);
        module.set_param(crate::P_MONITOR, 1.0);
        // Known and there: late. Known and not there: not late. Not known yet: not late either.
        for (state, late) in [(Some(true), 1.0), (Some(false), 0.0), (None, 0.0)] {
            match state {
                Some(available) => crate::codec::test_mark(0, 128, available),
                None => crate::codec::test_unknown(0, 128),
            }
            module.reset();
            let mut left = [0.0; 1300];
            let mut right = left;
            left[18] = 0.3;
            right[151] = -0.5;
            module.process(&mut left, &mut right);
            assert_eq!(left[1042], 0.3);
            assert_eq!(right[1175], -0.5);
            let mut view = [0.0; VIEW_LEN];
            module.view(&mut view);
            assert_eq!(view[VIEW_WORKER_LATE], late);
            assert_eq!(view[crate::VIEW_TRUE_PEAK_DB], -120.0);
            assert_eq!(view[crate::VIEW_OVER_ZERO], 0.0);
            assert_eq!(view[crate::VIEW_OVER_MINUS_ONE], 0.0);
        }
    }
    #[test]
    fn a_bounce_with_an_unavailable_codec_passes_the_delayed_input() {
        let (mut module, _unread, _producer) = stalled_module(24);
        // Probed, and the chosen codec is not on this machine: no frame is owed, so an offline
        // render carries the delayed input, with nothing counted as missing and no wait.
        crate::codec::test_mark(0, 128, false);
        module.set_offline(true);
        module.reset();
        let mut left = [0.0; 1300];
        let mut right = left;
        left[18] = 0.3;
        right[151] = -0.5;
        let started = std::time::Instant::now();
        module.process(&mut left, &mut right);
        assert!(started.elapsed().as_secs_f32() < 1.0);
        assert_eq!(left[1042], 0.3);
        assert_eq!(right[1175], -0.5);
        let mut view = [0.0; VIEW_LEN];
        module.view(&mut view);
        assert_eq!(view[VIEW_WORKER_LATE], 0.0);
        assert_eq!(view[crate::VIEW_OFFLINE_INEXACT], 0.0);
        assert_eq!(view[crate::VIEW_OFFLINE_MISSED_FRAMES], 0.0);
    }
    #[test]
    fn offline_timeout_is_silent_and_sticky_across_the_render() {
        crate::codec::test_mark(0, 128, true);
        let (mut module, _unread, _producer) = stalled_module(24);
        module.set_offline(true);
        let mut left = [0.2; 1300];
        let mut right = [-0.3; 1300];
        module.process_block(&mut left, &mut right, Some(Instant::now()));
        assert!(left.iter().chain(&right).all(|&sample| sample == 0.0));
        let mut view = [0.0; VIEW_LEN];
        module.view(&mut view);
        assert_eq!(view[crate::VIEW_OFFLINE_INEXACT], 1.0);
        assert_eq!(view[crate::VIEW_OFFLINE_MISSED_FRAMES], 276.0);

        module.set_param(crate::P_BITRATE, 2.0);
        crate::codec::test_mark(0, 96, true);
        module.reset();
        module.process(&mut [0.2; 32], &mut [0.3; 32]);
        module.set_offline(false);
        module.view(&mut view);
        assert_eq!(view[VIEW_WORKER_LATE], 0.0);
        assert_eq!(view[crate::VIEW_OFFLINE_MISSED_FRAMES], 276.0);
        module.set_offline(true);
        module.view(&mut view);
        assert_eq!(view[crate::VIEW_OFFLINE_INEXACT], 0.0);
        assert_eq!(view[crate::VIEW_OFFLINE_MISSED_FRAMES], 0.0);
    }


    #[test]
    fn original_offline_timeout_passes_delayed_input_and_reports_the_codec_miss() {
        crate::codec::test_mark(0, 160, true);
        let (mut module, _unread, _producer) = stalled_module(24);
        module.set_param(crate::P_BITRATE, 4.0);
        module.set_param(crate::P_MONITOR, 2.0);
        module.set_offline(true);
        let mut left = [0.2; 1300];
        let mut right = [-0.3; 1300];
        module.process_block(&mut left, &mut right, Some(Instant::now()));
        let mut view = [0.0; VIEW_LEN];
        module.view(&mut view);
        assert_eq!(view[VIEW_WORKER_LATE], 1.0);
        assert_eq!(view[crate::VIEW_OFFLINE_INEXACT], 1.0);
        assert_eq!(view[crate::VIEW_OFFLINE_MISSED_FRAMES], 276.0);

        let latency = module.latency();
        for (output, dry) in [(left, 0.2_f32), (right, -0.3)] {
            assert!(output[..latency].iter().all(|&sample| sample == 0.0));
            assert!(
                output[latency..].iter().all(|sample| sample.to_bits() == dry.to_bits()),
                "Original was silenced at the codec deadline"
            );
        }

        let mut left = [0.0; 16];
        let mut right = [0.0; 16];
        module.process(&mut left, &mut right);
        assert_eq!((left, right), ([0.2; 16], [-0.3; 16]));
        module.view(&mut view);
        assert_eq!(view[crate::VIEW_OFFLINE_INEXACT], 1.0);
        assert_eq!(view[crate::VIEW_OFFLINE_MISSED_FRAMES], 276.0);
    }

    #[test]
    fn one_block_reclaims_a_full_stale_output_ring() {
        let capacity = 24;
        let (mut module, _unread, mut producer) = stalled_module(capacity);
        let packet = |generation, position| Output {
            generation,
            position,
            frames: [Decoded::default(); CHUNK],
        };
        for index in 0..capacity {
            assert!(producer.push(packet(1, (index * CHUNK) as u64)).is_ok());
        }
        assert!(producer.push(packet(1, 0)).is_err());

        module.set_param(crate::P_BITRATE, 2.0);
        crate::codec::test_mark(0, 96, true);
        // The new generation has not reached its 120 ms output boundary.
        module.process(&mut [0.0; 8], &mut [0.0; 8]);
        for index in 0..capacity {
            assert!(producer.push(packet(2, (index * CHUNK) as u64)).is_ok());
        }
    }
    // The block form takes a call in which the codec can serve no position. These hold it to the
    // edges of the per-sample loop. A test that needs an answer of the probe takes a codec and
    // rate of its own: the answers are shared by all tests.

    /// The first position a stream can serve comes from the codec, in a call that starts before it.
    #[test]
    fn the_block_form_stops_before_the_first_decoded_position() {
        crate::codec::test_mark(0, 64, true);
        let (mut module, _unread, mut producer) = stalled_module(64);
        module.set_param(crate::P_BITRATE, 1.0);
        let frames = [Decoded { frame: [0.5; 2], peak: 0.5 }; CHUNK];
        assert!(producer.push(Output { generation: module.generation, position: 0, frames }).is_ok());
        let (mut left, mut right) = ([0.25f32; 1025], [0.25f32; 1025]);
        module.process(&mut left, &mut right);
        assert_eq!((left[1023], left[1024], right[1024]), (0.0, 0.5, 0.5));
    }

    #[test]
    fn a_block_form_chunk_carries_its_streams_stamp() {
        crate::codec::test_mark(3, 192, true);
        let (mut module, mut unread, _producer) = stalled_module(64);
        module.set_param(crate::P_CODEC, 3.0);
        module.set_param(crate::P_BITRATE, 5.0);
        module.process(&mut [0.25; 256], &mut [0.25; 256]);
        for position in [0, CHUNK as u64] {
            let sent = unread.pop().unwrap();
            assert_eq!((sent.position, sent.generation, sent.codec, sent.bitrate), (position, module.generation, 3, 192));
        }
    }

    #[test]
    fn a_full_input_ring_is_late_in_the_block_form() {
        crate::codec::test_mark(0, 256, true);
        let (mut module, _unread, _producer) = stalled_module(2);
        module.set_param(crate::P_BITRATE, 6.0);
        module.process(&mut [0.25; 1024], &mut [0.25; 1024]);
        let mut view = [0.0; VIEW_LEN];
        module.view(&mut view);
        assert_eq!(view[VIEW_WORKER_LATE], 1.0);
    }

    #[test]
    fn a_reset_is_silent_until_the_delay_line_has_filled_again() {
        let (mut module, _unread, _producer) = stalled_module(64);
        module.process(&mut [0.25; 2048], &mut [0.25; 2048]);
        module.reset();
        let (mut left, mut right) = ([0.5f32; 1024], [0.5f32; 1024]);
        module.process(&mut left, &mut right);
        assert!(left.iter().chain(&right).all(|&sample| sample == 0.0));
    }

    /// A new stream inside a bounce still owes every frame: silence, counted as missed, not the
    /// block form's delayed input.
    #[test]
    fn a_restart_inside_a_bounce_is_silent_and_counted() {
        crate::codec::test_mark(0, 192, true);
        crate::codec::test_mark(0, 320, true);
        let (mut module, _unread, _producer) = stalled_module(64);
        module.set_param(crate::P_BITRATE, 5.0);
        module.set_offline(true);
        module.process(&mut [0.25; 1024], &mut [0.25; 1024]);
        module.set_param(crate::P_BITRATE, 7.0);
        let (mut left, mut right) = ([0.25f32; 500], [0.25f32; 500]);
        module.process(&mut left, &mut right);
        let mut view = [0.0; VIEW_LEN];
        module.view(&mut view);
        assert_eq!((left[0], right[499], view[crate::VIEW_OFFLINE_MISSED_FRAMES]), (0.0, 0.0, 500.0));
    }

    #[test]
    fn measure_one_input_gap_and_reprime() {
        for rate in [44_100, 48_000, 384_000] {
            for (codec, name) in CODECS
                .iter()
                .enumerate()
                // Only what this machine can open: AAC depends on the system or the user.
                .filter(|(id, _)| codec::works(*id, 128))
            {
                let mut packet = Input {
                    codec,
                    bitrate: 128,
                    generation: 1,
                    frames: [[0.08, -0.07]; CHUNK],
                    ..Input::default()
                };
                let mut before = Session::new(rate as f64, &packet).unwrap();
                let mut previous_end = 0;
                let gap_start = 2 * rate / CHUNK * CHUNK;
                let mut native = Vec::new();
                for _ in 0..gap_start / CHUNK {
                    native.clear();
                    before.pipeline.feed(&packet.frames, &mut native).unwrap();
                    for &frame in &native {
                        if let Some(output) = before.push(frame) {
                            previous_end = output.position + CHUNK as u64;
                        }
                    }
                }
                packet.position = (gap_start + CHUNK) as u64;
                let mut after = Session::new(rate as f64, &packet).unwrap();
                let mut first = None;
                let mut fed = 0;
                let latency = (rate as f64 * 0.120).round() as usize;
                while first.is_none() && fed < latency {
                    native.clear();
                    after.pipeline.feed(&packet.frames, &mut native).unwrap();
                    fed += CHUNK;
                    for &frame in &native {
                        if let Some(output) = after.push(frame) {
                            first.get_or_insert(output.position);
                        }
                    }
                }
                assert_eq!(first, Some(packet.position));
                let missing = packet.position - previous_end;
                assert!((CHUNK as u64..latency as u64).contains(&missing));
                eprintln!(
                    "{name} at {rate} Hz: {missing} missing host frames, {fed} frames to re-prime"
                );
            }
        }
    }
}
