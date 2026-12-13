//! Listening aids for the whole plugin, after the output meters: Autogain and Delta.
//!
//! Autogain matches what you hear to the loudness of the plugin's input (before the input
//! gain), so a louder master does not sound better only for being louder. Delta plays what the
//! plugin changed: the output minus the input after the input gain, delayed by the plugin's
//! latency so the two line up sample for sample. With both on, the difference is played at the
//! matched level.
//!
//! Both change what leaves the plugin, so they must be off when printing. The meters measure
//! ahead of this stage and keep showing the processed signal.

use crate::loudness::{k_weighting, Loudness};

/// The loudness compared, as an exponential average: about the short-term window (3 s).
const AVG_S: f64 = 3.0;
/// How fast the heard gain and the delta mix follow, seconds.
const GLIDE_S: f32 = 0.05;
/// In f32 a glide this slow stalls about 1.4e-4 short of its target, so it lands on the target
/// from within this (0.002 dB, or a delta residual 74 dB down).
const SNAP: f32 = 2e-4;
/// Autogain never goes further than this, dB.
const RANGE_DB: f32 = 24.0;
/// Below this K-weighted power (about -60 LUFS) the input counts as quiet: the gain is held.
const QUIET: f64 = 1e-6;

#[derive(Clone, Copy, Default)]
struct Biquad {
    c: [f64; 5],
    z: [f64; 2],
}

impl Biquad {
    fn run(&mut self, x: f64) -> f64 {
        let [b0, b1, b2, a1, a2] = self.c;
        let y = b0 * x + self.z[0];
        self.z[0] = b1 * x - a1 * y + self.z[1];
        self.z[1] = b2 * x - a2 * y;
        y
    }
}

/// K-weighted power of a stereo signal, averaged.
#[derive(Clone, Copy, Default)]
struct Power {
    filters: [[Biquad; 2]; 2],
    avg: f64,
}

impl Power {
    fn new(sr: f64) -> Self {
        let (s1, s2) = k_weighting(sr);
        let f = [Biquad { c: s1, z: [0.0; 2] }, Biquad { c: s2, z: [0.0; 2] }];
        Self { filters: [f, f], avg: 0.0 }
    }

    fn feed(&mut self, l: f32, r: f32, coef: f64) {
        let mut sum = 0.0;
        for (c, x) in [l, r].into_iter().enumerate() {
            let [a, b] = &mut self.filters[c];
            let y = b.run(a.run(f64::from(x)));
            sum += y * y;
        }
        self.avg += (sum - self.avg) * coef;
    }

    /// Whether `loud`'s K-weighting is this one, coefficients and state, to the bit: then its
    /// powers of a stereo block are the ones `feed` would compute.
    fn same_as(&self, loud: &Loudness) -> bool {
        let same = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits());
        let (s1, s2) = loud.k_coefficients();
        let z = loud.k_state();
        (0..2).all(|c| {
            let [a, b] = &self.filters[c];
            same(&a.c, &s1) && same(&b.c, &s2) && same(&a.z, &z[c]) && same(&b.z, &z[2 + c])
        })
    }

    /// Takes over `loud`'s K-weighting state after it measured a block for this power.
    fn adopt(&mut self, loud: &Loudness) {
        let z = loud.k_state();
        for (c, [a, b]) in self.filters.iter_mut().enumerate() {
            a.z = z[c];
            b.z = z[2 + c];
        }
    }
}

pub struct Monitor {
    /// The input after the input gain, kept for Delta.
    ring: [Vec<f32>; 2],
    pos: usize,
    raw: Power,
    out: Power,
    avg_coef: f64,
    glide: f32,
    /// Heard gain now and where it is heading, linear.
    gain: f32,
    gain_target: f32,
    /// Delta mix now, 0 (off) to 1 (on).
    mix: f32,
    pub autogain: bool,
    pub delta: bool,
}

impl Monitor {
    /// A stage at rest with the given switches (Delta starts fully in).
    pub fn new(sample_rate: f32, autogain: bool, delta: bool) -> Self {
        let sr = f64::from(sample_rate);
        // Two seconds of latency at least.
        let len = ((sample_rate * 2.0) as usize).next_power_of_two();
        Self {
            ring: [vec![0.0; len], vec![0.0; len]],
            pos: 0,
            raw: Power::new(sr),
            out: Power::new(sr),
            avg_coef: 1.0 - (-1.0 / (AVG_S * sr)).exp(),
            glide: 1.0 - (-1.0 / (GLIDE_S * sample_rate)).exp(),
            gain: 1.0,
            gain_target: 1.0,
            mix: if delta { 1.0 } else { 0.0 },
            autogain,
            delta,
        }
    }

    /// Back to the state `new` gives with these switches, without allocating.
    pub fn reset(&mut self, autogain: bool, delta: bool) {
        for ring in &mut self.ring {
            ring.fill(0.0);
        }
        self.pos = 0;
        for p in [&mut self.raw, &mut self.out] {
            p.avg = 0.0;
            p.filters.iter_mut().flatten().for_each(|f| f.z = [0.0; 2]);
        }
        self.gain = 1.0;
        self.gain_target = 1.0;
        self.mix = if delta { 1.0 } else { 0.0 };
        self.autogain = autogain;
        self.delta = delta;
    }

    /// The gain Autogain applies now, dB (0 when it is off).
    pub fn gain_db(&self) -> f32 {
        20.0 * self.gain.max(1e-6).log10()
    }

    /// The plugin's input before the input gain: the loudness Autogain matches.
    pub fn feed_raw(&mut self, l: &[f32], r: &[f32]) {
        for (&a, &b) in l.iter().zip(r) {
            self.raw.feed(a, b, self.avg_coef);
        }
    }

    /// Whether the input loudness meter can measure a stereo block for `feed_raw` (its
    /// K-weighting is this stage's to the bit). If so: `raw_avg` to it, then `adopt_raw`.
    pub fn shares_raw(&self, loud: &Loudness) -> bool {
        self.raw.same_as(loud)
    }

    /// The same for the output meter and `process`: `out_avg`, `adopt_out`, then `process_fed`.
    pub fn shares_out(&self, loud: &Loudness) -> bool {
        self.out.same_as(loud)
    }

    /// The raw input's average and its coefficient, for `Loudness::process_block`.
    pub fn raw_avg(&mut self) -> (&mut f64, f64) {
        (&mut self.raw.avg, self.avg_coef)
    }

    /// The output's average and its coefficient, for `Loudness::process_block`.
    pub fn out_avg(&mut self) -> (&mut f64, f64) {
        (&mut self.out.avg, self.avg_coef)
    }

    pub fn adopt_raw(&mut self, loud: &Loudness) {
        self.raw.adopt(loud);
    }

    pub fn adopt_out(&mut self, loud: &Loudness) {
        self.out.adopt(loud);
    }

    /// The input after the input gain: what Delta subtracts.
    pub fn feed_input(&mut self, l: &[f32], r: &[f32]) {
        // As one frame at a time: of more frames than the ring holds, the last ones stay.
        let len = self.ring[0].len();
        let total = l.len().min(r.len());
        let n = total.min(len);
        let skip = total - n;
        let pos = (self.pos + skip) & (len - 1);
        let first = n.min(len - pos);
        for (ring, src) in self.ring.iter_mut().zip([&l[skip..total], &r[skip..total]]) {
            ring[pos..pos + first].copy_from_slice(&src[..first]);
            ring[..n - first].copy_from_slice(&src[first..]);
        }
    }

    /// Turns the output (after the meters) into what is heard, in place. `latency` is the
    /// plugin's latency in samples. Both off and settled: the audio is not touched.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], latency: usize) {
        for (&a, &b) in l.iter().zip(r.iter()) {
            self.out.feed(a, b, self.avg_coef);
        }
        self.process_fed(l, r, latency);
    }

    /// `process` for a block whose output power was already measured (`shares_out`).
    pub fn process_fed(&mut self, l: &mut [f32], r: &mut [f32], latency: usize) {
        let mask = self.ring[0].len() - 1;
        let n = l.len().min(r.len());
        if self.autogain {
            if self.raw.avg > QUIET && self.out.avg > QUIET {
                let db = (10.0 * (self.raw.avg / self.out.avg).log10()) as f32;
                self.gain_target = 10f32.powf(db.clamp(-RANGE_DB, RANGE_DB) / 20.0);
            }
        } else {
            self.gain_target = 1.0;
        }
        let mix_target = if self.delta { 1.0 } else { 0.0 };
        let still = self.gain == self.gain_target && self.mix == mix_target;
        if still && !(self.gain == 1.0 && self.mix == 0.0) {
            // Settled: each step adds (target - x) * glide = +0 to x, and the snap sets x to the
            // target it already is, so gain and mix hold for the whole block.
            let (gain, mix) = (self.gain, self.mix);
            let delay = latency.min(mask);
            let start = (self.pos + mask + 1 - delay) & mask;
            let first = n.min(mask + 1 - start);
            for (ring, out) in self.ring.iter().zip([&mut l[..n], &mut r[..n]]) {
                let (head, tail) = out.split_at_mut(first);
                for (o, d) in head.iter_mut().zip(&ring[start..start + first]).chain(tail.iter_mut().zip(ring.iter())) {
                    *o = (*o - mix * *d) * gain;
                }
            }
        } else if !still {
            let delay = latency.min(mask);
            for j in 0..n {
                self.gain += (self.gain_target - self.gain) * self.glide;
                if (self.gain - self.gain_target).abs() <= SNAP * self.gain_target {
                    self.gain = self.gain_target;
                }
                self.mix += (mix_target - self.mix) * self.glide;
                if (self.mix - mix_target).abs() <= SNAP {
                    self.mix = mix_target;
                }
                let i = (self.pos + j + mask + 1 - delay) & mask;
                l[j] = (l[j] - self.mix * self.ring[0][i]) * self.gain;
                r[j] = (r[j] - self.mix * self.ring[1][i]) * self.gain;
            }
        }
        self.pos = (self.pos + n) & mask;
    }
}
