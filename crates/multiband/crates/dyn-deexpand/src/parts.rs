//! Building blocks: delay line, sliding maximum, level follower and key filter. Everything
//! is allocated once (`alloc`) and then runs without allocation; ring sizes are powers of two
//! and every index is masked.

#[inline]
pub fn one_pole(time_s: f64, sr: f64) -> f64 {
    let n = time_s * sr;
    if n <= 1.0e-3 {
        1.0
    } else {
        1.0 - (-1.0 / n).exp()
    }
}

// ---------------------------------------------------------------------------------------------

#[derive(Default)]
pub struct Delay {
    buf: Vec<f32>,
    mask: usize,
    pos: usize,
    /// Samples stored since the ring was last zeroed, up to its length: the slots before them
    /// read as 0 (`begin`). `clear` zeroes the whole ring, as 5334247 does, so that the first
    /// block after a reset has nothing to zero.
    valid: usize,
}

impl Delay {
    pub fn alloc(&mut self, len: usize) {
        let len = len.max(2).next_power_of_two();
        self.buf = vec![0.0; len];
        self.mask = len - 1;
        self.clear();
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
        self.valid = self.buf.len();
    }

    /// Stores `x` and returns the sample from `d` samples ago (`d = 0` returns `x`).
    #[inline]
    pub fn push(&mut self, x: f32, d: usize) -> f32 {
        if self.buf.is_empty() {
            return x;
        }
        let m = self.mask;
        self.buf[self.pos & m] = x;
        let r = self.buf[(self.pos + m + 1 - (d & m)) & m];
        self.pos = (self.pos + 1) & m;
        r
    }

    /// Before `n` calls of `push` with the delay `d`: zeroes the slots they read that were not
    /// stored since `clear` (at most `n`), and counts the `n` as stored. A ring that is full
    /// costs one comparison.
    #[inline]
    pub fn begin(&mut self, d: usize, n: usize) {
        let len = self.buf.len();
        if self.valid >= len {
            return;
        }
        let m = self.mask;
        let d = d & m;
        // Push `i` reads the slot `d - i` behind `pos`: stored since `clear` when that is at
        // most `valid`, or in this block when it is not behind `pos` at all.
        for i in 0..d.saturating_sub(self.valid).min(n) {
            self.buf[(self.pos + len - d + i) & m] = 0.0;
        }
        self.valid = (self.valid + n).min(len);
    }
}

// ---------------------------------------------------------------------------------------------

/// Maximum over the last `window` values: the dynamics crate's.
pub use dynamics::parts::{SlideMax, CHUNK};

// ---------------------------------------------------------------------------------------------

/// Attack / hold / release follower on a linear level.
///
/// * input at or above the level: `p += (v - p) * attack` (one pole, time constant = attack
///   time), and the hold restarts;
/// * input below the level for more than `hold` samples: `p = max(v, p * release)`
///   (exponential decay, time constant = release time, 8.686 dB per time constant).
#[derive(Clone, Copy, Default)]
pub struct Follower {
    p: f64,
    hold: u32,
}

impl Follower {
    #[inline]
    pub fn step(&mut self, v: f64, attack: f64, release: f64, hold: u32) -> f64 {
        if v >= self.p {
            self.p += (v - self.p) * attack;
            self.hold = hold;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.p = (self.p * release).max(v);
            if self.p < 1.0e-30 {
                self.p = 0.0;
            }
        }
        self.p
    }

    pub fn level(&self) -> f64 {
        self.p
    }
}

// ---------------------------------------------------------------------------------------------

/// Second-order Butterworth high- or low-pass (transposed direct form II, f64), or a wire.
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    /// The two states, each for both channels side by side.
    s: [[f64; 2]; 2],
    on: bool,
}

impl Biquad {
    /// `high`: high-pass, else low-pass. `on = false` passes the signal unchanged.
    pub fn design(&mut self, high: bool, f: f64, sr: f64, on: bool) {
        self.on = on;
        if !on {
            return;
        }
        let f = f.clamp(1.0, 0.45 * sr);
        let w = std::f64::consts::TAU * f / sr;
        let (sn, cs) = w.sin_cos();
        let alpha = sn / std::f64::consts::SQRT_2; // Q = 1/sqrt(2)
        let a0 = 1.0 + alpha;
        let (b0, b1) = if high { ((1.0 + cs) / 2.0, -(1.0 + cs)) } else { ((1.0 - cs) / 2.0, 1.0 - cs) };
        self.b = [b0 / a0, b1 / a0, b0 / a0];
        self.a = [-2.0 * cs / a0, (1.0 - alpha) / a0];
    }

    pub fn clear(&mut self) {
        self.s = [[0.0; 2]; 2];
    }

    /// One sample of each channel, side by side: each lane is the single-channel recursion,
    /// operation for operation.
    #[inline]
    pub fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        if !self.on {
            return x;
        }
        let (b, a, [s0, s1]) = (self.b, self.a, self.s);
        let y: [f64; 2] = std::array::from_fn(|c| b[0] * x[c] + s0[c]);
        let n0: [f64; 2] = std::array::from_fn(|c| b[1] * x[c] - a[0] * y[c] + s1[c]);
        let n1: [f64; 2] = std::array::from_fn(|c| b[2] * x[c] - a[1] * y[c]);
        let flush = |v: f64| if v.abs() < 1.0e-30 { 0.0 } else { v };
        self.s = [n0.map(flush), n1.map(flush)];
        y
    }
}

// ---------------------------------------------------------------------------------------------

/// Moving average over the last `len` values (look-ahead ramp). After a hold of the same
/// length it makes a step into a straight ramp that reaches the held value exactly `len - 1`
/// samples later: with an audio delay of `len - 1`, the ramp ends on the onset sample.
/// The running sum is recomputed once per ring turn, so it never drifts.
#[derive(Default)]
pub struct BoxAvg {
    buf: Vec<f64>,
    mask: usize,
    pos: usize,
    len: usize,
    sum: f64,
    turn: usize,
    /// Values stored since the history was last set, up to the ring's length: the slots before
    /// them read as `base` (`begin`). `clear` and `fill` write the whole ring, as 5334247 does,
    /// so that the first block after a reset has nothing to write.
    filled: usize,
    base: f64,
}

impl BoxAvg {
    pub fn alloc(&mut self, len: usize) {
        let cap = len.max(4).next_power_of_two();
        self.buf = vec![0.0; cap];
        self.mask = cap - 1;
        self.clear();
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
        self.filled = self.buf.len();
        self.base = 0.0;
        self.pos = 0;
        self.len = 0;
        self.sum = 0.0;
        self.turn = 0;
    }

    /// Before `n` calls of `push` with the window `len`: writes `base` into the slots they read
    /// that were not stored since the history was set, and counts the `n` as stored. A ring
    /// that is full costs one comparison.
    #[inline]
    pub fn begin(&mut self, len: usize, n: usize) {
        let cap = self.buf.len();
        if self.filled >= cap {
            return;
        }
        let m = self.mask;
        let len = len.min(m);
        if len > 1 {
            // Push `i` reads the slot `len - i` behind `pos`; the first push of a new window
            // adds up all `len - 1` slots behind `pos` (a sum by ring turn comes only after a
            // full turn of pushes, when nothing is unstored).
            let newest = if len != self.len { self.filled + 1 } else { (len - n.min(len)).max(self.filled) + 1 };
            for k in newest..=len {
                self.buf[(self.pos + cap - k) & m] = self.base;
            }
        }
        self.filled = (self.filled + n).min(cap);
    }

    #[inline]
    pub fn push(&mut self, v: f64, len: usize) -> f64 {
        if self.buf.is_empty() || len <= 1 {
            if !self.buf.is_empty() {
                self.buf[self.pos] = v;
                self.pos = (self.pos + 1) & self.mask;
                self.len = 0;
            }
            return v;
        }
        let m = self.mask;
        let len = len.min(m);
        self.buf[self.pos] = v;
        self.turn += 1;
        if len != self.len || self.turn > m {
            self.len = len;
            self.turn = 0;
            self.sum = (0..len).map(|k| self.buf[(self.pos + m + 1 - k) & m]).sum();
        } else {
            self.sum += v - self.buf[(self.pos + m + 1 - len) & m];
        }
        self.pos = (self.pos + 1) & m;
        self.sum / len as f64
    }
}

