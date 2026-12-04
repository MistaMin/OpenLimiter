//! A small filter bank for the editor's picture: how loud the codec's difference is, and how loud
//! the aligned dry signal is, in 16 bands from 40 Hz to 18 kHz.
//!
//! One two-pole band-pass per band on the mid and on the side of each of the two signals, and a
//! 50 ms average of its square. Mid and side energies add up to the mean power of the two
//! channels, so a change that is only in the stereo image shows too. Fixed size, no allocation;
//! the audio is not touched.

/// Bands of the read-out, low to high.
pub const BANDS: usize = 16;
const LOW_HZ: f32 = 40.0;
const HIGH_HZ: f32 = 18_000.0;
/// Averaging time of a band's level.
const AVERAGE_S: f64 = 0.050;
/// Levels end here.
pub(crate) const FLOOR_DB: f32 = -120.0;

/// The centre of a band in Hz. Bands lie 0.59 octave apart.
pub fn band_frequency(band: usize) -> f32 {
    LOW_HZ * (HIGH_HZ / LOW_HZ).powf(band.min(BANDS - 1) as f32 / (BANDS - 1) as f32)
}

/// The four signals of the bank: the difference's mid and side, the dry signal's mid and side.
type Lanes = [f32; 4];

#[derive(Clone, Copy, Default)]
pub(crate) struct Bank {
    /// Band-pass coefficients (`b1` is 0, `b2` is `-b0`). `b0` 0: the band is above this rate's range.
    b0: [f32; BANDS],
    a1: [f32; BANDS],
    a2: [f32; BANDS],
    state: [[Lanes; 2]; BANDS],
    energy: [Lanes; BANDS],
    average: f32,
}

impl Bank {
    pub(crate) fn prepare(&mut self, rate: f64) {
        let spacing = f64::from(HIGH_HZ / LOW_HZ).powf(1.0 / (BANDS - 1) as f64);
        let q = spacing.sqrt() / (spacing - 1.0);
        for band in 0..BANDS {
            let f = f64::from(band_frequency(band));
            let w = std::f64::consts::TAU * f / rate;
            let alpha = w.sin() / (2.0 * q);
            let active = f < 0.45 * rate;
            self.b0[band] = if active { (alpha / (1.0 + alpha)) as f32 } else { 0.0 };
            self.a1[band] = (-2.0 * w.cos() / (1.0 + alpha)) as f32;
            self.a2[band] = ((1.0 - alpha) / (1.0 + alpha)) as f32;
        }
        self.average = (1.0 / (AVERAGE_S * rate)) as f32;
        self.clear();
    }

    pub(crate) fn clear(&mut self) {
        self.state = [[[0.0; 4]; 2]; BANDS];
        self.energy = [[0.0; 4]; BANDS];
    }

    /// One frame of the decoded signal and of the dry signal it lines up with.
    #[inline]
    pub(crate) fn push(&mut self, decoded: [f32; 2], dry: [f32; 2]) {
        let difference = [decoded[0] - dry[0], decoded[1] - dry[1]];
        let x: Lanes = [
            0.5 * (difference[0] + difference[1]),
            0.5 * (difference[0] - difference[1]),
            0.5 * (dry[0] + dry[1]),
            0.5 * (dry[0] - dry[1]),
        ];
        for band in 0..BANDS {
            let (b0, a1, a2) = (self.b0[band], self.a1[band], self.a2[band]);
            let [z1, z2] = &mut self.state[band];
            let energy = &mut self.energy[band];
            for lane in 0..4 {
                let y = b0 * x[lane] + z1[lane];
                z1[lane] = z2[lane] - a1 * y;
                z2[lane] = -b0 * x[lane] - a2 * y;
                // The small constant keeps a decaying average out of the denormals.
                energy[lane] += self.average * (y * y + 1.0e-20 - energy[lane]);
            }
        }
    }

    /// The level of the difference (`signal` false) or of the dry signal in a band, dB re full
    /// scale as the mean power of the two channels.
    pub(crate) fn db(&self, band: usize, signal: bool) -> f32 {
        let lane = if signal { 2 } else { 0 };
        let power = self.energy[band][lane] + self.energy[band][lane + 1];
        if self.b0[band] == 0.0 || !power.is_finite() {
            return FLOOR_DB;
        }
        (10.0 * power.max(1.0e-12).log10()).max(FLOOR_DB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, amplitude: f32, i: usize) -> f32 {
        amplitude * (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin()
    }

    /// A tone in each signal shows in its own band at the tone's power, and in no far band.
    #[test]
    fn a_tone_reads_at_its_power_in_its_band() {
        let mut bank = Bank::default();
        bank.prepare(48_000.0);
        let (music, change) = (band_frequency(6), band_frequency(12));
        for i in 0..48_000 {
            let dry = [tone(music, 0.5, i), tone(music, 0.5, i)];
            // The codec adds a quiet tone on the left only: a change of the mid and of the side.
            let decoded = [dry[0] + tone(change, 0.02, i), dry[1]];
            bank.push(decoded, dry);
        }
        // Mean power of the two channels: 0.5^2 / 2 for the music; (0.02^2 / 2) / 2 for the change.
        let (want_music, want_change) = (10.0 * (0.125f32).log10(), 10.0 * (0.0001f32).log10());
        assert!((bank.db(6, true) - want_music).abs() < 0.3, "{}", bank.db(6, true));
        assert!((bank.db(12, false) - want_change).abs() < 0.3, "{}", bank.db(12, false));
        // Six bands (3.5 octaves) away a two-pole band-pass is 29 dB down; three bands away 15 dB.
        assert!(bank.db(12, true) < want_music - 27.0 && bank.db(0, true) < want_music - 27.0);
        assert!(bank.db(6, false) < want_change - 27.0 && bank.db(15, false) < want_change - 13.0);
        // Equal signals: no difference anywhere. Silence: the floor, and nothing odd in the state.
        bank.clear();
        for i in 0..48_000 {
            let dry = [tone(1_000.0, 0.5, i), -tone(3_000.0, 0.25, i)];
            bank.push(dry, dry);
        }
        assert!((0..BANDS).all(|band| bank.db(band, false) == FLOOR_DB));
        for _ in 0..96_000 {
            bank.push([0.0; 2], [0.0; 2]);
        }
        assert!((0..BANDS).all(|band| bank.db(band, true) == FLOOR_DB));
        assert!(bank.energy.iter().flatten().all(|e| e.is_finite() && (*e == 0.0 || e.is_normal())));
    }

    /// Bands above the rate's range stay at the floor; the centres are the documented ones.
    #[test]
    fn bands_follow_the_sample_rate() {
        assert!((band_frequency(0) - 40.0).abs() < 1e-3 && (band_frequency(BANDS - 1) - 18_000.0).abs() < 0.5);
        let mut bank = Bank::default();
        bank.prepare(22_050.0);
        for i in 0..22_050 {
            let v = tone(2_000.0, 0.5, i);
            bank.push([v, v], [0.0; 2]);
        }
        assert!(bank.db(15, false) == FLOOR_DB && bank.db(14, false) == FLOOR_DB, "12 and 18 kHz are past 22.05 kHz audio");
        assert!((0..BANDS).any(|band| bank.db(band, false) > -20.0));
    }

    /// What the bank costs per frame: `cargo test --release bank_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bank_cost() {
        let mut bank = Bank::default();
        bank.prepare(48_000.0);
        let frames: Vec<[f32; 2]> = (0..480_000).map(|i| [tone(441.0, 0.3, i), tone(1_733.0, 0.2, i)]).collect();
        let best = (0..5)
            .map(|_| {
                let start = std::time::Instant::now();
                for f in &frames {
                    bank.push([f[0] * 0.99, f[1] * 1.01], *f);
                }
                start.elapsed().as_nanos() as f64 / frames.len() as f64
            })
            .fold(f64::INFINITY, f64::min);
        println!("filter bank: {best:.1} ns per stereo frame ({:.2} % of one core at 48 kHz), level {:.1} dB", best * 48_000.0 / 1e7, bank.db(5, true));
    }
}
