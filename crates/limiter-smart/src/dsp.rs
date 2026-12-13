//! Small building blocks. Every buffer is allocated in `alloc`; `push`, `run` and `clear`
//! never allocate, lock or panic (rings are powers of two indexed through a mask, and every
//! method checks for an unallocated buffer first).

use std::f64::consts::{LN_10, PI};

pub const LN10_20: f64 = LN_10 / 20.0;
/// What `lin_to_db` returns for silence.
pub const DB_FLOOR: f64 = -600.0;

#[inline]
pub fn db_to_lin(db: f64) -> f64 {
    (db * LN10_20).exp()
}

#[inline]
pub fn lin_to_db(x: f64) -> f64 {
    if x > 1e-30 {
        20.0 * x.log10()
    } else {
        DB_FLOOR
    }
}

/// One-pole coefficient `exp(-1 / (t fs))` for a time constant in ms; 0 (instant) for 0 ms.
pub fn pole(ms: f64, fs: f64) -> f64 {
    let n = ms * 1e-3 * fs;
    if n <= 1e-9 || !n.is_finite() {
        0.0
    } else {
        (-1.0 / n).exp()
    }
}

/// Samples for a time in ms, rounded, at least `min`.
pub fn ms_to_samples(ms: f64, fs: f64, min: usize) -> usize {
    ((ms * 1e-3 * fs).round().max(0.0) as usize).max(min)
}

pub fn pow2_at_least(n: usize) -> usize {
    n.max(2).next_power_of_two()
}

pub fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    let mut k = 1.0;
    while k < 80.0 {
        term *= q / (k * k);
        sum += term;
        if term < 1e-18 * sum {
            break;
        }
        k += 1.0;
    }
    sum
}

#[inline]
pub fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// Kaiser window at `t` in [-1, 1].
#[inline]
pub fn kaiser(t: f64, beta: f64) -> f64 {
    let r = 1.0 - t * t;
    if r <= 0.0 {
        0.0
    } else {
        bessel_i0(beta * r.sqrt()) / bessel_i0(beta)
    }
}

// ---------------------------------------------------------------------------------------------

/// Delay line on a power-of-two ring.
#[derive(Default)]
pub struct Delay {
    buf: Vec<f64>,
    mask: usize,
    pos: usize,
}

impl Delay {
    pub fn alloc(&mut self, max_delay: usize) {
        let n = pow2_at_least(max_delay + 1);
        self.buf = vec![0.0; n];
        self.mask = n - 1;
        self.pos = 0;
    }
    pub fn clear(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.pos = 0;
    }
    /// Sets every stored value to `v`.
    pub fn fill(&mut self, v: f64) {
        self.buf.iter_mut().for_each(|x| *x = v);
    }
    /// The value written `d` pushes ago (`d = 0`: the newest), without pushing.
    #[inline]
    pub fn tap(&self, d: usize) -> f64 {
        self.buf.get(self.pos.wrapping_sub(d.min(self.mask)) & self.mask).copied().unwrap_or(0.0)
    }
    /// Writes `x` and returns the value written `d` pushes ago (`d = 0` returns `x`).
    #[inline]
    pub fn push(&mut self, x: f64, d: usize) -> f64 {
        if self.buf.is_empty() {
            return x;
        }
        self.pos = (self.pos + 1) & self.mask;
        self.buf[self.pos] = x;
        self.buf[self.pos.wrapping_sub(d.min(self.mask)) & self.mask]
    }
}

/// Minimum of the last `window` pushed values (monotonic queue). The window may change from
/// one push to the next; growing it by one sample per push is exact, shrinking always is.
#[derive(Default)]
pub struct SlidingMin {
    val: Vec<f64>,
    stamp: Vec<u64>,
    mask: usize,
    head: usize,
    len: usize,
    now: u64,
}

impl SlidingMin {
    pub fn alloc(&mut self, max_window: usize) {
        let n = pow2_at_least(max_window + 2);
        self.val = vec![0.0; n];
        self.stamp = vec![0; n];
        self.mask = n - 1;
        self.clear();
    }
    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
        self.now = 0;
    }
    #[inline]
    pub fn push(&mut self, v: f64, window: usize) -> f64 {
        if self.val.is_empty() {
            return v;
        }
        let window = window.clamp(1, self.mask) as u64;
        self.now += 1;
        while self.len > 0 {
            let b = (self.head + self.len - 1) & self.mask;
            if self.val[b] >= v {
                self.len -= 1;
            } else {
                break;
            }
        }
        if self.len > self.mask {
            self.head = (self.head + 1) & self.mask;
            self.len -= 1;
        }
        let b = (self.head + self.len) & self.mask;
        self.val[b] = v;
        self.stamp[b] = self.now;
        self.len += 1;
        while self.len > 1 && self.stamp[self.head] + window <= self.now {
            self.head = (self.head + 1) & self.mask;
            self.len -= 1;
        }
        self.val[self.head]
    }
}

/// Maximum of the last `w` pushed values for a fixed window `w`, branch-free (van Herk /
/// Gil-Werman, streaming): the window is the suffix of the previous `w`-sample segment plus the
/// prefix of the current one. A maximum is exact, so this returns the same value as
/// [`SlidingMax`] for every input it is used with: finite values `>= +0`, where equal values
/// have equal bits (no NaN, no `-0`).
#[derive(Default)]
pub struct WinMax {
    buf: Vec<f64>,
    /// Suffix maxima of the previous segment; `suf[w]` is the empty maximum.
    suf: Vec<f64>,
    w: usize,
    j: usize,
    run: f64,
}

impl WinMax {
    pub fn alloc(&mut self, w: usize) {
        self.w = w.max(1);
        self.buf = vec![f64::NEG_INFINITY; self.w];
        self.suf = vec![f64::NEG_INFINITY; self.w + 1];
        self.clear();
    }
    pub fn clear(&mut self) {
        self.suf.iter_mut().for_each(|v| *v = f64::NEG_INFINITY);
        self.j = 0;
        self.run = f64::NEG_INFINITY;
    }
    #[inline]
    pub fn push(&mut self, v: f64) -> f64 {
        let (Some(b), Some(&s)) = (self.buf.get_mut(self.j), self.suf.get(self.j + 1)) else {
            return v;
        };
        *b = v;
        self.run = if self.j == 0 { v } else { self.run.max(v) };
        let out = s.max(self.run);
        self.j += 1;
        if self.j >= self.w {
            self.j = 0;
            let mut m = f64::NEG_INFINITY;
            for (s, b) in self.suf.iter_mut().zip(self.buf.iter()).rev() {
                m = m.max(*b);
                *s = m;
            }
        }
        out
    }
}

/// Minimum of the last `w` values for a fixed window, for finite values `> 0` (see [`WinMax`]).
#[derive(Default)]
pub struct WinMin(WinMax);

impl WinMin {
    pub fn alloc(&mut self, w: usize) {
        self.0.alloc(w);
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    #[inline]
    pub fn push(&mut self, v: f64) -> f64 {
        -self.0.push(-v)
    }
}

/// Maximum of the last `window` values.
#[derive(Default)]
pub struct SlidingMax(SlidingMin);

impl SlidingMax {
    pub fn alloc(&mut self, max_window: usize) {
        self.0.alloc(max_window);
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    #[inline]
    pub fn push(&mut self, v: f64, window: usize) -> f64 {
        -self.0.push(-v, window)
    }
}

/// Running mean over the last `len` values. The running sum is rebuilt from scratch every
/// `len` pushes, so it cannot drift, and a run of zeros gives exactly zero. The length may
/// change between pushes: growing takes older values from the history.
#[derive(Default)]
pub struct MovingMean {
    buf: Vec<f64>,
    mask: usize,
    pos: usize,
    len: usize,
    sum: f64,
    fresh: f64,
    count: usize,
}

impl MovingMean {
    pub fn alloc(&mut self, max_len: usize) {
        let n = pow2_at_least(max_len + 1);
        self.buf = vec![0.0; n];
        self.mask = n - 1;
        self.len = self.len.clamp(1, self.mask);
        self.clear();
    }
    pub fn clear(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.pos = 0;
        self.sum = 0.0;
        self.fresh = 0.0;
        self.count = 0;
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    #[inline]
    fn at(&self, k: usize) -> f64 {
        self.buf.get(self.pos.wrapping_sub(k) & self.mask).copied().unwrap_or(0.0)
    }
    pub fn set_len(&mut self, n: usize) {
        if self.buf.is_empty() {
            return;
        }
        let n = n.clamp(1, self.mask);
        if n == self.len {
            return;
        }
        while self.len < n {
            self.len += 1;
            self.sum += self.at(self.len);
        }
        while self.len > n {
            self.sum -= self.at(self.len);
            self.len -= 1;
        }
        self.fresh = 0.0;
        self.count = 0;
    }
    #[inline]
    pub fn push(&mut self, x: f64) -> f64 {
        if self.buf.is_empty() {
            return x;
        }
        self.buf[self.pos] = x;
        let old = self.buf[self.pos.wrapping_sub(self.len) & self.mask];
        self.sum += x - old;
        self.pos = (self.pos + 1) & self.mask;
        self.fresh += x;
        self.count += 1;
        if self.count >= self.len {
            self.sum = self.fresh;
            self.fresh = 0.0;
            self.count = 0;
        }
        self.sum / self.len as f64
    }
}

// ---------------------------------------------------------------------------------------------

/// Transposed direct form II biquad.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
    z1: f64,
    z2: f64,
}

impl Default for Biquad {
    fn default() -> Self {
        Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z1: 0.0, z2: 0.0 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BqKind {
    Low,
    High,
    All,
}

impl Biquad {
    #[inline]
    pub fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
    pub fn clear(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
    /// Sets the coefficients (bilinear, prewarped at `f`), keeping the state.
    pub fn design(&mut self, kind: BqKind, f: f64, q: f64, fs: f64) {
        let f = f.clamp(1.0, 0.49 * fs);
        let w = 2.0 * PI * f / fs;
        let (sn, cs) = w.sin_cos();
        let alpha = sn / (2.0 * q);
        let a0 = 1.0 + alpha;
        let (b0, b1, b2) = match kind {
            BqKind::Low => ((1.0 - cs) / 2.0, 1.0 - cs, (1.0 - cs) / 2.0),
            BqKind::High => ((1.0 + cs) / 2.0, -(1.0 + cs), (1.0 + cs) / 2.0),
            BqKind::All => (1.0 - alpha, -2.0 * cs, 1.0 + alpha),
        };
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = -2.0 * cs / a0;
        self.a2 = (1.0 - alpha) / a0;
    }
    pub fn flush(&mut self) {
        if self.z1.abs() < 1e-30 {
            self.z1 = 0.0;
        }
        if self.z2.abs() < 1e-30 {
            self.z2 = 0.0;
        }
    }
}

/// BS.1770 K-weighting (head shelf + RLB high-pass) from the analogue prototype, exact
/// BS.1770 Table 1 and 2 values at 48 kHz.
#[derive(Clone, Copy, Default)]
pub struct KWeighting {
    shelf: Biquad,
    hp: Biquad,
}

impl KWeighting {
    pub fn prepare(&mut self, fs: f64) {
        let (f0, g, q) = (1681.974450955533_f64, 3.999843853973347_f64, 0.7071752369554196_f64);
        let k = (PI * f0 / fs).tan();
        let vh = 10f64.powf(g / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        self.shelf.b0 = (vh + vb * k / q + k * k) / a0;
        self.shelf.b1 = 2.0 * (k * k - vh) / a0;
        self.shelf.b2 = (vh - vb * k / q + k * k) / a0;
        self.shelf.a1 = 2.0 * (k * k - 1.0) / a0;
        self.shelf.a2 = (1.0 - k / q + k * k) / a0;
        let (f0, q) = (38.13547087602444_f64, 0.5003270373238773_f64);
        let k = (PI * f0 / fs).tan();
        let a0 = 1.0 + k / q + k * k;
        self.hp.b0 = 1.0;
        self.hp.b1 = -2.0;
        self.hp.b2 = 1.0;
        self.hp.a1 = 2.0 * (k * k - 1.0) / a0;
        self.hp.a2 = (1.0 - k / q + k * k) / a0;
        self.clear();
    }
    pub fn clear(&mut self) {
        self.shelf.clear();
        self.hp.clear();
    }
    #[inline]
    pub fn run(&mut self, x: f64) -> f64 {
        let y = self.hp.run(self.shelf.run(x));
        if y.is_finite() {
            y
        } else {
            self.clear();
            0.0
        }
    }
}

// ---------------------------------------------------------------------------------------------

/// Taps of the true-peak reader. The spec asks for 16 taps (Kaiser beta 8); that kernel
/// reads 1.2 dB low at 20 kHz and 7.6 dB low at 22.5 kHz (48 kHz), so the reader here uses
/// 48 taps, Kaiser beta 7: within 0.01 dB to 21 kHz, -0.55 dB at 22.5 kHz.
pub const TP_TAPS: usize = 48;
/// Kaiser beta of the reader.
pub const TP_BETA: f64 = 7.0;
/// How far the reader runs behind its input: the interval it reads lies between the samples
/// `TP_HALF` and `TP_HALF - 1` pushes ago.
pub const TP_HALF: usize = TP_TAPS / 2;
const TP_RING: usize = 64;

/// The reader's kernels in `f32`, the form [`interval_peak`] runs with.
pub type TpKernels = [[f32; TP_TAPS]; 3];

/// The largest absolute tap sum of the three interpolators: no interpolated point can exceed
/// this times the largest sample magnitude in the window (`f32` rounding of the taps and of
/// the sums is covered by a relative 1e-6).
pub fn tp_gain_bound(k: &TpKernels) -> f64 {
    k.iter().map(|row| row.iter().map(|h| (*h as f64).abs()).sum::<f64>()).fold(1.0, f64::max) * (1.0 + 1e-6)
}

/// The three quarter-sample interpolators (Kaiser-windowed sinc, unit DC gain), designed in
/// `f64`. Row `r` gives the point `(r + 1) / 4` of the way from tap `TP_HALF - 1` to tap
/// `TP_HALF`.
pub fn tp_kernels_f64() -> [[f64; TP_TAPS]; 3] {
    let mut out = [[0.0; TP_TAPS]; 3];
    for (r, row) in out.iter_mut().enumerate() {
        let frac = (r + 1) as f64 / 4.0;
        let mut sum = 0.0;
        for (j, h) in row.iter_mut().enumerate() {
            let t = j as f64 - (TP_HALF as f64 - 1.0) - frac;
            *h = sinc(t) * kaiser(t / TP_HALF as f64, TP_BETA);
            sum += *h;
        }
        for h in row.iter_mut() {
            *h /= sum;
        }
    }
    out
}

/// [`tp_kernels_f64`] rounded to `f32`.
pub fn tp_kernels() -> TpKernels {
    let k = tp_kernels_f64();
    let mut out = [[0.0f32; TP_TAPS]; 3];
    for (o, r) in out.iter_mut().zip(k.iter()) {
        for (a, b) in o.iter_mut().zip(r.iter()) {
            *a = *b as f32;
        }
    }
    out
}

/// History for the true-peak reader: the last `TP_TAPS` samples of one channel, contiguous,
/// in `f32` for the filter, plus the two interval end points in `f64` (exact sample peaks).
#[derive(Clone, Copy)]
pub struct TpHist {
    buf: [f32; 2 * TP_RING],
    pos: usize,
    /// The samples `TP_HALF` and `TP_HALF - 1` pushes ago, exact.
    ends: [f64; TP_HALF + 1],
    epos: usize,
}

impl Default for TpHist {
    fn default() -> Self {
        Self { buf: [0.0; 2 * TP_RING], pos: 0, ends: [0.0; TP_HALF + 1], epos: 0 }
    }
}

impl TpHist {
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    #[inline]
    pub fn push(&mut self, x: f64) {
        self.pos = (self.pos + 1) & (TP_RING - 1);
        let v = x as f32;
        self.buf[self.pos] = v;
        self.buf[self.pos + TP_RING] = v;
        self.epos = if self.epos >= TP_HALF { 0 } else { self.epos + 1 };
        self.ends[self.epos] = x;
    }
    /// The `TP_TAPS` newest samples, oldest first (`f32`).
    #[inline]
    pub fn window(&self) -> &[f32] {
        let e = self.pos + TP_RING + 1;
        &self.buf[e - TP_TAPS..e]
    }
    /// The `n` (at most 64) newest samples, oldest first (`f32`).
    #[inline]
    pub fn recent(&self, n: usize) -> &[f32] {
        let e = self.pos + TP_RING + 1;
        &self.buf[e - n.min(TP_RING)..e]
    }
    /// The interval end points, exact: the samples `TP_HALF` and `TP_HALF - 1` pushes ago
    /// (`window()[TP_HALF - 1]` and `window()[TP_HALF]` in full precision).
    #[inline]
    pub fn ends(&self) -> (f64, f64) {
        // ends holds the last TP_HALF + 1 samples; the oldest of them is TP_HALF pushes ago
        let old = if self.epos >= TP_HALF { 0 } else { self.epos + 1 };
        let next = if old >= TP_HALF { 0 } else { old + 1 };
        (self.ends[old], self.ends[next])
    }
    /// The larger magnitude of the two interval end points (the sample peak).
    #[inline]
    pub fn end_peak(&self) -> f64 {
        let (a, b) = self.ends();
        a.abs().max(b.abs())
    }
}

/// Largest magnitude on the interval between taps `TP_HALF - 1` and `TP_HALF` of `w` (the two
/// samples `ends` and three interpolated points). With `refine`, a three-point parabola
/// through the largest of the five points and its neighbours refines an interior maximum
/// (bounded to +0.5 dB). The filter runs in `f32` with four independent accumulators per
/// phase; the parabola in `f64`.
#[inline]
pub fn interval_peak(w: &[f32], ends: (f64, f64), k: &TpKernels, refine: bool) -> f64 {
    if w.len() < TP_TAPS {
        return 0.0;
    }
    let p = phases(w, k);
    pick([ends.0, p[0], p[1], p[2], ends.1], refine)
}

/// The three interpolated points of [`interval_peak`] (as `f64`), in its exact operation order.
#[inline]
fn phases(w: &[f32], k: &TpKernels) -> [f64; 3] {
    let mut v = [0.0f64; 3];
    // three phases in one pass, a 4-wide accumulator each (vectorises), over the older
    // TP_TAPS - 4 taps; the 4 newest (one of them stored just now) as scalars, so no vector
    // load overlaps the scalar store of this push (store-to-load forwarding)
    const V: usize = TP_TAPS - 4;
    let w = &w[..TP_TAPS];
    let mut acc = [[0.0f32; 4]; 3];
    for c in 0..V / 4 {
        for i in 0..4 {
            let x = w[4 * c + i];
            acc[0][i] += k[0][4 * c + i] * x;
            acc[1][i] += k[1][4 * c + i] * x;
            acc[2][i] += k[2][4 * c + i] * x;
        }
    }
    for r in 0..3 {
        let kr = &k[r];
        let tail = (kr[V] * w[V] + kr[V + 1] * w[V + 1]) + (kr[V + 2] * w[V + 2] + kr[V + 3] * w[V + 3]);
        v[r] = (((acc[r][0] + acc[r][1]) + (acc[r][2] + acc[r][3])) + tail) as f64;
    }
    v
}

/// [`interval_peak`] of two channels at once, to the bit. On aarch64 the six accumulators (two
/// channels, three phases, four lanes each) run as NEON vectors in one pass, each lane with the
/// same separate multiply and add in the same order as the portable code (no fused
/// multiply-add); elsewhere it is two calls of the portable code.
#[inline]
pub fn interval_peak2(w: [&[f32]; 2], ends: [(f64, f64); 2], k: &TpKernels, refine: bool) -> [f64; 2] {
    if w[0].len() < TP_TAPS || w[1].len() < TP_TAPS {
        return [interval_peak(w[0], ends[0], k, refine), interval_peak(w[1], ends[1], k, refine)];
    }
    let p = phases2(w[0], w[1], k);
    [
        pick([ends[0].0, p[0][0], p[0][1], p[0][2], ends[0].1], refine),
        pick([ends[1].0, p[1][0], p[1][1], p[1][2], ends[1].1], refine),
    ]
}

#[cfg(not(target_arch = "aarch64"))]
#[inline]
fn phases2(w0: &[f32], w1: &[f32], k: &TpKernels) -> [[f64; 3]; 2] {
    [phases(w0, k), phases(w1, k)]
}

#[cfg(target_arch = "aarch64")]
#[inline]
fn phases2(w0: &[f32], w1: &[f32], k: &TpKernels) -> [[f64; 3]; 2] {
    use std::arch::aarch64::{float32x4_t, vaddq_f32, vdupq_n_f32, vld1q_f32, vmulq_f32, vst1q_f32};
    const V: usize = TP_TAPS - 4;
    let w = [&w0[..TP_TAPS], &w1[..TP_TAPS]];
    let mut acc = [[[0.0f32; 4]; 3]; 2];
    // SAFETY: every load and store covers 4 values inside a slice of TP_TAPS (48) values or a
    // kernel row of TP_TAPS values: offsets 4 c + 3 <= V - 1 = 43.
    unsafe {
        let z = vdupq_n_f32(0.0);
        let mut a: [[float32x4_t; 3]; 2] = [[z; 3]; 2];
        for c in 0..V / 4 {
            let x0 = vld1q_f32(w[0].as_ptr().add(4 * c));
            let x1 = vld1q_f32(w[1].as_ptr().add(4 * c));
            for r in 0..3 {
                let kk = vld1q_f32(k[r].as_ptr().add(4 * c));
                a[0][r] = vaddq_f32(a[0][r], vmulq_f32(kk, x0));
                a[1][r] = vaddq_f32(a[1][r], vmulq_f32(kk, x1));
            }
        }
        for ch in 0..2 {
            for r in 0..3 {
                vst1q_f32(acc[ch][r].as_mut_ptr(), a[ch][r]);
            }
        }
    }
    let mut out = [[0.0f64; 3]; 2];
    for ch in 0..2 {
        let w = w[ch];
        for r in 0..3 {
            let kr = &k[r];
            let a = &acc[ch][r];
            let tail = (kr[V] * w[V] + kr[V + 1] * w[V + 1]) + (kr[V + 2] * w[V + 2] + kr[V + 3] * w[V + 3]);
            out[ch][r] = (((a[0] + a[1]) + (a[2] + a[3])) + tail) as f64;
        }
    }
    out
}

/// [`phases`] of the four windows `x[t..t + TP_TAPS]`, t = 0..4, as `[phase][t]` (before the
/// conversion to `f64`), to the bit: the four windows are the four vector lanes, each with
/// `phases`' own accumulators, tail and sums, so no lane ever sums across lanes. aarch64: NEON
/// `vmulq_f32` then a separate `vaddq_f32` (no fused multiply-add); elsewhere the same in
/// portable arrays.
#[cfg(target_arch = "aarch64")]
#[inline]
pub fn phases4(x: &[f32], k: &TpKernels) -> [[f32; 4]; 3] {
    use std::arch::aarch64::{vaddq_f32, vdupq_n_f32, vld1q_f32, vmulq_f32, vst1q_f32};
    const V: usize = TP_TAPS - 4;
    let x = &x[..TP_TAPS + 3];
    let mut out = [[0.0f32; 4]; 3];
    // SAFETY: every load reads 4 values from offset j <= TP_TAPS - 1 of a slice of TP_TAPS + 3.
    unsafe {
        let p = x.as_ptr();
        for (kr, o) in k.iter().zip(out.iter_mut()) {
            let m = |j: usize| vmulq_f32(vdupq_n_f32(kr[j]), vld1q_f32(p.add(j)));
            let z = vdupq_n_f32(0.0);
            let mut a = [z; 4];
            for c in 0..V / 4 {
                for (i, a) in a.iter_mut().enumerate() {
                    *a = vaddq_f32(*a, m(4 * c + i));
                }
            }
            let tail = vaddq_f32(vaddq_f32(m(V), m(V + 1)), vaddq_f32(m(V + 2), m(V + 3)));
            let s = vaddq_f32(vaddq_f32(vaddq_f32(a[0], a[1]), vaddq_f32(a[2], a[3])), tail);
            vst1q_f32(o.as_mut_ptr(), s);
        }
    }
    out
}

#[cfg(not(target_arch = "aarch64"))]
#[inline]
pub fn phases4(x: &[f32], k: &TpKernels) -> [[f32; 4]; 3] {
    const V: usize = TP_TAPS - 4;
    let x = &x[..TP_TAPS + 3];
    let mut out = [[0.0f32; 4]; 3];
    for (kr, o) in k.iter().zip(out.iter_mut()) {
        let mut a = [[0.0f32; 4]; 4];
        for c in 0..V / 4 {
            for (i, a) in a.iter_mut().enumerate() {
                let j = 4 * c + i;
                for t in 0..4 {
                    a[t] += kr[j] * x[j + t];
                }
            }
        }
        for t in 0..4 {
            let m = |j: usize| kr[j] * x[j + t];
            let tail = (m(V) + m(V + 1)) + (m(V + 2) + m(V + 3));
            o[t] = ((a[0][t] + a[1][t]) + (a[2][t] + a[3][t])) + tail;
        }
    }
    out
}

/// The larger of two channels' peaks; 0 when that is not finite.
#[inline]
fn fold2(p: [f64; 2]) -> f64 {
    let mut q = 0.0f64;
    for p in p {
        q = q.max(p);
    }
    if q.is_finite() {
        q
    } else {
        0.0
    }
}

/// A stereo true-peak reader on a stream: for each sample, the larger of both channels'
/// [`interval_peak`] of the interval it closes. The filter is skipped (same result) while the
/// largest sample in its window times the kernels' gain bound stays within the level `c` given
/// with the sample, and with `tp` off; then the interval's sample peak is the reading.
pub struct TpReader {
    hist: [TpHist; 2],
    kern: TpKernels,
    bound: f64,
    wmax: WinMax,
}

impl Default for TpReader {
    fn default() -> Self {
        let kern = tp_kernels();
        Self { hist: [TpHist::default(); 2], bound: tp_gain_bound(&kern), kern, wmax: WinMax::default() }
    }
}

impl TpReader {
    pub fn alloc(&mut self) {
        self.wmax.alloc(TP_TAPS);
    }
    pub fn clear(&mut self) {
        for h in self.hist.iter_mut() {
            h.clear();
        }
        self.wmax.clear();
    }

    #[inline]
    fn one(&mut self, l: f64, r: f64, c: f64, tp: bool, refine: bool) -> f64 {
        self.hist[0].push(l);
        self.hist[1].push(r);
        let wm = self.wmax.push(l.abs().max(r.abs()));
        let read = tp && wm * self.bound > c;
        let [h0, h1] = &self.hist;
        let p = if read {
            interval_peak2([h0.window(), h1.window()], [h0.ends(), h1.ends()], &self.kern, refine)
        } else {
            [h0.end_peak(), h1.end_peak()]
        };
        fold2(p)
    }

    /// Pushes the samples `x` (`[left, right]`) in order and writes each one's reading to `out`.
    /// Four samples at a time: their four windows go through the filter side by side
    /// ([`phases4`]), each reading the same to the bit as one sample at a time.
    pub fn read(&mut self, x: &[[f64; 2]], c: &[f64], tp: bool, refine: bool, out: &mut [f64]) {
        let n = out.len().min(x.len()).min(c.len());
        let mut j = 0;
        while j + 4 <= n {
            let mut ends = [[(0.0, 0.0); 2]; 4];
            let mut read = [false; 4];
            for t in 0..4 {
                let [l, r] = x[j + t];
                self.hist[0].push(l);
                self.hist[1].push(r);
                let wm = self.wmax.push(l.abs().max(r.abs()));
                read[t] = tp && wm * self.bound > c[j + t];
                ends[t] = [self.hist[0].ends(), self.hist[1].ends()];
            }
            let ph = if read.iter().any(|r| *r) {
                [phases4(self.hist[0].recent(TP_TAPS + 3), &self.kern), phases4(self.hist[1].recent(TP_TAPS + 3), &self.kern)]
            } else {
                [[[0.0; 4]; 3]; 2]
            };
            for t in 0..4 {
                let p = if read[t] {
                    let at = |ch: usize| {
                        let (e, p) = (ends[t][ch], &ph[ch]);
                        pick([e.0, p[0][t] as f64, p[1][t] as f64, p[2][t] as f64, e.1], refine)
                    };
                    [at(0), at(1)]
                } else {
                    ends[t].map(|(a, b)| a.abs().max(b.abs()))
                };
                out[j + t] = fold2(p);
            }
            j += 4;
        }
        for t in j..n {
            out[t] = self.one(x[t][0], x[t][1], c[t], tp, refine);
        }
    }
}

/// The largest magnitude of the five points, refined as [`interval_peak`] says.
#[inline]
fn pick(v: [f64; 5], refine: bool) -> f64 {
    // the same choices as the branching form, made with selects (the data decides them at
    // random, so branches would mispredict); the parabola is formed at the clamped index and
    // only taken where the branching form takes it, so the result is the same to the bit
    let mut best = 0;
    let mut peak = 0.0f64;
    for (i, x) in v.iter().enumerate() {
        let a = x.abs();
        let up = a > peak;
        peak = if up { a } else { peak };
        best = if up { i } else { best };
    }
    let b = best.clamp(1, 3);
    let (ym, y0, yp) = (v[b - 1], v[b], v[b + 1]);
    let den = yp - 2.0 * y0 + ym;
    // A maximum of |y|: the curvature points back towards zero.
    let e = y0 - (yp - ym) * (yp - ym) / (8.0 * den);
    let a = e.abs();
    let take = refine & (b == best) & (den * y0 < 0.0) & a.is_finite() & (a > peak);
    if take {
        a.min(peak * 1.059_253_7)
    } else {
        peak
    }
}
