//! Worker-owned native codec streams. Each feeds successive 48 kHz stereo frames.

#[cfg(target_os = "macos")]
mod aac;
#[cfg(target_os = "linux")]
mod aac_fdk;
#[cfg(target_os = "windows")]
mod aac_mf;
mod mp3;
mod opus;
mod vorbis;

use crate::{resample::Resampler, Stereo};

const RATE: u32 = 48_000;

pub(super) trait Backend {
    /// Number of leading decoded frames to discard so frame zero matches input frame zero.
    fn delay(&self) -> usize;
    fn feed(&mut self, input: &[Stereo], decoded: &mut Vec<Stereo>) -> Option<()>;
}

/// AAC is whatever the system or the user provides: AudioToolbox on macOS,
/// Media Foundation on Windows, and a user-installed `libfdk-aac` on Linux. No
/// AAC code is compiled in and no AAC library is shipped.
pub(super) fn supported(codec: usize) -> bool {
    if codec == 3 {
        return cfg!(any(
            target_os = "macos",
            target_os = "windows",
            target_os = "linux"
        ));
    }
    codec <= 2
}

/// The process-wide capability probe. The selected cell is probed first; the rest of the matrix
/// follows in the background. Unknown cells are distinct from known-unavailable ones.
struct Probe {
    known: std::sync::atomic::AtomicU32,
    available: std::sync::atomic::AtomicU32,
    /// Cells probed with the full open (on Windows this includes the one-time delay measurement).
    full: std::sync::atomic::AtomicU32,
    selected: std::sync::atomic::AtomicU32,
    /// Every instance's outstanding request; the latest selection is served first.
    pending: std::sync::atomic::AtomicU32,
    started: std::sync::atomic::AtomicBool,
    stop: std::sync::atomic::AtomicBool,
    instances: std::sync::atomic::AtomicUsize,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
    clock: std::time::Instant,
    /// Selected cell as (codec<<32 | bitrate), or u64::MAX before the first request.
    diag_selected: std::sync::atomic::AtomicU64,
    diag_requested_ns: std::sync::atomic::AtomicU64,
    diag_known_ns: std::sync::atomic::AtomicU64,
    diag_stage: std::sync::atomic::AtomicU8,
    diag_startup_ns: std::sync::atomic::AtomicU64,
    decoded: [std::sync::atomic::AtomicU64; 32],
    decode_ns: [std::sync::atomic::AtomicU64; 32],
}

/// The module's fixed 120 ms lead at 48 kHz. A cell that has not produced one decoded frame
/// within this many input frames cannot meet the module's latency, so it is not available.
pub(crate) const INPUT_LEAD: usize = 5_760;

/// Where a selected cell is in the probe. Public so the probe test can say what a 5 s wait found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeStage {
    Queued,
    Opening,
    MeasuringDelay,
    Done,
}

#[derive(Clone, Copy, Debug)]
pub struct ProbeReport {
    pub codec: usize,
    pub bitrate: u32,
    pub known: bool,
    pub elapsed_ms: f64,
    pub stage: ProbeStage,
    pub startup_ms: Option<f64>,
    pub decoded_frames: u64,
    pub decode_ms: f64,
}

const DIAG_NONE: u64 = u64::MAX;
const STAGE_QUEUED: u8 = 0;
const STAGE_OPENING: u8 = 1;
const STAGE_MEASURING: u8 = 2;
const STAGE_DONE: u8 = 3;

fn diag_key(codec: usize, bitrate: u32) -> u64 {
    ((codec as u64) << 32) | u64::from(bitrate)
}

const CELLS: u32 = (crate::CODECS.len() * crate::BITRATES_KBPS.len()) as u32;
// A rate row is returned as a u8 and every cell is one bit of the u32 atomics: the tables have
// to stay inside both. A ninth rate or a fifth codec stops the build here instead of the shift
// at run time.
const _: () = assert!(crate::BITRATES_KBPS.len() <= u8::BITS as usize);
const _: () = assert!(CELLS <= u32::BITS);

static PROBE: std::sync::LazyLock<Probe> = std::sync::LazyLock::new(|| Probe {
    known: std::sync::atomic::AtomicU32::new(0),
    available: std::sync::atomic::AtomicU32::new(0),
    full: std::sync::atomic::AtomicU32::new(0),
    selected: std::sync::atomic::AtomicU32::new(0),
    pending: std::sync::atomic::AtomicU32::new(0),
    started: std::sync::atomic::AtomicBool::new(false),
    stop: std::sync::atomic::AtomicBool::new(false),
    instances: std::sync::atomic::AtomicUsize::new(0),
    thread: std::sync::Mutex::new(None),
    clock: std::time::Instant::now(),
    diag_selected: std::sync::atomic::AtomicU64::new(DIAG_NONE),
    diag_requested_ns: std::sync::atomic::AtomicU64::new(0),
    diag_known_ns: std::sync::atomic::AtomicU64::new(DIAG_NONE),
    diag_stage: std::sync::atomic::AtomicU8::new(STAGE_QUEUED),
    diag_startup_ns: std::sync::atomic::AtomicU64::new(0),
    decoded: std::array::from_fn(|_| std::sync::atomic::AtomicU64::new(0)),
    decode_ns: std::array::from_fn(|_| std::sync::atomic::AtomicU64::new(0)),
});

fn cell(codec: usize, bitrate: u32) -> u32 {
    (codec * crate::BITRATES_KBPS.len() + crate::bitrate_index(bitrate)) as u32
}

/// The module instances own the probe thread: the last instance's drop stops and joins it.
pub fn probe_acquire() {
    PROBE.instances.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    PROBE.stop.store(false, std::sync::atomic::Ordering::Release);
}

pub fn probe_release() {
    if PROBE.instances.fetch_sub(1, std::sync::atomic::Ordering::AcqRel) == 1 {
        PROBE.stop.store(true, std::sync::atomic::Ordering::Release);
        if let Ok(mut slot) = PROBE.thread.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
        PROBE.started.store(false, std::sync::atomic::Ordering::Release);
        PROBE.stop.store(false, std::sync::atomic::Ordering::Release);
        PROBE.pending.store(0, std::sync::atomic::Ordering::Release);
    }
}

/// Ask the background probe to answer this codec/rate first. Called on prepare and on every
/// stream restart (codec, bitrate or transport), so a changed selection is prioritised.
pub(super) fn request(codec: usize, bitrate: u32) {
    let key = diag_key(codec, bitrate);
    let now = PROBE.clock.elapsed().as_nanos() as u64;
    if PROBE.diag_selected.swap(key, std::sync::atomic::Ordering::AcqRel) != key {
        PROBE.diag_requested_ns.store(now, std::sync::atomic::Ordering::Release);
        PROBE.diag_known_ns.store(DIAG_NONE, std::sync::atomic::Ordering::Release);
        PROBE.diag_stage.store(STAGE_QUEUED, std::sync::atomic::Ordering::Release);
    }
    let index = cell(codec, bitrate);
    PROBE.pending.fetch_or(1 << index, std::sync::atomic::Ordering::Release);
    PROBE.selected.store(index, std::sync::atomic::Ordering::Release);
    if !PROBE.started.swap(true, std::sync::atomic::Ordering::AcqRel) {
        PROBE.stop.store(false, std::sync::atomic::Ordering::Release);
        let probe = &*PROBE;
        if let Ok(handle) = std::thread::Builder::new()
            .name("codec-probe".into())
            .spawn(move || probe.run())
        {
            if let Ok(mut slot) = PROBE.thread.lock() {
                *slot = Some(handle);
            }
        }
    }
}

impl Probe {
    fn run(&self) {
        loop {
            if self.stop.load(std::sync::atomic::Ordering::Acquire) {
                return;
            }
            let selected = self.selected.load(std::sync::atomic::Ordering::Acquire);
            let bit = 1 << selected;
            let loaded = self.known.load(std::sync::atomic::Ordering::Acquire);
            let full = self.full.load(std::sync::atomic::Ordering::Acquire);
            let codec = (selected as usize) / crate::BITRATES_KBPS.len();
            let rate = crate::BITRATES_KBPS[selected as usize % crate::BITRATES_KBPS.len()];
            // Only Windows AAC pays a separate delay measurement in its real open. If the
            // selected cell was learned by the background pass without it, measure it now,
            // once, before a render can need it; the selected cell goes unknown meanwhile.
            #[cfg(test)]
            let test_windows = TEST_WINDOWS_SHAPE.load(std::sync::atomic::Ordering::Acquire);
            #[cfg(not(test))]
            let test_windows = false;
            let needs_full = (cfg!(target_os = "windows") || test_windows) && codec == 3;
            let pending = self.pending.load(std::sync::atomic::Ordering::Acquire);
            if pending != 0 {
                let requested = if pending & bit != 0 { selected } else { pending.trailing_zeros() };
                let rbit = 1 << requested;
                let rcodec = (requested as usize) / crate::BITRATES_KBPS.len();
                let rrate = crate::BITRATES_KBPS[requested as usize % crate::BITRATES_KBPS.len()];
                let rfull = (cfg!(target_os = "windows") || test_windows) && rcodec == 3;
                let rloaded = self.known.load(std::sync::atomic::Ordering::Acquire);
                let rfullmask = self.full.load(std::sync::atomic::Ordering::Acquire);
                self.pending.fetch_and(!rbit, std::sync::atomic::Ordering::Release);
                if rloaded & rbit == 0 || (rfull && rfullmask & rbit == 0) {
                    if requested == selected {
                        mark_opening(rcodec, rrate);
                    }
                    self.known.fetch_and(!rbit, std::sync::atomic::Ordering::Release);
                    self.available.fetch_and(!rbit, std::sync::atomic::Ordering::Release);
                    self.probe(requested, rfull);
                    if requested == selected {
                        mark_done(rcodec, rrate);
                    }
                }
                continue;
            }
            if needs_full && full & bit == 0 {
                self.known.fetch_and(!bit, std::sync::atomic::Ordering::Release);
                self.available.fetch_and(!bit, std::sync::atomic::Ordering::Release);
                mark_opening(codec, rate);
                self.probe(selected, true);
                mark_done(codec, rate);
                continue;
            }
            if loaded & bit == 0 {
                mark_opening(codec, rate);
                self.probe(selected, needs_full);
                mark_done(codec, rate);
                continue;
            }
            mark_done(codec, rate);
            // The selected codec's other rates next, then the rest of the matrix. Windows AAC
            // is only probed when selected: the system codec is not opened in the background.
            let row = (codec * crate::BITRATES_KBPS.len()) as u32;
            let known = self.known.load(std::sync::atomic::Ordering::Acquire);
            let skip_aac = cfg!(target_os = "windows") || test_windows
                || cfg!(test) && {
                    #[cfg(test)]
                    {
                        TEST_REFUSAL.load(std::sync::atomic::Ordering::Acquire) != 0
                    }
                    #[cfg(not(test))]
                    {
                        false
                    }
                };
            let mut next = if skip_aac && codec == 3 {
                None
            } else {
                (row..row + crate::BITRATES_KBPS.len() as u32).find(|index| known & (1 << index) == 0)
            };
            if next.is_none() {
                next = (0..CELLS).find(|index| {
                    known & (1 << index) == 0 && !(skip_aac && (*index as usize) / crate::BITRATES_KBPS.len() == 3)
                });
            }
            match next {
                Some(index) => self.probe(index, false),
                None => std::thread::sleep(std::time::Duration::from_millis(50)),
            }
        }
    }

    fn probe(&self, index: u32, full: bool) {
        let codec = (index as usize) / crate::BITRATES_KBPS.len();
        let rate = crate::BITRATES_KBPS[index as usize % crate::BITRATES_KBPS.len()];
        // The selected cell may measure the Windows priming delay now, once, before a render.
        // The rest of the matrix opens without that cost.
        let result = if full { works_result(codec, rate, true) } else { works_result(codec, rate, false) };
        if result.0 {
            self.available.fetch_or(1 << index, std::sync::atomic::Ordering::Release);
        }
        if let Some(slot) = self.decoded.get(index as usize) {
            slot.store(result.1, std::sync::atomic::Ordering::Release);
            if let Some(time) = self.decode_ns.get(index as usize) {
                time.store(result.2.as_nanos() as u64, std::sync::atomic::Ordering::Release);
            }
        }
        if full {
            self.full.fetch_or(1 << index, std::sync::atomic::Ordering::Release);
        }
        self.known.fetch_or(1 << index, std::sync::atomic::Ordering::Release);
    }
}

fn mark_stage(codec: usize, bitrate: u32, stage: u8) {
    if PROBE.diag_selected.load(std::sync::atomic::Ordering::Acquire) == diag_key(codec, bitrate) {
        PROBE.diag_stage.store(stage, std::sync::atomic::Ordering::Release);
    }
}

fn mark_done(codec: usize, bitrate: u32) {
    let now = PROBE.clock.elapsed().as_nanos() as u64;
    if PROBE.diag_known_ns.load(std::sync::atomic::Ordering::Acquire) == DIAG_NONE {
        PROBE.diag_known_ns.store(now, std::sync::atomic::Ordering::Release);
    }
    mark_stage(codec, bitrate, STAGE_DONE);
    let _ = PROBE.diag_startup_ns.compare_exchange(0, now, std::sync::atomic::Ordering::AcqRel, std::sync::atomic::Ordering::Acquire);
}

pub(super) fn mark_opening(codec: usize, bitrate: u32) {
    if PROBE.diag_stage.load(std::sync::atomic::Ordering::Acquire) != STAGE_DONE {
        mark_stage(codec, bitrate, STAGE_OPENING);
    }
}

#[cfg(target_os = "windows")]
pub(super) fn mark_measuring(codec: usize, bitrate: u32) {
    if PROBE.diag_selected.load(std::sync::atomic::Ordering::Acquire) == diag_key(codec, bitrate)
        && PROBE.diag_stage.load(std::sync::atomic::Ordering::Acquire) == STAGE_OPENING
    {
        PROBE.diag_stage.store(STAGE_MEASURING, std::sync::atomic::Ordering::Release);
    }
}

pub(super) fn probe_report() -> Option<ProbeReport> {
    let key = PROBE.diag_selected.load(std::sync::atomic::Ordering::Acquire);
    if key == DIAG_NONE {
        return None;
    }
    let codec = (key >> 32) as usize;
    let bitrate = key as u32;
    let requested = PROBE.diag_requested_ns.load(std::sync::atomic::Ordering::Acquire);
    let known_ns = PROBE.diag_known_ns.load(std::sync::atomic::Ordering::Acquire);
    let now = PROBE.clock.elapsed().as_nanos() as u64;
    let known = known_ns != DIAG_NONE || known_cell(codec, bitrate);
    // A cell can be learned by the background pass before the service revisits the selection;
    // for the report that is already done.
    let stage = if known {
        ProbeStage::Done
    } else {
        match PROBE.diag_stage.load(std::sync::atomic::Ordering::Acquire) {
            STAGE_OPENING => ProbeStage::Opening,
            STAGE_MEASURING => ProbeStage::MeasuringDelay,
            STAGE_DONE => ProbeStage::Done,
            _ => ProbeStage::Queued,
        }
    };
    let startup = PROBE.diag_startup_ns.load(std::sync::atomic::Ordering::Acquire);
    let end = if known_ns != DIAG_NONE { known_ns } else { now };
    let at = cell(codec, bitrate) as usize;
    let decoded_frames = PROBE.decoded[at].load(std::sync::atomic::Ordering::Acquire);
    let decode_ms = PROBE.decode_ns[at].load(std::sync::atomic::Ordering::Acquire) as f64 / 1.0e6;
    Some(ProbeReport {
        codec,
        bitrate,
        known,
        elapsed_ms: end.saturating_sub(requested) as f64 / 1.0e6,
        stage,
        startup_ms: (startup != 0).then_some(startup as f64 / 1.0e6),
        decoded_frames,
        decode_ms,
    })
}

#[cfg(target_os = "linux")]
pub(super) fn aac_fdk_readback() -> u8 {
    aac_fdk::readback_state()
}

pub(super) fn known_cell(codec: usize, bitrate: u32) -> bool {
    known_bit(cell_bit(codec, bitrate))
}

pub(super) fn available_cell(codec: usize, bitrate: u32) -> bool {
    available_bit(cell_bit(codec, bitrate))
}

/// The probe's bit of a codec and rate: what `known_cell` and `available_cell` test.
pub(super) fn cell_bit(codec: usize, bitrate: u32) -> u32 {
    1 << cell(codec, bitrate)
}

pub(super) fn known_bit(bit: u32) -> bool {
    PROBE.known.load(std::sync::atomic::Ordering::Acquire) & bit != 0
}

pub(super) fn available_bit(bit: u32) -> bool {
    PROBE.available.load(std::sync::atomic::Ordering::Acquire) & bit != 0
}

/// The mask of a row with `rates` answered cells. The shift is only taken below the width of the
/// row, so the mask cannot overflow for any rate count up to (or past) that width.
const fn rate_mask(rates: usize) -> u8 {
    if rates < u8::BITS as usize {
        (1u8 << rates) - 1
    } else {
        u8::MAX
    }
}

/// A codec can only be struck through when the whole row has answered.
pub(super) fn all_rates_known(codec: usize) -> bool {
    known_rates(codec) == rate_mask(crate::BITRATES_KBPS.len())
}

pub(super) fn available_codec(codec: usize) -> bool {
    available_rates(codec) != 0
}

pub(super) fn known_rates(codec: usize) -> u8 {
    let known = PROBE.known.load(std::sync::atomic::Ordering::Acquire);
    (known >> (codec * crate::BITRATES_KBPS.len())) as u8
}

pub(super) fn available_rates(codec: usize) -> u8 {
    let available = PROBE.available.load(std::sync::atomic::Ordering::Acquire);
    (available >> (codec * crate::BITRATES_KBPS.len())) as u8
}

/// Wait (bounded) for the one cell a render needs. Unknown stays distinct from unavailable.
pub(super) fn wait_cell(codec: usize, bitrate: u32, deadline: Option<std::time::Instant>) -> bool {
    loop {
        if known_cell(codec, bitrate) {
            return true;
        }
        if let Some(deadline) = deadline {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return false;
            }
            std::thread::sleep(left.min(std::time::Duration::from_micros(100)));
        } else {
            std::thread::sleep(std::time::Duration::from_micros(100));
        }
    }
}

/// Open without measuring the Windows priming delay. The capability probe must not pay that
/// cost for eight rates; the real backend measures it once when the rate is first used.
fn open_probe(codec: usize, bitrate: u32) -> Option<Box<dyn Backend>> {
    #[cfg(target_os = "windows")]
    if codec == 3 {
        return Some(Box::new(aac_mf::Aac::probe(bitrate)?));
    }
    open(codec, bitrate)
}

/// Open a codec at a rate and push the module's 120 ms lead through it in 128-frame chunks,
/// exactly as the worker does. A cell that produces no decoded frame within that lead cannot
/// meet the module's latency and is not available.
pub(super) fn works_result(codec: usize, bitrate: u32, full: bool) -> (bool, u64, std::time::Duration) {
    let started = std::time::Instant::now();
    let mut decoded = 0;
    for _ in 0..3 {
        let (available, frames) = works_once_with(codec, bitrate, full);
        decoded = decoded.max(frames);
        if available {
            return (true, frames, started.elapsed());
        }
    }
    (false, decoded, started.elapsed())
}

#[cfg(test)]
pub(super) fn works(codec: usize, bitrate: u32) -> bool {
    works_result(codec, bitrate, false).0
}

fn works_once_with(codec: usize, bitrate: u32, full: bool) -> (bool, u64) {
    #[cfg(test)]
    if TRANSIENT_FAILURE.swap(false, std::sync::atomic::Ordering::Relaxed) {
        return (false, 0);
    }
    let opened = if full { open(codec, bitrate) } else { open_probe(codec, bitrate) };
    let Some(mut backend) = opened else {
        return (false, 0);
    };
    let input = vec![[0.01_f32, -0.01]; 128];
    let mut output = Vec::new();
    let mut decoded = 0_u64;
    for _ in 0..INPUT_LEAD / 128 {
        output.clear();
        if backend.feed(&input, &mut output).is_none() {
            return (false, decoded);
        }
        decoded += output.len() as u64;
        if decoded > 0 {
            return (true, decoded);
        }
    }
    (false, decoded)
}

#[cfg(test)]
pub(super) fn test_mark(codec: usize, bitrate: u32, available: bool) {
    let bit = 1 << cell(codec, bitrate);
    if available {
        PROBE.available.fetch_or(bit, std::sync::atomic::Ordering::Release);
    } else {
        PROBE.available.fetch_and(!bit, std::sync::atomic::Ordering::Release);
    }
    PROBE.known.fetch_or(bit, std::sync::atomic::Ordering::Release);
}

#[cfg(test)]
pub(super) fn test_unknown(codec: usize, bitrate: u32) {
    let bit = 1 << cell(codec, bitrate);
    PROBE.known.fetch_and(!bit, std::sync::atomic::Ordering::Release);
    PROBE.available.fetch_and(!bit, std::sync::atomic::Ordering::Release);
}

#[cfg(test)]
static TRANSIENT_FAILURE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);


#[cfg(any(test, feature = "test-codec"))]
static TEST_REFUSAL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
#[cfg(any(test, feature = "test-codec"))]
static TEST_OPENS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(any(test, feature = "test-codec"))]
static TEST_WINDOWS_SHAPE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(any(test, feature = "test-codec"))]
pub fn test_windows_shape(on: bool) {
    TEST_WINDOWS_SHAPE.store(on, std::sync::atomic::Ordering::Release);
}

/// Test-only codec shapes: 1 refuses by query (macOS-like), 2 refuses after a 100 ms open
/// (Windows-like), 3 accepts the first open and refuses the second after 100 ms.
#[cfg(any(test, feature = "test-codec"))]
pub fn test_refusal(mode: u8) {
    TEST_REFUSAL.store(mode, std::sync::atomic::Ordering::Release);
    TEST_OPENS.store(0, std::sync::atomic::Ordering::Release);
}

#[cfg(any(test, feature = "test-codec"))]
pub fn test_opens() -> u32 {
    TEST_OPENS.load(std::sync::atomic::Ordering::Acquire)
}

#[cfg(any(test, feature = "test-codec"))]
pub fn test_forget(codec: usize, bitrate: u32) {
    let bit = 1 << cell(codec, bitrate);
    PROBE.known.fetch_and(!bit, std::sync::atomic::Ordering::Release);
    PROBE.available.fetch_and(!bit, std::sync::atomic::Ordering::Release);
    PROBE.full.fetch_and(!bit, std::sync::atomic::Ordering::Release);
    PROBE.diag_selected.store(DIAG_NONE, std::sync::atomic::Ordering::Release);
    PROBE.diag_known_ns.store(DIAG_NONE, std::sync::atomic::Ordering::Release);
    PROBE.diag_stage.store(STAGE_QUEUED, std::sync::atomic::Ordering::Release);
}

#[cfg(any(test, feature = "test-codec"))]
struct TestBackend {
    produce_after: Option<usize>,
    seen: usize,
}

#[cfg(any(test, feature = "test-codec"))]
impl Backend for TestBackend {
    fn delay(&self) -> usize {
        0
    }
    fn feed(&mut self, input: &[Stereo], decoded: &mut Vec<Stereo>) -> Option<()> {
        self.seen += input.len();
        if self.produce_after.is_some_and(|after| self.seen >= after) {
            decoded.extend_from_slice(input);
        }
        Some(())
    }
}

#[cfg(any(test, feature = "test-codec"))]
fn test_open(codec: usize, bitrate: u32) -> Option<Option<Box<dyn Backend>>> {
    let mode = TEST_REFUSAL.load(std::sync::atomic::Ordering::Acquire);
    if mode == 0 || codec != 3 || crate::bitrate_index(bitrate) > 1 {
        return None;
    }
    let attempt = TEST_OPENS.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    match mode {
        1 => Some(None),
        2 => {
            std::thread::sleep(std::time::Duration::from_millis(100));
            Some(None)
        }
        3 => Some(Some(Box::new(TestBackend { produce_after: None, seen: 0 }))),
        4 => Some(Some(Box::new(TestBackend { produce_after: Some(20_000), seen: 0 }))),
        6 => Some(Some(Box::new(TestBackend { produce_after: Some(6_144), seen: 0 }))),
        7 => {
            std::thread::sleep(std::time::Duration::from_secs(6));
            Some(None)
        }
        _ if attempt == 0 => Some(Some(Box::new(TestBackend { produce_after: Some(0), seen: 0 }))),
        _ => Some(Some(Box::new(TestBackend { produce_after: None, seen: 0 }))),
    }
}

pub(super) fn open(codec: usize, bitrate: u32) -> Option<Box<dyn Backend>> {
    #[cfg(any(test, feature = "test-codec"))]
    if let Some(fake) = test_open(codec, bitrate) {
        return fake;
    }
    match codec {
        0 => Some(Box::new(opus::Opus::new(bitrate)?)),
        1 => Some(Box::new(vorbis::Vorbis::new(bitrate)?)),
        2 => Some(Box::new(mp3::Mp3::new(bitrate)?)),
        #[cfg(target_os = "macos")]
        3 => Some(Box::new(aac::Aac::new(bitrate)?)),
        #[cfg(target_os = "windows")]
        3 => Some(Box::new(aac_mf::Aac::new(bitrate)?)),
        #[cfg(target_os = "linux")]
        3 => Some(Box::new(aac_fdk::Aac::new(bitrate)?)),
        _ => None,
    }
}

pub(super) struct Pipeline {
    backend: Box<dyn Backend>,
    input: Resampler,
    output: Resampler,
    native_in: Vec<Stereo>,
    native_out: Vec<Stereo>,
    skip: usize,
}

impl Pipeline {
    pub(super) fn new(backend: Box<dyn Backend>, host_rate: f64) -> Self {
        let skip = backend.delay();
        Self {
            backend,
            input: Resampler::new(host_rate, f64::from(RATE)),
            output: Resampler::new(f64::from(RATE), host_rate),
            native_in: Vec::new(),
            native_out: Vec::new(),
            skip,
        }
    }

    pub(super) fn feed(&mut self, input: &[Stereo], output: &mut Vec<Stereo>) -> Option<()> {
        self.native_in.clear();
        self.native_out.clear();
        self.input.feed(input, &mut self.native_in);
        // Leave headroom for overs while keeping hostile float input inside native codec ranges.
        for frame in &mut self.native_in {
            *frame = frame.map(|sample| crate::finite(sample).clamp(-8.0, 8.0));
        }
        self.backend.feed(&self.native_in, &mut self.native_out)?;
        let skip = self.skip.min(self.native_out.len());
        self.skip -= skip;
        self.output.feed(&self.native_out[skip..], output);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transient_probe_failure_is_retried() {
        TRANSIENT_FAILURE.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(works(0, 128), "the first constructor failure must not hide Opus 128");
    }
}
