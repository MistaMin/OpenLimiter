const TP_TAPS: usize = 16;
/// Delay in samples between a sample going in and its peak reading coming out.
pub const TP_DELAY: usize = 8;
/// The detector and the true-peak reader work at this multiple of the sample rate.
pub const OVERSAMPLE: usize = 4;
/// Reads the true peak of a signal: the largest magnitude among each sample and the three
/// values a 4x reconstruction puts between it and the next sample (section 70.3).
pub struct TruePeak {
    h: [[f32; TP_TAPS]; 3],
    buf: [f32; 2 * TP_TAPS],
    pos: usize,
}

impl TruePeak {
    pub fn new() -> Self {
        let mut h = [[0.0f32; TP_TAPS]; 3];
        for (p, row) in h.iter_mut().enumerate() {
            let frac = (p + 1) as f64 / 4.0;
            let mut sum = 0.0;
            let mut tmp = [0.0f64; TP_TAPS];
            for (j, t) in tmp.iter_mut().enumerate() {
                // window slot j holds x[n - 15 + j]; the wanted instant is n - 8 + frac
                let a = 7.0 - j as f64 + frac;
                let s = if a.abs() < 1.0e-12 {
                    1.0
                } else {
                    (std::f64::consts::PI * a).sin() / (std::f64::consts::PI * a)
                };
                let u = std::f64::consts::PI * a / 8.0;
                // Blackman-Harris style 3-term window over +-8 samples
                let w = 0.42 + 0.5 * u.cos() + 0.08 * (2.0 * u).cos();
                *t = s * w.max(0.0);
                sum += *t;
            }
            for (o, t) in row.iter_mut().zip(tmp.iter()) {
                *o = (*t / sum) as f32;
            }
        }
        Self {
            h,
            buf: [0.0; 2 * TP_TAPS],
            pos: 0,
        }
    }

    /// Stores `x`; returns the sample from `TP_DELAY` samples ago.
    #[inline]
    pub fn push_plain(&mut self, x: f32) -> f32 {
        let p = self.pos & (TP_TAPS - 1);
        self.buf[p] = x;
        self.buf[p + TP_TAPS] = x;
        self.pos = (p + 1) & (TP_TAPS - 1);
        self.buf[self.pos + TP_TAPS - 1 - TP_DELAY]
    }

    /// Stores `x`; returns the sample from `TP_DELAY` samples ago and the magnitudes of the 4x
    /// reconstruction from that sample up to (not including) the next one, in time order.
    #[inline]
    pub fn push(&mut self, x: f32) -> (f32, [f32; OVERSAMPLE]) {
        let d = self.push_plain(x);
        let w = &self.buf[self.pos..self.pos + TP_TAPS];
        let mut out = [d.abs(); OVERSAMPLE];
        for (o, row) in out[1..].iter_mut().zip(self.h.iter()) {
            let mut v = 0.0f32;
            for j in 0..TP_TAPS {
                v += w[j] * row[j];
            }
            *o = v.abs();
        }
        (d, out)
    }
}

// ---------------------------------------------------------------------------------------------
