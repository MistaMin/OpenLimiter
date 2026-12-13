//! The quiet-window skip of the true-peak reader against windows built to sit at the ceiling.
//!
//! The reader skips a window when every sample times the largest tap-magnitude sum of a phase,
//! times 1.0001, is under the ceiling. The 1.0001 covers the rounding of the single-precision
//! sums. Random signals never come within 1e-4 of the ceiling, so these windows are built: each
//! sample is the largest magnitude a bound allows, with the sign of its tap in one phase, so the
//! reconstructed value of that phase is as large as the bound lets it be. The windows are built
//! for a bound without the margin, with half of it and with all of it. Without the margin the
//! true peak of about 6 % of them is above the ceiling, so a reader that skipped them would miss
//! it: every decision "above the ceiling or not" is checked against sums worked out here, in
//! tap order, as the reader without the skip makes them.
use dyn_decompress::parts::{TruePeak, CHUNK};

const TAPS: usize = 64;
const PHASES: usize = 7;

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..40 {
        term *= q / (k as f64 * k as f64);
        sum += term;
    }
    sum
}

/// The reader's taps, worked out as `TruePeak::new` does (checked by `taps_are_the_readers`).
fn taps() -> [[f32; TAPS]; PHASES] {
    let mut h = [[0.0f32; TAPS]; PHASES];
    for (p, row) in h.iter_mut().enumerate() {
        let frac = (p + 1) as f64 / 8.0;
        let mut sum = 0.0;
        let mut tmp = [0.0f64; TAPS];
        for (j, t) in tmp.iter_mut().enumerate() {
            let a = 31.0 - j as f64 + frac;
            let s = if a.abs() < 1.0e-12 { 1.0 } else { (std::f64::consts::PI * a).sin() / (std::f64::consts::PI * a) };
            let u = a / 32.0;
            let w = if u.abs() < 1.0 { bessel_i0(8.0 * (1.0 - u * u).sqrt()) / bessel_i0(8.0) } else { 0.0 };
            *t = s * w;
            sum += *t;
        }
        for (o, t) in row.iter_mut().zip(tmp.iter()) {
            *o = (*t / sum) as f32;
        }
    }
    h
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// The peak the reader without the skip reports for the window ending at `s`: the magnitude of
/// the sample `TP_DELAY` back and of the seven reconstructed values, each a sum in tap order.
fn peak(h: &[[f32; TAPS]; PHASES], stream: &[f32], s: usize) -> f32 {
    let w = &stream[s + 1 - TAPS..=s];
    let mut m = stream[s - 32].abs();
    for row in h {
        let mut v = 0.0f32;
        for j in 0..TAPS {
            v += w[j] * row[j];
        }
        m = m.max(v.abs());
    }
    m
}

/// Runs `stream` through a fresh reader in pieces (all of `CHUNK`, or of random length) and
/// returns the reported peaks.
fn read(stream: &[f32], ceiling: f32, rng: &mut Rng, ragged: bool) -> Vec<f32> {
    let mut tp = TruePeak::new();
    let (mut d, mut pk) = ([0.0f32; CHUNK], [0.0f32; CHUNK]);
    let mut out = Vec::with_capacity(stream.len());
    let mut pos = 0;
    while pos < stream.len() {
        let n = if ragged { 1 + rng.below(CHUNK) } else { CHUNK }.min(stream.len() - pos);
        tp.block(&stream[pos..pos + n], true, ceiling, &mut d[..n], &mut pk[..n]);
        out.extend_from_slice(&pk[..n]);
        pos += n;
    }
    out
}

/// Largest f32 `m` with `(m as f64) * bound < ceiling as f64`.
fn largest_under(ceiling: f32, bound: f64) -> f32 {
    let mut m = (ceiling as f64 / bound) as f32;
    while (m as f64) * bound >= ceiling as f64 {
        m = m.next_down();
    }
    while (m.next_up() as f64) * bound < ceiling as f64 {
        m = m.next_up();
    }
    m
}

#[test]
fn taps_are_the_readers() {
    // a ceiling of zero: no window is quiet, every peak is worked out
    let h = taps();
    let mut rng = Rng(3);
    let stream: Vec<f32> = (0..2000).map(|_| (rng.f() * 2.0 - 1.0) as f32).collect();
    let got = read(&stream, 0.0, &mut rng, true);
    for (s, g) in got.iter().enumerate().skip(TAPS) {
        assert_eq!(g.to_bits(), peak(&h, &stream, s).to_bits(), "sample {s}");
    }
}

#[test]
fn skip_never_hides_a_peak_over_the_ceiling() {
    let h = taps();
    let most = h.iter().map(|row| row.iter().map(|v| v.abs() as f64).sum::<f64>()).fold(0.0, f64::max);
    let mut rng = Rng(0x5eed);
    let (mut over, mut skipped) = (0u32, 0u32);
    let trials = 1500;
    for t in 0..trials {
        let ceiling = match t % 5 {
            0 => 1.0f32,
            1 => 10f64.powf(-24.0 / 20.0) as f32,
            _ => 10f64.powf(-24.0 * rng.f() / 20.0) as f32,
        };
        let p = rng.below(PHASES);
        let variant = rng.below(6);
        for margin in [1.0, 1.00005, 1.0001] {
            let m = largest_under(ceiling, most * margin);
            // 64 zeros fill the reader's count of quiet samples, then the window, then zeros
            let mut stream = vec![0.0f32; TAPS];
            for &hj in &h[p] {
                let s = if hj < 0.0 { -1.0f32 } else { 1.0 };
                let mut v = m;
                match variant {
                    1 => {
                        for _ in 0..rng.below(4) {
                            v = v.next_down();
                        }
                    }
                    2 if rng.below(8) == 0 => v = [0.0, 1.0e-40, f32::from_bits(1)][rng.below(3)],
                    3 if rng.below(3) == 0 => v *= rng.f() as f32,
                    4 if rng.below(10) == 0 => v = -v,
                    _ => {}
                }
                stream.push(if v == 0.0 && rng.below(2) == 0 { -0.0 } else { s * v });
            }
            stream.extend_from_slice(&[0.0; 8]);
            let got = read(&stream, ceiling, &mut rng, variant == 5);
            for (s, g) in got.iter().enumerate().skip(TAPS) {
                let want = peak(&h, &stream, s);
                assert_eq!(*g > ceiling, want > ceiling, "trial {t}, margin {margin}, sample {s}: peak {} against {want}, ceiling {ceiling}", g);
                if g.to_bits() != want.to_bits() {
                    skipped += 1;
                }
            }
            over += (peak(&h, &stream, 2 * TAPS - 1) > ceiling) as u32;
        }
    }
    // the windows reach the ceiling, and the reader does skip (the test reaches the skip)
    assert!(over > 0, "no window above the ceiling: the construction is not adversarial");
    assert!(skipped > 0, "the skip was never taken");
}
