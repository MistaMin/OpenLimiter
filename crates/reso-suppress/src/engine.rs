//! Resonance suppressor engine (OpenEQ `ResonanceEngine`).
//!
//! Works on a short-time spectrum (Hann analysis and synthesis, 4x overlap). For every bin it asks
//! how far the level stands above its own surroundings (a 1.2-octave average, taken twice with
//! peaks held down in the second pass) and turns down only that excess, so a tilted or broadly
//! shaped spectrum passes untouched and the result does not depend on the input level. With no
//! reduction the input is reconstructed after `latency()` samples. `process` never allocates.

use crate::fft::Fft;

pub const DISPLAY_BANDS: usize = 120;
pub const MAX_FOCUS: usize = 24;

pub fn display_band_hz(band: usize) -> f32 {
    20.0 * 1000f32.powf(band as f32 / (DISPLAY_BANDS - 1) as f32)
}

#[derive(Clone, Copy, Debug)]
pub struct Focus {
    pub hz: f32,
    /// -1..1: +1 quadruples the cut at the centre, -1 quarters it.
    pub amount: f32,
    pub q: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub depth: f32,
    pub sharpness: f32,
    pub selectivity: f32,
    pub attack_s: f32,
    pub release_s: f32,
    pub floor_db: f32,
    pub centre_hz: f32,
    pub width_octaves: f32,
    pub mix: f32,
    pub link: f32,
    pub hard: bool,
    pub delta: bool,
    pub mid_side: bool,
    pub focus: [Focus; MAX_FOCUS],
    pub focus_count: usize,
    /// With a key: duck where the key has energy, in place of cutting what rings in the key.
    /// A bin is then cut by how far the key is over `floor_db` in it (less the knee), whatever
    /// the level of the signal that is cut. Without a key it changes nothing.
    pub unmask: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            depth: 0.0,
            sharpness: 0.5,
            selectivity: 0.35,
            attack_s: 0.001 * 500f32.powf(0.2),
            release_s: 0.02 * 100f32.powf(0.3),
            floor_db: -80.0,
            centre_hz: 3000.0,
            width_octaves: 10.0,
            mix: 1.0,
            link: 1.0,
            hard: false,
            delta: false,
            mid_side: false,
            focus: [Focus { hz: 1000.0, amount: 0.0, q: 1.0 }; MAX_FOCUS],
            focus_count: 0,
            unmask: false,
        }
    }
}

pub struct Engine {
    sample_rate: f64,
    fft_size: usize,
    hop: usize,
    bins: usize,
    fft: Fft,
    window: Vec<f32>,
    hop_scale: Vec<f32>,
    magnitude_scale: f32,
    hop_seconds: f32,
    detector_coef: f32,
    input: [Vec<f32>; 4],
    output: [Vec<f32>; 2],
    /// The spectra (left, right, key left, key right; mid and side in mid/side mode) as real and
    /// imaginary rows `fft_size` long, of which bins `0..bins` are used: the transform runs in
    /// them, and the bins above are the mirror image of those below when the frame goes back.
    re: [Vec<f32>; 4],
    im: [Vec<f32>; 4],
    /// The inverse transform's real output.
    frame: Vec<f32>,
    focus_weight: Vec<f32>,
    focus_cached: [Focus; MAX_FOCUS],
    focus_cached_count: isize,
    /// The centre and width region factor of every bin, for the centre and half width in
    /// `region_key`.
    region: Vec<f32>,
    region_key: Option<(u32, u32)>,
    detector: [Vec<f32>; 2],
    level_db: [Vec<f32>; 2],
    wanted: [Vec<f32>; 2],
    reduction: [Vec<f32>; 2],
    prefix: Vec<f64>,
    scratch: Vec<f32>,
    env_low: Vec<usize>,
    env_high: Vec<usize>,
    /// The bins `1..bins` with a readout band, as runs of one band: (band, first bin, end bin).
    band_runs: Vec<(usize, usize, usize)>,
    seen: u64,
    primed: bool,
    /// Length of the current run of exact digital silence, in samples.
    silent: u64,
    /// The silence run has reached the settle time and the state is fresh already.
    settled: bool,
    /// Reduction per readout band per channel (L/R, or M/S in mid/side mode), dB, positive.
    pub display: [[f32; DISPLAY_BANDS]; 2],
}

impl Engine {
    pub fn new(sample_rate: f64) -> Self {
        let sr = if sample_rate > 0.0 { sample_rate } else { 44100.0 };
        let order = if sr <= 50000.0 { 11 } else if sr <= 100000.0 { 12 } else { 13 };
        let n = 1usize << order;
        let hop = n / 4;
        let bins = n / 2 + 1;
        let window: Vec<f32> = (0..n).map(|i| 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos())).collect();
        let wsum: f64 = window.iter().map(|&w| w as f64).sum();
        let mut hop_scale = vec![1.0f32; hop];
        for (r, hs) in hop_scale.iter_mut().enumerate() {
            let s: f32 = (0..n / hop).map(|k| window[r + k * hop] * window[r + k * hop]).sum();
            *hs = if s > 1.0e-8 { 1.0 / s } else { 0.0 };
        }
        let down = 2f64.powf(-0.6);
        let up = 2f64.powf(0.6);
        let mut env_low = vec![0usize; bins];
        let mut env_high = vec![0usize; bins];
        for k in 0..bins {
            let (mut lo, mut hi) = ((k as f64 * down).floor() as i64, (k as f64 * up).ceil() as i64);
            if hi - lo < 8 {
                lo = k as i64 - 4;
                hi = k as i64 + 4;
            }
            env_low[k] = lo.clamp(1, bins as i64 - 1) as usize;
            env_high[k] = hi.clamp(1, bins as i64 - 1) as usize;
        }
        let bin_band: Vec<i32> = (0..bins)
            .map(|k| {
                let hz = (k as f64 * sr / n as f64).max(1.0);
                let pos = (hz / 20.0).ln() / 1000f64.ln() * (DISPLAY_BANDS - 1) as f64;
                if !(20.0..=20000.0).contains(&hz) {
                    -1
                } else {
                    (pos.round() as i32).clamp(0, DISPLAY_BANDS as i32 - 1)
                }
            })
            .collect();
        let band_runs = band_runs(&bin_band);
        let hop_seconds = (hop as f64 / sr) as f32;
        let mut e = Engine {
            sample_rate: sr,
            fft_size: n,
            hop,
            bins,
            fft: Fft::new(order),
            window,
            hop_scale,
            magnitude_scale: (2.0 / wsum) as f32,
            hop_seconds,
            detector_coef: (-hop_seconds / 0.02).exp(),
            input: std::array::from_fn(|_| vec![0.0; n]),
            output: std::array::from_fn(|_| vec![0.0; 2 * n]),
            re: std::array::from_fn(|_| vec![0.0; n]),
            im: std::array::from_fn(|_| vec![0.0; n]),
            frame: vec![0.0; n],
            focus_weight: vec![1.0; bins],
            focus_cached: [Focus { hz: 0.0, amount: 0.0, q: 0.0 }; MAX_FOCUS],
            focus_cached_count: -1,
            region: vec![0.0; bins],
            region_key: None,
            detector: std::array::from_fn(|_| vec![0.0; bins]),
            level_db: std::array::from_fn(|_| vec![-200.0; bins]),
            wanted: std::array::from_fn(|_| vec![0.0; bins]),
            reduction: std::array::from_fn(|_| vec![0.0; bins]),
            prefix: vec![0.0; bins + 1],
            scratch: vec![0.0; bins],
            env_low,
            env_high,
            band_runs,
            seen: 0,
            primed: false,
            silent: 0,
            settled: false,
            display: [[0.0; DISPLAY_BANDS]; 2],
        };
        e.reset();
        e
    }

    pub fn reset(&mut self) {
        // A fresh object and a settled one skip leading digital zeros (see process); the first
        // sound then resets once more, which is what makes a setting changed during the pause
        // and a prepare at a new rate land on the fresh state.
        self.silent = u64::MAX;
        self.settled = true;
        for r in self.input.iter_mut().chain(self.output.iter_mut()) {
            r.fill(0.0);
        }
        for v in self.detector.iter_mut().chain(self.reduction.iter_mut()) {
            v.fill(0.0);
        }
        self.display = [[0.0; DISPLAY_BANDS]; 2];
        self.seen = 0;
        self.primed = false;
    }

    pub fn latency(&self) -> usize {
        self.fft_size - 1
    }

    pub fn latency_for(sample_rate: f64) -> usize {
        let order = if sample_rate <= 50000.0 { 11 } else if sample_rate <= 100000.0 { 12 } else { 13 };
        (1usize << order) - 1
    }

    /// Samples of exact digital silence after which [`Engine::process`] resets the engine:
    /// [`crate::SETTLE_FACTOR`] times the release time in use, with the same clamp as the release
    /// coefficient, plus [`crate::SETTLE_DETECTOR_S`] for the detector's hold. The per-bin
    /// reduction decays with the release time constant and can start at 40 dB.
    pub fn settle_samples_for(sample_rate: f64, release_s: f32) -> u64 {
        let seconds = crate::SETTLE_FACTOR * release_s.clamp(0.02, 2.0) + crate::SETTLE_DETECTOR_S;
        (seconds as f64 * sample_rate).ceil() as u64
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// Stereo in place. `key` (left, right) replaces the detection input when given.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], s: &Settings, key: Option<(&[f32], &[f32])>) {
        let n = left.len().min(right.len());
        let keyed = key.is_some();
        let mask = self.fft_size - 1;
        let hop_mask = self.hop - 1;
        let settle = Self::settle_samples_for(self.sample_rate, s.release_s);
        for i in 0..n {
            // A run of exact digital silence: the key pair counts too when there is a key. Once
            // it has lasted the settle time, the reset below makes every field the value a fresh
            // object has; the run is then skipped whole, so the frame phase stays at zero.
            let key_silent = match key {
                Some((a, b)) => a.get(i).copied().unwrap_or(0.0) == 0.0 && b.get(i).copied().unwrap_or(0.0) == 0.0,
                None => true,
            };
            if left[i] == 0.0 && right[i] == 0.0 && key_silent {
                self.silent = self.silent.saturating_add(1);
                if self.silent >= settle {
                    if !self.settled {
                        self.reset();
                        self.settled = true;
                    }
                    left[i] = 0.0;
                    right[i] = 0.0;
                    continue;
                }
            } else {
                if self.settled {
                    self.reset();
                }
                self.silent = 0;
                self.settled = false;
            }
            let slot = self.seen as usize & mask;
            self.input[0][slot] = left[i];
            self.input[1][slot] = right[i];
            let (kl, kr) = match key {
                Some((a, b)) => (a.get(i).copied().unwrap_or(0.0), b.get(i).copied().unwrap_or(0.0)),
                None => (0.0, 0.0),
            };
            self.input[2][slot] = kl;
            self.input[3][slot] = kr;
            self.seen += 1;
            if self.seen as usize & hop_mask == 0 {
                self.process_frame(keyed, s);
            }
            let emit = self.seen as i64 - 1 - self.latency() as i64;
            left[i] = self.take(0, emit);
            right[i] = self.take(1, emit);
        }
    }

    fn take(&mut self, ch: usize, t: i64) -> f32 {
        if t < 0 {
            return 0.0;
        }
        let ring = &mut self.output[ch];
        let idx = t as usize & (ring.len() - 1);
        let v = ring[idx];
        ring[idx] = 0.0;
        v
    }

    fn analyse(&mut self, ch: usize) {
        let n = self.fft_size;
        let mask = n - 1;
        let start = self.seen as i64 - n as i64;
        let (input, window) = (&self.input[ch][..n], &self.window[..n]);
        let (re, im) = (&mut self.re[ch][..n], &mut self.im[ch][..n]);
        // Slot `i` of the rows takes frame sample `rev[i]`, as eq-core's swaps leave it.
        for ((r, i), &from) in re.iter_mut().zip(im.iter_mut()).zip(self.fft.rev()) {
            let j = from as usize;
            let t = start + j as i64;
            let x = if t >= 0 { input[t as usize & mask] } else { 0.0 };
            *r = x * window[j];
            *i = 0.0;
        }
        self.fft.forward_rows(re, im);
    }

    // `*r = product + *r` on purpose: the reference's operand order (it picks which of two NaNs
    // survives), not `*r += product`.
    #[allow(clippy::assign_op_pattern)]
    fn add_frame(&mut self, ch: usize) {
        let n = self.fft_size;
        let bins = self.bins;
        self.fft.inverse_real(&self.re[ch][..bins], &self.im[ch][..bins], &mut self.frame);
        let start = self.seen as i64 - n as i64;
        let ring = &mut self.output[ch];
        let ring_mask = ring.len() - 1;
        // `start` is a multiple of the hop (frames end on hops, the size is whole hops), so the
        // hop position of `t = start + i` is that of `i`.
        let hop_mask = self.hop - 1;
        if start >= 0 {
            // The ring is twice the frame: the frame's place in it wraps at most once.
            let at = start as usize & ring_mask;
            let first = (ring.len() - at).min(n);
            // Product first, as the reference's `*r = product + *r`: the order decides which of two
            // NaNs comes out.
            let (low, high) = ring.split_at_mut(at);
            let (head, tail) = (&mut high[..first], &mut low[..n - first]);
            for (i, r) in head.iter_mut().chain(tail.iter_mut()).enumerate() {
                *r = self.frame[i] * self.window[i] * self.hop_scale[i & hop_mask] + *r;
            }
        } else {
            for i in 0..n {
                let t = start + i as i64;
                if t < 0 {
                    continue;
                }
                let r = &mut ring[t as usize & ring_mask];
                *r = self.frame[i] * self.window[i] * self.hop_scale[i & hop_mask] + *r;
            }
        }
    }

    /// `l.add(r).scale(0.5)` and `l.sub(r).scale(0.5)` per bin.
    fn apply_mid_side(&mut self, a: usize, b: usize) {
        let bins = self.bins;
        for rows in [&mut self.re, &mut self.im] {
            let (x, y) = rows.split_at_mut(b);
            for (l, r) in x[a][..bins].iter_mut().zip(y[0][..bins].iter_mut()) {
                (*l, *r) = ((*l + *r) * 0.5, (*l - *r) * 0.5);
            }
        }
    }

    /// `m.add(s)` and `m.sub(s)` per bin (the mirror image above follows in `add_frame`).
    fn apply_left_right(&mut self) {
        let bins = self.bins;
        for rows in [&mut self.re, &mut self.im] {
            let (x, y) = rows.split_at_mut(1);
            for (m, s) in x[0][..bins].iter_mut().zip(y[0][..bins].iter_mut()) {
                (*m, *s) = (*m + *s, *m - *s);
            }
        }
    }

    /// The region factor of every bin for this centre and half width, worked out again only when
    /// they change.
    fn update_region(&mut self, centre: f32, half_width: f32) {
        let key = (centre.to_bits(), half_width.to_bits());
        if self.region_key == Some(key) {
            return;
        }
        self.region_key = Some(key);
        let n = self.fft_size;
        for (k, region) in self.region.iter_mut().enumerate().skip(1) {
            let hz = (k as f64 * self.sample_rate / n as f64) as f32;
            let distance = (hz.max(1.0) / centre).log2().abs();
            *region = if distance <= half_width { 1.0 } else { (1.0 - (distance - half_width) * 2.0).max(0.0) };
        }
    }

    fn update_focus(&mut self, s: &Settings) {
        let count = s.focus_count.min(MAX_FOCUS);
        let mut same = count as isize == self.focus_cached_count;
        for i in 0..count {
            if !same {
                break;
            }
            let (a, b) = (s.focus[i], self.focus_cached[i]);
            same = a.hz == b.hz && a.amount == b.amount && a.q == b.q;
        }
        if same {
            return;
        }
        self.focus_cached_count = count as isize;
        self.focus_cached = s.focus;
        for k in 0..self.bins {
            let hz = ((k as f64 * self.sample_rate / self.fft_size as f64) as f32).max(1.0);
            let mut octaves = 0.0f32;
            for band in &s.focus[..count] {
                let sigma = (0.7 / band.q.max(0.05)).clamp(0.06, 2.5);
                let d = (hz / band.hz.clamp(20.0, 20000.0)).log2() / sigma;
                octaves += 2.0 * band.amount.clamp(-1.0, 1.0) * (-0.5 * d * d).exp();
            }
            self.focus_weight[k] = 2f32.powf(octaves.clamp(-4.0, 4.0));
        }
    }

    fn process_frame(&mut self, keyed: bool, s: &Settings) {
        let bins = self.bins;
        for ch in 0..2 {
            self.analyse(ch);
        }
        if keyed {
            self.analyse(2);
            self.analyse(3);
        }
        if s.mid_side {
            self.apply_mid_side(0, 1);
            if keyed {
                self.apply_mid_side(2, 3);
            }
        }
        self.update_focus(s);

        let depth = s.depth.clamp(0.0, 1.0);
        let sharpness = s.sharpness.clamp(0.0, 1.0);
        let knee = 1.0 + 8.0 * s.selectivity.clamp(0.0, 1.0);
        let ceiling = 4.0 + 14.0 * depth;
        let ratio = (if s.hard { 3.0 } else { 1.5 }) * depth;
        let half_width = s.width_octaves.max(0.05) * 0.5;
        let centre = s.centre_hz.clamp(20.0, 20000.0);
        let spread = 2f64.powf(0.5 * (0.4 + (0.03 - 0.4) * sharpness as f64)) - 1.0;
        self.update_region(centre, half_width);

        for ch in 0..2 {
            let src = if keyed { 2 + ch } else { ch };
            let (re, im) = (&self.re[src][..bins], &self.im[src][..bins]);
            for ((p, &r), &i) in self.detector[ch][..bins].iter_mut().zip(re).zip(im) {
                // `C32::abs`
                let m = r.hypot(i) * self.magnitude_scale;
                let inst = m * m;
                *p = if self.primed { inst + (*p - inst) * self.detector_coef } else { inst };
            }
            if depth <= 0.0 {
                // No bin is cut (`excess > 0.0 && depth > 0.0` never holds): every `cut` is +0,
                // the averages of +0 are +0, so `wanted` is +0 throughout. The levels and the
                // sums behind them are worked out anew every frame and used for nothing else.
                self.wanted[ch].fill(0.0);
                continue;
            }
            // `prefix[k + 1] = prefix[k] + x[k]` from `prefix[0] = 0.0`, the sum kept in a register.
            self.prefix[0] = 0.0;
            let mut sum = 0.0f64;
            let levels = self.level_db[ch][..bins].iter_mut().zip(&self.detector[ch][..bins]);
            for ((level, &p), prefix) in levels.zip(self.prefix[1..=bins].iter_mut()) {
                *level = 10.0 * (p + 1.0e-20).log10();
                sum += *level as f64;
                *prefix = sum;
            }
            for k in 1..bins {
                let (lo, hi) = (self.env_low[k], self.env_high[k]);
                self.scratch[k] = ((self.prefix[hi + 1] - self.prefix[lo]) / (hi - lo + 1) as f64) as f32;
            }
            self.scratch[0] = self.scratch[1];
            self.prefix[0] = 0.0;
            let mut sum = 0.0f64;
            let levels = self.level_db[ch][..bins].iter().zip(&self.scratch[..bins]);
            for ((&level, &around), prefix) in levels.zip(self.prefix[1..=bins].iter_mut()) {
                sum += level.min(around + 2.0) as f64;
                *prefix = sum;
            }
            self.wanted[ch][0] = 0.0;
            for k in 1..bins {
                let (lo, hi) = (self.env_low[k], self.env_high[k]);
                let surroundings = ((self.prefix[hi + 1] - self.prefix[lo]) / (hi - lo + 1) as f64) as f32;
                let level = self.level_db[ch][k];
                // The suppressor cuts a bin that sticks out of its surroundings. Unmasking cuts a
                // bin in which the key is over the floor: the key alone says where.
                let excess = if s.unmask && keyed { level - s.floor_db - knee } else { level - surroundings - knee };
                let mut cut = 0.0f32;
                if excess > 0.0 && depth > 0.0 {
                    cut = if s.hard { (ratio * excess).min(40.0) } else { ceiling * (ratio * excess / ceiling).tanh() };
                    let region = self.region[k];
                    let audible = ((level - s.floor_db) * 0.1).clamp(0.0, 1.0);
                    cut = (cut * region * audible * self.focus_weight[k]).min(40.0);
                }
                self.wanted[ch][k] = cut;
            }
            self.prefix[0] = 0.0;
            let mut sum = 0.0f64;
            for (&w, prefix) in self.wanted[ch][..bins].iter().zip(self.prefix[1..=bins].iter_mut()) {
                sum += w as f64;
                *prefix = sum;
            }
            for k in 1..bins {
                let reach = ((k as f64 * spread).round() as usize).max(1);
                let lo = k.saturating_sub(reach).max(1);
                let hi = (k + reach).min(bins - 1);
                self.scratch[k] = ((self.prefix[hi + 1] - self.prefix[lo]) / (hi - lo + 1) as f64) as f32;
            }
            let (w, sc) = (&mut self.wanted[ch], &self.scratch);
            w[1..].copy_from_slice(&sc[1..]);
        }
        self.primed = true;

        if s.link > 0.0 {
            let link = s.link.min(1.0);
            let (w0, w1) = self.wanted.split_at_mut(1);
            for (a, b) in w0[0][1..bins].iter_mut().zip(w1[0][1..bins].iter_mut()) {
                let deeper = a.max(*b);
                *a += (deeper - *a) * link;
                *b += (deeper - *b) * link;
            }
        }

        let attack_coef = (-self.hop_seconds / s.attack_s.clamp(0.001, 0.5)).exp();
        let release_coef = (-self.hop_seconds / s.release_s.clamp(0.02, 2.0)).exp();
        let mix = s.mix.clamp(0.0, 1.0);
        let mut shown = [[0.0f32; DISPLAY_BANDS]; 2];
        for (ch, sh) in shown.iter_mut().enumerate() {
            // Three passes over the bins, each bin's operations in their order: the follower, the
            // cut gain (into `scratch`), the gain applied.
            for (cur, &target) in self.reduction[ch][..bins].iter_mut().zip(&self.wanted[ch][..bins]) {
                let coef = if target > *cur { attack_coef } else { release_coef };
                *cur = target + (*cur - target) * coef;
            }
            for (g, &cur) in self.scratch[..bins].iter_mut().zip(&self.reduction[ch][..bins]) {
                // `exp` of a zero of either sign is exactly 1.
                *g = if cur == 0.0 { 1.0 } else { (-0.115129255 * cur).exp() };
            }
            let rows = self.re[ch][..bins].iter_mut().zip(self.im[ch][..bins].iter_mut());
            for (&cut_gain, (re, im)) in self.scratch[..bins].iter().zip(rows) {
                let gain = if s.delta { 1.0 - cut_gain } else { 1.0 + (cut_gain - 1.0) * mix };
                // `scale(gain)`; the bins above are their mirror image (see `add_frame`)
                *re *= gain;
                *im *= gain;
            }
            // `sh[band] = sh[band].max(cur)` bin by bin, the band's value held in a register over
            // its run.
            let cur = &self.reduction[ch];
            for &(b, lo, hi) in &self.band_runs {
                sh[b] = cur[lo..hi].iter().fold(sh[b], |m, &c| m.max(c));
            }
        }
        if s.mid_side {
            self.apply_left_right();
        }
        for ch in 0..2 {
            self.add_frame(ch);
        }
        for (ch, sh) in shown.iter_mut().enumerate() {
            // Bin by bin, a bin of the band before it changes nothing (an empty fill, the same
            // `last`): the runs' first bins do all the work.
            let mut last = 0.0f32;
            let mut last_band: i32 = -1;
            for &(b, _, _) in &self.band_runs {
                let band = b as i32;
                for fill in (last_band + 1)..band {
                    sh[fill as usize] = last.max(sh[b]);
                }
                last = sh[b];
                last_band = band;
            }
            self.display[ch] = *sh;
        }
    }
}

/// The bins `1..` with a readout band (`band >= 0`) as runs of one band, in bin order.
fn band_runs(bin_band: &[i32]) -> Vec<(usize, usize, usize)> {
    let mut runs: Vec<(usize, usize, usize)> = Vec::new();
    for (k, &band) in bin_band.iter().enumerate().skip(1) {
        if band < 0 {
            continue;
        }
        match runs.last_mut() {
            Some(last) if last.0 == band as usize && last.2 == k => last.2 = k + 1,
            _ => runs.push((band as usize, k, k + 1)),
        }
    }
    runs
}
