//! Five-band compressor with an optional per-band peak limiter.
//!
//! Built from measured behaviour only: MASTER_BRIEF.md section 4.2 (source F) and the source F
//! table file in `spec/params/` (sections 3, 4 and 5). Section numbers in the comments below
//! refer to that table file unless they say "brief".
//!
//! Signal path per channel:
//!
//! ```text
//! in -> crossover (4 first-order splits, tree) -> 5 bands
//!          each band: detector (undelayed) -> gain computer -> hold -> slew -> smoother
//!                     audio delay (15 ms, fixed) -> band gain -> [band limiter, own addition]
//!       -> sum -> out
//! ```
//!
//! What the measurements pin down, and how it is built here:
//!
//! * Crossover (section 5): a tree of first-order low-pass / high-pass pairs made with the
//!   bilinear transform and frequency pre-warping. `Lo = LP1`, `LoMid = HP1*LP2`,
//!   `Mid = HP1*HP2*LP3`, `HiMid = HP1*HP2*HP3*LP4`, `Hi = HP1*HP2*HP3*HP4`. This reproduces the
//!   measured complex band responses to 1e-6 and sums to exactly one.
//! * Static curve (section 4.1): inside one band the knee is hard and the ratio is the nominal
//!   one. The "soft, wide knee" and the "infinite ratio only reaches 2.9:1" of the table are what
//!   the broad band overlap makes of it once the bands are summed (a 4 kHz tone sits in three
//!   bands). Nothing is tabulated; the table falls out of the structure.
//! * Detector (sections 4.1, 4.6): mean square of the band signal (two poles), calibrated to the
//!   sine peak, with a faster path 3 dB under it for sudden steps and, for the crest settings, a
//!   peak path under it by the crest value. The detector input carries a small weighting.
//! * Timing (section 4.3): the gain moves at a constant rate in dB, 10 dB per attack time and
//!   9.75 dB per release time, with a hold of 20.5 ms before the release starts.
//! * Look-ahead (sections 4.3, 4.6): the audio delay is fixed; the look-ahead setting moves the
//!   gain curve earlier against the audio (by at most 3.3 attack times).
//! * Modes (sections 4.4, 4.5): downward, parallel (`0.5 * (dry + wet * compressed)`), parallel
//!   with one detector per channel, and a low-level lift.
//!
//! The per-band limiter is this project's own addition and is not derived from any measurement.

#![deny(unsafe_code)]

use olm_api::{Kind, Meters, Module, ParamDesc};

pub const BANDS: usize = 5;

/// The settle time is at least this many longest band release times. The band gain moves at a
/// constant 9.75 dB per release time; at least four release times are always allowed for the
/// hold, the gain smoother and the detector, and a larger reduction lengthens the settle (see
/// [`BandCompressor::settle_seconds`]).
pub const SETTLE_FACTOR: f32 = 4.0;
/// The loudest level the settle sizing assumes, dBFS. The largest reduction a band can reach is
/// its threshold below this level; above full scale a floating-point signal can leave more.
pub const SETTLE_WORST_LEVEL_DB: f32 = 0.0;
/// Extra release times on top of the reduction the settings can reach.
pub const SETTLE_RELEASE_MARGIN: f32 = 0.1;
/// The band limiter's envelope recovers exponentially, so it needs more time constants than the
/// linear band release: 14 put the remaining gain error below [`SETTLE_BOUND`].
pub const SETTLE_LIMITER_FACTOR: f32 = 14.0;
/// Extra time for the hold and the gain smoother, seconds.
pub const SETTLE_MARGIN_S: f32 = 0.2;
/// The largest change the settle may make to the output of the signal after it: 1e-6 of full
/// scale (-120 dBFS).
pub const SETTLE_BOUND: f32 = 1.0e-6;

// ---------------------------------------------------------------------------------------------
// Parameters
// ---------------------------------------------------------------------------------------------

pub const P_MODE: usize = 0;
pub const P_REFERENCE: usize = 1;
pub const P_LOOKAHEAD: usize = 2;
pub const P_DETECTOR: usize = 3;
pub const P_WET_GAIN: usize = 4;
pub const P_FLOOR_GUARD_THRESHOLD: usize = 5;
pub const P_FLOOR_GUARD_RATIO: usize = 6;
pub const P_SPLIT_1: usize = 7;
pub const P_SPLIT_2: usize = 8;
pub const P_SPLIT_3: usize = 9;
pub const P_SPLIT_4: usize = 10;
pub const P_BAND_LIMITER: usize = 11;
pub const P_BAND_LIMITER_RELEASE: usize = 12;
/// First per-band parameter. Band `b` (0 = lowest) uses `P_BAND_BASE + b * PER_BAND + offset`.
pub const P_BAND_BASE: usize = 13;
pub const PER_BAND: usize = 9;
pub const B_THRESHOLD: usize = 0;
pub const B_RATIO: usize = 1;
pub const B_ATTACK: usize = 2;
pub const B_RELEASE: usize = 3;
pub const B_MAKEUP: usize = 4;
pub const B_LIFT: usize = 5;
pub const B_SOLO: usize = 6;
pub const B_BYPASS: usize = 7;
pub const B_CEILING: usize = 8;
/// Where the detectors listen when the host feeds a key: 0 = the module's own input, 1 = the
/// key. Appended after the band parameters so no earlier index moves.
pub const P_KEY_SOURCE: usize = P_BAND_BASE + BANDS * PER_BAND;
pub const PARAM_COUNT: usize = P_KEY_SOURCE + 1;

/// Index of a per-band parameter.
pub const fn band_param(band: usize, offset: usize) -> usize {
    P_BAND_BASE + band * PER_BAND + offset
}

pub const MODE_DOWNWARD: f32 = 0.0;
pub const MODE_PARALLEL: f32 = 1.0;
pub const MODE_PARALLEL_UNLINKED: f32 = 2.0;
pub const MODE_LIFT: f32 = 3.0;

/// A ratio at or above this value is treated as infinite.
pub const RATIO_INFINITE: f32 = 100.0;
/// A wet gain at or below this value silences the compressed path (section 4.4, "Off").
pub const WET_OFF_DB: f32 = -40.0;
/// The two lower splits are switched off at or below this frequency: the band below the split
/// is then empty and its content passes to the band above (section 5).
pub const SPLIT_LOW_OFF_HZ: f32 = 20.0;
/// The two upper splits are switched off at or above this frequency: the band above the split
/// is then empty and its content stays in the band below (section 5).
pub const SPLIT_HIGH_OFF_HZ: f32 = 20000.0;
/// The audio delay, fixed, equal to the longest look-ahead.
pub const MAX_LOOKAHEAD_MS: f32 = 15.0;

static MODE_LABELS: [&str; 4] = ["Downward", "Parallel", "Parallel Unlinked", "Low-Level Lift"];
static KEY_SOURCE_LABELS: [&str; 2] = ["Internal", "External"];
static DETECTOR_LABELS: [&str; 9] =
    ["Peak", "Crest 6 dB", "Crest 10 dB", "Crest 12 dB", "Crest 14 dB", "Crest 16 dB", "Crest 20 dB", "Crest 24 dB", "RMS"];

macro_rules! band_params {
    ($id:literal, $name:literal, $thr:expr, $att:expr, $rel:expr) => {
        [
            ParamDesc::new(concat!($id, "Threshold"), concat!($name, " Threshold"), -25.0, 20.0, $thr, Kind::Db),
            ParamDesc::new(concat!($id, "Ratio"), concat!($name, " Ratio"), 1.0, RATIO_INFINITE, 2.0, Kind::Ratio).log(),
            ParamDesc::new(concat!($id, "Attack"), concat!($name, " Attack"), 0.3, 350.0, $att, Kind::Ms).log(),
            ParamDesc::new(concat!($id, "Release"), concat!($name, " Release"), 20.0, 7000.0, $rel, Kind::Ms).log(),
            ParamDesc::new(concat!($id, "Makeup"), concat!($name, " Make-Up"), -24.0, 12.0, 0.0, Kind::Db),
            ParamDesc::new(concat!($id, "Lift"), concat!($name, " Lift Amount"), 0.0, 50.0, 35.0, Kind::Percent),
            ParamDesc::toggle(concat!($id, "Solo"), concat!($name, " Solo"), false),
            ParamDesc::toggle(concat!($id, "Bypass"), concat!($name, " Bypass"), false),
            ParamDesc::new(concat!($id, "Ceiling"), concat!($name, " Limiter Ceiling"), -24.0, 0.0, -3.0, Kind::Db),
        ]
    };
}

const GLOBAL_PARAMS: [ParamDesc; P_BAND_BASE] = [
    ParamDesc::choice("mode", "Mode", &MODE_LABELS, 0),
    ParamDesc::new("referenceLevel", "Reference Level", -24.0, 0.0, -8.0, Kind::Db),
    ParamDesc::new("lookahead", "Look-Ahead", 0.0, MAX_LOOKAHEAD_MS, 10.0, Kind::Ms),
    ParamDesc::choice("detector", "Detector", &DETECTOR_LABELS, 8),
    ParamDesc::new("wetGain", "Parallel Wet Gain", WET_OFF_DB, 6.0, 0.0, Kind::Db),
    ParamDesc::new("floorGuardThreshold", "Floor Guard Threshold", -50.0, -3.0, -30.0, Kind::Db),
    ParamDesc::new("floorGuardRatio", "Floor Guard Ratio", 1.0, RATIO_INFINITE, 1.0, Kind::Ratio).log(),
    ParamDesc::new("split1", "Split 1 (Low | Low-Mid)", SPLIT_LOW_OFF_HZ, 4000.0, 125.0, Kind::Hz).log(),
    ParamDesc::new("split2", "Split 2 (Low-Mid | Mid)", SPLIT_LOW_OFF_HZ, 4000.0, 500.0, Kind::Hz).log(),
    ParamDesc::new("split3", "Split 3 (Mid | High-Mid)", 100.0, SPLIT_HIGH_OFF_HZ, 2000.0, Kind::Hz).log(),
    ParamDesc::new("split4", "Split 4 (High-Mid | High)", 100.0, SPLIT_HIGH_OFF_HZ, 8000.0, Kind::Hz).log(),
    ParamDesc::toggle("bandLimiter", "Band Limiter", false),
    ParamDesc::new("bandLimiterRelease", "Band Limiter Release", 10.0, 1000.0, 100.0, Kind::Ms).log(),
];

// Defaults per band: section 2 (indices 82 to 131) for the four bands the original exposes, and
// section 3 (the values its editor held) for the middle band.
const BAND_PARAMS: [[ParamDesc; PER_BAND]; BANDS] = [
    band_params!("low", "Low", -7.0, 50.0, 300.0),
    band_params!("lowMid", "Low-Mid", -7.0, 40.0, 250.0),
    band_params!("mid", "Mid", -8.0, 35.0, 200.0),
    band_params!("highMid", "High-Mid", -9.0, 30.0, 175.0),
    band_params!("high", "High", -10.0, 25.0, 150.0),
];

const fn build_params() -> [ParamDesc; PARAM_COUNT] {
    let mut out = [GLOBAL_PARAMS[0]; PARAM_COUNT];
    let mut i = 0;
    while i < P_BAND_BASE {
        out[i] = GLOBAL_PARAMS[i];
        i += 1;
    }
    let mut b = 0;
    while b < BANDS {
        let mut k = 0;
        while k < PER_BAND {
            out[P_BAND_BASE + b * PER_BAND + k] = BAND_PARAMS[b][k];
            k += 1;
        }
        b += 1;
    }
    out[P_KEY_SOURCE] = ParamDesc::choice("keySource", "Key Source", &KEY_SOURCE_LABELS, 0);
    out
}

static PARAMS: [ParamDesc; PARAM_COUNT] = build_params();

// ---------------------------------------------------------------------------------------------
// Constants fitted to the measurements
// ---------------------------------------------------------------------------------------------

/// The gain moves 10 dB in one attack time and 9.75 dB in one release time (section 4.3: release
/// 20 ms / 175 ms / 374 ms / 1.62 s give 63 % after 28 / 141 / 285 / 1180 ms from about 11 dB of
/// band reduction; attack 350 ms reaches about 5.8 dB of band reduction in 210 ms).
const ATTACK_DB_PER_TIME: f32 = 10.0;
const RELEASE_DB_PER_TIME: f32 = 9.75;
/// The reduction is held this long before the release starts (section 4.3 table "Lookahead and
/// attack overshoot" with look-ahead 0: release 63 % after 151 ms at release 175 ms, of which
/// the ramp itself takes about 126 ms; release 20 ms: 63 % after 28 ms with 10 ms look-ahead).
const HOLD_MS: f32 = 20.5;
/// Look-ahead (sections 4.3, 4.6): the whole gain curve, attack and release, is moved earlier by
/// the look-ahead time, but by no more than this many attack times. Round 5 data: with attack
/// 30 ms the release moves 10 ms and 15 ms earlier for 10 and 15 ms of look-ahead; with attack
/// 0.3 ms it moves 1.0 ms earlier for every look-ahead from 1 to 15 ms.
const ADVANCE_ATTACK_TIMES: f32 = 10.0 / 3.0;
/// Time constant of each of the two cascaded one-poles that average the squared signal. A
/// compromise between the measured burst reaction, a reading without ripple on low tones and
/// the pink-noise result (REPORT.md, open questions).
const RMS_TIME_MS: f32 = 2.0;
/// `RMS_TIME_MS` holds for a band whose lower edge is at this frequency; other bands scale it
/// with the edge ratio to the power `RMS_EDGE_POWER` (lower bands average longer). The edge of
/// the lowest band is taken as a quarter of the first split. Round 5 "band timing":
/// with a 0.3 ms attack the low, low-mid, high-mid and high bands reach 63 % after 3.7, 2.6,
/// 0.47 and 0.02 ms.
const RMS_REFERENCE_HZ: f32 = 2000.0;
const RMS_EDGE_POWER: f32 = 0.4;
/// A second, fast average of the squared signal (one pole, `FAST_TIME_RATIO` of the slow time)
/// sits `FAST_PATH_MARGIN_DB` under the slow one. It catches a sudden level step within a
/// fraction of a millisecond; the slow average then takes over. At 3 dB it can never exceed the
/// slow average on a steady sine of any frequency, so the static curve is not touched. (Attack
/// 0.3 ms curve: fast first part, then a tail; overshoot table of section 4.3.)
const FAST_TIME_RATIO: f32 = 0.125;
const FAST_PATH_MARGIN_DB: f32 = 3.0;
/// After the constant-rate stage the gain passes a one-pole smoother whose time constant is
/// `SOFT_K * sqrt(attack in ms)` ms. Empirical: the measured ramps start and end softly and lag
/// the ideal ramp by a time that grows roughly with the square root of the attack time.
const SOFT_K: f32 = 0.77;
/// Detector weighting (inferred from section 4.1, see REPORT.md): the level every band detector
/// reads on a sine differs from the band level by an amount that depends on the tone frequency
/// and not on the band: about -0.3 dB at 200 Hz, -0.2 dB at 1 kHz, +0.7 dB at 4 kHz (the same in
/// three bands) and +0.25 dB at 12 kHz. Modelled as a trim and a bell in front of the detector
/// crossover. (The 40 Hz tables ask for a much lower reading still; a detector high-pass that
/// gives it makes the pink-noise result of section 4.4 wrong by 1.4 dB, so it is left out.)
const DETECTOR_TRIM_DB: f32 = -0.3;
const WEIGHT_BELL_HZ: f64 = 6000.0;
const WEIGHT_BELL_Q: f64 = 0.6;
const WEIGHT_BELL_DB: f64 = 1.28;
/// Low-level lift (sections 4.4, 4.5): band gain = (1 - w) + w * (level / reference)^-p above
/// the threshold, constant below it: a dry path plus a compressor of ratio 1 / (1 - p) whose
/// output is brought back to the reference level. `w` is the lift amount. The six measured
/// lift curves are each fitted to 0.01 dB by one (w, p) pair (the default one, which has three
/// curves, to 0.14 dB); the largest is w = 0.5, p = 1
/// (half dry, half an infinite-ratio compressor). The table gives p for a given w.
const LIFT_W: [f32; 6] = [0.0, 0.03, 0.19, 0.35, 0.44, 0.5];
const LIFT_P: [f32; 6] = [0.3, 0.4, 0.53, 0.725, 0.88, 1.0];
/// The floor guard takes the lift back completely this many dB under its threshold when its
/// ratio is infinite (section 4.5, direction only).
const GUARD_SPAN_DB: f32 = 10.0;
/// Look-ahead of the added band limiter.
const LIMITER_WINDOW_MS: f32 = 1.5;

const LN10_OVER_20: f32 = 0.115_129_25;
const DB_PER_LN_POWER: f32 = 4.342_944_8; // 10 / ln(10)

#[inline]
fn db_to_lin(db: f32) -> f32 {
    (db * LN10_OVER_20).exp()
}

/// The detector's level in dB from its squared level: the one expression the gain computer and
/// the read-out use.
#[doc(hidden)]
#[inline]
pub fn detector_db(level2: f32) -> f32 {
    DB_PER_LN_POWER * (level2 + 1.0e-30).ln() + DETECTOR_TRIM_DB
}

/// The largest squared level whose [`detector_db`] is at most `threshold_db` (from the
/// analytic inverse, then single-ulp steps to the boundary), or -1 when even 0 is above it. The
/// steps find the same value as a bisection over all bit patterns would, because `detector_db` is
/// non-decreasing (below); `tests` checks both on half a million thresholds.
///
/// Proof that a level `x <= level_floor(t)` gives the target the logarithm would give:
/// `detector_db` is non-decreasing on 0 ..= infinity (each step is: `+ 1e-30` and the scaling
/// round monotonically, and the platform's `ln` is checked to be non-decreasing on every
/// single-precision value by `tests/detector_floor.rs`), so `detector_db(x) <= t`. Then
/// `detector_db(x) - t <= 0` exactly (an IEEE difference has the sign of the exact one and is 0
/// only for equal operands), `(..).max(0.0)` is `+0.0` and `+0.0 * slope` is `+0.0`. A NaN level
/// gives NaN, and `NaN.max(0.0)` is `+0.0` as well: the run marks a level whose logarithm it did
/// not take by NaN, which takes the same path. Infinity and NaN levels compare as above the
/// floor and as not above it, so the first takes the logarithm and the second is the NaN path,
/// both as the logarithm would. The Low-Level Lift uses the level beyond the threshold test
/// (its floor guard compares it again), so that mode always takes the logarithm.
fn level_floor(threshold_db: f32) -> f32 {
    // Both are finite (the threshold is a clamped parameter).
    if detector_db(0.0) > threshold_db {
        return -1.0;
    }
    if detector_db(f32::INFINITY) <= threshold_db {
        return f32::INFINITY;
    }
    // detector_db(0) <= threshold_db < detector_db(infinity): both loops end, the first at 0 at the latest
    let mut x = (((threshold_db - DETECTOR_TRIM_DB) / DB_PER_LN_POWER).exp() - 1.0e-30).max(0.0);
    while detector_db(x) > threshold_db {
        x = x.next_down();
    }
    while detector_db(x.next_up()) <= threshold_db {
        x = x.next_up();
    }
    x
}

// ---------------------------------------------------------------------------------------------
// Sliding maximum (monotonic wedge): the reference's hold, which the tests compare with
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
#[derive(Clone, Default)]
struct Wedge {
    val: Vec<f32>,
    idx: Vec<u32>,
    head: usize,
    len: usize,
    mask: usize,
    /// A NaN was pushed since the last `clear` (see `push`).
    nan_seen: bool,
}

#[cfg(test)]
impl Wedge {
    fn with_window(max_window: usize) -> Self {
        let cap = (max_window + 2).next_power_of_two();
        Self { val: vec![0.0; cap], idx: vec![0; cap], head: 0, len: 0, mask: cap - 1, nan_seen: false }
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
        self.nan_seen = false;
    }

    /// Adds `v` at sample `i` and returns the largest value of the last `window + 1` samples.
    ///
    /// Fast path, exact: without NaN the queue falls strictly from its front to its back (each
    /// push first removes every value at or under it), so a `v` at or above the front value
    /// would empty it in the first loop below; the loops then leave `v` alone at the head. A
    /// NaN never compares, so it can break that order, and it stays broken after the NaN has
    /// left the window when the caller skips counter values (a queue that is not pushed for a
    /// while, as the right channel's in the linked modes): so no fast path once a NaN was pushed,
    /// until the next `clear`. A NaN pushed into an empty queue sits at the head, where it fails
    /// the comparison itself, and the values behind it are in order.
    #[inline]
    fn push(&mut self, v: f32, i: u32, window: u32) -> f32 {
        if self.val.is_empty() {
            return v;
        }
        if self.len == 0 || (self.val[self.head] <= v && !self.nan_seen) {
            self.val[self.head] = v;
            self.idx[self.head] = i;
            self.len = 1;
            return v;
        }
        if v.is_nan() {
            self.nan_seen = true;
        }
        while self.len > 0 && self.val[(self.head + self.len - 1) & self.mask] <= v {
            self.len -= 1;
        }
        while self.len > 0 && i.wrapping_sub(self.idx[self.head]) > window {
            self.head = (self.head + 1) & self.mask;
            self.len -= 1;
        }
        if self.len > self.mask {
            self.head = (self.head + 1) & self.mask;
            self.len -= 1;
        }
        let t = (self.head + self.len) & self.mask;
        self.val[t] = v;
        self.idx[t] = i;
        self.len += 1;
        self.val[self.head]
    }
}

// ---------------------------------------------------------------------------------------------
// The holds as a block maximum, exact with NaN and -0 goals
// ---------------------------------------------------------------------------------------------

/// A lane that is not pushed at a sample (the right chains in the linked modes): no goal there.
/// No goal is ever -inf (they are finite, +inf or NaN).
const ABSENT: f32 = f32::NEG_INFINITY;

/// The hold of every chain as a sliding maximum over segments of `seg` = window / 2 samples
/// (rounded down), window = hold + 1. The window of the current sample is the end of the
/// segment before last (from position `p + 1 - window % 2` of it on, `p` being the current
/// sample's position in its own segment), all of the last segment, and the current segment so
/// far. So the hold is the larger of three rows: the running maximum of the current segment,
/// the maximum of the last one, and the suffix maximum of the one before. Those suffix maxima of
/// a segment are made while the next segment runs, one row per sample from its end, and are
/// complete before they are first read: every sample does the same work, none redoes a whole
/// window.
/// Without NaN and -0 in the window that is the queue's result to the bit (the largest value;
/// equal values other than the two zeros have equal bits, so the grouping cannot show). A lane
/// with a NaN or -0 goal in its window takes the queue's result from the same three parts
/// (`OddLanes`). The queue pops from its back every value at or under the one pushed, so a NaN,
/// which never compares, is never popped and pops nothing, and of equal values the later one
/// stays; its state depends only on the pushes inside the window, gaps included. So its head is
/// the largest goal from the window's start up to the oldest NaN in it, the later of equal ones,
/// or that NaN when no goal comes before it. Nothing is rebuilt. A lane that is not pushed is
/// absent from the ring, as the queue does not see it either.
/// `clear` rewrites no row: the rows from before it count as absent (see `since`).
#[derive(Clone, Default)]
struct BlockMax {
    /// The goals by sample (`counter` modulo its length, a power of two), absent lanes -inf.
    raw: Vec<[f32; LANES]>,
    /// Samples per segment, and `window - 2 * seg` (0 or 1).
    seg: usize,
    odd_window: usize,
    /// The suffix maxima of the segment before last, read now, and of the last segment, made
    /// now from its end; `seg + 1` rows each, the last one -inf.
    older: Vec<[f32; LANES]>,
    last: Vec<[f32; LANES]>,
    /// `seg + 1` rows of -inf, never written: read in place of `older` while the segment before
    /// last is from before the last `clear`.
    blank: Vec<[f32; LANES]>,
    /// Samples since the last `clear`, saturating. Segments start at the clear, so for its first
    /// two segments the segment before last is stale and `blank` is read instead (and no
    /// `Odd` of it is kept); the first segment's suffix maxima are made from stale rows, and only
    /// read (as `older`) in the second, so never; from the second segment on they are made from
    /// rows written since.
    since: u32,
    /// The maximum of the last segment.
    whole: [f32; LANES],
    /// The running maximum of the last segment from its end (the row `last` takes next).
    pass: [f32; LANES],
    /// The maximum of the current segment so far, and the position in it (both as of the start
    /// of a call, while it runs).
    prefix: [f32; LANES],
    pos: usize,
    /// The lanes with a NaN or -0 goal in the window.
    odd: OddLanes,
}

/// A segment's NaN and -0 goals, per lane, from the lane's first such goal in the segment on.
#[derive(Clone, Copy)]
struct Odd {
    /// Some lane has one.
    any: bool,
    /// The lane has one.
    odd: [bool; LANES],
    /// The largest goal before the first NaN (all of them without one), the later of equal
    /// ones; -inf for none.
    pre: [f32; LANES],
    /// The first NaN, -inf for none.
    first_nan: [f32; LANES],
    /// The position of the last NaN plus one, 0 for none.
    last_nan: [usize; LANES],
}

impl Default for Odd {
    fn default() -> Self {
        Self { any: false, odd: [false; LANES], pre: [ABSENT; LANES], first_nan: [ABSENT; LANES], last_nan: [0; LANES] }
    }
}

/// What the lanes with a NaN or -0 goal in the window need besides the block maximum's rows.
/// Kept by `odd_lanes`, which runs for every sample while such a lane is alive, so for every
/// sample of the segments after one with such a goal (the window is longer than a segment).
#[derive(Clone, Default)]
struct OddLanes {
    /// Per lane: the sample of the last NaN or -0 goal while it may be in the window.
    odd_at: [Option<u32>; LANES],
    /// Some lane has an `odd_at`.
    alive: bool,
    /// The current segment, the last one and the one before.
    cur: Odd,
    last: Odd,
    before: Odd,
    /// The suffix maxima of the last segment and of the one before, as `BlockMax::last` and
    /// `older` but restarting at every NaN (`restart_back`), the later of equal goals: made and
    /// read while that segment has a NaN or -0 goal. `seg + 1` rows each, the last one -inf.
    last_rows: Vec<[f32; LANES]>,
    older_rows: Vec<[f32; LANES]>,
    /// The running row of `last_rows`, from the last segment's end.
    back: [f32; LANES],
    /// The current segment's running maximum (`BlockMax`'s `prefix`) up to the sample before
    /// `run_next`; at any other sample, or at a segment's start, it is made again.
    run: [f32; LANES],
    run_next: Option<u32>,
    /// The counter at the start of the current call to `run`.
    c0: u32,
    /// `BlockMax`'s `seg` and `odd_window`.
    seg: usize,
    odd_window: usize,
}

impl OddLanes {
    /// Everything but the rows, which are read only after being written since.
    fn clear(&mut self) {
        self.odd_at = [None; LANES];
        self.alive = false;
        self.cur = Odd::default();
        self.last = Odd::default();
        self.before = Odd::default();
        self.run_next = None;
    }
}

/// The larger of two goals, the later one when they are equal (the two zeros); neither is NaN.
#[inline(always)]
fn max_later(earlier: f32, later: f32) -> f32 {
    if later >= earlier {
        later
    } else {
        earlier
    }
}

/// A row of the suffix maxima that restart at every NaN, from the goal `x` and the next row `n`:
/// the largest goal from here up to the next NaN, the later of equal ones, or that NaN when no
/// goal comes before it.
#[inline(always)]
fn restart_back(x: f32, n: f32) -> f32 {
    if x.is_nan() {
        x
    } else if n.is_nan() {
        if x == ABSENT {
            n
        } else {
            x
        }
    } else {
        max_later(x, n)
    }
}

impl BlockMax {
    fn with_window(hold: usize) -> Self {
        let window = hold + 1;
        // a power of two of at least `window` rows: the backward pass reads `2 * seg - 1` back
        let size = window.next_power_of_two();
        let seg = window / 2;
        let mut s = Self {
            raw: vec![[ABSENT; LANES]; size],
            seg,
            odd_window: window % 2,
            older: vec![[ABSENT; LANES]; seg + 1],
            last: vec![[ABSENT; LANES]; seg + 1],
            blank: vec![[ABSENT; LANES]; seg + 1],
            ..Self::default()
        };
        (s.odd.seg, s.odd.odd_window) = (seg, window % 2);
        s.odd.last_rows = vec![[ABSENT; LANES]; seg + 1];
        s.odd.older_rows = vec![[ABSENT; LANES]; seg + 1];
        s.clear();
        s
    }

    /// The state of a fresh object, in constant time: no row is rewritten (see `since`).
    fn clear(&mut self) {
        self.since = 0;
        self.whole = [ABSENT; LANES];
        self.pass = [ABSENT; LANES];
        self.prefix = [ABSENT; LANES];
        self.pos = 0;
        self.odd.clear();
    }

    /// The goals of lanes `0..CHAINS` at samples `c0`, `c0 + 1`, ... in (a row per sample),
    /// their held values out (as a queue per lane pushed with `(goal, c, hold)` would give them).
    /// Called for every sample the module counts, `hold` fixed since the last `clear`. The
    /// running rows stay in locals for the whole call, which goes in stretches inside one segment.
    #[inline(always)]
    fn run<const CHAINS: usize>(&mut self, rows: &mut [[f32; LANES]], c0: u32, hold: u32) {
        let seg = self.seg;
        if seg == 0 {
            // Not prepared, or a window of one sample: the goal itself, as the queue gives it.
            return;
        }
        self.odd.c0 = c0;
        let (mut prefix, mut whole, mut pass, mut p) = (self.prefix, self.whole, self.pass, self.pos);
        let odd_window = self.odd_window;
        let raw = &mut self.raw[..];
        let mask = raw.len() - 1;
        let mut c = c0;
        let mut rest = rows;
        while !rest.is_empty() {
            let len = (seg - p).min(rest.len());
            let (now, later) = core::mem::take(&mut rest).split_at_mut(len);
            rest = later;
            let q = p + 1 - odd_window;
            let older = if (self.since as usize) < 2 * seg { &self.blank[q..q + len] } else { &self.older[q..q + len] };
            let last = &mut self.last[seg - p - len..seg - p];
            // one row of the last segment's suffix maxima per sample, from its end (c - 2p - 1)
            let mut back = 2 * p as u32 + 1;
            for ((goals, older), last) in now.iter_mut().zip(older).zip(last.iter_mut().rev()) {
                let mut row = [ABSENT; LANES];
                row[..CHAINS].copy_from_slice(&goals[..CHAINS]);
                raw[c as usize & mask] = row;
                let r = &raw[c.wrapping_sub(back) as usize & mask];
                for j in 0..LANES {
                    pass[j] = r[j].max(pass[j]);
                }
                *last = pass;
                let mut held = [0.0f32; LANES];
                for j in 0..LANES {
                    // `max` passes over a NaN; such a window takes `odd_lanes` below
                    prefix[j] = prefix[j].max(row[j]);
                    held[j] = prefix[j].max(whole[j].max(older[j]));
                }
                let mut odd = false;
                for v in &row[..CHAINS] {
                    odd |= v.is_nan() | (v.to_bits() == 0x8000_0000);
                }
                if odd || self.odd.alive {
                    odd_lanes::<CHAINS>(&mut self.odd, raw, &row, older, &mut held, c, hold, back, &self.prefix, &self.whole);
                }
                goals[..CHAINS].copy_from_slice(&held[..CHAINS]);
                c = c.wrapping_add(1);
                back += 2;
            }
            self.since = self.since.saturating_add(len as u32);
            p += len;
            if p == seg {
                // The segment is complete: it becomes the last one, the last one the one before.
                whole = prefix;
                self.whole = whole;
                prefix = [ABSENT; LANES];
                pass = [ABSENT; LANES];
                core::mem::swap(&mut self.older, &mut self.last);
                let o = &mut self.odd;
                if o.cur.any | o.last.any | o.before.any {
                    o.before = o.last;
                    o.last = o.cur;
                    o.cur = Odd::default();
                    o.back = [ABSENT; LANES];
                    core::mem::swap(&mut o.older_rows, &mut o.last_rows);
                }
                p = 0;
            }
        }
        (self.prefix, self.whole, self.pass, self.pos) = (prefix, whole, pass, p);
    }
}

/// The lanes with a NaN or -0 goal in the window take the queue's result (see `BlockMax`), for
/// the sample `c`, which makes row `c - back` of the last segment's suffix maxima. `older` is
/// the block maximum's suffix row of the segment before last; `prefix` and `whole` are
/// `BlockMax`'s as of the call's start, the second kept current at each segment's end. A free
/// function of `BlockMax`'s fields, so that `run` keeps its rows borrowed and its running rows
/// in locals.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
fn odd_lanes<const CHAINS: usize>(s: &mut OddLanes, raw: &[[f32; LANES]], row: &[f32; LANES], older: &[f32; LANES], held: &mut [f32; LANES], c: u32, hold: u32, back: u32, prefix: &[f32; LANES], whole: &[f32; LANES]) {
    let mask = raw.len() - 1;
    let seg = s.seg;
    // the position in the current segment, the start of its stretch in this call (the first
    // stretch starts at `BlockMax::pos`, the others at 0), and the first position of the
    // segment before last in the window
    let at = (back as usize - 1) / 2;
    let p = at.saturating_sub(c.wrapping_sub(s.c0) as usize);
    let q = at + 1 - s.odd_window;
    if at == 0 || s.run_next != Some(c) {
        // Not run for every row of the segment so far: its maximum again, from the call's start
        // at the most (`prefix` holds the rows before that), so never more rows than the call's.
        let mut m = if p == 0 { [ABSENT; LANES] } else { *prefix };
        for k in p..at {
            let r = &raw[c.wrapping_sub((at - k) as u32) as usize & mask];
            for j in 0..LANES {
                m[j] = m[j].max(r[j]);
            }
        }
        s.run = m;
    }
    for j in 0..LANES {
        s.run[j] = s.run[j].max(row[j]);
    }
    s.run_next = Some(c.wrapping_add(1));
    if s.last.any {
        // The last segment's rows that restart at its NaNs, one per sample from its end, as in
        // `run` (its NaN or -0 keeps a lane alive for every sample of this segment).
        let r = &raw[c.wrapping_sub(2 * at as u32 + 1) as usize & mask];
        for j in 0..LANES {
            s.back[j] = restart_back(r[j], s.back[j]);
        }
        s.last_rows[seg - 1 - at] = s.back;
    }
    let mut alive = false;
    for j in 0..2 * BANDS {
        let x = row[j];
        let odd = j < CHAINS && (x.is_nan() || x.to_bits() == 0x8000_0000);
        let cur = &mut s.cur;
        if cur.odd[j] {
            if x.is_nan() {
                if !cur.first_nan[j].is_nan() {
                    cur.first_nan[j] = x;
                }
                cur.last_nan[j] = at + 1;
            } else if !cur.first_nan[j].is_nan() {
                cur.pre[j] = max_later(cur.pre[j], x);
            }
        } else if odd {
            cur.any = true;
            cur.odd[j] = true;
            if x.is_nan() {
                // `max` passed over it: the largest goal before it
                cur.pre[j] = s.run[j];
                cur.first_nan[j] = x;
                cur.last_nan[j] = at + 1;
            } else {
                // a zero only when nothing before was larger, and then the later zero is this -0
                cur.pre[j] = if s.run[j] == 0.0 { -0.0 } else { s.run[j] };
            }
        }
        if odd {
            s.odd_at[j] = Some(c);
        }
        let Some(t) = s.odd_at[j] else { continue };
        if c.wrapping_sub(t) > hold {
            s.odd_at[j] = None;
            continue;
        }
        alive = true;
        if j >= CHAINS {
            continue;
        }
        let r0 = if s.before.any { s.older_rows[q][j] } else { older[j] };
        held[j] = if s.before.last_nan[j] > q {
            // a NaN in the segment before last: its suffix maxima stop there
            r0
        } else {
            let (pre, nan) = if s.last.odd[j] { (s.last.pre[j], s.last.first_nan[j]) } else { (whole[j], ABSENT) };
            let acc = max_later(r0, pre);
            if nan.is_nan() {
                if acc == ABSENT {
                    nan
                } else {
                    acc
                }
            } else {
                let (pre, nan) = if cur.odd[j] { (cur.pre[j], cur.first_nan[j]) } else { (s.run[j], ABSENT) };
                let acc = max_later(acc, pre);
                if nan.is_nan() && acc == ABSENT {
                    nan
                } else {
                    acc
                }
            }
        };
    }
    s.alive = alive;
}

// ---------------------------------------------------------------------------------------------
// The band limiters, as lanes
// ---------------------------------------------------------------------------------------------

/// Rows per group of the band limiters' minimum (see `Limiters`).
const GROUP: usize = 32;

/// The added band limiters of the five bands side by side (lane = band), each linked over both
/// channels of its band. Every band has the same window, so the three rings (the minimum's
/// block, the box average and the audio delay) share one position: a ring is one row per
/// position. Each lane is the scalar limiter of its band, operation for operation (the sliding
/// minimum regroups only `min`s of envelopes, which are never NaN or -0, so its value is the
/// queue's to the bit).
#[derive(Clone, Default)]
struct Limiters {
    env: [f32; BANDS],
    /// Sliding minimum of the last `window` envelopes, by two passes over one block: the prefix
    /// minimum of the current block and the suffix minimum of the previous one. The suffix
    /// minima are made in groups of `GROUP` rows, so that no sample redoes a whole block: per
    /// position to the end of its group when the group is complete, per group to the end of the
    /// block when the block is complete (`groups`, and a last row of +inf), and a group's rows
    /// joined with the groups after it just before the next block reads them.
    block: Vec<[f32; BANDS]>,
    suffix: Vec<[f32; BANDS]>,
    groups: Vec<[f32; BANDS]>,
    prefix: [f32; BANDS],
    min_pos: usize,
    /// Box average of the last `window` minima (f64 sum).
    box_ring: Vec<[f32; BANDS]>,
    box_sum: [f64; BANDS],
    box_pos: usize,
    /// Audio delay of `window - 1` samples, lanes `ch * BANDS + b`.
    delay: Vec<[f32; 2 * BANDS]>,
    delay_pos: usize,
}

impl Limiters {
    /// `window` is at least 2 (see `prepare`), so no ring is empty.
    fn with_window(window: usize) -> Self {
        let mut s = Self {
            block: vec![[0.0; BANDS]; window],
            suffix: vec![[f32::INFINITY; BANDS]; window],
            groups: vec![[f32::INFINITY; BANDS]; window.div_ceil(GROUP) + 1],
            box_ring: vec![[1.0; BANDS]; window],
            delay: vec![[0.0; 2 * BANDS]; window - 1],
            ..Self::default()
        };
        s.clear();
        s
    }

    fn clear(&mut self) {
        self.env = [1.0; BANDS];
        self.min_pos = 0;
        self.prefix = [f32::INFINITY; BANDS];
        self.suffix.as_flattened_mut().fill(f32::INFINITY);
        self.groups.as_flattened_mut().fill(f32::INFINITY);
        self.box_ring.as_flattened_mut().fill(1.0);
        self.box_sum = [self.box_ring.len() as f64; BANDS];
        self.delay.as_flattened_mut().fill(0.0);
        self.box_pos = 0;
        self.delay_pos = 0;
    }

    /// The rows of the sliding minimum at the end of a group (position `p` of the block of
    /// `len`): the group's suffix minima and its minimum; at the end of the block the minima from
    /// each group on and its first group joined, otherwise the next group of the previous block
    /// joined, from row `p + 1` on: the row this sample reads next, which must be complete by then.
    #[inline(never)]
    fn group_end(&mut self, p: usize, len: usize) {
        let mut m = self.block[p];
        self.suffix[p] = m;
        for q in (p - p % GROUP..p).rev() {
            for (lane, v) in m.iter_mut().zip(self.block[q]) {
                *lane = v.min(*lane);
            }
            self.suffix[q] = m;
        }
        self.groups[p / GROUP] = m;
        let first = if p + 1 == len {
            let mut m = [f32::INFINITY; BANDS];
            for g in self.groups[..=p / GROUP].iter_mut().rev() {
                for (lane, v) in m.iter_mut().zip(*g) {
                    *lane = v.min(*lane);
                }
                *g = m;
            }
            0
        } else {
            p + 1
        };
        let outer = self.groups[first / GROUP + 1];
        for r in &mut self.suffix[first..(first + GROUP).min(len)] {
            for (lane, v) in r.iter_mut().zip(outer) {
                *lane = lane.min(v);
            }
        }
    }

    /// One sample of every band: `band_out` (lanes `ch * BANDS + b`) in, the limited samples
    /// out; returns the gain each band applied.
    #[inline(always)]
    fn run(&mut self, band_out: &mut [f32; 2 * BANDS], ceiling: &[f32; BANDS], release: f32) -> [f32; BANDS] {
        let len = self.box_ring.len();
        if len == 0 {
            // Not prepared: no window, as the scalar limiter without one.
            return [1.0; BANDS];
        }
        let mut env = self.env;
        for b in 0..BANDS {
            let peak = band_out[b].abs().max(band_out[BANDS + b].abs());
            let need = if peak > ceiling[b] { ceiling[b] / peak } else { 1.0 };
            env[b] = need.min(env[b] + (1.0 - env[b]) * release);
        }
        self.env = env;
        // The sliding minimum.
        let p = self.min_pos;
        self.block[p] = env;
        if (p + 1).is_multiple_of(GROUP) || p + 1 == len {
            self.group_end(p, len);
        }
        let prev = if p + 1 < len { self.suffix[p + 1] } else { [f32::INFINITY; BANDS] };
        let mut floor = [0.0f32; BANDS];
        for b in 0..BANDS {
            self.prefix[b] = if p == 0 { env[b] } else { self.prefix[b].min(env[b]) };
            floor[b] = self.prefix[b].min(prev[b]);
        }
        self.min_pos = if p + 1 == len { 0 } else { p + 1 };
        if p + 1 == len {
            self.prefix = [f32::INFINITY; BANDS];
        }
        // The box average of the minima.
        let p = self.box_pos;
        self.box_pos = if p + 1 == len { 0 } else { p + 1 };
        let old = self.box_ring[p];
        self.box_ring[p] = floor;
        let mut gain = [0.0f32; BANDS];
        for b in 0..BANDS {
            self.box_sum[b] += floor[b] as f64 - old[b] as f64;
            gain[b] = ((self.box_sum[b] / len as f64) as f32).min(1.0);
        }
        // The delayed audio under that gain, clamped to the ceiling.
        let q = self.delay_pos;
        self.delay_pos = if q + 1 == len - 1 { 0 } else { q + 1 };
        let delayed = self.delay[q];
        self.delay[q] = *band_out;
        for b in 0..BANDS {
            band_out[b] = (delayed[b] * gain[b]).clamp(-ceiling[b], ceiling[b]);
            band_out[BANDS + b] = (delayed[BANDS + b] * gain[b]).clamp(-ceiling[b], ceiling[b]);
        }
        gain
    }
}

// ---------------------------------------------------------------------------------------------
// Crossover: four first-order splits in a tree (section 5)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Split {
    Active,
    /// The band below the split is empty.
    LowerEmpty,
    /// The band above the split (and everything above it) is empty.
    UpperEmpty,
}

#[derive(Clone, Copy)]
struct Crossover {
    /// g / (1 + g) with g = tan(pi * f / sample rate): the trapezoidal one-pole low-pass, which
    /// is the bilinear low-pass with pre-warping. High-pass = input - low-pass, exactly.
    coef: [f64; 4],
    kind: [Split; 4],
    /// Per split, the left and the right channel side by side (two lanes).
    state: [[f64; 2]; 4],
}

impl Crossover {
    fn new() -> Self {
        Self { coef: [0.0; 4], kind: [Split::Active; 4], state: [[0.0; 2]; 4] }
    }

    fn reset(&mut self) {
        self.state = [[0.0; 2]; 4];
    }

    /// Both channels at once, lane `ch` being channel `ch`: each lane is the scalar split of
    /// that channel, operation for operation. Writes band `b`, channel `ch` to `out[ch * BANDS + b]`.
    #[inline(always)]
    fn split2(&mut self, x: [f32; 2], out: &mut [f32; 2 * BANDS]) {
        let mut rest = [x[0] as f64, x[1] as f64];
        for k in 0..4 {
            let low = match self.kind[k] {
                Split::Active => {
                    let st = &mut self.state[k];
                    let c = self.coef[k];
                    let v = [(rest[0] - st[0]) * c, (rest[1] - st[1]) * c];
                    let y = [v[0] + st[0], v[1] + st[1]];
                    *st = [y[0] + v[0] + 1.0e-30, y[1] + v[1] + 1.0e-30];
                    y
                }
                Split::LowerEmpty => [0.0; 2],
                Split::UpperEmpty => rest,
            };
            out[k] = low[0] as f32;
            out[BANDS + k] = low[1] as f32;
            rest = [rest[0] - low[0], rest[1] - low[1]];
        }
        out[4] = rest[0] as f32;
        out[9] = rest[1] as f32;
    }
}

/// Detector weighting: a bell, per channel.
#[derive(Clone, Copy)]
struct Weighting {
    b: [f64; 3],
    a: [f64; 2],
    /// `state[j]` is memory `j` of the left and the right channel (two lanes).
    state: [[f64; 2]; 2],
}

impl Weighting {
    fn new() -> Self {
        Self { b: [1.0, 0.0, 0.0], a: [0.0; 2], state: [[0.0; 2]; 2] }
    }

    fn set(&mut self, sr: f64) {
        let amp = 10f64.powf(WEIGHT_BELL_DB / 40.0);
        let w = 2.0 * core::f64::consts::PI * WEIGHT_BELL_HZ.min(0.45 * sr) / sr;
        let alpha = w.sin() / (2.0 * WEIGHT_BELL_Q);
        let a0 = 1.0 + alpha / amp;
        self.b = [(1.0 + alpha * amp) / a0, -2.0 * w.cos() / a0, (1.0 - alpha * amp) / a0];
        self.a = [-2.0 * w.cos() / a0, (1.0 - alpha / amp) / a0];
    }

    /// Both channels at once; each lane is the scalar biquad of its channel.
    #[inline(always)]
    fn run2(&mut self, x: [f32; 2]) -> [f32; 2] {
        let [s0, s1] = &mut self.state;
        let (b, a) = (self.b, self.a);
        let h = [x[0] as f64, x[1] as f64];
        let y = [b[0] * h[0] + s0[0], b[0] * h[1] + s0[1]];
        *s0 = [b[1] * h[0] - a[0] * y[0] + s1[0] + 1.0e-30, b[1] * h[1] - a[0] * y[1] + s1[1] + 1.0e-30];
        *s1 = [b[2] * h[0] - a[1] * y[0], b[2] * h[1] - a[1] * y[1]];
        [y[0] as f32, y[1] as f32]
    }
}

// ---------------------------------------------------------------------------------------------
// The gain chains and their detectors, as lanes
// ---------------------------------------------------------------------------------------------

/// Lane `ch * BANDS + b` is band `b`, channel `ch`; the last two lanes are padding.
const LANES: usize = 12;
/// Samples per chunk of the staged loop (`run_lanes` without the silence logic).
const STAGE_CHUNK: usize = 32;

/// The detector memories of all ten chains side by side (every chain's three one-poles, as
/// [`BandCompressor::run`] used to keep them per chain), and their coefficients.
#[derive(Clone, Copy, Default)]
struct Detectors {
    mean_square_1: [f32; LANES],
    mean_square: [f32; LANES],
    fast_square: [f32; LANES],
    rms_coef: [f32; LANES],
    fast_coef: [f32; LANES],
}

impl Detectors {
    /// One sample of every chain: each lane is the scalar code of its chain, operation for
    /// operation (`a += b + c` is `a + (b + c)`), and `fast2` is `2.0 * fast_k` (Rust reads
    /// `2.0 * fast_k * fast_square` from the left). Returns the squared level of each lane.
    #[inline(always)]
    fn run(&mut self, x: &[f32; 2 * BANDS], peak_only: bool, fast2: f32, crest_k: f32) -> [f32; LANES] {
        let mut sq = [0.0f32; LANES];
        for j in 0..2 * BANDS {
            sq[j] = x[j] * x[j];
        }
        let mut level2 = [0.0f32; LANES];
        for j in 0..LANES {
            let m1 = self.mean_square_1[j] + (self.rms_coef[j] * (sq[j] - self.mean_square_1[j]) + 1.0e-30);
            self.mean_square_1[j] = m1;
            self.mean_square[j] += self.rms_coef[j] * (m1 - self.mean_square[j]);
            self.fast_square[j] += self.fast_coef[j] * (sq[j] - self.fast_square[j]) + 1.0e-30;
            level2[j] = (2.0 * self.mean_square[j]).max(fast2 * self.fast_square[j]).max(sq[j] * crest_k);
        }
        if peak_only {
            sq
        } else {
            level2
        }
    }
}

#[derive(Clone, Default)]
struct Band {
    // Derived from parameters.
    threshold_abs: f32,
    /// Levels at or under this need no logarithm (see [`level_floor`]); -1 in the lift mode.
    level_floor: f32,
    /// The threshold bits `level_floor` was last found for, and that floor (`set_param` runs
    /// `update` for every parameter, and the search costs about 40 logarithms).
    floor_memo: Option<(u32, f32)>,
    slope: f32,
    up: f32,
    down: f32,
    advance: u32,
    soft: f32,
    rms_coef: f32,
    fast_coef: f32,
    makeup_db: f32,
    makeup_lin: f32,
    lift_w: f32,
    lift_p: f32,
    lift_rest_db: f32,
    lift_threshold_rel: f32,
    solo: bool,
    bypass: bool,
    ceiling_lin: f32,
    // Meter.
    deepest: f32,
    // Read-out for the editor (`view`), of the last block.
    view_detector: f32,
    view_output: f32,
    view_gain: f32,
    view_channel: [f32; 2],
}

/// The five-band compressor. See the crate documentation.
pub struct BandCompressor {
    values: [f32; PARAM_COUNT],
    sample_rate: f32,
    bands: [Band; BANDS],
    xover: Crossover,
    key_xover: Crossover,
    weighting: Weighting,
    detectors: Detectors,
    limiters: Limiters,
    /// Per chain (lane): the hold (as block maxima), the constant-rate depth and the smoothed depth.
    block_max: BlockMax,
    chain_depth: [f32; LANES],
    chain_smooth: [f32; LANES],
    /// The audio delay of every band and channel, one row per ring position (lane `ch * BANDS + b`).
    delay_rows: Vec<[f32; 2 * BANDS]>,
    /// The gain history of every chain, laid out as `delay_rows`.
    history_rows: Vec<[f32; 2 * BANDS]>,
    // Derived, global.
    mode: u8,
    reference: f32,
    look: u32,
    max_delay: u32,
    hold: u32,
    ring_mask: u32,
    counter: u32,
    peak_only: bool,
    crest_k: f32,
    fast_k: f32,
    wet_lin: f32,
    guard_abs: f32,
    guard_slope: f32,
    any_solo: bool,
    limiter_on: bool,
    limiter_window: u32,
    limiter_release: f32,
    meters: Meters,
    /// The editor read-out of the last block (see [`view`]).
    view: [f32; view::LEN],
    /// Length of the current run of exact digital silence, in samples.
    silent: u64,
    /// The silence run has reached the settle time and the state is fresh already.
    settled: bool,
    /// No sample was processed since `reset` last cleared the rings and the band limiters, so they
    /// are still a fresh object's: the reset at the first sound after a settled pause skips them.
    rings_fresh: bool,
    /// Tests only: the silence detection is off and the audio path is the old one.
    settle_enabled: bool,
    /// Tests only: a deliberate fault of the skipped logarithm (see `set_skip_fault`).
    #[cfg(test)]
    skip_fault: u8,
}

impl Default for BandCompressor {
    fn default() -> Self {
        let mut values = [0.0; PARAM_COUNT];
        for (v, p) in values.iter_mut().zip(PARAMS.iter()) {
            *v = p.default;
        }
        let mut s = Self {
            values,
            sample_rate: 48000.0,
            bands: Default::default(),
            xover: Crossover::new(),
            key_xover: Crossover::new(),
            weighting: Weighting::new(),
            detectors: Detectors::default(),
            limiters: Limiters::default(),
            block_max: BlockMax::default(),
            chain_depth: [0.0; LANES],
            chain_smooth: [0.0; LANES],
            delay_rows: Vec::new(),
            history_rows: Vec::new(),
            mode: 0,
            reference: -8.0,
            look: 0,
            max_delay: 0,
            hold: 0,
            ring_mask: 0,
            counter: 0,
            peak_only: false,
            crest_k: 0.0,
            fast_k: 0.5,
            wet_lin: 1.0,
            guard_abs: -38.0,
            guard_slope: 0.0,
            any_solo: false,
            limiter_on: false,
            limiter_window: 2,
            limiter_release: 0.0,
            meters: Meters::default(),
            view: [0.0; view::LEN],
            silent: 0,
            settled: false,
            rings_fresh: false,
            settle_enabled: true,
            #[cfg(test)]
            skip_fault: 0,
        };
        s.prepare(48000.0, 512);
        s
    }
}

impl BandCompressor {
    pub fn new() -> Self {
        Self::default()
    }

    /// The value a parameter currently has (after clamping).
    pub fn param(&self, index: usize) -> f32 {
        self.values.get(index).copied().unwrap_or(0.0)
    }

    /// Tests only: turn the silence detection off, so `process` is exactly the old audio path.
    /// Not a parameter and not for hosts.
    #[doc(hidden)]
    pub fn set_silence_settle(&mut self, enabled: bool) {
        self.settle_enabled = enabled;
    }

    /// Tests only: 1 loosens the level under which the logarithm is skipped by 0.1 %, 2 skips it in
    /// the Low-Level Lift too. Both must change the output (`skip_fault_tests`).
    #[cfg(test)]
    pub fn set_skip_fault(&mut self, fault: u8) {
        self.skip_fault = fault;
        self.update();
    }

    /// Low-Level Lift with Floor Guard on keeps its memory through a pause: silence is not rest
    /// for it, so it must not reset there and must sound as it did before this change. In that
    /// mode the store simply does not use the stems prepared ahead.
    fn resets_after_silence(&self) -> bool {
        !(self.mode == MODE_LIFT as u8 && self.values[P_FLOOR_GUARD_RATIO] > 1.0)
    }

    /// Seconds of exact digital silence after which `process` resets the module to its fresh
    /// state. Follows the settings: the band gain moves at 9.75 dB per release time, so the time
    /// covers the largest reduction the thresholds can reach (a threshold 49 dB under full scale
    /// needs five release times); the band limiter's exponential envelope, when it is on, needs
    /// its own count; the hold and the smoother are covered by [`SETTLE_MARGIN_S`].
    pub fn settle_seconds(&self) -> f32 {
        let mut longest_release = 0.0f32;
        let mut releases = SETTLE_FACTOR;
        for b in 0..BANDS {
            let release = self.values[band_param(b, B_RELEASE)] * 0.001;
            longest_release = longest_release.max(release);
            let ratio = self.values[band_param(b, B_RATIO)];
            let slope = if ratio >= RATIO_INFINITE { 1.0 } else { 1.0 - 1.0 / ratio.max(1.0) };
            let threshold_abs = self.values[P_REFERENCE] + self.values[band_param(b, B_THRESHOLD)];
            let gap = (SETTLE_WORST_LEVEL_DB - threshold_abs).max(0.0) * slope;
            releases = releases.max(gap / RELEASE_DB_PER_TIME + SETTLE_RELEASE_MARGIN);
        }
        let mut settle = releases * longest_release;
        if self.values[P_BAND_LIMITER] >= 0.5 {
            let limiter_release = self.values[P_BAND_LIMITER_RELEASE] * 0.001;
            settle = settle.max(SETTLE_LIMITER_FACTOR * limiter_release);
        }
        settle + SETTLE_MARGIN_S
    }

    /// [`Self::settle_seconds`] at the sample rate of the last `prepare`.
    pub fn settle_samples(&self) -> u64 {
        (self.settle_seconds() as f64 * self.sample_rate as f64).ceil() as u64
    }

    fn update(&mut self) {
        let sr = self.sample_rate;
        let v = &self.values;
        self.mode = v[P_MODE].round().clamp(0.0, 3.0) as u8;
        self.reference = v[P_REFERENCE];
        self.look = ((v[P_LOOKAHEAD] * 0.001 * sr).round() as u32).min(self.max_delay);

        // Detector (section 4.6). Index 0 is peak, 8 is RMS, between them a crest limit.
        let det = v[P_DETECTOR].round().clamp(0.0, 8.0) as usize;
        const CREST_DB: [f32; 9] = [0.0, 6.0, 10.0, 12.0, 14.0, 16.0, 20.0, 24.0, f32::INFINITY];
        self.peak_only = det == 0;
        // A crest limit: the peak path sits (crest - 3 dB) under the level a sine would read, so
        // it only wins on signals whose crest factor exceeds the setting. RMS: no peak path.
        self.crest_k = if det == 8 { 0.0 } else { db_to_lin(-2.0 * (CREST_DB[det] - 3.0103)) };
        self.fast_k = db_to_lin(-2.0 * FAST_PATH_MARGIN_DB);

        self.wet_lin = if v[P_WET_GAIN] <= WET_OFF_DB { 0.0 } else { db_to_lin(v[P_WET_GAIN]) };
        self.guard_abs = self.reference + v[P_FLOOR_GUARD_THRESHOLD];
        let gr = v[P_FLOOR_GUARD_RATIO];
        self.guard_slope = if gr >= RATIO_INFINITE { 1.0 } else { 1.0 - 1.0 / gr.max(1.0) };

        // Crossover.
        let freqs = [v[P_SPLIT_1], v[P_SPLIT_2], v[P_SPLIT_3], v[P_SPLIT_4]];
        for (k, &freq) in freqs.iter().enumerate() {
            let kind = if k < 2 && freq <= SPLIT_LOW_OFF_HZ {
                Split::LowerEmpty
            } else if k >= 2 && freq >= SPLIT_HIGH_OFF_HZ {
                Split::UpperEmpty
            } else {
                Split::Active
            };
            let f = (freq as f64).min(0.49 * sr as f64);
            let g = (core::f64::consts::PI * f / sr as f64).tan();
            let coef = g / (1.0 + g);
            for x in [&mut self.xover, &mut self.key_xover] {
                if x.kind[k] != kind && kind != Split::Active {
                    x.state[k] = [0.0; 2];
                }
                x.kind[k] = kind;
                x.coef[k] = coef;
            }
        }

        let limiter_on = v[P_BAND_LIMITER] >= 0.5;
        let limiter_changed = limiter_on != self.limiter_on;
        self.limiter_on = limiter_on;
        self.limiter_release = 1.0 - (-1.0 / (v[P_BAND_LIMITER_RELEASE] * 0.001 * sr)).exp();
        if limiter_changed {
            self.limiters.clear();
        }

        self.any_solo = false;
        let lift = self.mode == 3;
        #[cfg(test)]
        let fault = self.skip_fault;
        #[cfg(not(test))]
        let fault = 0u8;
        for b in 0..BANDS {
            let p = |o: usize| v[band_param(b, o)];
            let band = &mut self.bands[b];
            band.threshold_abs = self.reference + p(B_THRESHOLD);
            let key = band.threshold_abs.to_bits();
            let floor = match band.floor_memo {
                Some((k, f)) if k == key => f,
                _ => level_floor(band.threshold_abs),
            };
            band.floor_memo = Some((key, floor));
            band.level_floor = if lift && fault != 2 { -1.0 } else { floor };
            if fault == 1 && band.level_floor > 0.0 {
                band.level_floor *= 1.001;
            }
            let ratio = p(B_RATIO);
            band.slope = if ratio >= RATIO_INFINITE { 1.0 } else { 1.0 - 1.0 / ratio.max(1.0) };
            let attack_ms = p(B_ATTACK).max(0.01);
            band.up = ATTACK_DB_PER_TIME / (attack_ms * 0.001 * sr);
            band.down = RELEASE_DB_PER_TIME / (p(B_RELEASE).max(0.01) * 0.001 * sr);
            band.advance = self.look.min((ADVANCE_ATTACK_TIMES * attack_ms * 0.001 * sr).round() as u32);
            // Detector times follow the lower edge of the band (see RMS_TIME_MS).
            let edge = match b {
                0 => freqs[0] * 0.25,
                k => freqs[k - 1],
            }
            .clamp(20.0, 8000.0);
            let rms_ms = RMS_TIME_MS * (RMS_REFERENCE_HZ / edge).powf(RMS_EDGE_POWER);
            band.rms_coef = 1.0 - (-1.0 / (rms_ms * 0.001 * sr)).exp();
            band.fast_coef = 1.0 - (-1.0 / (rms_ms * FAST_TIME_RATIO * 0.001 * sr)).exp();
            for ch in 0..2 {
                self.detectors.rms_coef[ch * BANDS + b] = band.rms_coef;
                self.detectors.fast_coef[ch * BANDS + b] = band.fast_coef;
            }
            band.soft = 1.0 - (-1.0 / (SOFT_K * attack_ms.sqrt() * 0.001 * sr)).exp();
            band.makeup_db = p(B_MAKEUP);
            band.makeup_lin = db_to_lin(band.makeup_db);
            band.lift_w = (p(B_LIFT) * 0.01).clamp(0.0, 0.5);
            band.lift_p = lift_power(band.lift_w);
            band.lift_threshold_rel = p(B_THRESHOLD);
            band.lift_rest_db = if lift { lift_gain_db(band.lift_w, band.lift_p, band.lift_threshold_rel) } else { 0.0 };
            band.solo = p(B_SOLO) >= 0.5;
            band.bypass = p(B_BYPASS) >= 0.5;
            band.ceiling_lin = db_to_lin(p(B_CEILING));
            self.any_solo |= band.solo;
        }
    }

    fn run(&mut self, left: &mut [f32], right: &mut [f32], key: Option<(&[f32], &[f32])>) {
        // Every chain runs in lane `ch * BANDS + b`; the right channel's chains only in Parallel
        // Unlinked, so the linked modes work five lanes and leave the other five untouched.
        //
        // A block with no exact zero pair in it (on the key too, when there is one) takes the
        // "sound" branch of the silence logic at every sample, which only clears the silence
        // count, unless the module is settled (then its first sample resets). Such a block runs
        // without the per-sample silence logic, after clearing the count once.
        let n = left.len().min(right.len());
        let n = match key {
            Some((kl, kr)) => n.min(kl.len()).min(kr.len()),
            None => n,
        };
        let any_zero_pair = match key {
            Some((kl, kr)) => (0..n).any(|i| left[i] == 0.0 && right[i] == 0.0 && kl[i] == 0.0 && kr[i] == 0.0),
            None => left[..n].iter().zip(&right[..n]).any(|(l, r)| *l == 0.0 && *r == 0.0),
        };
        let watch = any_zero_pair || self.settled;
        if !watch && n > 0 && self.ring_mask != 0 {
            self.silent = 0;
            self.settled = false;
        }
        match (self.mode == 2, self.limiter_on, watch) {
            (false, false, true) => self.run_lanes::<BANDS, false, true>(left, right, key),
            (false, true, true) => self.run_lanes::<BANDS, true, true>(left, right, key),
            (true, false, true) => self.run_lanes::<{ 2 * BANDS }, false, true>(left, right, key),
            (true, true, true) => self.run_lanes::<{ 2 * BANDS }, true, true>(left, right, key),
            (false, false, false) => self.run_lanes::<BANDS, false, false>(left, right, key),
            (false, true, false) => self.run_lanes::<BANDS, true, false>(left, right, key),
            (true, false, false) => self.run_lanes::<{ 2 * BANDS }, false, false>(left, right, key),
            (true, true, false) => self.run_lanes::<{ 2 * BANDS }, true, false>(left, right, key),
        }
    }

    /// The audio path with `CHAINS` gain chains (5 linked, 10 unlinked) and the band limiter on
    /// or off, and the per-sample silence logic or not (`WATCH`, see `run`). Each lane is the
    /// scalar code of its chain, operation for operation and in the same order; the loops over
    /// lanes are what the compiler turns into vector operations.
    // the stages index several per-sample arrays by the same sample and lane
    #[allow(clippy::needless_range_loop)]
    fn run_lanes<const CHAINS: usize, const LIMITER: bool, const WATCH: bool>(&mut self, left: &mut [f32], right: &mut [f32], key: Option<(&[f32], &[f32])>) {
        let n = left.len().min(right.len());
        let n = match key {
            Some((kl, kr)) => n.min(kl.len()).min(kr.len()),
            None => n,
        };
        if self.ring_mask == 0 {
            return;
        }
        let settle = if self.settle_enabled { self.settle_samples() } else { u64::MAX };
        let unlinked = CHAINS == 2 * BANDS;
        let parallel = self.mode == 1 || self.mode == 2;
        let lift = self.mode == 3;
        let mask = self.ring_mask;
        let fast2 = 2.0 * self.fast_k;
        let (peak_only, crest_k, hold) = (self.peak_only, self.crest_k, self.hold);

        // The block's constants per lane (the parameters do not move inside `run`).
        let mut threshold = [0.0f32; LANES];
        let mut slope = [0.0f32; LANES];
        let mut up = [0.0f32; LANES];
        let mut down = [0.0f32; LANES];
        let mut soft = [0.0f32; LANES];
        let mut bypass = [false; LANES];
        let mut rest = [0.0f32; LANES];
        let mut makeup = [0.0f32; LANES];
        let mut lag = [0u32; LANES];
        let mut floor = [0.0f32; BANDS];
        let mut ceiling = [0.0f32; BANDS];
        // Gain law per lane: an exponential or not, the parallel blend or not, and the factor
        // of the plain path (0 for a band silenced by another band's solo, else 1).
        let mut needs_exp = [false; LANES];
        let mut blend = [false; LANES];
        let mut plain = [1.0f32; LANES];
        let mut wet_makeup = [0.0f32; LANES];
        for (b, band) in self.bands.iter().enumerate() {
            floor[b] = band.level_floor;
            ceiling[b] = band.ceiling_lin;
            // Modes as the scalar code picks them: 3 silenced, 0 bypassed, 2 parallel, 1 plain.
            let gain_mode = if self.any_solo && !band.solo {
                3
            } else if band.bypass {
                0
            } else if parallel {
                2
            } else {
                1
            };
            for j in [b, BANDS + b] {
                threshold[j] = band.threshold_abs;
                slope[j] = band.slope;
                up[j] = band.up;
                down[j] = band.down;
                soft[j] = band.soft;
                bypass[j] = band.bypass;
                rest[j] = band.lift_rest_db;
                makeup[j] = band.makeup_db;
                lag[j] = self.max_delay - band.advance;
                needs_exp[j] = gain_mode == 1 || gain_mode == 2;
                blend[j] = gain_mode == 2;
                plain[j] = if gain_mode == 3 { 0.0 } else { 1.0 };
                // `wet_lin * makeup_lin * lin` is `(wet_lin * makeup_lin) * lin`.
                wet_makeup[j] = self.wet_lin * band.makeup_lin;
            }
        }
        let mut depth = self.chain_depth;
        let mut smooth = self.chain_smooth;

        let mut worst_limiter = [1.0f32; BANDS];
        // Per lane: the deepest gain of the block (cleared with the state) and of the read-out.
        let mut deepest = [0.0f32; LANES];
        let mut view_channel = [0.0f32; LANES];
        let mut last_depth: Option<[f32; LANES]> = None;
        // The largest squared detector level of the block per band (NaN never wins).
        let mut view_level = [f32::NEG_INFINITY; BANDS];
        let mut view_output = [0.0f32; BANDS];

        // A block without the per-sample silence logic runs in chunks, one stage of the chain
        // over the whole chunk before the next (filters and detectors, the hold, slew and
        // smoother, the gain exponential, the output), so each loop keeps its state in
        // registers and no library call sits in a vector loop. Exact: per lane the operations
        // and their order are those of the per-sample loop below, and a stage only reads what
        // the earlier stages wrote for the same or earlier samples. The rings are the one
        // place where a later sample could overwrite what an earlier one still reads: a chunk
        // is at most `ring - max_delay` long, so a row written in it is not read back before
        // its time (the delay reads `max_delay` back, the gain history `lag <= max_delay`).
        if !WATCH {
            let ring = mask as usize + 1;
            let chunk_max = STAGE_CHUNK.min(ring - self.max_delay as usize).max(1);
            let mut level = [[0.0f32; LANES]; STAGE_CHUNK];
            let mut held = [[0.0f32; LANES]; STAGE_CHUNK];
            let mut lin = [[1.0f32; LANES]; STAGE_CHUNK];
            let mut at = 0;
            while at < n {
                let len = chunk_max.min(n - at);
                let c0 = self.counter;

                // Stage 1: both crossovers, the weighting and the detectors, the audio into
                // its delay row and the level each gain computer sees.
                let mut xover = self.xover;
                let mut key_xover = self.key_xover;
                let mut weighting = self.weighting;
                let mut detectors = self.detectors;
                for k in 0..len {
                    let i = at + k;
                    let (xl, xr) = (left[i], right[i]);
                    let mut audio = [0.0f32; 2 * BANDS];
                    xover.split2([xl, xr], &mut audio);
                    self.delay_rows[(c0.wrapping_add(k as u32) & mask) as usize] = audio;
                    let (kl, kr) = match key {
                        Some((kl, kr)) => (kl[i], kr[i]),
                        None => (xl, xr),
                    };
                    let mut heard = [0.0f32; 2 * BANDS];
                    let weighted = weighting.run2([kl, kr]);
                    key_xover.split2(weighted, &mut heard);
                    let level2 = detectors.run(&heard, peak_only, fast2, crest_k);
                    let mut lv = level2;
                    if !unlinked {
                        for b in 0..BANDS {
                            lv[b] = level2[b].max(level2[BANDS + b]);
                        }
                    }
                    level[k] = lv;
                }
                self.xover = xover;
                self.key_xover = key_xover;
                self.weighting = weighting;
                self.detectors = detectors;

                // Stage 2, a chain at a time: the level in dB (none at or under the floor) and
                // the gain computer; then the hold of all chains, sample by sample.
                for j in 0..CHAINS {
                    let b = if j < BANDS { j } else { j - BANDS };
                    let band = &self.bands[b];
                    let mut top = view_level[b];
                    for k in 0..len {
                        let x = level[k][j];
                        if x > top {
                            top = x;
                        }
                        let db = if x > floor[b] { detector_db(x) } else { f32::NAN };
                        let target = if lift {
                            let u = (db - self.reference).max(band.lift_threshold_rel);
                            let mut d = band.lift_rest_db - lift_gain_db(band.lift_w, band.lift_p, u);
                            if self.guard_slope > 0.0 && band.lift_rest_db > 0.0 && db < self.guard_abs {
                                let f = (self.guard_slope * (self.guard_abs - db) / GUARD_SPAN_DB).min(1.0);
                                d += band.lift_rest_db * f;
                            }
                            d
                        } else {
                            (db - threshold[j]).max(0.0) * slope[j]
                        };
                        held[k][j] = if bypass[j] { 0.0 } else { target };
                    }
                    view_level[b] = top;
                }
                self.block_max.run::<CHAINS>(&mut held[..len], c0, hold);

                // Stage 3: attack and release at constant rates, the smoother, the history.
                for k in 0..len {
                    for j in 0..CHAINS {
                        let d = depth[j];
                        let h = held[k][j];
                        depth[j] = if h > d { (d + up[j]).min(h) } else { (d - down[j]).max(h) };
                        smooth[j] += soft[j] * (depth[j] - smooth[j]);
                    }
                    self.history_rows[(c0.wrapping_add(k as u32) & mask) as usize][..CHAINS].copy_from_slice(&smooth[..CHAINS]);
                }

                // Stage 4: the gain that belongs to each audio sample, and its exponential.
                for k in 0..len {
                    let c = c0.wrapping_add(k as u32);
                    let mut late = [0.0f32; LANES];
                    for j in 0..CHAINS {
                        late[j] = self.history_rows[(c.wrapping_sub(lag[j]) & mask) as usize][j];
                    }
                    for j in 0..CHAINS {
                        if late[j] > deepest[j] {
                            deepest[j] = late[j];
                        }
                        if late[j] > view_channel[j] {
                            view_channel[j] = late[j];
                        }
                    }
                    let mut g = [1.0f32; LANES];
                    for j in 0..CHAINS {
                        let arg = if parallel { -late[j] } else { rest[j] - late[j] + makeup[j] };
                        if needs_exp[j] && arg != 0.0 {
                            g[j] = db_to_lin(arg);
                        }
                    }
                    if !unlinked {
                        for b in 0..BANDS {
                            g[BANDS + b] = g[b];
                        }
                    }
                    lin[k] = g;
                    last_depth = Some(late);
                }

                // Stage 5: the delayed audio under its gains, the band limiters, the sum.
                for k in 0..len {
                    let c = c0.wrapping_add(k as u32);
                    let delayed = self.delay_rows[(c.wrapping_sub(self.max_delay) & mask) as usize];
                    let mut band_out = [0.0f32; 2 * BANDS];
                    for j in 0..2 * BANDS {
                        let gain = if blend[j] { 0.5 * (1.0 + wet_makeup[j] * lin[k][j]) } else { lin[k][j] * plain[j] };
                        band_out[j] = delayed[j] * gain;
                    }
                    if LIMITER {
                        let gain = self.limiters.run(&mut band_out, &ceiling, self.limiter_release);
                        for (worst, g) in worst_limiter.iter_mut().zip(gain) {
                            if g < *worst {
                                *worst = g;
                            }
                        }
                    }
                    let mut out_l = 0.0f32;
                    let mut out_r = 0.0f32;
                    for b in 0..BANDS {
                        let (bl, br) = (band_out[b], band_out[BANDS + b]);
                        let peak = bl.abs().max(br.abs());
                        if peak > view_output[b] {
                            view_output[b] = peak;
                        }
                        out_l += bl;
                        out_r += br;
                    }
                    if out_l.is_nan() || out_r.is_nan() {
                        // As in the per-sample loop, a NaN sum keeps its own bits. Without a NaN at
                        // the end there was none on the way, so only this case needs the slow sum.
                        (out_l, out_r) = (0.0, 0.0);
                        for b in 0..BANDS {
                            out_l = if out_l.is_nan() { out_l } else { out_l + band_out[b] };
                            out_r = if out_r.is_nan() { out_r } else { out_r + band_out[BANDS + b] };
                        }
                    }
                    left[at + k] = out_l;
                    right[at + k] = out_r;
                }
                self.counter = c0.wrapping_add(len as u32);
                self.rings_fresh = false;
                at += len;
            }
        }
        // With the silence logic: sample by sample (none here when the block ran above).
        let per_sample = if WATCH { n } else { 0 };
        for i in 0..per_sample {
            let xl = left[i];
            let xr = right[i];
            // A run of exact digital silence: the key pair counts too when the host feeds one.
            // Once it has lasted the settle time, the complete reset below makes the module act as
            // a fresh object, bit for bit; the run is then skipped whole, so the counters stay zero.
            let key_silent = match key {
                Some((kl, kr)) => kl[i] == 0.0 && kr[i] == 0.0,
                None => true,
            };
            if !WATCH {
                // No zero pair in the block and not settled: the branch below is a no-op.
            } else if self.settle_enabled && xl == 0.0 && xr == 0.0 && key_silent {
                self.silent = self.silent.saturating_add(1);
                if self.silent >= settle && self.resets_after_silence() {
                    if !self.settled {
                        self.reset();
                        self.settled = true;
                        deepest = [0.0f32; LANES];
                        depth = [0.0f32; LANES];
                        smooth = [0.0f32; LANES];
                    }
                    left[i] = 0.0;
                    right[i] = 0.0;
                    continue;
                }
                // Keep-memory mode: this zero is processed as the old code processed it.
            } else {
                if self.settled && self.settle_enabled && self.resets_after_silence() {
                    self.reset();
                    deepest = [0.0f32; LANES];
                    depth = [0.0f32; LANES];
                    smooth = [0.0f32; LANES];
                }
                self.silent = 0;
                self.settled = false;
            }
            // Both channels of each crossover and of the weighting as two lanes.
            let mut audio = [0.0f32; 2 * BANDS];
            self.xover.split2([xl, xr], &mut audio);
            // The detectors listen to the weighted input (or key), split by a second crossover.
            let (kl, kr) = match key {
                Some((kl, kr)) => (kl[i], kr[i]),
                None => (xl, xr),
            };
            let mut heard = [0.0f32; 2 * BANDS];
            let weighted = self.weighting.run2([kl, kr]);
            self.key_xover.split2(weighted, &mut heard);
            let c = self.counter;
            let w = (c & mask) as usize;
            let r_audio = (c.wrapping_sub(self.max_delay) & mask) as usize;

            // Every chain's detector (ten lanes) and the level its gain computer sees: the
            // louder channel when linked.
            let level2 = self.detectors.run(&heard, peak_only, fast2, crest_k);
            let mut level = level2;
            if !unlinked {
                for b in 0..BANDS {
                    level[b] = level2[b].max(level2[BANDS + b]);
                }
            }
            let mut level_db = [0.0f32; LANES];
            for j in 0..CHAINS {
                let x = level[j];
                let b = if j < BANDS { j } else { j - BANDS };
                if x > view_level[b] {
                    view_level[b] = x;
                }
                // At or under the floor the target is +0 whatever the logarithm: NaN stands
                // for the level and takes the same path (see `level_floor`).
                level_db[j] = if x > floor[b] { detector_db(x) } else { f32::NAN };
            }

            // Gain computer: how far under its resting gain the band should be, in dB.
            let mut target = [0.0f32; LANES];
            if lift {
                for j in 0..CHAINS {
                    let band = &self.bands[if j < BANDS { j } else { j - BANDS }];
                    let u = (level_db[j] - self.reference).max(band.lift_threshold_rel);
                    let mut d = band.lift_rest_db - lift_gain_db(band.lift_w, band.lift_p, u);
                    if self.guard_slope > 0.0 && band.lift_rest_db > 0.0 && level_db[j] < self.guard_abs {
                        let f = (self.guard_slope * (self.guard_abs - level_db[j]) / GUARD_SPAN_DB).min(1.0);
                        d += band.lift_rest_db * f;
                    }
                    target[j] = d;
                }
            } else {
                for j in 0..CHAINS {
                    target[j] = (level_db[j] - threshold[j]).max(0.0) * slope[j];
                }
            }
            // Hold: the largest goal of the window, per chain.
            let mut held = [0.0f32; LANES];
            for j in 0..CHAINS {
                held[j] = if bypass[j] { 0.0 } else { target[j] };
            }
            self.block_max.run::<CHAINS>(core::slice::from_mut(&mut held), c, hold);
            // Constant-rate attack and release in dB, then the smoother.
            for j in 0..CHAINS {
                let d = depth[j];
                depth[j] = if held[j] > d { (d + up[j]).min(held[j]) } else { (d - down[j]).max(held[j]) };
                smooth[j] += soft[j] * (depth[j] - smooth[j]);
            }
            // The gain that belongs to this audio sample was computed `advance` samples after
            // the sample passed the detector.
            let row = &mut self.history_rows[w];
            row[..CHAINS].copy_from_slice(&smooth[..CHAINS]);
            let mut late = [0.0f32; LANES];
            for j in 0..CHAINS {
                late[j] = self.history_rows[(c.wrapping_sub(lag[j]) & mask) as usize][j];
            }
            for j in 0..CHAINS {
                if late[j] > deepest[j] {
                    deepest[j] = late[j];
                }
                if late[j] > view_channel[j] {
                    view_channel[j] = late[j];
                }
            }
            last_depth = Some(late);
            // The gain is one exponential of this argument: through the parallel blend, or on
            // its own (an exact zero argument gives 1).
            let mut lin = [1.0f32; LANES];
            for j in 0..CHAINS {
                let arg = if parallel { -late[j] } else { rest[j] - late[j] + makeup[j] };
                if needs_exp[j] && arg != 0.0 {
                    lin[j] = db_to_lin(arg);
                }
            }
            if !unlinked {
                for b in 0..BANDS {
                    lin[BANDS + b] = lin[b];
                }
            }

            // Audio delay, fixed at the longest look-ahead: one row per sample.
            self.delay_rows[w] = audio;
            let delayed = self.delay_rows[r_audio];
            let mut band_out = [0.0f32; 2 * BANDS];
            for j in 0..2 * BANDS {
                let gain = if blend[j] { 0.5 * (1.0 + wet_makeup[j] * lin[j]) } else { lin[j] * plain[j] };
                band_out[j] = delayed[j] * gain;
            }
            if LIMITER {
                let gain = self.limiters.run(&mut band_out, &ceiling, self.limiter_release);
                for (worst, g) in worst_limiter.iter_mut().zip(gain) {
                    if g < *worst {
                        *worst = g;
                    }
                }
            }
            let mut out_l = 0.0f32;
            let mut out_r = 0.0f32;
            for b in 0..BANDS {
                let (bl, br) = (band_out[b], band_out[BANDS + b]);
                let peak = bl.abs().max(br.abs());
                if peak > view_output[b] {
                    view_output[b] = peak;
                }
                // A NaN sum keeps its own bits, as `out += band` does in the reference builds (the first
                // operand's NaN wins; band values are never signalling). Written out because the
                // compiler may commute the addition here, and then the band's NaN would win.
                out_l = if out_l.is_nan() { out_l } else { out_l + bl };
                out_r = if out_r.is_nan() { out_r } else { out_r + br };
            }
            left[i] = out_l;
            right[i] = out_r;
            self.counter = c.wrapping_add(1);
            self.rings_fresh = false;
        }
        self.chain_depth = depth;
        self.chain_smooth = smooth;

        for b in 0..BANDS {
            let band = &mut self.bands[b];
            band.deepest = if deepest[BANDS + b] > deepest[b] { deepest[BANDS + b] } else { deepest[b] };
            // detector_db is non-decreasing, so the largest level gives the largest reading.
            let top = if view_level[b] >= 0.0 { detector_db(view_level[b]) } else { VIEW_FLOOR_DB };
            band.view_detector = if top > VIEW_FLOOR_DB { top } else { VIEW_FLOOR_DB };
            band.view_output = view_output[b];
            band.view_channel = [view_channel[b], view_channel[BANDS + b]];
            if let Some(late) = last_depth {
                band.view_gain = band.lift_rest_db - late[if unlinked { BANDS + b } else { b }];
            }
        }

        let mut meters = Meters::default();
        for (b, &worst) in worst_limiter.iter().enumerate() {
            let mut r = self.bands[b].deepest;
            if self.limiter_on && worst < 1.0 {
                r += -20.0 * worst.max(1.0e-6).log10();
            }
            meters.band_reduction_db[b] = r;
            if r > meters.reduction_db {
                meters.reduction_db = r;
            }
            let band = &self.bands[b];
            let limit = if self.limiter_on && worst < 1.0 { -20.0 * worst.max(1.0e-6).log10() } else { 0.0 };
            let channel = if unlinked { band.view_channel } else { [band.view_channel[0]; 2] };
            self.view[view::GR + b] = band.deepest;
            self.view[view::LIMIT + b] = limit;
            self.view[view::DETECTOR + b] = band.view_detector.max(VIEW_FLOOR_DB);
            self.view[view::OUTPUT + b] = (20.0 * band.view_output.max(1.0e-6).log10()).max(VIEW_FLOOR_DB);
            self.view[view::GAIN + b] = if band.bypass { 0.0 } else { band.view_gain };
            self.view[view::GR_CHANNEL + 2 * b] = channel[0];
            self.view[view::GR_CHANNEL + 2 * b + 1] = channel[1];
        }
        self.view[view::KEYED] = if key.is_some() { 1.0 } else { 0.0 };
        self.meters = meters;
    }
}

/// Gain of the low-level lift in dB at `u` dB relative to the reference level (section 4.4).
#[inline]
fn lift_gain_db(w: f32, p: f32, u: f32) -> f32 {
    let lin = (1.0 - w) + w * db_to_lin(-p * u);
    20.0 * lin.max(1.0e-6).log10()
}

impl Module for BandCompressor {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, _max_block: usize) {
        let sr = if sample_rate.is_finite() && sample_rate >= 8000.0 { sample_rate } else { 48000.0 };
        self.sample_rate = sr;
        self.max_delay = (MAX_LOOKAHEAD_MS * 0.001 * sr).round() as u32;
        self.hold = (HOLD_MS * 0.001 * sr).round() as u32;
        let ring = (self.max_delay as usize + 2).next_power_of_two();
        self.ring_mask = ring as u32 - 1;
        self.limiter_window = ((LIMITER_WINDOW_MS * 0.001 * sr).round() as u32).max(2);
        let window = self.limiter_window as usize;
        self.delay_rows = vec![[0.0; 2 * BANDS]; ring];
        self.history_rows = vec![[0.0; 2 * BANDS]; ring];
        self.block_max = BlockMax::with_window(self.hold as usize);
        self.limiters = Limiters::with_window(window);
        self.weighting.set(sr as f64);
        self.update();
        self.reset();
    }

    fn reset(&mut self) {
        // A fresh object and a settled one skip leading digital zeros (see run); the first sound
        // then resets once more, which lands on the fresh state after a setting changed during
        // the pause or a prepare at a new rate. A keep-memory mode starts unsettled, so leading
        // zeros are processed exactly as the old code processed them.
        self.settled = self.resets_after_silence();
        self.silent = if self.settled { u64::MAX } else { 0 };
        self.xover.reset();
        self.key_xover.reset();
        self.weighting.state = [[0.0; 2]; 2];
        self.counter = 0;
        self.detectors.mean_square_1 = [0.0; LANES];
        self.detectors.mean_square = [0.0; LANES];
        self.detectors.fast_square = [0.0; LANES];
        self.block_max.clear();
        self.chain_depth = [0.0; LANES];
        self.chain_smooth = [0.0; LANES];
        if !self.rings_fresh {
            // Only the rows read before they are written again: the last `max_delay` (the delay
            // reads that far back from position 0 on; the chunk bound keeps the others unread).
            let ring = self.delay_rows.len();
            self.delay_rows[ring - self.max_delay as usize..].as_flattened_mut().fill(0.0);
            self.history_rows.as_flattened_mut().fill(0.0);
            self.limiters.clear();
            self.rings_fresh = true;
        }
        for band in self.bands.iter_mut() {
            band.deepest = 0.0;
        }
        self.meters = Meters::default();
        self.view = [0.0; view::LEN];
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if index >= PARAM_COUNT || !value.is_finite() {
            return;
        }
        let p = &PARAMS[index];
        let mut v = value.clamp(p.min, p.max);
        if matches!(p.kind, Kind::Toggle | Kind::Choice(_)) {
            v = v.round();
        }
        if v != self.values[index] {
            self.values[index] = v;
            self.update();
        }
    }

    fn latency(&self) -> usize {
        let limiter = if self.limiter_on { self.limiter_window as usize - 1 } else { 0 };
        self.max_delay as usize + limiter
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.run(left, right, None);
    }

    /// The key is used only with Key Source set to External; otherwise this is `process`.
    fn process_keyed(&mut self, left: &mut [f32], right: &mut [f32], key_left: &[f32], key_right: &[f32]) {
        if self.values[P_KEY_SOURCE] >= 0.5 {
            self.run(left, right, Some((key_left, key_right)));
        } else {
            self.run(left, right, None);
        }
    }

    fn meters(&self) -> Meters {
        self.meters
    }

    /// The read-out of the last block, laid out as [`view`] says.
    fn view(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(view::LEN);
        out[..n].copy_from_slice(&self.view[..n]);
        n
    }
}

/// Slot layout of [`Module::view`]: all values dB, of the block just processed.
pub mod view {
    use super::BANDS;
    /// Compressor reduction per band, positive, the deepest in the block.
    pub const GR: usize = 0;
    /// Band-limiter reduction per band, positive, the deepest in the block.
    pub const LIMIT: usize = GR + BANDS;
    /// Detector level per band, dBFS: the highest value the gain computer saw.
    pub const DETECTOR: usize = LIMIT + BANDS;
    /// Band output peak, dBFS, after its gain and limiter.
    pub const OUTPUT: usize = DETECTOR + BANDS;
    /// Signed band gain at the end of the block, without make-up (negative reduces, the lift
    /// is positive).
    pub const GAIN: usize = OUTPUT + BANDS;
    /// Reduction per band and channel, L then R; equal unless the mode is Parallel Unlinked.
    pub const GR_CHANNEL: usize = GAIN + BANDS;
    /// 1 when the block was detected from the key, else 0.
    pub const KEYED: usize = GR_CHANNEL + 2 * BANDS;
    pub const LEN: usize = KEYED + 1;
}

/// The lowest level the read-out reports, dBFS.
pub const VIEW_FLOOR_DB: f32 = -120.0;

/// Steady-state band gain in dB, without make-up and without the parallel mix, for a detector
/// level `level_rel` dB relative to the reference level. `mode` is the Mode index (0 downward,
/// 1 parallel, 2 parallel unlinked, 3 low-level lift); `threshold` is relative to the
/// reference, as the parameter is; `lift` is the Lift Amount in percent; the guard threshold
/// is relative to the reference too. The same law as the audio path, without its timing.
pub fn static_gain_db(mode: usize, level_rel: f32, threshold: f32, ratio: f32, lift: f32, guard_threshold: f32, guard_ratio: f32) -> f32 {
    if mode == 3 {
        let w = (lift * 0.01).clamp(0.0, 0.5);
        let p = lift_power(w);
        let rest = lift_gain_db(w, p, threshold);
        let u = level_rel.max(threshold);
        let mut depth = rest - lift_gain_db(w, p, u);
        let guard_slope = if guard_ratio >= RATIO_INFINITE { 1.0 } else { 1.0 - 1.0 / guard_ratio.max(1.0) };
        if guard_slope > 0.0 && rest > 0.0 && level_rel < guard_threshold {
            depth += rest * (guard_slope * (guard_threshold - level_rel) / GUARD_SPAN_DB).min(1.0);
        }
        rest - depth
    } else {
        let slope = if ratio >= RATIO_INFINITE { 1.0 } else { 1.0 - 1.0 / ratio.max(1.0) };
        -(level_rel - threshold).max(0.0) * slope
    }
}

/// Magnitude in dB of band `band` (0 = lowest) of the crossover tree at `f` Hz, for the four
/// split frequencies and the sample rate, with the same off rules as the audio path.
pub fn band_response_db(splits: [f32; 4], band: usize, f: f32, sample_rate: f32) -> f32 {
    let (re, im) = band_response(splits, band, f, sample_rate);
    10.0 * (re * re + im * im).max(1.0e-24).log10() as f32
}

/// The complex response of one band of the crossover tree (see [`band_response_db`]).
pub fn band_response(splits: [f32; 4], band: usize, f: f32, sample_rate: f32) -> (f64, f64) {
    let sr = sample_rate.max(8000.0) as f64;
    let w = (core::f64::consts::PI * (f as f64).clamp(0.0, 0.499 * sr) / sr).tan();
    let mul = |a: (f64, f64), b: (f64, f64)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    let mut rest = (1.0, 0.0);
    for (k, &fc) in splits.iter().enumerate() {
        // The trapezoidal one-pole is the bilinear one: LP = g / (g + jw), HP = jw / (g + jw).
        let (low, high) = if k < 2 && fc <= SPLIT_LOW_OFF_HZ {
            ((0.0, 0.0), (1.0, 0.0))
        } else if k >= 2 && fc >= SPLIT_HIGH_OFF_HZ {
            ((1.0, 0.0), (0.0, 0.0))
        } else {
            let g = (core::f64::consts::PI * (fc as f64).min(0.49 * sr) / sr).tan();
            let d = g * g + w * w;
            ((g * g / d, -g * w / d), (w * w / d, g * w / d))
        };
        if band == k {
            return mul(rest, low);
        }
        rest = mul(rest, high);
    }
    if band >= 4 {
        rest
    } else {
        (0.0, 0.0)
    }
}

/// The compressor exponent that belongs to a lift amount (see `LIFT_W`).
fn lift_power(w: f32) -> f32 {
    for k in 1..LIFT_W.len() {
        if w <= LIFT_W[k] {
            let t = (w - LIFT_W[k - 1]) / (LIFT_W[k] - LIFT_W[k - 1]);
            return LIFT_P[k - 1] + t * (LIFT_P[k] - LIFT_P[k - 1]);
        }
    }
    LIFT_P[LIFT_P.len() - 1]
}

#[cfg(test)]
mod wedge_tests {
    use super::Wedge;

    /// The push without the fast path, as it was before it.
    fn push_plain(w: &mut Wedge, v: f32, i: u32, window: u32) -> f32 {
        while w.len > 0 && w.val[(w.head + w.len - 1) & w.mask] <= v {
            w.len -= 1;
        }
        while w.len > 0 && i.wrapping_sub(w.idx[w.head]) > window {
            w.head = (w.head + 1) & w.mask;
            w.len -= 1;
        }
        if w.len > w.mask {
            w.head = (w.head + 1) & w.mask;
            w.len -= 1;
        }
        let t = (w.head + w.len) & w.mask;
        w.val[t] = v;
        w.idx[t] = i;
        w.len += 1;
        w.val[w.head]
    }

    /// The fast path gives the plain push's result and the same held values, on rising, falling
    /// and resting runs with NaN and both zeros in them, with the counter wrapping.
    #[test]
    fn fast_path_matches_the_plain_push() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let values = [0.0f32, -0.0, 1.0, 2.0, 3.0, 0.5, f32::NAN, f32::INFINITY, 7.0];
        for case in 0..400u32 {
            let window = [0u32, 1, 2, 5, 13, 40][case as usize % 6];
            let mut fast = Wedge::with_window(window as usize);
            let mut plain = Wedge::with_window(window as usize);
            let start = if case % 3 == 0 { u32::MAX - 100 } else { 0 };
            let nan_rate = [0u64, 50, 7][case as usize % 3];
            let mut v = 0.0f32;
            for k in 0..600u32 {
                let r = next();
                v = match r % 5 {
                    0 => values[(r >> 8) as usize % values.len()],
                    1 => v,
                    2 => v + 0.25,
                    _ => (v - 0.25).max(0.0),
                };
                if nan_rate > 0 && (r >> 20) % nan_rate == 0 {
                    v = f32::NAN;
                }
                let i = start.wrapping_add(k);
                let a = fast.push(v, i, window);
                let b = push_plain(&mut plain, v, i, window);
                assert!(a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()), "case {case} step {k}: {a} != {b}");
                let held = |w: &Wedge| (0..w.len).map(|q| (w.val[(w.head + q) & w.mask].to_bits(), w.idx[(w.head + q) & w.mask])).collect::<Vec<_>>();
                assert_eq!(held(&fast), held(&plain), "case {case} step {k}");
                if v.is_nan() {
                    v = 1.0;
                }
            }
        }
    }

    /// The same with counter values skipped between pushes (a queue that is not pushed for a
    /// while: the right channel's holds in the linked modes), gaps shorter and longer than the
    /// window, NaN in the queue at the start of a gap. Fails with a fast path that only waits for
    /// the last NaN to leave the window.
    #[test]
    fn fast_path_matches_the_plain_push_across_gaps() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let values = [0.0f32, -0.0, 1.0, 2.0, 3.0, 0.5, f32::NAN, f32::INFINITY, 7.0];
        for case in 0..600u32 {
            let window = [1u32, 2, 5, 13, 40, 983][case as usize % 6];
            let mut fast = Wedge::with_window(window as usize);
            let mut plain = Wedge::with_window(window as usize);
            let mut i = if case % 3 == 0 { u32::MAX - 3000 } else { 0 };
            let nan_rate = [0u64, 40, 6][case as usize % 3];
            let mut v = 0.0f32;
            for k in 0..800u32 {
                let r = next();
                v = match r % 5 {
                    0 => values[(r >> 8) as usize % values.len()],
                    1 => v,
                    2 => v + 0.25,
                    _ => (v - 0.25).max(0.0),
                };
                if nan_rate > 0 && (r >> 20) % nan_rate == 0 {
                    v = f32::NAN;
                }
                let gap = match (r >> 32) % 8 {
                    0 => window / 2,
                    1 => window + 1 + (r >> 40) as u32 % (2 * window + 2),
                    _ => 0,
                };
                i = i.wrapping_add(1 + gap);
                let a = fast.push(v, i, window);
                let b = push_plain(&mut plain, v, i, window);
                assert!(a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()), "case {case} step {k}: {a} != {b}");
                let held = |w: &Wedge| (0..w.len).map(|q| (w.val[(w.head + q) & w.mask].to_bits(), w.idx[(w.head + q) & w.mask])).collect::<Vec<_>>();
                assert_eq!(held(&fast), held(&plain), "case {case} step {k}");
                if v.is_nan() {
                    v = 1.0;
                }
            }
        }
    }
}

#[cfg(test)]
mod floor_tests {
    use super::{detector_db, level_floor};

    /// The search `level_floor` replaced: a bisection over the bit patterns of 0 ..= infinity.
    fn level_floor_bisect(threshold_db: f32) -> f32 {
        if detector_db(0.0) > threshold_db {
            return -1.0;
        }
        if detector_db(f32::INFINITY) <= threshold_db {
            return f32::INFINITY;
        }
        let (mut lo, mut hi) = (0u32, f32::INFINITY.to_bits());
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if detector_db(f32::from_bits(mid)) <= threshold_db {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        f32::from_bits(lo)
    }

    /// Thresholds from -60 to +30 dB (the module's reach is -49 to +20): an even spread, and every
    /// value a 0.01 dB grid of the two parameters makes, with their neighbours.
    fn thresholds() -> Vec<f32> {
        let n = if cfg!(debug_assertions) { 20_000 } else { 400_000 };
        let mut t: Vec<f32> = (0..=n).map(|k| -60.0 + 90.0 * k as f32 / n as f32).collect();
        let grid = if cfg!(debug_assertions) { 10 } else { 1 };
        for r in (-2400..=0).step_by(10 * grid) {
            for b in (-2500..=2000).step_by(grid) {
                let v = r as f32 / 100.0 + b as f32 / 100.0;
                t.extend([v, v.next_down(), v.next_up()]);
            }
        }
        t
    }

    /// The level floor is the boundary: its reading is at or under the threshold and the next
    /// value's is over it (catches a floor one ulp off either way), and it is what the bisection
    /// over every bit pattern finds.
    #[test]
    fn floor_is_the_exact_boundary_and_the_bisection_agrees() {
        let mut checked = 0u64;
        for t in thresholds() {
            let f = level_floor(t);
            assert_eq!(f.to_bits(), level_floor_bisect(t).to_bits(), "threshold {t}");
            if f >= 0.0 && f.is_finite() {
                assert!(detector_db(f) <= t && detector_db(f.next_up()) > t, "threshold {t}: floor {f} is not the boundary");
                checked += 1;
            }
        }
        assert!(checked > 10_000, "only {checked} floors checked");
    }
}

#[cfg(test)]
mod block_max_tests {
    use super::{BlockMax, Limiters, Wedge, BANDS, LANES};

    fn rng(mut seed: u64) -> impl FnMut() -> u64 {
        move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        }
    }

    /// The block maximum gives every chain the queue's result, bits and all: rising, falling and
    /// resting goals with NaNs of both signs and several payloads, both zeros and +inf in them;
    /// the linked modes (the right chains not pushed) switching with Parallel Unlinked; calls of
    /// 1 to 97 rows; clears, often enough that many fall inside the first two segments after the
    /// last one and inside a NaN's window; windows from 1 to 983 samples; the counter wrapping.
    /// Fails without the queue fallback, and when a row from before a clear is read as present.
    #[test]
    fn block_max_matches_the_queues() {
        let mut next = rng(0x6a09_e667_f3bc_c909);
        let values = [0.0f32, -0.0, 1.0, 2.5, 3.0, 0.5, f32::INFINITY, 7.0, f32::NAN, f32::from_bits(0xffc0_0123), f32::from_bits(0x7fc0_4000)];
        let steps = if cfg!(debug_assertions) { 1500 } else { 6000 };
        for case in 0..180u32 {
            let hold = [1u32, 2, 5, 40, 983, 13, 63, 64, 0][case as usize % 9];
            let mut bm = BlockMax::with_window(hold as usize);
            let mut plain: [Wedge; 2 * BANDS] = core::array::from_fn(|_| Wedge::with_window(hold as usize));
            let mut c = if case % 3 == 0 { u32::MAX - 1000 } else { 7 };
            let odd_rate = [0u64, 400, 9][case as usize % 3];
            // a clear about every 2, 6 or 40 windows
            let clear_every = [2u64, 6, 40][case as usize / 3 % 3] * (hold as u64 + 1);
            let mut unlinked = case % 2 == 0;
            let mut v = [0.0f32; LANES];
            let mut rows: Vec<[f32; LANES]> = Vec::new();
            let mut k = 0;
            while k < steps {
                let r = next();
                if r.is_multiple_of(7) {
                    unlinked = !unlinked;
                }
                if (r >> 3) % clear_every.max(2) < 97 / 2 {
                    bm.clear();
                    plain.iter_mut().for_each(Wedge::clear);
                }
                let n = 1 + (r >> 24) as usize % 97;
                rows.clear();
                for _ in 0..n {
                    let r = next();
                    for (j, x) in v.iter_mut().enumerate().take(2 * BANDS) {
                        let s = (r >> (4 * j)) & 0xf;
                        let last = if x.is_nan() { 1.0 } else { *x };
                        *x = match s {
                            0 => values[(r >> 50) as usize % 6],
                            1..=4 => last,
                            5..=8 => last + 0.25,
                            _ => (last - 0.25).max(0.0),
                        };
                        if odd_rate > 0 && (r >> (2 * j + 20)).is_multiple_of(odd_rate) {
                            *x = values[6 + (r >> 44) as usize % 5];
                        }
                    }
                    rows.push(v);
                }
                let mut got = rows.clone();
                let chains = if unlinked {
                    bm.run::<{ 2 * BANDS }>(&mut got, c, hold);
                    2 * BANDS
                } else {
                    bm.run::<BANDS>(&mut got, c, hold);
                    BANDS
                };
                for (row, got) in rows.iter().zip(&got) {
                    for j in 0..chains {
                        let want = plain[j].push(row[j], c, hold);
                        assert_eq!(got[j].to_bits(), want.to_bits(), "case {case} step {k} lane {j}: {} != {}", got[j], want);
                    }
                    c = c.wrapping_add(1);
                    k += 1;
                }
            }
        }
    }

    /// `clear` forgets the running maximum's sample too: the module's reset restarts the counter,
    /// so the first NaN goal after it can come at the very count the last run stopped at.
    #[test]
    fn clear_forgets_the_running_maximum() {
        let hold = 16;
        let mut bm = BlockMax::with_window(hold as usize);
        let run = |bm: &mut BlockMax, goals: &[f32]| {
            let mut rows: Vec<[f32; LANES]> = goals.iter().map(|&g| [g; LANES]).collect();
            bm.run::<{ 2 * BANDS }>(&mut rows, 0, hold);
            rows[rows.len() - 1][0]
        };
        run(&mut bm, &[9.0, f32::NAN, 1.0]);
        bm.clear();
        assert_eq!(run(&mut bm, &[1.0, 1.0, 1.0, f32::NAN]), 1.0);
    }

    /// The block maximum under many NaNs, against the queue, bits and all: NaNs on half the rows,
    /// in runs up to three windows long, or at the edges of the segments (first and last
    /// position, so also at the window's start and at the newest row), with both zeros, +inf and
    /// NaN payloads of both signs around them; windows of 1 to 983 samples, the odd and even
    /// ones near powers of two; the linked modes switching; clears and window changes while
    /// NaNs are in the window; calls of 1 to 97 rows.
    #[test]
    fn block_max_matches_the_queues_under_many_nans() {
        let mut next = rng(0xbb67_ae85_84ca_a73b);
        let nans = [f32::NAN, f32::from_bits(0xffc0_0123), f32::from_bits(0x7fc0_4000), f32::from_bits(0xff80_0001), f32::from_bits(0x7f80_0f00)];
        let plain = [0.0f32, -0.0, 1.0, 2.5, 3.0, 0.5, f32::INFINITY, 7.0];
        let holds = [1u32, 2, 3, 4, 5, 6, 7, 8, 9, 14, 15, 16, 17, 31, 32, 33, 64, 100, 255, 983];
        let steps = if cfg!(debug_assertions) { 1200 } else { 8000 };
        for case in 0..240u32 {
            let mut hold = holds[case as usize % holds.len()];
            let kind = case / holds.len() as u32 % 4;
            let mut bm = BlockMax::with_window(hold as usize);
            let mut want: [Wedge; 2 * BANDS] = core::array::from_fn(|_| Wedge::with_window(1000));
            let mut c = if case % 5 == 0 { u32::MAX - 700 } else { 3 };
            let mut since = 0u64;
            let mut unlinked = case % 2 == 0;
            let mut run_left = [0u32; 2 * BANDS];
            let mut v = [0.0f32; LANES];
            let mut rows: Vec<[f32; LANES]> = Vec::new();
            let mut k = 0;
            while k < steps {
                let r = next();
                if r.is_multiple_of(11) {
                    unlinked = !unlinked;
                }
                if (r >> 8).is_multiple_of(23) {
                    if (r >> 16).is_multiple_of(3) {
                        hold = holds[(r >> 20) as usize % holds.len()];
                        bm = BlockMax::with_window(hold as usize);
                    } else {
                        bm.clear();
                    }
                    want.iter_mut().for_each(Wedge::clear);
                    since = 0;
                }
                let seg = (hold as u64).div_ceil(2); // the window (hold + 1) halved, rounded down
                let n = 1 + (r >> 24) as usize % 97;
                rows.clear();
                for _ in 0..n {
                    let r = next();
                    let at = if seg == 0 { 0 } else { since % seg };
                    for (j, x) in v.iter_mut().enumerate().take(2 * BANDS) {
                        let s = (r >> (3 * j)) & 7;
                        *x = plain[((r >> (3 * j + 30)) as usize + s as usize) % plain.len()];
                        let nan = match kind {
                            0 => (r >> (j + 40)) & 1 == 1,
                            1 => {
                                if run_left[j] == 0 && s == 0 {
                                    run_left[j] = 1 + (r >> 50) as u32 % (3 * (hold + 1));
                                }
                                let on = run_left[j] > 0 && (r >> 61) & 1 == 0;
                                run_left[j] = run_left[j].saturating_sub(1);
                                on || (r >> (j + 40)).is_multiple_of(5)
                            }
                            2 => (at == 0 || at + 1 == seg) && (s < 6),
                            _ => s == 0 && (r >> (j + 40)).is_multiple_of(3),
                        };
                        if nan {
                            *x = nans[(r >> (2 * j + 20)) as usize % nans.len()];
                        }
                    }
                    rows.push(v);
                    since += 1;
                }
                let mut got = rows.clone();
                let chains = if unlinked {
                    bm.run::<{ 2 * BANDS }>(&mut got, c, hold);
                    2 * BANDS
                } else {
                    bm.run::<BANDS>(&mut got, c, hold);
                    BANDS
                };
                for (row, got) in rows.iter().zip(&got) {
                    for j in 0..chains {
                        let w = want[j].push(row[j], c, hold);
                        assert_eq!(got[j].to_bits(), w.to_bits(), "case {case} hold {hold} step {k} lane {j}: {} != {}", got[j], w);
                    }
                    c = c.wrapping_add(1);
                    k += 1;
                }
            }
        }
    }

    /// The band limiters' grouped sliding minimum is the plain minimum of the envelopes since the
    /// last clear, at most `window` of them, bits and all: every window from 2 to 99 and around
    /// group and block sizes up to 700, envelopes from peaks of every size (+inf, MAX, subnormal
    /// and NaN samples included), clears at any position of a block. Read from the box ring, which
    /// takes each sample's minimum. Portable: it needs no recorded digest.
    #[test]
    fn limiter_minimum_matches_the_plain_minimum() {
        let mut next = rng(0xbb67_ae85_84ca_a73b);
        let mut windows: Vec<usize> = (2..100).collect();
        windows.extend([127, 128, 129, 191, 192, 193, 288, 575, 576, 577, 700]);
        let samples = [0.0f32, 0.3, 0.9, 1.7, 4.0, 60.0, 1.0e30, f32::MAX, f32::INFINITY, f32::NAN, 1.0e-40, -2.0];
        for (case, &window) in windows.iter().enumerate() {
            let mut lim = Limiters::with_window(window);
            let ceiling = [0.5f32, 0.8, 1.0, 0.25, 0.1];
            let release = [0.5f32, 0.05, 0.002][case % 3];
            let mut envs: Vec<[f32; BANDS]> = Vec::new();
            let steps = (6 * window).max(400);
            for k in 0..steps {
                let r = next();
                if (r >> 40).is_multiple_of(3 * window as u64) {
                    lim.clear();
                    envs.clear();
                }
                let mut band_out = [0.0f32; 2 * BANDS];
                for (j, x) in band_out.iter_mut().enumerate() {
                    let s = (r >> (3 * j)) & 0x7;
                    *x = if s < 5 { samples[(r >> (4 * j + 8)) as usize % samples.len()] } else { (s as f32) * 0.1 };
                }
                let at = lim.box_pos;
                lim.run(&mut band_out, &ceiling, release);
                envs.push(lim.env);
                let from = envs.len().saturating_sub(window);
                for b in 0..BANDS {
                    let want = envs[from..].iter().fold(f32::INFINITY, |m, e| e[b].min(m));
                    let got = lim.box_ring[at][b];
                    assert_eq!(got.to_bits(), want.to_bits(), "window {window} step {k} band {b}: {got} != {want}");
                }
            }
        }
    }
}

/// The two deliberate faults of the skipped detector logarithm (`set_skip_fault`) must change the
/// output. The switch exists only in this unit-test build: the integration tests, the benches and
/// every dependent crate build the module as it ships.
#[cfg(test)]
mod skip_fault_tests {
    use super::*;

    /// A stereo sine at 300 Hz whose level sweeps from -40 to 0 dBFS and back over 4 s, so every
    /// band's level crosses its threshold slowly, with a quiet noise floor.
    fn sweep(sr: f32) -> (Vec<f32>, Vec<f32>) {
        let n = (4.0 * sr) as usize;
        let mut seed = 0x1234_5678u32;
        let mut l = vec![0.0f32; n];
        let mut r = vec![0.0f32; n];
        for i in 0..n {
            let t = i as f64 / sr as f64;
            let pos = (i as f64 / n as f64) * 2.0;
            let db = -40.0 + 40.0 * if pos < 1.0 { pos } else { 2.0 - pos };
            let a = 10f64.powf(db / 20.0);
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let noise = (seed as f64 / u32::MAX as f64 - 0.5) * 1.0e-3;
            let s = (2.0 * std::f64::consts::PI * 300.0 * t).sin() + 0.5 * (2.0 * std::f64::consts::PI * 2500.0 * t).sin();
            l[i] = (a * s + noise) as f32;
            r[i] = (a * 0.8 * s - noise) as f32;
        }
        (l, r)
    }

    fn run(sets: &[(usize, f32)], fault: u8) -> Vec<u32> {
        let mut m = BandCompressor::default();
        for (i, v) in sets {
            m.set_param(*i, *v);
        }
        m.prepare(48_000.0, 256);
        m.set_skip_fault(fault);
        let (mut l, mut r) = sweep(48_000.0);
        let mut bits = Vec::new();
        let mut view = [0.0f32; 64];
        for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
            m.process(a, b);
            bits.extend(a.iter().chain(b.iter()).map(|v| v.to_bits()));
            let k = m.view(&mut view);
            bits.extend(view[..k].iter().map(|v| v.to_bits()));
            bits.push(m.meters().reduction_db.to_bits());
        }
        bits
    }

    /// The floor loosened by 0.1 % (a level 0.004 dB over the threshold taken as under it) changes
    /// the output on the sweep, in the downward and in the parallel mode.
    #[test]
    fn a_loosened_floor_is_caught() {
        for mode in [MODE_DOWNWARD, MODE_PARALLEL] {
            let sets = [(P_MODE, mode)];
            assert_ne!(run(&sets, 0), run(&sets, 1), "mode {mode}: a loosened floor went unnoticed");
        }
    }

    /// Skipping the logarithm in the Low-Level Lift with the floor guard on (which reads the level
    /// under the threshold too) changes the output.
    #[test]
    fn a_skip_in_the_lift_is_caught() {
        let sets = [(P_MODE, MODE_LIFT), (P_FLOOR_GUARD_RATIO, 4.0), (P_FLOOR_GUARD_THRESHOLD, -20.0)];
        assert_ne!(run(&sets, 0), run(&sets, 2), "a skipped logarithm in the lift went unnoticed");
    }

    /// Without a fault the faulty switch is inert: the same output as a module never switched.
    #[test]
    fn no_fault_is_the_plain_path() {
        let mut m = BandCompressor::default();
        m.prepare(48_000.0, 256);
        let (mut l, mut r) = sweep(48_000.0);
        let (mut left_b, mut right_b) = (l.clone(), r.clone());
        for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
            m.process(a, b);
        }
        let mut m2 = BandCompressor::default();
        m2.prepare(48_000.0, 256);
        m2.set_skip_fault(0);
        for (a, b) in left_b.chunks_mut(256).zip(right_b.chunks_mut(256)) {
            m2.process(a, b);
        }
        assert!(l.iter().zip(&left_b).all(|(a, b)| a.to_bits() == b.to_bits()));
        assert!(r.iter().zip(&right_b).all(|(a, b)| a.to_bits() == b.to_bits()));
    }
}
