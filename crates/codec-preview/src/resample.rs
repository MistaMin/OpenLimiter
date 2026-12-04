//! Worker-only streaming, centred windowed-sinc sample-rate conversion.

use crate::Stereo;
use std::collections::VecDeque;
use std::f64::consts::PI;

const PHASES: usize = 256;
const HALF_TAPS: f64 = 20.0;

pub(super) struct Resampler {
    ratio: f64,
    radius: i64,
    coeffs: Vec<f32>,
    history: VecDeque<Stereo>,
    first: i64,
    next: u64,
}

impl Resampler {
    pub(super) fn new(from: f64, to: f64) -> Self {
        let ratio = from / to;
        let cutoff = (to / from).min(1.0) * 0.94;
        let radius = (HALF_TAPS / cutoff).ceil() as i64;
        let mut coeffs = Vec::new();
        if from != to {
            for phase in 0..PHASES {
                let frac = phase as f64 / PHASES as f64;
                let start = coeffs.len();
                let mut sum = 0.0;
                for tap in (-radius + 1)..=radius {
                    let distance = tap as f64 - frac;
                    let argument = PI * distance * cutoff;
                    let sinc = if argument.abs() < 1e-12 {
                        1.0
                    } else {
                        argument.sin() / argument
                    };
                    let phase = PI * distance / radius as f64;
                    let window = 0.42 + 0.5 * phase.cos() + 0.08 * (2.0 * phase).cos();
                    let coefficient = sinc * window;
                    coeffs.push(coefficient as f32);
                    sum += coefficient;
                }
                for coefficient in &mut coeffs[start..] {
                    *coefficient /= sum as f32;
                }
            }
        }
        Self {
            ratio,
            radius,
            coeffs,
            history: VecDeque::new(),
            first: 0,
            next: 0,
        }
    }

    pub(super) fn feed(&mut self, input: &[Stereo], output: &mut Vec<Stereo>) {
        if self.coeffs.is_empty() {
            output.extend_from_slice(input);
            return;
        }

        self.history.extend(input);
        let last = self.first + self.history.len() as i64;
        loop {
            let at = self.next as f64 * self.ratio;
            let grid = (at * PHASES as f64).round() as i64;
            let center = grid / PHASES as i64;
            if center + self.radius >= last {
                break;
            }
            let taps = 2 * self.radius as usize;
            let phase = grid as usize % PHASES;
            let start = center - self.radius + 1;
            let mut frame = [0.0; 2];
            for (tap, &coefficient) in self.coeffs[phase * taps..(phase + 1) * taps]
                .iter()
                .enumerate()
            {
                let index = start + tap as i64;
                if index >= 0 {
                    let sample = self.history[(index - self.first) as usize];
                    frame[0] += sample[0] * coefficient;
                    frame[1] += sample[1] * coefficient;
                }
            }
            output.push(frame);
            self.next += 1;
        }
        let keep = (self.next as f64 * self.ratio).floor() as i64 - self.radius;
        let discard = (keep - self.first).clamp(0, self.history.len() as i64);
        self.history.drain(..discard as usize);
        self.first += discard;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn convert(input: &[Stereo], from: usize, to: usize) -> Vec<Stereo> {
        let mut resampler = Resampler::new(from as f64, to as f64);
        let mut output = Vec::new();
        for chunk in input.chunks(113) {
            resampler.feed(chunk, &mut output);
        }
        output
    }

    fn tone(rate: usize, frequency: f64, seconds: f64) -> Vec<Stereo> {
        (0..(rate as f64 * seconds) as usize)
            .map(|index| {
                let phase = 2.0 * PI * frequency * index as f64 / rate as f64;
                [phase.sin() as f32, phase.cos() as f32]
            })
            .collect()
    }

    fn power(frames: &[Stereo]) -> f64 {
        frames
            .iter()
            .map(|&[l, r]| f64::from(l).powi(2) + f64::from(r).powi(2))
            .sum::<f64>()
            / frames.len() as f64
    }

    #[test]
    fn response_matches_analytic_tones_and_unshifted_impulses() {
        const PASSBAND_RIPPLE_DB: f64 = 0.08;
        const STOPBAND_DB: f64 = -48.0;
        for (host, down_stop, up_tone) in [
            (44_100, [23_300.0, 23_600.0, 23_900.0], 21_000.0),
            (384_000, [29_000.0, 36_000.0, 57_000.0], 1000.0),
        ] {
            let mut max_ripple = 0.0_f64;
            for i in 0..=20 {
                let frequency = 80.0 * (18_000.0_f64 / 80.0).powf(f64::from(i) / 20.0);
                let input = tone(host, frequency, 0.05);
                let native = convert(&input, host, 48_000);
                let restored = convert(&native, 48_000, host);
                let stable = host / 100..4 * host / 100;
                let gain_db =
                    10.0 * (power(&restored[stable.clone()]) / power(&input[stable])).log10();
                max_ripple = max_ripple.max(gain_db.abs());
            }
            assert!(
                max_ripple <= PASSBAND_RIPPLE_DB,
                "{host}: ripple {max_ripple:.3} dB"
            );

            let (high, low) = (host.max(48_000), host.min(48_000));
            let mut worst_stop = f64::NEG_INFINITY;
            for frequency in down_stop {
                let input = tone(high, frequency, 0.05);
                let output = convert(&input, high, low);
                let gain_db = 10.0 * power(&output[low / 100..4 * low / 100]).log10();
                worst_stop = worst_stop.max(gain_db);
            }
            assert!(
                worst_stop <= STOPBAND_DB,
                "{host}: downsample stopband {worst_stop:.2} dB"
            );

            let image = low as f64 - up_tone;
            let up = convert(&tone(low, up_tone, 0.05), low, high);
            let (sin, cos) = (high / 100..4 * high / 100).fold((0.0, 0.0), |(s, c), i| {
                let phase = 2.0 * PI * image * i as f64 / high as f64;
                let value = f64::from(up[i][0]);
                (s + value * phase.sin(), c + value * phase.cos())
            });
            let image_db = 20.0 * (2.0 * sin.hypot(cos) / (3.0 * high as f64 / 100.0)).log10();
            assert!(
                image_db <= STOPBAND_DB,
                "{host}: upsample image {image_db:.2} dB"
            );

            for (from, to) in [(host, 48_000), (48_000, host)] {
                let mut impulse = vec![[0.0; 2]; from / 20];
                impulse[from / 100] = [1.0, 1.0];
                let output = convert(&impulse, from, to);
                let peak = output
                    .iter()
                    .enumerate()
                    .max_by(|(_, a), (_, b)| a[0].abs().total_cmp(&b[0].abs()))
                    .unwrap()
                    .0;
                assert_eq!(peak, to / 100, "{from} to {to}");
            }
            eprintln!("{host} Hz round trip: ripple {max_ripple:.4} dB, worst downsample stopband {worst_stop:.1} dB, upsample image {image_db:.1} dB, zero impulse offset");
        }
    }
}
