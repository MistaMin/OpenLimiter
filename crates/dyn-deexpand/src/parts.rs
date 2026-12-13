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
}

impl Delay {
    pub fn alloc(&mut self, len: usize) {
        let len = len.max(2).next_power_of_two();
        self.buf = vec![0.0; len];
        self.mask = len - 1;
        self.pos = 0;
    }

    pub fn clear(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.pos = 0;
    }

    /// Stores `x` and returns the sample from `d` samples ago (`d = 0` returns `x`).
    #[inline]
    pub fn push(&mut self, x: f32, d: usize) -> f32 {
        let len = self.buf.len();
        if len == 0 {
            return x;
        }
        // the mask comes from the length, so no index below can be out of range
        let m = len - 1;
        let p = self.pos & m;
        self.buf[p] = x;
        let r = self.buf[p.wrapping_sub(d) & m];
        self.pos = (p + 1) & m;
        r
    }
}

// ---------------------------------------------------------------------------------------------

/// Maximum over the last `window` values.
///
/// What it returns is the largest value pushed from `start` on, where `start` only moves
/// forward: to `count - window + 1` whenever that is further (the rule of a monotonic queue
/// that drops entries older than the window, also while the window changes). The values of
/// the window are kept as two stacks: an older part with, for each value, the largest from it
/// to the end of that part, and a newer part with one running maximum. When the older part is
/// used up the whole window becomes the older part (one pass, once a window). No step depends
/// on how the values compare, so nothing is mispredicted on noisy levels.
///
/// The values must not be NaN and must not mix zeros of both signs (levels are magnitudes or
/// roots, the limiter's are `-gain`): then every maximum is the bit pattern a queue returns.
#[derive(Default)]
pub struct SlideMax {
    /// The values by push count, and for the older part the largest from each to its end.
    v: Vec<f64>,
    suf: Vec<f64>,
    /// Pushes so far; the oldest push still in the window; where the newer part begins.
    n: usize,
    start: usize,
    split: usize,
    /// The largest value of the newer part (-inf while it is empty).
    back: f64,
}

impl SlideMax {
    pub fn alloc(&mut self, len: usize) {
        let len = len.max(4).next_power_of_two();
        self.v = vec![0.0; len];
        self.suf = vec![0.0; len];
        self.clear();
    }

    pub fn clear(&mut self) {
        self.n = 0;
        self.start = 0;
        self.split = 0;
        self.back = f64::NEG_INFINITY;
    }

    #[inline]
    pub fn push(&mut self, v: f64, window: usize) -> f64 {
        let (val, suf) = (&mut self.v[..], &mut self.suf[..]);
        if val.is_empty() || suf.len() != val.len() || window <= 1 {
            return v;
        }
        // the mask comes from the length, so no index below can be out of range
        let m = val.len() - 1;
        let window = window.clamp(1, m.saturating_sub(1).max(1));
        let n = self.n;
        val[n & m] = v;
        let start = self.start.max((n + 1).saturating_sub(window));
        self.start = start;
        self.n = n + 1;
        if start >= self.split {
            let mut best = f64::NEG_INFINITY;
            let mut j = n + 1;
            while j > start {
                j -= 1;
                best = best.max(val[j & m]);
                suf[j & m] = best;
            }
            self.split = n + 1;
            self.back = f64::NEG_INFINITY;
            best
        } else {
            self.back = self.back.max(v);
            suf[start & m].max(self.back)
        }
    }
}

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

/// Second-order Butterworth high- or low-pass (transposed direct form II, f64), or a wire,
/// for the two channels at once: one design, a state per channel, the channels side by side.
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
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

    pub fn is_on(&self) -> bool {
        self.on
    }

    pub fn clear(&mut self) {
        self.s = [[0.0; 2]; 2];
    }

    /// One sample of each channel. Each lane is the single-channel recursion, operation for
    /// operation.
    #[inline]
    pub fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        if !self.on {
            return x;
        }
        let (b, a) = (self.b, self.a);
        let [s0, s1] = self.s;
        let y: [f64; 2] = std::array::from_fn(|c| b[0] * x[c] + s0[c]);
        let n0: [f64; 2] = std::array::from_fn(|c| b[1] * x[c] - a[0] * y[c] + s1[c]);
        let n1: [f64; 2] = std::array::from_fn(|c| b[2] * x[c] - a[1] * y[c]);
        self.s = [n0.map(|v| if v.abs() < 1.0e-30 { 0.0 } else { v }), n1.map(|v| if v.abs() < 1.0e-30 { 0.0 } else { v })];
        y
    }
}
