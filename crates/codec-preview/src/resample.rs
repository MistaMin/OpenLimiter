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
