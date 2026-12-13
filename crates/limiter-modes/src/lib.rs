//! Table-driven maximizer modes and character limiter types (sources D and E of
//! `spec/MASTER_BRIEF.md`, build-order step 7).
//!
//! One look-ahead limiter with thirteen styles: ten modes whose latency, attack and
//! release follow SPEC_LIMITERS.md sections 21, 30 and 39, and three character types from
//! the params table of source E. The spec gives tables, not algorithms; the internal
//! method below is this crate's own design:
//!
//! 1. The input is raised by the channel gain, the drive and the style's gain offset.
//! 2. A detector turns each sample (or, with the true-peak switch, the 4x interpolated
//!    signal around it) into the reduction in dB needed to stay under the limit.
//! 3. A sliding maximum holds that reduction over the look-ahead window plus a short hold.
//! 4. Two followers track the held reduction: a fast one and a slow one (exponential in
//!    dB, optionally with a hold). The reduction is a fixed mix of the two; the mix and the
//!    time constants come from the style and the character value (`tables::timing`).
//! 5. Two moving averages in series (a triangular window as long as the look-ahead) turn
//!    the step into a ramp that ends when the peak arrives.
//! 6. The delayed audio is multiplied by the gain, then clamped at the limit, so the
//!    sample-peak ceiling holds in every state, including while settings change.
//!
//! Nothing in `process`, `set_param` or `reset` allocates, locks or panics.

#![deny(unsafe_code)]

/// `log10` and `exp` that give the same bits on every platform (a copy of the file the other
/// dynamics crates carry). The two conversions made per sample use them; `configure` keeps
/// the system's functions, so every setting-derived value is what it was.
pub mod dmath;
pub mod tables;

use olm_api::{Kind, Meters, Module, ParamDesc};
use tables::{timing, STYLES, STYLE_COUNT, STYLE_LABELS};

pub const P_STYLE: usize = 0;
pub const P_CHARACTER: usize = 1;
pub const P_LEARN_TARGET: usize = 2;
pub const P_LEARN_LOUDNESS: usize = 3;
pub const P_DRIVE: usize = 4;
pub const P_CEILING: usize = 5;
pub const P_TRUE_PEAK: usize = 6;
pub const P_STEREO_LINK: usize = 7;
pub const P_INPUT_LINKED: usize = 8;
pub const P_INPUT_GAIN: usize = 9;
pub const P_INPUT_GAIN_LEFT: usize = 10;
pub const P_INPUT_GAIN_RIGHT: usize = 11;
pub const P_OUTPUT_LINKED: usize = 12;
pub const P_OUTPUT_GAIN: usize = 13;
pub const P_OUTPUT_GAIN_LEFT: usize = 14;
pub const P_OUTPUT_GAIN_RIGHT: usize = 15;
pub const P_UNITY_GAIN: usize = 16;
const PARAM_COUNT: usize = 17;

/// The "nothing learned yet" value of the learn-loudness parameter.
pub const LEARN_IDLE: f32 = -70.0;

/// The settle time is this many times the longest follower time constant in use. The slow and
/// fast followers recover exponentially in dB, so the reset waits for that decay; 15 time
/// constants leave a 40 dB residual below the bound.
pub const SETTLE_FACTOR: f32 = 15.0;
/// Extra time for the look-ahead ramp, the follower hold and the smoothing averages, seconds.
pub const SETTLE_MARGIN_S: f32 = 0.005;
/// The largest change the settle may make to the output of the signal after it: 1e-6 of full
/// scale (-120 dBFS).
pub const SETTLE_BOUND: f32 = 1.0e-6;

static PARAMS: [ParamDesc; PARAM_COUNT] = [
    ParamDesc::choice("style", "Style", &STYLE_LABELS, 0),
    ParamDesc::new("character", "Character", 0.0, 10.0, 2.0, Kind::Plain),
    ParamDesc::new("learnTarget", "Learn Target (LUFS)", -32.0, -1.0, -11.0, Kind::Plain),
    ParamDesc::new("learnLoudness", "Learn: Measured Loudness (LUFS)", LEARN_IDLE, 0.0, LEARN_IDLE, Kind::Plain),
    ParamDesc::new("drive", "Drive", 0.0, 20.0, 0.0, Kind::Db),
    ParamDesc::new("ceiling", "Ceiling", -20.0, 0.0, 0.0, Kind::Db),
    ParamDesc::toggle("truePeak", "True Peak Ceiling", false),
    ParamDesc::new("stereoLink", "Stereo Link", 0.0, 100.0, 100.0, Kind::Percent),
    ParamDesc::toggle("inputLinked", "Input Gains Linked", true),
    ParamDesc::new("inputGain", "Input Gain", -144.0, 10.0, 0.0, Kind::Db),
    ParamDesc::new("inputGainLeft", "Input Gain Left", -144.0, 10.0, 0.0, Kind::Db),
    ParamDesc::new("inputGainRight", "Input Gain Right", -144.0, 10.0, 0.0, Kind::Db),
    ParamDesc::toggle("outputLinked", "Output Gains Linked", true),
    ParamDesc::new("outputGain", "Output Gain", -144.0, 10.0, 0.0, Kind::Db),
    ParamDesc::new("outputGainLeft", "Output Gain Left", -144.0, 10.0, 0.0, Kind::Db),
    ParamDesc::new("outputGainRight", "Output Gain Right", -144.0, 10.0, 0.0, Kind::Db),
    ParamDesc::toggle("unityGain", "Unity Gain", false),
];

/// Drive that "learn" sets from a measured integrated loudness of the input.
///
/// SPEC_LIMITERS.md sections 55 to 55.5 (measurements/learn_gain/learn2.json, learn3.json,
/// learn4_repeat.json): drive = target minus loudness, limited to 0..+20 dB; a needed gain
/// of 0.38 dB gave 0.00 and 0.53 dB was applied in full, so the switch point here is 0.45.
pub fn learned_drive(target_lufs: f32, loudness_lufs: f32) -> f32 {
    let need = target_lufs - loudness_lufs;
    // A NaN fails the comparison and so also lands in the 0 branch.
    if need >= 0.45 {
        need.min(20.0)
    } else {
        0.0
    }
}

/// `process` works in chunks of this many samples, pass by pass (a multiple of four).
const CHUNK: usize = 64;
const TP_TAPS: usize = 12;
const TP_HALF: usize = TP_TAPS / 2;
const DB_TO_NEPER: f32 = core::f32::consts::LN_10 / 20.0;

#[inline]
fn db_to_lin(db: f32) -> f32 {
    (db * DB_TO_NEPER).exp()
}

/// The gain of a reduction in dB, per sample: the exponential is taken in double precision
/// by the deterministic `exp` and rounded once, so it is within 0.51 units of the last
/// single-precision place of the true value and the same bits on every platform.
#[inline]
fn reduction_to_lin(db: f32) -> f32 {
    dmath::exp((-db * DB_TO_NEPER) as f64) as f32
}

fn pow2_at_least(n: usize) -> usize {
    n.max(2).next_power_of_two()
}

/// The three interpolator rows of the true-peak detector over runs of samples.
///
/// For each of `count` detector positions and for both channels, the three sums of the
/// detector: each is one chain over the 12 taps in tap order, product then addition (never a
/// fused multiply-add). Four neighbouring positions are worked side by side as lanes; a lane
/// does to its sum exactly what the single sum did, so every sum is the same bits. `sl` and
/// `sr` hold the samples from 5 before the first position on.
#[allow(clippy::needless_range_loop)]
#[allow(unsafe_code)]
mod rows {
    use super::{CHUNK, TP_TAPS};

    /// Samples the caller hands over: a chunk, the taps of its last position, and three more
    /// so a last group of four lanes reads inside the array.
    pub const SPAN: usize = CHUNK + TP_TAPS + 3;
    /// Sums per row.
    pub type Sums = [[f32; CHUNK]; 3];

    #[cfg(target_arch = "aarch64")]
    #[inline]
    pub fn run(taps: &[[f32; TP_TAPS]; 3], sl: &[f32; SPAN], sr: &[f32; SPAN], count: usize, out_l: &mut Sums, out_r: &mut Sums) {
        use core::arch::aarch64::*;
        let mut i = 0;
        while i < count.min(CHUNK) {
            // SAFETY: NEON is part of every aarch64 target Rust builds for. `i` is a multiple
            // of 4 under CHUNK (itself one), so loads at `i + k`, `k` under 12, end at most
            // at `CHUNK - 4 + 11 + 4` (75), inside the `SPAN` (79) samples of the inputs, and the
            // stores at `i` end at most at CHUNK.
            unsafe {
                let mut al = [vdupq_n_f32(0.0); 3];
                let mut ar = [vdupq_n_f32(0.0); 3];
                for k in 0..TP_TAPS {
                    let xl = vld1q_f32(sl.as_ptr().add(i + k));
                    let xr = vld1q_f32(sr.as_ptr().add(i + k));
                    for r in 0..3 {
                        let h = vdupq_n_f32(taps[r][k]);
                        al[r] = vaddq_f32(al[r], vmulq_f32(h, xl));
                        ar[r] = vaddq_f32(ar[r], vmulq_f32(h, xr));
                    }
                }
                for r in 0..3 {
                    vst1q_f32(out_l[r].as_mut_ptr().add(i), al[r]);
                    vst1q_f32(out_r[r].as_mut_ptr().add(i), ar[r]);
                }
            }
            i += 4;
        }
    }

    #[cfg(not(target_arch = "aarch64"))]
    #[inline]
    pub fn run(taps: &[[f32; TP_TAPS]; 3], sl: &[f32; SPAN], sr: &[f32; SPAN], count: usize, out_l: &mut Sums, out_r: &mut Sums) {
        for i in 0..count.min(CHUNK) {
            let (mut al, mut ar) = ([0.0f32; 3], [0.0f32; 3]);
            for k in 0..TP_TAPS {
                for r in 0..3 {
                    al[r] += taps[r][k] * sl[i + k];
                    ar[r] += taps[r][k] * sr[i + k];
                }
            }
            for r in 0..3 {
                out_l[r][i] = al[r];
                out_r[r][i] = ar[r];
            }
        }
    }
}

/// Moving average over the last `len` values, kept exact by a periodic recount.
struct Average {
    buf: Vec<f64>,
    mask: usize,
    pos: usize,
    len: usize,
    sum: f64,
    /// How many of the newest pushes in a row were (positive) zero.
    zeros: usize,
    /// `1 / len`, rounded.
    inv: f64,
}

/// `Average::zeros` of an average filled with zeros: as if zero had been pushed for ever.
const ALL_ZERO: usize = usize::MAX / 2;

impl Average {
    fn empty() -> Self {
        Self { buf: Vec::new(), mask: 0, pos: 0, len: 1, sum: 0.0, zeros: 0, inv: 1.0 }
    }

    fn allocate(&mut self, max_len: usize) {
        let cap = pow2_at_least(max_len + 1);
        self.buf = vec![0.0; cap];
        self.mask = cap - 1;
        self.fill(0.0, 1);
    }

    fn fill(&mut self, value: f64, len: usize) {
        for b in self.buf.iter_mut() {
            *b = value;
        }
        self.len = len.clamp(1, self.mask.max(1));
        self.inv = 1.0 / self.len as f64;
        self.sum = value * self.len as f64;
        self.pos = 0;
        self.zeros = if value.to_bits() == 0 { ALL_ZERO } else { 0 };
    }

    /// Whether `o`'s state is this one's to the bit: every slot, the position, length, sum,
    /// count of zeros. Then the same pushes give the same results.
    fn same(&self, o: &Average) -> bool {
        self.buf.len() == o.buf.len()
            && (self.mask, self.pos, self.len, self.zeros) == (o.mask, o.pos, o.len, o.zeros)
            && (self.sum.to_bits(), self.inv.to_bits()) == (o.sum.to_bits(), o.inv.to_bits())
            && self.buf.iter().zip(o.buf.iter()).all(|(a, b)| a.to_bits() == b.to_bits())
    }

    /// Takes `o`'s state.
    fn follow(&mut self, o: &Average) {
        if self.buf.len() == o.buf.len() {
            self.buf.copy_from_slice(&o.buf);
        }
        (self.mask, self.pos, self.len, self.sum, self.zeros, self.inv) = (o.mask, o.pos, o.len, o.sum, o.zeros, o.inv);
    }

    /// A push of zero returns zero and changes nothing but the position: the sum is zero and
    /// so is every value a push or a recount reads.
    #[inline]
    fn resting(&self) -> bool {
        self.sum.to_bits() == 0 && self.zeros >= self.len
    }

    /// What `k` pushes of zero do to a resting average.
    #[inline]
    fn coast(&mut self, k: usize) {
        if self.zeros <= self.mask {
            // not every slot holds a zero yet
            for j in 0..k {
                self.buf[self.pos.wrapping_add(j) & self.mask] = 0.0;
            }
        }
        self.pos = self.pos.wrapping_add(k);
        self.zeros = self.zeros.saturating_add(k);
    }

    #[inline]
    fn push(&mut self, value: f64) -> f64 {
        self.zeros = if value.to_bits() == 0 { self.zeros.saturating_add(1) } else { 0 };
        let old = self.buf[self.pos.wrapping_sub(self.len) & self.mask];
        self.buf[self.pos & self.mask] = value;
        self.pos = self.pos.wrapping_add(1);
        self.sum += value - old;
        if self.pos & self.mask == 0 {
            let mut s = 0.0;
            for k in 1..=self.len {
                s += self.buf[self.pos.wrapping_sub(k) & self.mask];
            }
            self.sum = s;
        }
        self.sum / self.len as f64
    }
}

/// The recount of an average: the sum of the `len` values before position `pos`, newest
/// first (as `Average::push` does it).
#[inline]
fn recount(buf: &[f64], pos: usize, len: usize) -> f64 {
    let m = buf.len().wrapping_sub(1);
    let mut s = 0.0;
    for k in 1..=len {
        s += buf[pos.wrapping_sub(k) & m];
    }
    s
}

/// `(sum / len) as f32` without the division where that is provably the same value.
///
/// `d = sum / len` in double precision is what the division gives; `q = sum * inv`, with
/// `inv = 1 / len` rounded, is within `|t| (2u + u^2)` of the true quotient `t` (`u = 2^-53`),
/// and `d` within `u |t|`, so `q` and `d` are less than 4 units of `d`'s last place apart,
/// at most 8 of `q`'s. Rounding to single precision can only give two different results if a
/// rounding boundary of single precision (a point half-way between two neighbours) lies
/// between them, or on `d`. Inside the normal range of single precision, those points are the
/// doubles whose 29 bits below single precision are `2^28`; a `q` more than 16 units from
/// every one of them is not within 8 of one, so `q` and `d` round to the same single. Outside
/// that range (zero, subnormal results, very large ones, infinities and NaN), or near a
/// boundary, the division is made. `tests` below hold it.
#[inline]
fn quotient_f32(sum: f64, len: f64, inv: f64) -> f32 {
    let q = sum * inv;
    let bits = q.to_bits() & !(1u64 << 63);
    let exponent = bits >> 52;
    let below = bits & ((1u64 << 29) - 1);
    // 898 ..= 1149: 2^-125 <= |q| < 2^127
    if (898..1150).contains(&exponent) && below.abs_diff(1 << 28) > 16 {
        q as f32
    } else {
        (sum / len) as f32
    }
}

/// Settings shared by both channels, in samples and per-sample coefficients.
#[derive(Clone, Copy)]
struct Shape {
    window: u64,
    slow_share: f32,
    slow_coef: f32,
    slow_hold: u32,
    fast_coef: f32,
    sharp_release: bool,
}

/// One channel: delay line, sliding maximum, followers and smoother.
struct Channel {
    audio: Vec<f32>,
    held_value: Vec<f32>,
    held_index: Vec<u64>,
    held_mask: usize,
    head: usize,
    tail: usize,
    fast: f32,
    slow: f32,
    hold_left: u32,
    first: Average,
    second: Average,
    last_reduction: f32,
    previous_peak: f32,
}

impl Channel {
    fn empty() -> Self {
        Self {
            audio: Vec::new(),
            held_value: Vec::new(),
            held_index: Vec::new(),
            held_mask: 0,
            head: 0,
            tail: 0,
            fast: 0.0,
            slow: 0.0,
            hold_left: 0,
            first: Average::empty(),
            second: Average::empty(),
            last_reduction: 0.0,
            previous_peak: 0.0,
        }
    }

    fn allocate(&mut self, audio_len: usize, max_window: usize, max_look: usize) {
        self.audio = vec![0.0; audio_len];
        let cap = pow2_at_least(max_window + 2);
        self.held_value = vec![0.0; cap];
        self.held_index = vec![0; cap];
        self.held_mask = cap - 1;
        self.first.allocate(max_look);
        self.second.allocate(max_look);
    }

    fn clear(&mut self, len_first: usize, len_second: usize) {
        for a in self.audio.iter_mut() {
            *a = 0.0;
        }
        self.head = 0;
        self.tail = 0;
        self.fast = 0.0;
        self.slow = 0.0;
        self.hold_left = 0;
        self.first.fill(0.0, len_first);
        self.second.fill(0.0, len_second);
        self.last_reduction = 0.0;
        self.previous_peak = 0.0;
    }

    /// New smoother lengths without a jump in the gain: both averages restart from the
    /// reduction in force. The final clamp covers the samples still in the delay line.
    fn resize(&mut self, len_first: usize, len_second: usize) {
        let now = self.last_reduction as f64;
        self.first.fill(now, len_first);
        self.second.fill(now, len_second);
        self.head = 0;
        self.tail = 0;
        self.fast = self.fast.max(self.last_reduction);
        self.slow = self.slow.max(self.last_reduction);
    }

    /// Nothing is held: the sliding maximum holds one zero or nothing, both followers are at
    /// (positive) zero and both averages rest. A step with a need of zero then returns zero.
    #[inline]
    fn resting(&self) -> bool {
        let queue = match self.tail.wrapping_sub(self.head) {
            0 => true,
            1 => self.held_value[self.head & self.held_mask].to_bits() == 0,
            _ => false,
        };
        queue && self.fast.to_bits() == 0 && self.slow.to_bits() == 0 && self.first.resting() && self.second.resting()
    }

    /// What `k` steps with a need of zero do to a resting channel; `last` is the time of the
    /// last of them. The queue's one entry is the newest zero, the slow follower's hold is
    /// armed again, the averages move on.
    #[inline]
    fn coast(&mut self, k: usize, last: u64, s: &Shape) {
        let t = self.head & self.held_mask;
        self.held_value[t] = 0.0;
        self.held_index[t] = last;
        self.tail = self.head.wrapping_add(1);
        self.hold_left = s.slow_hold;
        self.first.coast(k);
        self.second.coast(k);
        self.last_reduction = 0.0;
    }

    /// Whether `o`'s follower state is this one's to the bit (the queue's entries between its
    /// ends, both followers, the hold count, both averages, the last reduction): then the same
    /// needs give the same steps.
    fn same(&self, o: &Channel) -> bool {
        let m = self.held_mask;
        let queue = (self.held_mask, self.head, self.tail) == (o.held_mask, o.head, o.tail)
            && self.held_value.len() == o.held_value.len()
            && self.held_index.len() == o.held_index.len()
            && self.held_value.len() == m.wrapping_add(1)
            && self.held_index.len() == m.wrapping_add(1)
            && (0..self.tail.wrapping_sub(self.head).min(m.wrapping_add(1))).all(|j| {
                let at = self.head.wrapping_add(j) & m;
                self.held_value[at].to_bits() == o.held_value[at].to_bits() && self.held_index[at] == o.held_index[at]
            });
        queue
            && (self.fast.to_bits(), self.slow.to_bits(), self.hold_left) == (o.fast.to_bits(), o.slow.to_bits(), o.hold_left)
            && self.last_reduction.to_bits() == o.last_reduction.to_bits()
            && self.first.same(&o.first)
            && self.second.same(&o.second)
    }

    /// Takes `o`'s follower state (queue, followers, averages, last reduction): what this
    /// channel's would be had it taken the same needs since both were last the same.
    fn follow(&mut self, o: &Channel) {
        if self.held_value.len() == o.held_value.len() && self.held_index.len() == o.held_index.len() {
            self.held_value.copy_from_slice(&o.held_value);
            self.held_index.copy_from_slice(&o.held_index);
        }
        (self.held_mask, self.head, self.tail) = (o.held_mask, o.head, o.tail);
        (self.fast, self.slow, self.hold_left) = (o.fast, o.slow, o.hold_left);
        self.first.follow(&o.first);
        self.second.follow(&o.second);
        self.last_reduction = o.last_reduction;
    }

    /// `step` over a run of needs (`now0` the time of the first), with the state held in
    /// locals: for every sample the same operations in the same order. The second average's
    /// quotient, which is rounded to single precision, comes from `quotient_f32`.
    #[allow(clippy::needless_range_loop)]
    fn steps(&mut self, needs: &[f32], now0: u64, s: &Shape, out: &mut [f32]) {
        let n = needs.len().min(out.len());
        let cap = self.held_value.len();
        let ok = cap.is_power_of_two()
            && self.held_index.len() == cap
            && self.first.buf.len() == self.first.mask + 1
            && self.second.buf.len() == self.second.mask + 1;
        if !ok {
            for i in 0..n {
                out[i] = self.step(needs[i], now0.wrapping_add(i as u64), s);
            }
            return;
        }
        let (hv, hx) = (&mut self.held_value[..], &mut self.held_index[..]);
        let (mut head, mut tail) = (self.head, self.tail);
        let (mut fast, mut slow, mut hold_left) = (self.fast, self.slow, self.hold_left);
        let mut last = self.last_reduction;
        let (f, g) = (&mut self.first, &mut self.second);
        let (fl, gl, ginv) = (f.len, g.len, g.inv);
        let (fb, gb) = (&mut f.buf[..], &mut g.buf[..]);
        // (the masks as the slices give them, equal to the fields, so no index is checked)
        let (fm, gm) = (fb.len() - 1, gb.len() - 1);
        let m = hv.len().min(hx.len()) - 1;
        let (mut fp, mut fs, mut fz) = (f.pos, f.sum, f.zeros);
        let (mut gp, mut gs, mut gz) = (g.pos, g.sum, g.zeros);
        for i in 0..n {
            let need = needs[i];
            let now = now0.wrapping_add(i as u64);
            // Sliding maximum over `window` samples (monotonic queue).
            while tail != head && hv[tail.wrapping_sub(1) & m] <= need {
                tail = tail.wrapping_sub(1);
            }
            hv[tail & m] = need;
            hx[tail & m] = now;
            tail = tail.wrapping_add(1);
            while tail.wrapping_sub(head) > 1 && hx[head & m].wrapping_add(s.window) <= now {
                head = head.wrapping_add(1);
            }
            let held = hv[head & m];

            // Followers: attack at once, recover exponentially in dB towards the held value.
            fast = if s.fast_coef > 0.0 { held.max(fast * s.fast_coef) } else { held };
            if fast < 1.0e-6 {
                fast = held;
            }
            if held >= slow {
                slow = held;
                hold_left = s.slow_hold;
            } else if hold_left > 0 {
                hold_left -= 1;
            } else {
                slow = held.max(slow * s.slow_coef);
                if slow < 1.0e-6 {
                    slow = held;
                }
            }
            let mixed = fast + s.slow_share * (slow - fast);

            // Triangular smoothing: the ramp ends when the delayed peak reaches the output.
            let v = mixed as f64;
            fz = if v.to_bits() == 0 { fz.saturating_add(1) } else { 0 };
            let old = fb[fp.wrapping_sub(fl) & fm];
            fb[fp & fm] = v;
            fp = fp.wrapping_add(1);
            fs += v - old;
            if fp & fm == 0 {
                fs = recount(fb, fp, fl);
            }
            let a = fs / fl as f64;
            gz = if a.to_bits() == 0 { gz.saturating_add(1) } else { 0 };
            let old = gb[gp.wrapping_sub(gl) & gm];
            gb[gp & gm] = a;
            gp = gp.wrapping_add(1);
            gs += a - old;
            if gp & gm == 0 {
                gs = recount(gb, gp, gl);
            }
            let b = quotient_f32(gs, gl as f64, ginv);
            let o = if s.sharp_release { b.min(mixed) } else { b };
            last = o.max(0.0);
            out[i] = last;
        }
        (f.pos, f.sum, f.zeros) = (fp, fs, fz);
        (g.pos, g.sum, g.zeros) = (gp, gs, gz);
        (self.head, self.tail) = (head, tail);
        (self.fast, self.slow, self.hold_left) = (fast, slow, hold_left);
        self.last_reduction = last;
    }

    /// Takes the reduction needed at the detector tap, returns the reduction to apply at
    /// the output tap. Both in dB, positive.
    #[inline]
    fn step(&mut self, need: f32, now: u64, s: &Shape) -> f32 {
        // Sliding maximum over `window` samples (monotonic queue).
        let m = self.held_mask;
        while self.tail != self.head && self.held_value[self.tail.wrapping_sub(1) & m] <= need {
            self.tail = self.tail.wrapping_sub(1);
        }
        self.held_value[self.tail & m] = need;
        self.held_index[self.tail & m] = now;
        self.tail = self.tail.wrapping_add(1);
        while self.tail.wrapping_sub(self.head) > 1 && self.held_index[self.head & m].wrapping_add(s.window) <= now {
            self.head = self.head.wrapping_add(1);
        }
        let held = self.held_value[self.head & m];

        // Followers: attack at once, recover exponentially in dB towards the held value.
        self.fast = if s.fast_coef > 0.0 { held.max(self.fast * s.fast_coef) } else { held };
        if self.fast < 1.0e-6 {
            self.fast = held;
        }
        if held >= self.slow {
            self.slow = held;
            self.hold_left = s.slow_hold;
        } else if self.hold_left > 0 {
            self.hold_left -= 1;
        } else {
            self.slow = held.max(self.slow * s.slow_coef);
            if self.slow < 1.0e-6 {
                self.slow = held;
            }
        }
        let mixed = self.fast + s.slow_share * (self.slow - self.fast);

        // Triangular smoothing: the ramp ends when the delayed peak reaches the output.
        let a = self.first.push(mixed as f64);
        let b = self.second.push(a) as f32;
        let out = if s.sharp_release { b.min(mixed) } else { b };
        self.last_reduction = out.max(0.0);
        self.last_reduction
    }
}

/// The module: thirteen limiter styles behind one `Module`.
pub struct LimiterModes {
    values: [f32; PARAM_COUNT],
    sample_rate: f32,
    prepared: bool,
    left: Channel,
    right: Channel,
    audio_mask: usize,
    write: usize,
    now: u64,
    max_look: usize,
    max_window: usize,
    // Derived from the parameters.
    latency: usize,
    detector_delay: usize,
    len_first: usize,
    len_second: usize,
    shape: Shape,
    true_peak: bool,
    link: f32,
    limit: f32,
    target: f32,
    in_target: [f32; 2],
    out_target: [f32; 2],
    in_gain: [f32; 2],
    out_gain: [f32; 2],
    smooth: f32,
    unity: bool,
    power_coef: f32,
    dry_power: f32,
    wet_power: f32,
    interp: [[f32; TP_TAPS]; 3],
    reduction_db: f32,
    /// Length of the current run of exact digital silence, in samples.
    silent: u64,
    /// The silence run has reached the settle time and the state is fresh already.
    settled: bool,
    /// Tests only: the silence detection is off and the audio path is the old one.
    settle_enabled: bool,
    /// The right channel's follower state is the left's: both took the same needs since
    /// they were last cleared, so only the left one is worked (`Channel::follow` makes it
    /// real again when their needs part).
    twin: bool,
    work: Work,
}

impl Default for LimiterModes {
    fn default() -> Self {
        let mut values = [0.0; PARAM_COUNT];
        for (v, p) in values.iter_mut().zip(PARAMS.iter()) {
            *v = p.default;
        }
        // 4x interpolator: 12-tap Hann-windowed sinc per phase, unity gain at DC.
        let mut interp = [[0.0f32; TP_TAPS]; 3];
        for (phase, taps) in interp.iter_mut().enumerate() {
            let frac = (phase + 1) as f64 * 0.25;
            let mut sum = 0.0;
            let mut raw = [0.0f64; TP_TAPS];
            for (k, r) in raw.iter_mut().enumerate() {
                // Tap k weights the sample at offset (k - 5) from the centre sample.
                let u = frac - (k as f64 - 5.0);
                let x = core::f64::consts::PI * u;
                let sinc = if x.abs() < 1.0e-12 { 1.0 } else { x.sin() / x };
                *r = sinc * (0.5 + 0.5 * (x / TP_HALF as f64).cos());
                sum += *r;
            }
            for (t, r) in taps.iter_mut().zip(raw.iter()) {
                *t = (*r / sum) as f32;
            }
        }
        let mut s = Self {
            values,
            sample_rate: 48_000.0,
            prepared: false,
            left: Channel::empty(),
            right: Channel::empty(),
            audio_mask: 0,
            write: 0,
            now: 0,
            max_look: 1,
            max_window: 1,
            latency: 0,
            detector_delay: 0,
            len_first: 1,
            len_second: 1,
            shape: Shape { window: 1, slow_share: 0.0, slow_coef: 0.0, slow_hold: 0, fast_coef: 0.0, sharp_release: false },
            true_peak: false,
            link: 1.0,
            limit: 1.0,
            target: 1.0,
            in_target: [1.0; 2],
            out_target: [1.0; 2],
            in_gain: [1.0; 2],
            out_gain: [1.0; 2],
            smooth: 1.0,
            unity: false,
            power_coef: 0.0,
            dry_power: 0.0,
            wet_power: 0.0,
            interp,
            reduction_db: 0.0,
            silent: 0,
            settled: false,
            settle_enabled: true,
            twin: true,
            work: Work::default(),
        };
        s.configure();
        s
    }
}

impl LimiterModes {
    pub fn new() -> Self {
        Self::default()
    }

    /// "Learn drive": hands in the integrated loudness of the input (LUFS, measured by the
    /// caller, for example with a BS.1770 meter) and sets the drive by `learned_drive`.
    /// Returns the new drive in dB. Same as setting the `learnLoudness` parameter.
    pub fn learn_drive(&mut self, integrated_lufs: f32) -> f32 {
        let drive = learned_drive(self.values[P_LEARN_TARGET], integrated_lufs);
        self.values[P_DRIVE] = drive;
        self.configure();
        drive
    }

    /// The value a parameter holds now (after clamping).
    pub fn param(&self, index: usize) -> f32 {
        if index < PARAM_COUNT {
            self.values[index]
        } else {
            0.0
        }
    }

    /// Tests only: turn the silence detection off, so `process` is exactly the old audio path.
    /// Not a parameter and not for hosts.
    #[doc(hidden)]
    pub fn set_silence_settle(&mut self, enabled: bool) {
        self.settle_enabled = enabled;
    }

    /// Unity Gain keeps its level matching through a pause: it must not reset after silence and
    /// must sound as it did before this change. The store simply does not use its stems then.
    fn resets_after_silence(&self) -> bool {
        !self.unity
    }

    /// Seconds of exact digital silence after which `process` resets the module to its fresh
    /// state. Follows the style and Character settings: the longer of the fast and slow follower
    /// time constants, the follower hold, the look-ahead latency and [`SETTLE_MARGIN_S`].
    pub fn settle_seconds(&self) -> f32 {
        let t = timing(self.style(), self.values[P_CHARACTER]);
        let tau = (t.slow_tau_ms.max(t.fast_tau_ms) * 0.001).max(0.0);
        let latency = self.latency as f32 / self.sample_rate;
        SETTLE_FACTOR * tau
            + t.slow_hold_ms * 0.001
            + t.hold_ms * 0.001
            + latency
            + SETTLE_MARGIN_S
    }

    /// [`Self::settle_seconds`] at the sample rate of the last `prepare`.
    pub fn settle_samples(&self) -> u64 {
        (self.settle_seconds() as f64 * self.sample_rate as f64).ceil() as u64
    }

    fn style(&self) -> usize {
        (self.values[P_STYLE].round() as usize).min(STYLE_COUNT - 1)
    }

    fn ms_to_samples(&self, ms: f32) -> usize {
        (ms * 0.001 * self.sample_rate).round().max(0.0) as usize
    }

    fn coef(&self, tau_ms: f32) -> f32 {
        let n = tau_ms * 0.001 * self.sample_rate;
        if n < 1.0 {
            0.0
        } else {
            (-1.0 / n).exp()
        }
    }

    /// Turns the parameter values into everything `process` reads. No allocation.
    fn configure(&mut self) {
        let v = self.values;
        let style = self.style();
        let spec = &STYLES[style];
        let t = timing(style, v[P_CHARACTER]);
        self.true_peak = v[P_TRUE_PEAK] >= 0.5;

        // Latency: table values are for 48 kHz and are kept constant in time at other rates.
        let scale = self.sample_rate / 48_000.0;
        let mut latency = (spec.latency_48k as f32 * scale).round() as usize;
        if self.true_peak {
            latency += ((spec.true_peak_extra_48k as f32 * scale).round() as usize).max(TP_HALF + 1);
        }
        let spare = if self.true_peak { TP_HALF + 1 } else { 0 };
        let early = self.ms_to_samples(t.early_ms).min(latency.saturating_sub(spare + 1));
        let look = self
            .ms_to_samples(t.look_ms)
            .clamp(1, self.max_look.max(1))
            .min(latency.saturating_sub(spare + early).max(1));
        let hold = self.ms_to_samples(t.hold_ms);
        // The window must reach from the output sample to the end of the ramp.
        let window = look + early + hold;
        let len_first = look.div_ceil(2);
        let len_second = look + 1 - len_first;
        self.latency = latency;
        self.detector_delay = latency.saturating_sub(look - 1 + early);
        self.shape = Shape {
            window: window as u64,
            slow_share: t.slow_share.clamp(0.0, 1.0),
            slow_coef: self.coef(t.slow_tau_ms),
            slow_hold: self.ms_to_samples(t.slow_hold_ms) as u32,
            fast_coef: self.coef(t.fast_tau_ms),
            sharp_release: t.sharp_release,
        };
        if len_first != self.len_first || len_second != self.len_second {
            self.len_first = len_first;
            self.len_second = len_second;
            if self.prepared {
                self.left.resize(len_first, len_second);
                self.right.resize(len_first, len_second);
            }
        }

        self.link = (v[P_STEREO_LINK] * 0.01).clamp(0.0, 1.0);
        self.limit = db_to_lin(spec.limit_db);
        // With the true-peak ceiling on, no style lets a tone over the limit (own choice;
        // the third type was not measured with the switch on).
        // The 0.05 dB margin covers the ripple of the 12-tap interpolator.
        self.target = db_to_lin(spec.limit_db + if self.true_peak { -0.05 } else { t.over_db });
        self.unity = v[P_UNITY_GAIN] >= 0.5;

        // Channel gains: linked uses the one gain on both channels, unlinked the two
        // per-channel gains; the other set keeps its value (SPEC_LIMITERS.md 68.1).
        let pre = v[P_DRIVE] + spec.offset_db;
        let (il, ir) = if v[P_INPUT_LINKED] >= 0.5 {
            (v[P_INPUT_GAIN], v[P_INPUT_GAIN])
        } else {
            (v[P_INPUT_GAIN_LEFT], v[P_INPUT_GAIN_RIGHT])
        };
        let (ol, or) = if v[P_OUTPUT_LINKED] >= 0.5 {
            (v[P_OUTPUT_GAIN], v[P_OUTPUT_GAIN])
        } else {
            (v[P_OUTPUT_GAIN_LEFT], v[P_OUTPUT_GAIN_RIGHT])
        };
        self.in_target = [db_to_lin(il + pre), db_to_lin(ir + pre)];
        self.out_target = [db_to_lin(ol + v[P_CEILING]), db_to_lin(or + v[P_CEILING])];
        if !self.prepared {
            self.in_gain = self.in_target;
            self.out_gain = self.out_target;
        }
    }

    /// The end of a block: tiny powers to zero, the meter.
    fn finish(&mut self, deepest: f32) {
        if self.dry_power < 1.0e-30 {
            self.dry_power = 0.0;
        }
        if self.wet_power < 1.0e-30 {
            self.wet_power = 0.0;
        }
        self.reduction_db = deepest;
    }

    /// A run of samples with no reset inside it, in chunks.
    fn run(&mut self, left: &mut [f32], right: &mut [f32], deepest: &mut f32) {
        for (l, r) in left.chunks_mut(CHUNK).zip(right.chunks_mut(CHUNK)) {
            self.chunk(l, r, deepest);
        }
    }

    /// One chunk of at most CHUNK samples, pass by pass: the gains and the delay lines, the
    /// detector, the followers, the output with the level tracking. Each pass does for a
    /// sample exactly what the one loop over everything did, in the same order per sample; a
    /// later pass reads the delay lines as far back as the earlier passes ran on.
    #[allow(clippy::needless_range_loop)]
    fn chunk(&mut self, left: &mut [f32], right: &mut [f32], deepest: &mut f32) {
        let k = left.len().min(right.len()).min(CHUNK);
        let size = self.audio_mask.wrapping_add(1);
        if k == 0 || !size.is_power_of_two() || self.left.audio.len() != size || self.right.audio.len() != size || size < rows::SPAN {
            return;
        }
        let shape = self.shape;
        let w0 = self.write;

        // Input gain, drive and style offset, then into the delay lines. Once a step leaves
        // all four gains as they are, every later step does (same values in, same out).
        let step = |g: f32, target: f32, smooth: f32| g + smooth * (target - g);
        let still = (0..2).all(|c| {
            step(self.in_gain[c], self.in_target[c], self.smooth).to_bits() == self.in_gain[c].to_bits()
                && step(self.out_gain[c], self.out_target[c], self.smooth).to_bits() == self.out_gain[c].to_bits()
        });
        {
            let w = &mut self.work;
            if still {
                w.gi = [[self.in_gain[0]; CHUNK], [self.in_gain[1]; CHUNK]];
                w.go = [[self.out_gain[0]; CHUNK], [self.out_gain[1]; CHUNK]];
            } else {
                for i in 0..k {
                    self.in_gain[0] += self.smooth * (self.in_target[0] - self.in_gain[0]);
                    self.in_gain[1] += self.smooth * (self.in_target[1] - self.in_gain[1]);
                    self.out_gain[0] += self.smooth * (self.out_target[0] - self.out_gain[0]);
                    self.out_gain[1] += self.smooth * (self.out_target[1] - self.out_gain[1]);
                    (w.gi[0][i], w.gi[1][i], w.go[0][i], w.go[1][i]) = (self.in_gain[0], self.in_gain[1], self.out_gain[0], self.out_gain[1]);
                }
            }
            for i in 0..k {
                let (dry_l, dry_r) = (left[i], right[i]);
                w.xl[i] = if dry_l.is_finite() { dry_l * w.gi[0][i] } else { 0.0 };
                w.xr[i] = if dry_r.is_finite() { dry_r * w.gi[1][i] } else { 0.0 };
            }
            scatter(&mut self.left.audio, w0, &w.xl, k);
            scatter(&mut self.right.audio, w0, &w.xr, k);
        }

        // Detector at its own tap, ahead of the output tap by the look-ahead: the peak of the
        // signal around it, then the reduction it asks for. The samples from 5 before the
        // first position on, so the true-peak rows find their taps in the same row.
        let c0 = w0.wrapping_sub(self.detector_delay);
        {
            let w = &mut self.work;
            gather(&self.left.audio, c0.wrapping_sub(TP_HALF - 1), &mut w.sl);
            gather(&self.right.audio, c0.wrapping_sub(TP_HALF - 1), &mut w.sr);
            for i in 0..CHUNK {
                w.nl[i] = w.sl[i + TP_HALF - 1].abs();
                w.nr[i] = w.sr[i + TP_HALF - 1].abs();
            }
            if self.true_peak {
                rows::run(&self.interp, &w.sl, &w.sr, k, &mut w.al, &mut w.ar);
                for i in 0..k {
                    let (mut pl, mut pr) = (w.nl[i], w.nr[i]);
                    for row in 0..3 {
                        pl = pl.max(w.al[row][i].abs());
                        pr = pr.max(w.ar[row][i].abs());
                    }
                    // An inter-sample peak belongs to both neighbours: cover the previous gap too.
                    w.nl[i] = pl.max(self.left.previous_peak);
                    w.nr[i] = pr.max(self.right.previous_peak);
                    self.left.previous_peak = pl;
                    self.right.previous_peak = pr;
                }
            } else {
                self.left.previous_peak = w.nl[k - 1];
                self.right.previous_peak = w.nr[k - 1];
            }
        }
        let asked = self.needs(k);

        // The followers: the reduction to apply at the output tap, per channel.
        // Every eighth chunk, apart channels are looked at: once their states are the same
        // to the bit again, the twin working resumes.
        if !self.twin && (self.now / CHUNK as u64).is_multiple_of(8) && self.left.same(&self.right) {
            self.twin = true;
        }
        let resting = self.left.resting() && (self.twin || self.right.resting());
        if asked || !resting {
            let w = &mut self.work;
            for i in 0..k {
                let (nl, nr) = (w.nl[i], w.nr[i]);
                let both = nl.max(nr);
                w.ml[i] = nl + self.link * (both - nl);
                w.mr[i] = nr + self.link * (both - nr);
            }
            // While the two channels' needs are the same, the right channel's followers would
            // do what the left's do: one is worked and both take its result.
            if self.twin && w.ml[..k].iter().zip(w.mr[..k].iter()).any(|(a, b)| a.to_bits() != b.to_bits()) {
                self.right.follow(&self.left);
                self.twin = false;
            }
            self.left.steps(&w.ml[..k], self.now, &shape, &mut w.rl[..k]);
            if self.twin {
                w.rr = w.rl;
            } else {
                self.right.steps(&w.mr[..k], self.now, &shape, &mut w.rr[..k]);
            }
            for i in 0..k {
                *deepest = deepest.max(w.rl[i]).max(w.rr[i]);
            }
        } else {
            // No sample asks for reduction and nothing is held: every step would return zero.
            let last = self.now.wrapping_add(k as u64 - 1);
            self.left.coast(k, last, &shape);
            if !self.twin {
                self.right.coast(k, last, &shape);
            }
            self.work.rl = [0.0; CHUNK];
            self.work.rr = [0.0; CHUNK];
        }
        self.output(left, right, k);
        self.write = w0.wrapping_add(k);
        self.now = self.now.wrapping_add(k as u64);
    }

    /// The reduction each detector sample asks for, both channels (`work.nl`, `work.nr` from
    /// peaks to needs); whether any is not zero. The logarithms of the two channels as the
    /// two lanes of `log10x2` where both are over the target.
    /// The natural logarithm in double precision from the deterministic `log10`, rounded once:
    /// within 0.51 units of the last single-precision place, on every platform.
    #[inline]
    fn needs(&mut self, k: usize) -> bool {
        let target = self.target;
        let w = &mut self.work;
        let top = w.nl[..k].iter().chain(w.nr[..k].iter()).fold(0.0f32, |m, &p| m.max(p));
        // (`top` is the largest peak but for NaN, which no peak is: they are absolute values of
        // finite samples and sums of them)
        if top <= target {
            w.nl = [0.0; CHUNK];
            w.nr = [0.0; CHUNK];
            return false;
        }
        let finish = |lg: f64| (lg * core::f64::consts::LN_10) as f32 / DB_TO_NEPER;
        let one = |p: f32| if p > target { finish(dmath::log10((p / target) as f64)) } else { 0.0 };
        let mut asked = false;
        for i in 0..k {
            let (pl, pr) = (w.nl[i], w.nr[i]);
            (w.nl[i], w.nr[i]) = if pl > target && pr > target {
                let [a, b] = dmath::log10x2([(pl / target) as f64, (pr / target) as f64]);
                (finish(a), finish(b))
            } else {
                (one(pl), one(pr))
            };
            asked |= w.nl[i].to_bits() != 0 || w.nr[i].to_bits() != 0;
        }
        asked
    }

    /// Output tap: gain, then the clamp that makes the ceiling unconditional; the level
    /// tracking; the unity gain.
    #[allow(clippy::needless_range_loop)]
    #[inline]
    fn output(&mut self, left: &mut [f32], right: &mut [f32], k: usize) {
        let w = &mut self.work;
        let out0 = self.write.wrapping_sub(self.latency);
        gather(&self.left.audio, out0, &mut w.sl);
        gather(&self.right.audio, out0, &mut w.sr);
        // A reduction of zero is a gain of exactly 1 (the exponential of zero), and equal
        // reductions (linked channels) are one gain. The exponentials two samples at a time.
        let mut i = 0;
        while i + 1 < k {
            let (a, b) = (w.rl[i], w.rl[i + 1]);
            [w.gl[i], w.gl[i + 1]] = if a != 0.0 && b != 0.0 {
                let [x, y] = dmath::expx2([(-a * DB_TO_NEPER) as f64, (-b * DB_TO_NEPER) as f64]);
                [x as f32, y as f32]
            } else {
                [gain(a), gain(b)]
            };
            i += 2;
        }
        if i < k {
            w.gl[i] = gain(w.rl[i]);
        }
        for i in 0..k {
            w.gr[i] = if w.rr[i].to_bits() == w.rl[i].to_bits() { w.gl[i] } else { gain(w.rr[i]) };
        }
        let lim = self.limit;
        // The second clamp keeps the ceiling while the output gain glides to a lower value.
        let (top_l, top_r) = (lim * self.out_target[0], lim * self.out_target[1]);
        // One loop around the two recursions: their chain of dependent operations sets the
        // pace, and the rest of a sample's work fits in under it.
        let (c, mut dry, mut wet, unity) = (self.power_coef, self.dry_power, self.wet_power, self.unity);
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate().take(k) {
            let (dl, dr) = (w.sl[i], w.sr[i]);
            let mut yl = ((dl * w.gl[i]).clamp(-lim, lim) * w.go[0][i]).clamp(-top_l, top_l);
            let mut yr = ((dr * w.gr[i]).clamp(-lim, lim) * w.go[1][i]).clamp(-top_r, top_r);
            // Level tracking for unity gain: the delayed input before any gain against the
            // output, both channels together (SPEC_LIMITERS.md 68.2).
            let il = undo(dl, w.gi[0][i]);
            let ir = undo(dr, w.gi[1][i]);
            dry += c * (il * il + ir * ir - dry);
            wet += c * (yl * yl + yr * yr - wet);
            if unity && wet > 1.0e-20 {
                let g = (dry / wet).sqrt().min(1.0);
                yl *= g;
                yr *= g;
            }
            (*l, *r) = (yl, yr);
        }
        (self.dry_power, self.wet_power) = (dry, wet);
    }
}

/// The gain of a reduction: exactly 1 for a reduction of zero (the exponential of zero).
#[inline]
fn gain(db: f32) -> f32 {
    if db == 0.0 {
        1.0
    } else {
        reduction_to_lin(db)
    }
}

/// The delayed input before its gain; a division by an input gain of exactly 1 returns its
/// dividend.
#[inline]
fn undo(v: f32, g: f32) -> f32 {
    if g > 1.0e-6 {
        if g == 1.0 {
            v
        } else {
            v / g
        }
    } else {
        0.0
    }
}

/// The rows a chunk works on, kept with the module so that a chunk does not clear them first.
/// A pass writes a row before the next one reads it; entries past the chunk's length are
/// left from an earlier chunk and never reach the output or the state.
struct Work {
    gi: [[f32; CHUNK]; 2],
    go: [[f32; CHUNK]; 2],
    xl: [f32; CHUNK],
    xr: [f32; CHUNK],
    /// Delay-line samples: for the detector from 5 before its first sample on, then the
    /// delayed audio for the output.
    sl: [f32; rows::SPAN],
    sr: [f32; rows::SPAN],
    al: rows::Sums,
    ar: rows::Sums,
    nl: [f32; CHUNK],
    nr: [f32; CHUNK],
    ml: [f32; CHUNK],
    mr: [f32; CHUNK],
    rl: [f32; CHUNK],
    rr: [f32; CHUNK],
    gl: [f32; CHUNK],
    gr: [f32; CHUNK],
}

impl Default for Work {
    fn default() -> Self {
        let z = [0.0f32; CHUNK];
        Self {
            gi: [[1.0; CHUNK]; 2],
            go: [[1.0; CHUNK]; 2],
            xl: z,
            xr: z,
            sl: [0.0; rows::SPAN],
            sr: [0.0; rows::SPAN],
            al: [z; 3],
            ar: [z; 3],
            nl: z,
            nr: z,
            ml: z,
            mr: z,
            rl: z,
            rr: z,
            gl: [1.0; CHUNK],
            gr: [1.0; CHUNK],
        }
    }
}

/// Copies `N` samples of a delay line (its length a power of two, at least `N`) from position
/// `start` (wrapped) on.
#[inline]
fn gather<const N: usize>(ring: &[f32], start: usize, out: &mut [f32; N]) {
    let s = start & ring.len().wrapping_sub(1);
    if s + N <= ring.len() {
        out.copy_from_slice(&ring[s..s + N]);
    } else {
        let first = ring.len() - s;
        let (a, b) = out.split_at_mut(first);
        a.copy_from_slice(&ring[s..]);
        b.copy_from_slice(&ring[..N - first]);
    }
}

/// Writes the first `k` of `src` into a delay line (as for `gather`) from position `start`
/// (wrapped) on.
#[inline]
fn scatter(ring: &mut [f32], start: usize, src: &[f32; CHUNK], k: usize) {
    let s = start & ring.len().wrapping_sub(1);
    if k == CHUNK && s + CHUNK <= ring.len() {
        ring[s..s + CHUNK].copy_from_slice(src);
    } else {
        let k = k.min(CHUNK);
        let first = (ring.len() - s).min(k);
        ring[s..s + first].copy_from_slice(&src[..first]);
        ring[..k - first].copy_from_slice(&src[first..k]);
    }
}

impl Module for LimiterModes {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, _max_block: usize) {
        self.sample_rate = if sample_rate.is_finite() && sample_rate >= 1_000.0 { sample_rate } else { 48_000.0 };
        let scale = self.sample_rate / 48_000.0;
        let mut longest = 0usize;
        for s in STYLES.iter() {
            let n = ((s.latency_48k + s.true_peak_extra_48k) as f32 * scale).round() as usize;
            longest = longest.max(n);
        }
        // (a pass reads up to a chunk behind the pass that wrote)
        let audio_len = pow2_at_least(longest + 2 * TP_TAPS + 8 + CHUNK);
        self.max_look = self.ms_to_samples(tables::MAX_LOOK_MS).max(1);
        self.max_window = self.max_look + self.ms_to_samples(tables::MAX_HOLD_MS + tables::MAX_EARLY_MS) + 2;
        self.left.allocate(audio_len, self.max_window, self.max_look);
        self.right.allocate(audio_len, self.max_window, self.max_look);
        self.audio_mask = audio_len - 1;
        // Gain steps are spread over about 5 ms; the detector sees the smoothed input gain.
        self.smooth = 1.0 - (-1.0 / (0.005 * self.sample_rate)).exp();
        self.power_coef = 1.0 - (-1.0 / (0.3 * self.sample_rate)).exp();
        self.prepared = true;
        self.configure();
        self.reset();
    }

    fn reset(&mut self) {
        // A fresh object and a settled one skip leading digital zeros (see process); the first
        // sound then resets once more, which lands on the fresh state after a setting changed
        // during the pause, a gain written then, or a prepare at a new rate. Unity Gain starts
        // unsettled, so leading zeros are processed exactly as the old code processed them.
        self.settled = self.resets_after_silence();
        self.silent = if self.settled { u64::MAX } else { 0 };
        self.left.clear(self.len_first, self.len_second);
        self.right.clear(self.len_first, self.len_second);
        self.twin = true;
        self.write = 0;
        self.now = 0;
        self.in_gain = self.in_target;
        self.out_gain = self.out_target;
        self.dry_power = 0.0;
        self.wet_power = 0.0;
        self.reduction_db = 0.0;
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if index >= PARAM_COUNT || value.is_nan() {
            return;
        }
        let p = &PARAMS[index];
        let mut v = value.clamp(p.min, p.max);
        if p.steps > 0 {
            v = v.round();
        }
        self.values[index] = v;
        // A loudness handed in above the idle value sets the drive (learn). The parameter
        // sits before the drive, so a host restoring all values in order ends on the
        // stored drive.
        if index == P_LEARN_LOUDNESS && v > LEARN_IDLE {
            self.values[P_DRIVE] = learned_drive(self.values[P_LEARN_TARGET], v);
        }
        self.configure();
    }

    fn latency(&self) -> usize {
        self.latency
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if !self.prepared || self.left.audio.is_empty() || self.right.audio.is_empty() {
            return;
        }
        let mut deepest = 0.0f32;
        // A block in which no sample is silent on both channels takes the second branch below
        // at every sample: only the first can reset, the rest only clear the count.
        let silent_pair = (0..n).fold(false, |any, i| any | ((left[i] == 0.0) & (right[i] == 0.0)));
        if !(self.settle_enabled && silent_pair) {
            if n > 0 {
                if self.settled && self.settle_enabled && self.resets_after_silence() {
                    self.reset();
                }
                self.silent = 0;
                self.settled = false;
            }
            self.run(&mut left[..n], &mut right[..n], &mut deepest);
            self.finish(deepest);
            return;
        }
        let settle = if self.settle_enabled { self.settle_samples() } else { u64::MAX };
        // Samples are gathered into runs and worked run by run; a reset comes between runs.
        let mut start = 0;
        for i in 0..n {
            // A run of exact digital silence. Once it has lasted the settle time, the complete
            // reset below makes every field the value a fresh object has; the run is then skipped
            // whole, so the delay lines and counters stay at zero.
            if self.settle_enabled && left[i] == 0.0 && right[i] == 0.0 {
                self.silent = self.silent.saturating_add(1);
                if self.silent >= settle && self.resets_after_silence() {
                    self.run(&mut left[start..i], &mut right[start..i], &mut deepest);
                    if !self.settled {
                        self.reset();
                        self.settled = true;
                    }
                    left[i] = 0.0;
                    right[i] = 0.0;
                    start = i + 1;
                    continue;
                }
                // Unity Gain keeps its memory: this zero is processed as the old code did.
            } else {
                if self.settled && self.settle_enabled && self.resets_after_silence() {
                    self.run(&mut left[start..i], &mut right[start..i], &mut deepest);
                    self.reset();
                    start = i;
                }
                self.silent = 0;
                self.settled = false;
            }
        }
        self.run(&mut left[start..n], &mut right[start..n], &mut deepest);
        self.finish(deepest);
    }

    fn meters(&self) -> Meters {
        Meters { reduction_db: self.reduction_db, band_reduction_db: [0.0; 8] }
    }
}

#[cfg(test)]
mod tests {
    use super::quotient_f32;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    fn check(sum: f64, len: usize) {
        let l = len as f64;
        let got = quotient_f32(sum, l, 1.0 / l);
        let want = (sum / l) as f32;
        assert_eq!(got.to_bits(), want.to_bits(), "sum {sum:e} len {len}");
    }

    /// Random sums over the whole range and sums whose quotient lies on, or within a few
    /// units of, a rounding boundary of single precision, for every length up to 4096.
    #[test]
    fn quotient_f32_is_the_division_rounded_to_single() {
        let mut rng = Rng(0x243f_6a88_85a3_08d3);
        for len in 1..=4096usize {
            let l = len as f64;
            for _ in 0..20 {
                check(f64::from_bits(rng.next()), len);
                check((rng.next() >> 11) as f64 * 2f64.powi((rng.next() % 60) as i32 - 50), len);
            }
            for _ in 0..20 {
                // a boundary: half-way between two neighbouring singles
                let v = f32::from_bits((rng.next() % 0x7f00_0000) as u32 | 0x0080_0000);
                let mid = f64::from_bits((v as f64).to_bits() + (1 << 28));
                for d in -40i64..=40 {
                    let t = f64::from_bits(mid.to_bits().wrapping_add(d as u64));
                    check(t * l, len);
                    check(-t * l, len);
                    let s = t * l;
                    check(f64::from_bits(s.to_bits().wrapping_add(1)), len);
                    check(f64::from_bits(s.to_bits().wrapping_sub(1)), len);
                }
            }
        }
        for s in [0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, f64::MIN_POSITIVE, 1e-40, 3.4e38, 1e300] {
            for len in [1, 2, 3, 7, 336, 4095] {
                check(s, len);
            }
        }
    }
}
