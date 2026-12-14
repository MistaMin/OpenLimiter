//! The block forms of the true-peak reader and the ceiling limiter against their sample forms,
//! bit for bit, on hostile input in parts of every length.
use dyn_decompress::parts::{Biquad, Limiter, TruePeak, CHUNK};

struct Lcg(u32);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }

    fn unit(&mut self) -> f32 {
        self.next() as f32 / (1u32 << 24) as f32
    }
}

/// Noise at levels from silence to far over full scale, with zeros of both signs, subnormals,
/// the largest values and (with `wild`) infinities and NaN.
fn signal(n: usize, seed: u32, wild: bool) -> Vec<f32> {
    let mut rng = Lcg(seed);
    let mut low = 0.0f32;
    (0..n)
        .map(|i| {
            let white = rng.unit() - 0.5;
            low += (white - low) * 0.1;
            let level = [0.0, 0.01, 0.3, 1.0, 3.0][(i / 700) % 5];
            let mut v = (4.0 * low + white) * level;
            match rng.next() % 211 {
                0 => v = -0.0,
                1 => v = 1.0e-40,
                2 => v = f32::MAX,
                3 => v = -f32::MAX,
                4 if wild => v = f32::INFINITY,
                5 if wild => v = f32::NAN,
                _ => {}
            }
            v
        })
        .collect()
}

fn parts(n: usize, seed: u32) -> Vec<usize> {
    let mut rng = Lcg(seed);
    let mut out = Vec::new();
    let mut left = n;
    while left > 0 {
        let len = (1 + rng.next() as usize % CHUNK).min(left);
        out.push(len);
        left -= len;
    }
    out
}

#[test]
fn true_peak_by_blocks_is_the_true_peak() {
    for (seed, wild) in [(1, false), (2, true), (3, false)] {
        let x = signal(20_000, seed, wild);
        for below in [0.0f32, 0.5, 0.891, 2.0] {
            for true_peak in [true, false] {
                let (mut one, mut block) = (TruePeak::new(), TruePeak::new());
                let mut at = 0;
                for len in parts(x.len(), seed + 7) {
                    let (mut d, mut pk) = ([0.0f32; CHUNK], [0.0f32; CHUNK]);
                    block.push_block(&x[at..at + len], true_peak, below, &mut d[..len], &mut pk[..len]);
                    for i in 0..len {
                        let (want_d, want_pk) = one.push(x[at + i], true_peak);
                        assert_eq!(want_d.to_bits(), d[i].to_bits(), "delayed sample {} (seed {seed})", at + i);
                        if below == 0.0 || !true_peak {
                            assert_eq!(want_pk.to_bits(), pk[i].to_bits(), "peak {} (seed {seed})", at + i);
                        } else {
                            // Skipped sums: the same verdict over `below`, and the same peak over it.
                            assert_eq!(want_pk > below, pk[i] > below, "verdict {} (seed {seed})", at + i);
                            if want_pk > below {
                                assert_eq!(want_pk.to_bits(), pk[i].to_bits(), "peak over {} (seed {seed})", at + i);
                            }
                        }
                    }
                    at += len;
                }
            }
        }
    }
}

#[test]
fn the_ceiling_by_blocks_is_the_ceiling() {
    for (seed, wild) in [(11, false), (12, true)] {
        let (xl, xr) = (signal(30_000, seed, wild), signal(30_000, seed + 100, wild));
        for (w, ceiling, true_peak, on) in [(72, 0.891f32, true, true), (72, 0.891, false, true), (576, 0.5, true, true), (72, 0.891, true, false), (2, 1.0, true, true)] {
            let (mut one, mut block) = (Limiter::default(), Limiter::default());
            one.alloc(w, 0.001);
            block.alloc(w, 0.001);
            let mut at = 0;
            for len in parts(xl.len(), seed + 3) {
                one.begin(len);
                block.begin(len);
                let (mut l, mut r, mut g) = ([0.0f32; CHUNK], [0.0f32; CHUNK], [0.0f32; CHUNK]);
                l[..len].copy_from_slice(&xl[at..at + len]);
                r[..len].copy_from_slice(&xr[at..at + len]);
                block.process_block(&mut l[..len], &mut r[..len], &mut g[..len], ceiling, true_peak, on);
                for i in 0..len {
                    let (wl, wr, wg) = one.process(xl[at + i], xr[at + i], ceiling, true_peak, on);
                    assert_eq!([wl.to_bits(), wr.to_bits(), wg.to_bits()], [l[i].to_bits(), r[i].to_bits(), g[i].to_bits()], "sample {} (w {w}, seed {seed})", at + i);
                }
                at += len;
            }
        }
    }
}

/// The key filter with both channels side by side against the single-channel recursion it
/// replaced, raw bits, on what reaches it: the host's key after `clean`, which makes NaNs and
/// infinities 0 (of both signs, quiet and signalling, with payloads, here), with denormals and
/// the largest values; no f32 makes an infinity in this f64 filter, so no NaN arises in it.
#[test]
fn paired_key_filter_is_the_single_recursion() {
    fn single(b: [f64; 3], a: [f64; 2], s: &mut [f64; 2], x: f64) -> f64 {
        let y = b[0] * x + s[0];
        s[0] = b[1] * x - a[0] * y + s[1];
        s[1] = b[2] * x - a[1] * y;
        if s[0].abs() < 1.0e-30 {
            s[0] = 0.0;
        }
        if s[1].abs() < 1.0e-30 {
            s[1] = 0.0;
        }
        y
    }
    let hostile = [
        f32::from_bits(0x7fc1_2345),
        f32::from_bits(0xffc0_0042),
        f32::from_bits(0x7f80_0001),
        f32::from_bits(0xff80_beef),
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::from_bits(1),
        -f32::from_bits(0x007f_ffff),
        f32::MAX,
        f32::MIN,
        0.0,
        -0.0,
    ];
    let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
    let mut seed = 9u32;
    for (high, f, sr, on) in [(true, 80.0, 48_000.0, true), (false, 9_000.0, 48_000.0, true), (true, 30.0, 384_000.0, true), (false, 1.0, 22_050.0, false)] {
        let mut pair = Biquad::default();
        pair.design(high, f, sr, on);
        // The coefficients as `design` makes them, for the single recursion.
        let w = std::f64::consts::TAU * f.clamp(1.0, 0.45 * sr) / sr;
        let (sn, cs) = w.sin_cos();
        let alpha = sn / std::f64::consts::SQRT_2;
        let a0 = 1.0 + alpha;
        let (b0, b1) = if high { ((1.0 + cs) / 2.0, -(1.0 + cs)) } else { ((1.0 - cs) / 2.0, 1.0 - cs) };
        let (b, a) = ([b0 / a0, b1 / a0, b0 / a0], [-2.0 * cs / a0, (1.0 - alpha) / a0]);
        let mut s = [[0.0f64; 2]; 2];
        for i in 0..40_000 {
            let mut x = [0.0f64; 2];
            for v in &mut x {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *v = if seed.is_multiple_of(61) { clean(hostile[(seed >> 8) as usize % hostile.len()]) as f64 } else { ((seed >> 8) as f64 / 16_777_216.0 - 0.5) * 2.0 };
            }
            if i % 5_000 == 4_999 {
                pair.clear();
                s = [[0.0; 2]; 2];
            }
            let got = pair.run(x);
            for c in 0..2 {
                let want = if on { single(b, a, &mut s[c], x[c]) } else { x[c] };
                assert_eq!(want.to_bits(), got[c].to_bits(), "sample {i} channel {c} high {high} f {f}");
            }
        }
    }
}
