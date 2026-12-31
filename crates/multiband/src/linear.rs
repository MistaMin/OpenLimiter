//! Linear-phase crossover for 1 to 6 stereo bands: the bands add up to the input, delayed by
//! [`LinearCrossover::latency`] samples, whatever the split frequencies and the slope.
//!
//! Each split is a zero-phase low-pass with the Linkwitz-Riley magnitude of its slope,
//! `1 / (1 + (f / fc)^n)` with `n` = 2, 4, 8 for 12, 24, 48 dB per octave, as a symmetric FIR.
//! Band 0 is the lowest low-pass, band `i` the difference of two neighbouring low-passes, and the
//! top band the delayed input minus the highest low-pass. The sum therefore telescopes to the
//! delayed input by construction; only f32 rounding is left.
//!
//! The FIRs run as a uniformly partitioned convolution (blocks of `B`, kernel `8 B` long, FFT of
//! `2 B`) on eq-core's FFT (`crate::fft`, the same bits in lanes). A real signal's spectrum
//! mirrors its lower half, so every spectrum is kept as bins `0..=B` only, a row of real parts
//! and a row of imaginary parts, and the multiply-adds run in lanes over the rows. Latency is half the kernel plus one block, `5 B`. A new split
//! frequency gets a new kernel; for one block the old and the new filter both run and their
//! outputs are crossfaded, so a change does not click. Nothing allocates after `prepare`.
#![forbid(unsafe_code)]

use crate::crossover::{Slope, DEFAULT_FREQS, FREQ_MIN, MAX_BANDS, MAX_SPLITS};
use eq_core::cx::C32;
use crate::fft::Fft;

/// Partitions of a kernel.
const PARTS: usize = 8;
/// The kernel spans about this long, so the splits keep their shape down to about 60 Hz
/// (48 dB per octave) or 25 Hz (12 dB); lower splits are softer, the sum stays exact.
const KERNEL_S: f64 = 0.085;

#[derive(Default)]
struct Channel {
    /// The block being collected, and the input of the last `kernel / 2 + block` samples.
    history: Vec<f32>,
    /// Spectra of the last `PARTS + 1` input blocks, newest at `head`, as half spectra (`half_len`).
    fdl: Vec<f32>,
    /// Per split: the tail of the last frame, added to the next block.
    overlap: [Vec<f32>; MAX_SPLITS],
    /// The bands of the last finished block, read while the next one is collected.
    out: [Vec<f32>; MAX_BANDS],
}

pub struct LinearCrossover {
    sr: f64,
    bands: usize,
    slope: Slope,
    raw_freqs: [f32; MAX_SPLITS],
    /// The frequency each split's kernel is made for; 0 when it has none.
    designed: [f32; MAX_SPLITS],
    block: usize,
    fill: usize,
    head: usize,
    /// Samples taken in since the audio was last cleared.
    since: usize,
    conv: Option<Fft>,
    design: Option<Fft>,
    window: Vec<f32>,
    /// Per split: `PARTS` half spectra (`half_len`). `next` is the kernel a split changes to.
    kernel: [Vec<f32>; MAX_SPLITS],
    next: Vec<f32>,
    ch: [Channel; 2],
    /// Scratch: the kernel in time, a kernel-long FFT buffer, a half spectrum being summed, two
    /// frames (real parts), a block of low-pass output.
    taps: Vec<f32>,
    long: Vec<C32>,
    acc: Vec<f32>,
    frame: [Vec<f32>; 2],
    low: [Vec<f32>; 2],
}

impl Default for LinearCrossover {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            bands: 4,
            slope: Slope::Db24,
            raw_freqs: DEFAULT_FREQS,
            designed: [0.0; MAX_SPLITS],
            block: 0,
            fill: 0,
            head: 0,
            since: 0,
            conv: None,
            design: None,
            window: Vec::new(),
            kernel: Default::default(),
            next: Vec::new(),
            ch: Default::default(),
            taps: Vec::new(),
            long: Vec::new(),
            acc: Vec::new(),
            frame: Default::default(),
            low: Default::default(),
        }
    }
}

/// The kernel length `prepare` takes at a rate.
fn kernel_len(sample_rate: f32) -> usize {
    ((KERNEL_S * f64::from(sample_rate)) as usize).next_power_of_two().clamp(1 << 9, 1 << 16)
}

/// Floats of one half spectrum: bins `0..=block` as a row of real parts, then a row of imaginary parts.
fn half_len(block: usize) -> usize {
    2 * (block + 1)
}

/// The latency a crossover prepared at this rate has.
pub fn latency_at(sample_rate: f32) -> usize {
    let sample_rate = if sample_rate.is_finite() && sample_rate >= 8_000.0 { sample_rate } else { 48_000.0 };
    kernel_len(sample_rate) / PARTS * (1 + PARTS / 2)
}

impl LinearCrossover {
    /// Allocates for this rate. The kernel is 4096 samples at 44.1 and 48 kHz and scales with the rate.
    pub fn prepare(&mut self, sample_rate: f32) {
        let sample_rate = if sample_rate.is_finite() && sample_rate >= 8_000.0 { sample_rate } else { 48_000.0 };
        self.sr = f64::from(sample_rate);
        let len = kernel_len(sample_rate);
        let block = len / PARTS;
        self.block = block;
        self.conv = Some(Fft::new((2 * block).trailing_zeros()));
        self.design = Some(Fft::new(len.trailing_zeros()));
        // Flat in the middle half, a cosine taper over the outer quarter on each side.
        self.window = (0..len)
            .map(|i| {
                let edge = i.min(len - i) as f64 / (len / 4) as f64;
                if edge >= 1.0 { 1.0 } else { (0.5 - 0.5 * (std::f64::consts::PI * edge).cos()) as f32 }
            })
            .collect();
        let spectrum = half_len(block);
        self.kernel = std::array::from_fn(|_| vec![0.0; PARTS * spectrum]);
        self.next = vec![0.0; PARTS * spectrum];
        for ch in &mut self.ch {
            ch.history = vec![0.0; len / 2 + block];
            ch.fdl = vec![0.0; (PARTS + 1) * spectrum];
            ch.overlap = std::array::from_fn(|_| vec![0.0; block]);
            ch.out = std::array::from_fn(|_| vec![0.0; block]);
        }
        self.taps = vec![0.0; len];
        self.long = vec![C32::ZERO; len];
        self.acc = vec![0.0; spectrum];
        self.frame = [vec![0.0; 2 * block], vec![0.0; 2 * block]];
        self.low = [vec![0.0; block], vec![0.0; block]];
        self.designed = [0.0; MAX_SPLITS];
        self.reset();
    }

    /// Clears the audio in the filters. The kernels stay.
    pub fn reset(&mut self) {
        for ch in &mut self.ch {
            ch.history.fill(0.0);
            ch.fdl.fill(0.0);
            ch.overlap.iter_mut().chain(&mut ch.out).for_each(|v| v.fill(0.0));
        }
        (self.fill, self.head, self.since) = (0, 0, 0);
    }

    /// Samples to go until the bands are made only of input since the audio was last cleared: a
    /// block of collecting and the whole kernel.
    pub(crate) fn unfilled(&self) -> usize {
        (self.block * (1 + PARTS)).saturating_sub(self.since)
    }

    /// Takes over `from`'s audio for a switch to `bands` and `slope`: `set_topology` with them
    /// then does here what it would do to `from`. A change of either clears the audio there, so
    /// nothing needs copying. Never allocates; both must be prepared for the same rate.
    ///
    /// A kernel is made from its frequency, the slope and the rate alone, so a split whose kernel
    /// here was made for the same frequency and slope as `from`'s keeps it: no copy.
    pub fn follow(&mut self, from: &Self, bands: usize, slope: Slope) {
        self.raw_freqs = from.raw_freqs;
        let same_slope = self.slope == from.slope;
        (self.bands, self.slope) = (from.bands, from.slope);
        if (bands, slope) != (from.bands, from.slope) {
            // `set_topology` makes every kernel again; none here may pass for one of `from`'s slope.
            self.designed = [0.0; MAX_SPLITS];
            return;
        }
        (self.fill, self.head, self.since) = (from.fill, from.head, from.since);
        for split in 0..bands - 1 {
            let kept = same_slope && from.designed[split] > 0.0 && self.designed[split] == from.designed[split];
            if !kept {
                self.kernel[split].copy_from_slice(&from.kernel[split]);
            }
        }
        self.designed = from.designed;
        for (ch, from) in self.ch.iter_mut().zip(&from.ch) {
            ch.history.copy_from_slice(&from.history);
            ch.fdl.copy_from_slice(&from.fdl);
            for (to, from) in ch.overlap.iter_mut().chain(&mut ch.out).zip(from.overlap.iter().chain(&from.out)) {
                to.copy_from_slice(from);
            }
        }
    }

    pub fn set_topology(&mut self, bands: usize, slope: Slope) {
        let bands = bands.clamp(1, MAX_BANDS);
        if bands != self.bands || slope != self.slope {
            self.bands = bands;
            self.slope = slope;
            // Every kernel is made again at the next block, with no crossfade: the module runs a
            // change of the band count or the slope on a path of its own and fades it in.
            self.designed = [0.0; MAX_SPLITS];
            self.reset();
        }
    }

    pub fn set_freq(&mut self, split: usize, freq_hz: f32) {
        if split < MAX_SPLITS && freq_hz.is_finite() {
            self.raw_freqs[split] = freq_hz;
        }
    }

    /// Samples between the input and the bands: one block of collecting plus half a kernel.
    /// 2560 at 44.1 and 48 kHz, 5120 at 96 kHz. The same for every band count and slope.
    pub fn latency(&self) -> usize {
        self.block * (1 + PARTS / 2)
    }

    /// The low-pass kernel of one split, as `PARTS` spectra: straight into the split's place, or
    /// into `next` when the split changes from a kernel in use.
    fn make_kernel(&mut self, freq: f32, place: Option<usize>) {
        let (Some(design), Some(conv)) = (&mut self.design, &mut self.conv) else { return };
        let len = self.taps.len();
        let block = self.block;
        let order = match self.slope {
            Slope::Db12 => 2,
            Slope::Db24 => 4,
            Slope::Db48 => 8,
        };
        for (j, bin) in self.long.iter_mut().enumerate() {
            let f = j.min(len - j) as f64 * self.sr / len as f64;
            *bin = C32::new((1.0 / (1.0 + (f / f64::from(freq)).powi(order))) as f32, 0.0);
        }
        design.inverse(&mut self.long);
        // Centred on half the kernel, windowed, and with a gain of exactly 1 at 0 Hz.
        let mut sum = 0.0f64;
        for (i, tap) in self.taps.iter_mut().enumerate() {
            *tap = self.long[(i + len / 2) % len].re * self.window[i];
            sum += f64::from(*tap);
        }
        let scale = if sum.abs() > 1e-12 { (1.0 / sum) as f32 } else { 1.0 };
        self.taps.iter_mut().for_each(|tap| *tap *= scale);
        let target = match place {
            Some(split) => &mut self.kernel[split],
            None => &mut self.next,
        };
        for (taps, spectrum) in self.taps.chunks_exact(block).zip(target.chunks_exact_mut(half_len(block))) {
            let (re, im) = spectrum.split_at_mut(block + 1);
            conv.forward_real(taps, re, im);
        }
    }

    /// One frame of a convolution: the spectra of the blocks up to `back` blocks ago, each times
    /// its part of the kernel, back in time. Its first half belongs to that block, its second
    /// half to the one after.
    /// `acc` is scratch of `half_len`; `frame` gets the real parts.
    #[allow(clippy::too_many_arguments)]
    fn convolve(conv: &mut Fft, fdl: &[f32], kernel: &[f32], head: usize, back: usize, block: usize, acc: &mut [f32], frame: &mut [f32]) {
        let size = half_len(block);
        let (acc_re, acc_im) = acc.split_at_mut(block + 1);
        acc_re.fill(0.0);
        acc_im.fill(0.0);
        for (part, h) in kernel.chunks_exact(size).enumerate() {
            let slot = (head + PARTS + 1 - back - part) % (PARTS + 1);
            let (xr, xi) = fdl[slot * size..(slot + 1) * size].split_at(block + 1);
            let (hr, hi) = h.split_at(block + 1);
            multiply_add(acc_re, acc_im, xr, xi, hr, hi);
        }
        // A real signal: the upper half of the spectrum mirrors the lower.
        conv.inverse_real(acc_re, acc_im, frame);
    }

    /// A block of input is complete: its bands replace the last block's.
    fn finish_block(&mut self) {
        let block = self.block;
        let size = half_len(block);
        let half = self.taps.len() / 2;
        let splits = self.bands - 1;
        // The active splits' frequencies, sorted, as the minimum-phase crossover takes them.
        let mut freqs = [0.0f32; MAX_SPLITS];
        freqs[..splits].copy_from_slice(&self.raw_freqs[..splits]);
        freqs[..splits].sort_unstable_by(|a, b| a.total_cmp(b));
        let top = (self.sr * 0.45).max(40.0) as f32;

        self.head = (self.head + 1) % (PARTS + 1);
        let head = self.head;
        // One band reads no spectrum: its band is the delayed input. A change to more bands clears
        // the spectra (`set_topology`), so none made here is ever read.
        if let Some(conv) = self.conv.as_mut().filter(|_| splits > 0) {
            for ch in &mut self.ch {
                let (re, im) = ch.fdl[head * size..(head + 1) * size].split_at_mut(block + 1);
                conv.forward_real(&ch.history[half..half + block], re, im);
            }
        }
        for split in 0..splits {
            let freq = freqs[split].clamp(FREQ_MIN, top);
            let fresh = self.designed[split] == 0.0;
            let changed = !fresh && self.designed[split] != freq;
            if fresh {
                self.make_kernel(freq, Some(split));
            } else if changed {
                self.make_kernel(freq, None);
            }
            self.designed[split] = freq;
            let Some(conv) = &mut self.conv else { return };
            for (c, ch) in self.ch.iter_mut().enumerate() {
                let [frame, other] = &mut self.frame;
                let acc = &mut self.acc;
                Self::convolve(conv, &ch.fdl, &self.kernel[split], head, 0, block, acc, frame);
                let low = &mut self.low[c];
                for i in 0..block {
                    low[i] = frame[i] + ch.overlap[split][i];
                }
                if changed {
                    // The new filter over the same input: the last block's frame for its tail, this
                    // block's for the rest. Old to new across the block.
                    Self::convolve(conv, &ch.fdl, &self.next, head, 1, block, acc, other);
                    Self::convolve(conv, &ch.fdl, &self.next, head, 0, block, acc, frame);
                    for i in 0..block {
                        let new = frame[i] + other[block + i];
                        low[i] += (new - low[i]) * ((i + 1) as f32 / block as f32);
                    }
                }
                ch.overlap[split].copy_from_slice(&frame[block..]);
                // Band `split` is this low-pass minus the one below; the band above starts from it.
                let (below, above) = ch.out.split_at_mut(split + 1);
                for i in 0..block {
                    below[split][i] = if split == 0 { low[i] } else { low[i] - below[split][i] };
                    above[0][i] = low[i];
                }
            }
            if changed {
                std::mem::swap(&mut self.kernel[split], &mut self.next);
            }
        }
        // The top band: the input, as late as the low-passes, minus the highest low-pass.
        for ch in &mut self.ch {
            for i in 0..block {
                let delayed = ch.history[i];
                ch.out[splits][i] = if splits == 0 { delayed } else { delayed - ch.out[splits][i] };
            }
            ch.history.copy_within(block.., 0);
        }
    }

    /// Splits stereo `(in_l, in_r)` into `out_l[0..bands]` and `out_r[0..bands]`, `latency()`
    /// samples late. Any block length; never allocates.
    pub fn split_block(&mut self, in_l: &[f32], in_r: &[f32], out_l: &mut [Vec<f32>; MAX_BANDS], out_r: &mut [Vec<f32>; MAX_BANDS]) {
        let block = self.block;
        if block == 0 {
            return;
        }
        let half = self.taps.len() / 2;
        self.since = self.since.saturating_add(in_l.len().min(in_r.len()));
        for i in 0..in_l.len().min(in_r.len()) {
            for (c, (x, out)) in [(in_l[i], &mut *out_l), (in_r[i], &mut *out_r)].into_iter().enumerate() {
                let ch = &mut self.ch[c];
                for (band, values) in out.iter_mut().enumerate().take(self.bands) {
                    values[i] = ch.out[band][self.fill];
                }
                ch.history[half + self.fill] = if x.is_finite() { x } else { 0.0 };
            }
            self.fill += 1;
            if self.fill == block {
                self.fill = 0;
                self.finish_block();
            }
        }
    }
}

/// `acc += x * h` per bin over the rows, as `C32::mul` and the sum wrote it bin by bin.
fn multiply_add(acc_re: &mut [f32], acc_im: &mut [f32], xr: &[f32], xi: &[f32], hr: &[f32], hi: &[f32]) {
    let n = acc_re.len();
    let (acc_im, xr, xi, hr, hi) = (&mut acc_im[..n], &xr[..n], &xi[..n], &hr[..n], &hi[..n]);
    for k in 0..n {
        acc_re[k] += xr[k] * hr[k] - xi[k] * hi[k];
        acc_im[k] += xr[k] * hi[k] + xi[k] * hr[k];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Microseconds of a boundary's parts at 384 kHz (blocks of 4,096): a forward transform, the
    /// multiply-adds of one convolution, its inverse.
    #[test]
    #[ignore = "a measurement"]
    fn cost() {
        let mut x = LinearCrossover::default();
        x.prepare(384_000.0);
        x.set_topology(6, Slope::Db24);
        let block = x.block;
        let mut seed = 1u32;
        for ch in &mut x.ch {
            for v in ch.fdl.iter_mut() {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *v = (seed >> 8) as f32 / 16_777_216.0 - 0.5;
            }
        }
        let n = x.kernel[0].len();
        x.kernel[0].copy_from_slice(&x.ch[1].fdl[..n]);
        let conv = x.conv.as_mut().unwrap();
        let turns = 200;
        for _ in 0..3 {
            let start = std::time::Instant::now();
            for _ in 0..turns {
                let (re, im) = x.acc.split_at_mut(block + 1);
                conv.forward_real(&x.ch[0].history[..block], re, im);
            }
            let fwd = start.elapsed().as_secs_f64() * 1e6 / turns as f64;
            let start = std::time::Instant::now();
            for _ in 0..turns {
                let size = half_len(block);
                let (acc_re, acc_im) = x.acc.split_at_mut(block + 1);
                acc_re.fill(0.0);
                acc_im.fill(0.0);
                for (part, h) in x.kernel[0].chunks_exact(size).enumerate() {
                    let (xr, xi) = x.ch[0].fdl[part * size..(part + 1) * size].split_at(block + 1);
                    let (hr, hi) = h.split_at(block + 1);
                    multiply_add(acc_re, acc_im, xr, xi, hr, hi);
                }
            }
            let mac = start.elapsed().as_secs_f64() * 1e6 / turns as f64;
            let start = std::time::Instant::now();
            for _ in 0..turns {
                let (re, im) = x.acc.split_at(block + 1);
                conv.inverse_real(re, im, &mut x.frame[0]);
            }
            let inv = start.elapsed().as_secs_f64() * 1e6 / turns as f64;
            println!("COST forward_real {fwd:.1} us, multiply-adds of 8 partitions {mac:.1} us, inverse_real {inv:.1} us");
        }
    }
}
