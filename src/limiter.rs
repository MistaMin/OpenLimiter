//! Look-ahead limiter engine.
//!
//! Written from two descriptions of behaviour only: the first clean-room package (parameters and
//! presets) and a published description of a comparable limiter (what the
//! controls do). No vendor code was read.
//!
//! Signal path per channel:
//! input gain -> phase invert -> soft clip -> look-ahead peak limiter (optional 5x
//! inter-sample peak detection) -> output gain -> dither -> alignment delay.
//!
//! What the manual fixes:
//! * The look-ahead delay is about 0.8 ms: 37, 39, 64 and 69 samples at 44.1, 48, 88.2 and 96 kHz.
//! * The top of the Threshold range is Off.
//! * Soft Clip works on the level after the input gain, per channel, and its top value is Off.
//! * With Auto Release on, the manual Release time is not used. The limiter recovers quickly
//!   from an occasional peak and slowly under sustained limiting.
//! * Gains at multiples of 6 dB are bit shifts, so below the threshold the path is bit-transparent.
//! * The meters always read inter-sample peaks, whatever Upsample says.
//!
//! The gain envelope is computed on a look-ahead window, so no sample above the ceiling gets
//! through. With Upsample the window holds inter-sample peaks, so the reconstructed waveform
//! stays under the ceiling too.
//!
//! Speed: a block runs in stretches of `CHUNK` frames, each stage over the whole stretch, with the
//! arithmetic of one frame at a time. The look-ahead window's maximum is kept in a monotonic
//! deque; while the window holds no peak above the ceiling and no NaN, the gain it asks for is 1
//! whatever its maximum, so the deque is left alone and rebuilt from the stored peaks, exactly as
//! pushing them one by one would have left it, when a frame needs its front again.

use crate::shared::Shared;
use std::sync::Arc;

const RING: usize = 8192; // power of two, larger than look-ahead + the interpolator
const RMASK: usize = RING - 1;
/// Frames per stretch of `process`: their peaks, gains and outputs sit on the stack.
const CHUNK: usize = 64;

/// The inter-sample interpolator: four points between each pair of samples (5x), each from
/// `TAPS` samples. It needs `ISP_DELAY` samples after the one it measures.
pub(crate) const TAPS: usize = 8;
pub(crate) const PHASES: usize = 4;
const ISP_DELAY: usize = 4;

/// Auto Release time constants at the Normal step, in milliseconds.
const AUTO_FAST_MS: f32 = 30.0;
const AUTO_SLOW_MS: f32 = 700.0;
/// How fast the slow stage sinks towards sustained reduction.
const AUTO_SINK_MS: f32 = 80.0;

/// Plain parameter values, already clamped to their ranges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub gain_l_db: f32,
    pub gain_r_db: f32,
    pub threshold_db: f32,  // above 0 = off
    pub soft_clip_db: f32,  // 24 = off
    pub release_step: i32,  // -3..3, only with auto release; negative = slower
    pub release_ms: f32,    // only without auto release
    pub auto_release: bool,
    pub output_db: f32,     // <= -120 = silence
    pub delay_l_ms: f32,
    pub delay_r_ms: f32,
    pub fine_l: u32,
    pub fine_r: u32,
    pub phase_l: bool,
    pub phase_r: bool,
    pub upsample: bool,
    pub link: bool,
    pub dither_bits: i32,   // 8..24 dither; 25 and above = off
    pub no_latency: bool,
}

#[derive(Clone)]
struct Chan {
    x: Vec<f32>,        // conditioned input history
    dq_idx: Vec<i64>,   // monotonic max deque over the look-ahead window
    dq_val: Vec<f32>,
    dq_head: u64,
    dq_tail: u64,
    delay: Vec<f32>,    // alignment delay ring
    recent_out: [f32; TAPS],
    env: f32,
    slow: f32,
    rng: u32,
    /// Every peak pushed, by its index: what a rebuild of the deque replays.
    pk: Vec<f32>,
    /// The deque holds every push so far (false: it is behind, see `dq_rebuild`).
    dq_live: bool,
    /// The first index pushed since the last reset or change of look-ahead (None: none yet).
    run_start: Option<i64>,
    /// From this index on, everything pushed before that reset or change has left the deque.
    settled_from: i64,
    /// The last and the largest index pushed, the last one above the ceiling and the last NaN.
    last_k: i64,
    max_k: i64,
    last_over: i64,
    last_nan: i64,
}

impl Chan {
    /// Clears the deque and its bookkeeping: as after a reset, nothing pushed.
    fn clear_window(&mut self) {
        self.dq_head = 0;
        self.dq_tail = 0;
        self.dq_live = true;
        self.run_start = None;
        self.settled_from = i64::MIN;
        self.last_k = i64::MIN;
        self.max_k = i64::MIN;
        self.last_over = i64::MIN;
        self.last_nan = i64::MIN;
    }

    /// The lowest index of the window that ends at `k` (the deque holds nothing older).
    fn lower(&self, k: i64, lookahead: i64) -> i64 {
        (k - lookahead).max(self.run_start.unwrap_or(k))
    }

    /// Brings a deque that is behind up to the last push. Only while settled (see `push`): the
    /// deque is then what pushing the window's peaks one by one into an empty deque leaves.
    fn dq_rebuild(&mut self, lookahead: i64) {
        if self.dq_live {
            return;
        }
        self.dq_head = 0;
        self.dq_tail = 0;
        if self.last_k != i64::MIN {
            for i in self.lower(self.last_k, lookahead)..=self.last_k {
                Limiter::push_peak(self, i, self.pk[i as usize & RMASK], lookahead);
            }
        }
        self.dq_live = true;
    }
}

pub struct Limiter {
    sr: f32,
    s: Settings,
    chans: [Chan; 2],
    kernel: [[f32; TAPS]; PHASES],
    delay_mask: usize,
    counter: u64,
    lookahead: usize,
    peak_delay: usize,
    delay_samples: [usize; 2],
    limiting: bool,
    ceil: f32,
    soft_clip: Option<f32>,
    out_lin: f32,
    in_gain: [f32; 2],
    sign: [f32; 2],
    release: Release,
    /// Meters and history for the editor. `None` in tests and headless use.
    shared: Option<Arc<Shared>>,
    /// The lowest gain of the last block (1 = no reduction).
    block_gain: f32,
}

/// Release coefficients per sample.
#[derive(Clone, Copy)]
struct Release {
    auto: bool,
    manual: f32,
    fast: f32,
    slow: f32,
    sink: f32,
}

/// One step of the gain envelope towards the gain `req` the window asks for. Takes and
/// returns `(env, slow)`. `env` never exceeds `req`, which is what keeps the ceiling.
fn step_env(r: &Release, env: f32, slow: f32, req: f32) -> (f32, f32) {
    if !r.auto {
        return (if req < env { req } else { req + (env - req) * r.manual }, slow);
    }
    // Two stages. The slow one sinks only under sustained reduction and recovers slowly;
    // the fast one recovers quickly, but only as far as the slow one allows. An isolated
    // peak barely moves the slow stage, so it is forgotten at once.
    let slow = req + (slow - req) * if req < slow { r.sink } else { r.slow };
    let target = req.min(slow);
    (if target < env { target } else { target + (env - target) * r.fast }, slow)
}


/// Decibels to a linear factor. A multiple of 6 dB is a bit shift (an exact power of two),
/// which keeps the path bit-transparent at those settings.
pub fn db_to_lin(db: f32) -> f32 {
    if db <= -120.0 {
        return 0.0;
    }
    let shifts = db / 6.0;
    if (shifts - shifts.round()).abs() < 1e-4 {
        2f32.powi(shifts.round() as i32)
    } else {
        10f32.powf(db / 20.0)
    }
}

/// The look-ahead delay in samples: the manual's figures, and 0.8 ms at other rates.
pub fn lookahead_samples(sample_rate: f32) -> usize {
    match sample_rate.round() as u32 {
        44_100 => 37,
        48_000 => 39,
        88_200 => 64,
        96_000 => 69,
        _ => (0.0008 * sample_rate).round().max(ISP_DELAY as f32 + 1.0) as usize,
    }
}

fn coef(ms: f32, sample_rate: f32) -> f32 {
    (-1.0 / (ms.max(0.01) * 0.001 * sample_rate)).exp()
}

fn bessel_i0(x: f32) -> f32 {
    let (mut sum, mut term) = (1.0f32, 1.0f32);
    for n in 1..20 {
        term *= (x / (2.0 * n as f32)).powi(2);
        sum += term;
    }
    sum
}

/// Kaiser-windowed sinc, one row per point between two samples.
pub(crate) fn make_kernel() -> [[f32; TAPS]; PHASES] {
    let mut k = [[0.0f32; TAPS]; PHASES];
    let beta = 6.0f32;
    for (p, row) in k.iter_mut().enumerate() {
        let frac = (p + 1) as f32 / (PHASES + 1) as f32;
        for (j, tap) in row.iter_mut().enumerate() {
            let t = j as f32 - (TAPS / 2 - 1) as f32 - frac;
            let sinc = if t.abs() < 1e-6 { 1.0 } else { (std::f32::consts::PI * t).sin() / (std::f32::consts::PI * t) };
            let span = (t / (TAPS / 2) as f32).clamp(-1.0, 1.0);
            *tap = sinc * bessel_i0(beta * (1.0 - span * span).sqrt()) / bessel_i0(beta);
        }
        let sum: f32 = row.iter().sum();
        row.iter_mut().for_each(|t| *t /= sum);
    }
    k
}

/// The peak around the sample `ISP_DELAY` before the newest of `window`: the sample itself
/// and the four points between it and the next. `window` is oldest first.
pub(crate) fn true_peak(kernel: &[[f32; TAPS]; PHASES], window: &[f32; TAPS]) -> f32 {
    let mut pk = window[TAPS / 2 - 1].abs();
    for row in kernel {
        let mut v = 0.0f32;
        for (h, x) in row.iter().zip(window) {
            v += h * x;
        }
        pk = pk.max(v.abs());
    }
    pk
}


/// `true_peak` of every window of `x`: `out[i]` is the peak of `x[i..i + TAPS]` (oldest first),
/// for `i` below `out.len()` and `x.len() - TAPS + 1`.
pub(crate) fn true_peaks(kernel: &[[f32; TAPS]; PHASES], x: &[f32], out: &mut [f32]) {
    let n = out.len().min(x.len().saturating_sub(TAPS - 1));
    #[cfg(target_arch = "aarch64")]
    // SAFETY: NEON is part of every aarch64 target Rust builds for; the kernel reads only
    // `x[..n + TAPS - 1]` and writes only `out[..n]`.
    let done = unsafe { simd::true_peaks4(kernel, &x[..n + TAPS - 1], &mut out[..n]) };
    #[cfg(not(target_arch = "aarch64"))]
    let done = 0;
    for (i, o) in out.iter_mut().enumerate().take(n).skip(done) {
        *o = true_peak(kernel, &std::array::from_fn(|j| x[i + j]));
    }
}

/// Four frames at a time on aarch64, one frame per lane: the same products added in the same
/// order as `true_peak` (a multiply, then an add: never a fused multiply-add), and the same
/// maxima in the same order.
#[cfg(target_arch = "aarch64")]
mod simd {
    use super::{PHASES, TAPS};
    use std::arch::aarch64::*;

    /// Writes `out[..k]` for the largest multiple of four `k` within `out.len()`; returns `k`.
    /// `x` holds at least `out.len() + TAPS - 1` samples.
    #[target_feature(enable = "neon")]
    pub(super) unsafe fn true_peaks4(kernel: &[[f32; TAPS]; PHASES], x: &[f32], out: &mut [f32]) -> usize {
        let k = (out.len().min(x.len().saturating_sub(TAPS - 1))) / 4 * 4;
        let lo: [float32x4_t; PHASES] = std::array::from_fn(|p| vld1q_f32(kernel[p].as_ptr()));
        let hi: [float32x4_t; PHASES] = std::array::from_fn(|p| vld1q_f32(kernel[p].as_ptr().add(4)));
        let (xp, op) = (x.as_ptr(), out.as_mut_ptr());
        let mut i = 0;
        while i < k {
            // w[j]: tap j of the windows of frames i..i + 4.
            let w: [float32x4_t; TAPS] = std::array::from_fn(|j| vld1q_f32(xp.add(i + j)));
            let mut pk = vabsq_f32(w[TAPS / 2 - 1]);
            for p in 0..PHASES {
                let mut v = vmulq_laneq_f32::<0>(w[0], lo[p]);
                v = vaddq_f32(v, vmulq_laneq_f32::<1>(w[1], lo[p]));
                v = vaddq_f32(v, vmulq_laneq_f32::<2>(w[2], lo[p]));
                v = vaddq_f32(v, vmulq_laneq_f32::<3>(w[3], lo[p]));
                v = vaddq_f32(v, vmulq_laneq_f32::<0>(w[4], hi[p]));
                v = vaddq_f32(v, vmulq_laneq_f32::<1>(w[5], hi[p]));
                v = vaddq_f32(v, vmulq_laneq_f32::<2>(w[6], hi[p]));
                v = vaddq_f32(v, vmulq_laneq_f32::<3>(w[7], hi[p]));
                pk = vmaxnmq_f32(pk, vabsq_f32(v));
            }
            vst1q_f32(op.add(i), pk);
            i += 4;
        }
        k
    }

    /// The largest of `v` and of 0 (NaN is passed over, as `f32::max` does).
    #[target_feature(enable = "neon")]
    pub(crate) unsafe fn max_abs_or_zero(v: &[f32]) -> f32 {
        let mut acc = vdupq_n_f32(0.0);
        let (chunks, rest) = v.as_chunks::<4>();
        for c in chunks {
            acc = vmaxnmq_f32(acc, vabsq_f32(vld1q_f32(c.as_ptr())));
        }
        rest.iter().fold(vmaxnmvq_f32(acc), |m, x| m.max(x.abs()))
    }
}

/// The largest absolute value of `v`, or 0 (NaN is passed over, as `f32::max` does).
#[cfg(target_arch = "aarch64")]
pub(crate) fn max_abs(v: &[f32]) -> f32 {
    // SAFETY: NEON is part of every aarch64 target Rust builds for.
    unsafe { simd::max_abs_or_zero(v) }
}

/// The largest absolute value of `v`, or 0 (NaN is passed over, as `f32::max` does).
#[cfg(not(target_arch = "aarch64"))]
pub(crate) fn max_abs(v: &[f32]) -> f32 {
    v.iter().fold(0.0f32, |m, x| m.max(x.abs()))
}

/// Writes `src` into the power-of-two ring `ring` from position `pos` on, wrapping.
fn ring_write(ring: &mut [f32], pos: usize, src: &[f32]) {
    let pos = pos & (ring.len() - 1);
    let first = src.len().min(ring.len() - pos);
    ring[pos..pos + first].copy_from_slice(&src[..first]);
    ring[..src.len() - first].copy_from_slice(&src[first..]);
}

/// Reads `dst.len()` values of the power-of-two ring `ring` from position `pos` on, wrapping.
fn ring_read(ring: &[f32], pos: usize, dst: &mut [f32]) {
    let pos = pos & (ring.len() - 1);
    let first = dst.len().min(ring.len() - pos);
    let n = dst.len();
    dst[..first].copy_from_slice(&ring[pos..pos + first]);
    dst[first..].copy_from_slice(&ring[..n - first]);
}

/// The maximum of the peaks in each frame's look-ahead window `[max(k - la, start), k]`, for the
/// frames `k = s, s + 1, ...` (`out.len()` of them, `start <= s`), from the ring `pk`. Each
/// window is cut at the first frame `t` of a stretch no longer than a window: a running maximum
/// back from `t - 1`, and one forward from `t`. Exact for every window that holds no NaN: the
/// peaks are absolute values (never -0), so the maximum of a set does not depend on how it is
/// taken, and +0, where each running maximum starts, is no larger than any of them.
fn window_maxima(pk: &[f32], s: i64, la: i64, start: i64, out: &mut [f32]) {
    let at = |i: i64| pk[i as usize & RMASK];
    let end = s + out.len() as i64;
    let mut t = s;
    while t < end {
        let u = (t + la + 1).min(end);
        let lo = (t - la).max(start);
        // before[j - lo]: the maximum of [j, t - 1], for the lower ends j of the stretch's windows.
        let mut before = [0.0f32; CHUNK];
        let mut m = 0.0f32;
        for j in (lo..t).rev() {
            m = m.max(at(j));
            if j - lo < CHUNK as i64 {
                before[(j - lo) as usize] = m;
            }
        }
        let mut after = 0.0f32;
        for k in t..u {
            after = after.max(at(k));
            let low = (k - la).max(start);
            let left = if low < t { before[(low - lo) as usize] } else { 0.0 };
            out[(k - s) as usize] = left.max(after);
        }
        t = u;
    }
}

impl Limiter {
    /// Allocates everything. Call from `prepare`, never from the audio path.
    pub fn new(sample_rate: f32, s: Settings, shared: Option<Arc<Shared>>) -> Self {
        let max_delay = (0.3 * sample_rate).ceil() as usize + 128;
        let delay_len = max_delay.next_power_of_two();
        let chan = || Chan {
            x: vec![0.0; RING],
            dq_idx: vec![0; RING],
            dq_val: vec![0.0; RING],
            dq_head: 0,
            dq_tail: 0,
            delay: vec![0.0; delay_len],
            recent_out: [0.0; TAPS],
            env: 1.0,
            slow: 1.0,
            rng: 0x1234_5678,
            pk: vec![0.0; RING],
            dq_live: true,
            run_start: None,
            settled_from: i64::MIN,
            last_k: i64::MIN,
            max_k: i64::MIN,
            last_over: i64::MIN,
            last_nan: i64::MIN,
        };
        let mut l = Self {
            sr: sample_rate,
            s,
            chans: [chan(), chan()],
            kernel: make_kernel(),
            delay_mask: delay_len - 1,
            counter: 0,
            lookahead: 0,
            peak_delay: 0,
            delay_samples: [0; 2],
            limiting: true,
            ceil: 1.0,
            soft_clip: None,
            out_lin: 1.0,
            in_gain: [1.0; 2],
            sign: [1.0; 2],
            release: Release { auto: true, manual: 0.0, fast: 0.0, slow: 0.0, sink: 0.0 },
            shared,
            block_gain: 1.0,
        };
        l.set_settings(s);
        l
    }

    /// Clears histories and state, keeps the settings. No allocation.
    pub fn reset(&mut self) {
        for c in &mut self.chans {
            c.x.fill(0.0);
            c.delay.fill(0.0);
            c.recent_out = [0.0; TAPS];
            c.clear_window();
            c.env = 1.0;
            c.slow = 1.0;
        }
        self.counter = 0;
    }

    /// Recomputes derived values. No allocation.
    pub fn set_settings(&mut self, s: Settings) {
        let (old_peak_delay, old_lookahead, old_ceil) = (self.peak_delay, self.lookahead, self.ceil);
        self.s = s;
        // The total look-ahead delay is the same with and without Upsample: the interpolator's
        // own delay comes out of it.
        self.peak_delay = if s.upsample && !s.no_latency { ISP_DELAY } else { 0 };
        self.lookahead = if s.no_latency { 0 } else { lookahead_samples(self.sr).saturating_sub(self.peak_delay) };
        self.limiting = s.threshold_db <= 0.05;
        self.ceil = 10f32.powf(s.threshold_db.min(0.0) / 20.0);
        self.soft_clip = (s.soft_clip_db < 24.0).then(|| 10f32.powf(s.soft_clip_db / 20.0));
        self.out_lin = db_to_lin(s.output_db);
        self.in_gain = [db_to_lin(s.gain_l_db), db_to_lin(s.gain_r_db)];
        self.sign = [if s.phase_l { -1.0 } else { 1.0 }, if s.phase_r { -1.0 } else { 1.0 }];
        let max_delay = self.delay_mask;
        self.delay_samples = [
            ((s.delay_l_ms * 0.001 * self.sr).round() as usize + s.fine_l as usize).min(max_delay),
            ((s.delay_r_ms * 0.001 * self.sr).round() as usize + s.fine_r as usize).min(max_delay),
        ];
        // Release. The Slow/Fast step scales both auto stages (negative = slower).
        let step = 2f32.powf(-0.5 * s.release_step as f32);
        self.release = Release {
            auto: s.auto_release,
            manual: coef(s.release_ms, self.sr),
            fast: coef(AUTO_FAST_MS * step, self.sr),
            slow: coef(AUTO_SLOW_MS * step, self.sr),
            sink: coef(AUTO_SINK_MS, self.sr),
        };
        if (self.peak_delay, self.lookahead) != (old_peak_delay, old_lookahead) {
            // The frames' indices or the window's length change: the deque is brought up to date
            // under the old look-ahead, then followed push by push until all it holds now has left.
            let la = self.lookahead as i64;
            for c in &mut self.chans {
                c.dq_rebuild(old_lookahead as i64);
                if c.max_k != i64::MIN {
                    c.settled_from = c.settled_from.max(c.max_k + la + 1);
                }
                c.run_start = None;
            }
        }
        if self.ceil.to_bits() != old_ceil.to_bits() {
            // The window's peaks were held against the old ceiling: count them all as above it.
            for c in &mut self.chans {
                c.last_over = c.last_over.max(c.last_k);
            }
        }
    }

    /// Samples between input and output: the look-ahead delay plus the longer alignment delay.
    pub fn latency(&self) -> usize {
        self.lookahead + self.peak_delay + self.delay_samples[0].max(self.delay_samples[1])
    }

    fn next_random(c: &mut Chan) -> f32 {
        let mut v = c.rng;
        v ^= v << 13;
        v ^= v >> 17;
        v ^= v << 5;
        c.rng = v;
        (v >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    fn push_peak(chan: &mut Chan, k: i64, pk: f32, lookahead: i64) {
        while chan.dq_tail > chan.dq_head && chan.dq_val[((chan.dq_tail - 1) as usize) & RMASK] <= pk {
            chan.dq_tail -= 1;
        }
        let slot = (chan.dq_tail as usize) & RMASK;
        chan.dq_idx[slot] = k;
        chan.dq_val[slot] = pk;
        chan.dq_tail += 1;
        while chan.dq_tail > chan.dq_head && chan.dq_idx[(chan.dq_head as usize) & RMASK] < k - lookahead {
            chan.dq_head += 1;
        }
    }

    /// Takes the peak of frame `k` (already in `chan.pk`) into the look-ahead window; returns the
    /// gain the window asks for when `want` (limiting, with an output frame), else 1. `None`:
    /// the window holds a peak above the ceiling and no NaN, and the caller takes its maximum
    /// (`window_maxima`).
    ///
    /// Settled (`k >= settled_from`): the deque holds only pushes since `run_start`, so it is
    /// the window's strict suffix maxima and its front is the window's maximum, or a NaN in it.
    /// With no NaN in the window that front is the plain maximum of the window's peaks, so the
    /// deque may fall behind; `dq_rebuild` replays the window when a NaN needs it again.
    #[inline]
    fn push(chan: &mut Chan, k: i64, pk: f32, lookahead: i64, ceil: f32, want: bool) -> Option<f32> {
        if pk > ceil {
            chan.last_over = k;
        }
        if pk.is_nan() {
            chan.last_nan = k;
        }
        chan.last_k = k;
        chan.max_k = chan.max_k.max(k);
        let lower = chan.lower(k, lookahead);
        let clean = k >= chan.settled_from && chan.last_nan < lower;
        if chan.dq_live {
            Self::push_peak(chan, k, pk, lookahead);
            if clean {
                chan.dq_live = false;
            }
        }
        if !want || (clean && chan.last_over < lower) {
            return Some(1.0);
        }
        if clean {
            return None;
        }
        chan.dq_rebuild(lookahead);
        let mw = chan.dq_val[(chan.dq_head as usize) & RMASK];
        Some(if mw > ceil { ceil / mw } else { 1.0 })
    }

    /// Dither and requantisation to `q` steps per unit (the output stage's word length).
    /// `q` is a power of two, so multiplying by `inv_q` is the division by `q`, bit for bit.
    fn dither(&mut self, c: usize, y: f32, q: f32, inv_q: f32, top: f32) -> f32 {
        let r1 = Self::next_random(&mut self.chans[c]);
        let r2 = Self::next_random(&mut self.chans[c]);
        let v = (y * q + 0.5 + (r1 - r2)).floor() * inv_q;
        v.clamp(-1.0, top)
    }

    /// Whether the envelope rests at gain 1 so that a step towards a request of 1 changes no bit
    /// (it adds (1 - 1) * coefficient = +0): env, and with Auto Release the slow stage, at 1, and
    /// when linked both channels alike (a linked step writes the first one's state to both).
    fn at_rest(&self, nch: usize, linked: bool) -> bool {
        let auto = self.release.auto;
        let one = |c: &Chan| c.env == 1.0 && (!auto || c.slow == 1.0);
        let [a, b] = &self.chans;
        if linked {
            one(a) && a.env.to_bits() == b.env.to_bits() && a.slow.to_bits() == b.slow.to_bits()
        } else {
            one(a) && (nch < 2 || one(b))
        }
    }

    /// Processes one block in place. `right` is `None` for mono.
    pub fn process(&mut self, left: &mut [f32], mut right: Option<&mut [f32]>) {
        self.block_gain = 1.0;
        let mut clipped = false;
        let n = left.len();
        let mut start = 0;
        while start < n {
            let m = (n - start).min(CHUNK);
            let r = right.as_deref_mut().map(|r| &mut r[start..start + m]);
            clipped |= self.run(&mut left[start..start + m], r);
            start += m;
        }
        if clipped {
            if let Some(shared) = &self.shared {
                shared.mark_soft_clip();
            }
        }
    }

    /// One stretch of at most `CHUNK` frames, each stage over all of them; true when Soft Clip
    /// clipped.
    fn run(&mut self, left: &mut [f32], right: Option<&mut [f32]>) -> bool {
        let m = left.len().min(CHUNK);
        let nch = if right.is_some() { 2 } else { 1 };
        let p = self.peak_delay;
        let la = self.lookahead;
        let lat = (la + p) as u64;
        let g0 = self.counter;
        let mut clipped = false;

        // 1) Input gain, phase and soft clip into the history. The peak each frame puts into
        //    the look-ahead window: the inter-sample peak around the frame ISP_DELAY back with
        //    Upsample, the frame's own level without. The gain the window then asks for.
        let mut req = [[1.0f32; CHUNK]; 2];
        let (knee, ceil, limiting) = (self.soft_clip, self.ceil, self.limiting);
        for (c, req) in req.iter_mut().enumerate().take(nch) {
            let input: &[f32] = if c == 0 { left } else { right.as_deref().unwrap_or(&[]) };
            let (gain, sign) = (self.in_gain[c], self.sign[c]);
            let mut v = [0.0f32; CHUNK];
            let mut pk = [0.0f32; CHUNK];
            for ((v, pk), &raw) in v.iter_mut().zip(pk.iter_mut()).zip(&input[..m]) {
                let mut x = raw * gain * sign;
                if let Some(knee) = knee {
                    if x.abs() > knee {
                        // Saturates towards 6 dB above the Soft Clip level.
                        let over = knee + knee * ((x.abs() - knee) / knee).tanh();
                        x = if x < 0.0 { -over } else { over };
                        clipped = true;
                    }
                }
                *v = x;
                *pk = x.abs();
            }
            let chan = &mut self.chans[c];
            if p == ISP_DELAY {
                let mut window = [0.0f32; CHUNK + TAPS - 1];
                for (j, w) in window[..TAPS - 1].iter_mut().enumerate() {
                    *w = chan.x[(g0 as usize + j).wrapping_sub(TAPS - 1) & RMASK];
                }
                window[TAPS - 1..TAPS - 1 + m].copy_from_slice(&v[..m]);
                true_peaks(&self.kernel, &window[..m + TAPS - 1], &mut pk[..m]);
            }
            ring_write(&mut chan.x, g0 as usize, &v[..m]);
            // The frames with a peak index (k = g - p >= 0) take their peaks into the window.
            let first = (p as u64).saturating_sub(g0).min(m as u64) as usize;
            if first < m {
                let k0 = (g0 + first as u64) as i64 - p as i64;
                let start = *chan.run_start.get_or_insert(k0);
                ring_write(&mut chan.pk, k0 as usize, &pk[first..m]);
                // No peak of the stretch above the ceiling or NaN, and the window clean and
                // settled at its first frame (its lower end only rises): `push` would ask 1 for
                // every frame (as `req` holds) and change only the last and largest index.
                let lower0 = chan.lower(k0, la as i64);
                if !chan.dq_live
                    && k0 >= chan.settled_from
                    && chan.last_nan < lower0
                    && chan.last_over < lower0
                    && pk[first..m].iter().fold(true, |all, &v| all & (v <= ceil))
                {
                    let k_last = (g0 + m as u64 - 1) as i64 - p as i64;
                    chan.last_k = k_last;
                    chan.max_k = chan.max_k.max(k_last);
                    continue;
                }
                let mut wmax = [0.0f32; CHUNK];
                let mut have_wmax = false;
                for (i, req) in req.iter_mut().enumerate().take(m).skip(first) {
                    let g = g0 + i as u64;
                    let k = g as i64 - p as i64;
                    *req = match Self::push(chan, k, pk[i], la as i64, ceil, limiting && g >= lat) {
                        Some(r) => r,
                        None => {
                            if !have_wmax {
                                window_maxima(&chan.pk, k0, la as i64, start, &mut wmax[first..m]);
                                have_wmax = true;
                            }
                            let mw = wmax[i];
                            if mw > ceil { ceil / mw } else { 1.0 }
                        }
                    };
                }
            }
        }

        // 2) The gain envelope, and the gain applied to output frame t = g - lat.
        let mut y = [[0.0f32; CHUNK]; 2];
        let linked = nch == 2 && self.s.link;
        let ones = req.iter().take(nch).all(|r| r[..m].iter().all(|&r| r == 1.0));
        if g0 >= lat && ones && self.at_rest(nch, linked) {
            // The gain stays exactly 1 and x * 1 is x (no history value is a signalling NaN:
            // each is the result of a multiply).
            for (c, y) in y.iter_mut().enumerate().take(nch) {
                ring_read(&self.chans[c].x, (g0 - lat) as usize, &mut y[..m]);
            }
        } else {
            let rel = self.release;
            for i in 0..m {
                let g = g0 + i as u64;
                if g < lat {
                    continue;
                }
                let t = (g - lat) as usize & RMASK;
                if linked {
                    let (env, slow) = step_env(&rel, self.chans[0].env, self.chans[0].slow, req[0][i].min(req[1][i]));
                    for chan in &mut self.chans {
                        chan.env = env;
                        chan.slow = slow;
                    }
                } else {
                    for (chan, req) in self.chans.iter_mut().take(nch).zip(&req) {
                        (chan.env, chan.slow) = step_env(&rel, chan.env, chan.slow, req[i]);
                    }
                }
                for (y, chan) in y.iter_mut().zip(&self.chans).take(nch) {
                    y[i] = chan.x[t] * chan.env;
                    self.block_gain = self.block_gain.min(chan.env);
                }
            }
        }

        // 3) Output gain, dither (only for frames with output) and the alignment delay.
        let dither = (8..=24).contains(&self.s.dither_bits);
        let q = if dither { 2f32.powi(self.s.dither_bits - 1) } else { 1.0 };
        let (inv_q, top) = (1.0 / q, (q - 1.0) / q);
        let first = (lat.saturating_sub(g0) as usize).min(m);
        let mut out = [[0.0f32; CHUNK]; 2];
        for (c, (y, out)) in y.iter_mut().zip(out.iter_mut()).enumerate().take(nch) {
            let v = &mut y[..m];
            v[..first].fill(0.0);
            let out_lin = self.out_lin;
            v[first..].iter_mut().for_each(|v| *v *= out_lin);
            if dither {
                for v in &mut v[first..] {
                    *v = self.dither(c, *v, q, inv_q, top);
                }
            }
            let ds = self.delay_samples[c];
            let chan = &mut self.chans[c];
            if ds == 0 {
                ring_write(&mut chan.delay, g0 as usize, v);
                out[..m].copy_from_slice(v);
            } else {
                let dm = self.delay_mask;
                for (i, (o, &v)) in out.iter_mut().zip(v.iter()).enumerate() {
                    let g = g0 as usize + i;
                    chan.delay[g & dm] = v;
                    *o = chan.delay[g.wrapping_sub(ds) & dm];
                }
            }
        }
        self.counter += m as u64;
        left[..m].copy_from_slice(&out[0][..m]);
        if let Some(r) = right {
            r[..m].copy_from_slice(&out[1][..m]);
        }
        clipped
    }

    /// The deepest reduction of the last block, in dB (positive).
    pub fn reduction_db(&self) -> f32 {
        -20.0 * self.block_gain.max(1e-6).log10()
    }
}
