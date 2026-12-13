//! The running-window helpers against plain references: the multiply-high quotient of
//! `BoxMean` for every window length it is used for and the whole input range, and both
//! helpers value by value on runs of every length.

use limiter_clear::window::{envelope, mean_multiplier, BoxMean, SlidingMax, MEAN_EXACT_LEN};

/// The largest running sum a window of `n` can hold: `n` values of `u32::MAX`.
fn top(n: u64) -> u64 {
    n * u32::MAX as u64
}

/// For every window length the quotient is taken by multiplication for, the condition of the
/// proof in `window.rs`: with `m n = 2^64 + e`, `0 <= e < n`, and every sum `x <= top(n)`,
/// `x e < 2^64`, so `floor(x m / 2^64) = floor(x / n)`.
#[test]
fn multiplier_condition_holds_for_every_length() {
    for n in 2..MEAN_EXACT_LEN as u64 {
        let m = mean_multiplier(n as usize) as u128;
        let e = m * n as u128 - (1u128 << 64);
        assert!(e < n as u128, "n {n}: e {e}");
        assert!(top(n) as u128 * e < 1u128 << 64, "n {n}");
    }
}

/// The quotient itself at the hardest points of the whole range, for every length: just
/// under, at and just over a multiple of `n`, at the top of the range and near zero.
#[test]
fn quotient_is_exact_over_the_whole_range() {
    for n in 2..MEAN_EXACT_LEN as u64 {
        let m = mean_multiplier(n as usize) as u128;
        let t = top(n);
        let q_top = t / n;
        for x in [0, 1, n - 1, n, n + 1, t, t - 1, q_top * n, q_top * n - 1, (q_top - 1) * n + n - 1, t / 2, t / 3] {
            assert_eq!(((x as u128 * m) >> 64) as u64, x / n, "n {n} x {x}");
        }
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// Runs of the given lengths through `run`, cut into pieces of 1 to 37 values.
fn pieces(rng: &mut Rng, total: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut left = total;
    while left > 0 {
        let p = (1 + rng.next() % 37) as usize;
        let p = p.min(left);
        out.push(p);
        left -= p;
    }
    out
}

#[test]
fn box_mean_matches_a_plain_mean() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for n in [1usize, 2, 3, 7, 768, 3648, 29184, MEAN_EXACT_LEN - 1, MEAN_EXACT_LEN] {
        let total = 3 * n + 500;
        // full-scale values, values at the top of the range, and small ones
        let input: Vec<u32> = (0..total)
            .map(|i| match (i / 97) % 3 {
                0 => rng.next() as u32,
                1 => u32::MAX - (rng.next() % 4) as u32,
                _ => (rng.next() % 1000) as u32,
            })
            .collect();
        let mut mean = BoxMean::with_len(n);
        let mut got = vec![0u32; total];
        let mut at = 0;
        for p in pieces(&mut rng, total) {
            mean.run(&input[at..at + p], &mut got[at..at + p]);
            at += p;
        }
        let mut sum = 0u64;
        for i in 0..total {
            sum += input[i] as u64;
            if i >= n {
                sum -= input[i - n] as u64;
            }
            assert_eq!(got[i], (sum / n as u64) as u32, "n {n} at {i}");
        }
    }
}

#[test]
fn sliding_max_matches_a_plain_maximum() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    for window in [1usize, 2, 3, 4, 5, 20, 44, 384, 3072] {
        let total = 4 * window + 300;
        let input: Vec<u32> = (0..total).map(|i| if (i / 50) % 4 == 3 { 0 } else { rng.next() as u32 >> (rng.next() % 32) }).collect();
        let mut max = SlidingMax::with_window(window);
        let mut got = vec![0u32; total];
        let mut at = 0;
        for p in pieces(&mut rng, total) {
            max.run(&input[at..at + p], &mut got[at..at + p]);
            at += p;
        }
        for i in 0..total {
            let want = input[i.saturating_sub(window - 1)..=i].iter().copied().max().unwrap_or(0);
            assert_eq!(got[i], want, "window {window} at {i}");
        }
    }
}

/// The joint pass of the envelope chain against the three passes one after the other, for
/// the lengths of every sample rate the module takes and for lengths only the fallback takes.
#[test]
fn envelope_matches_the_three_passes() {
    let mut rng = Rng(0x6a09_e667_f3bc_c908);
    for (hold, n1, n2) in [(384, 768, 3648), (176, 353, 1676), (3072, 6144, 29184), (3, 5, 7), (1, 1, 2), (8, 70_000, 9)] {
        let total = 3 * n2.max(n1) + 700;
        let input: Vec<u32> = (0..total).map(|i| if (i / 300) % 5 == 4 { 0 } else { (rng.next() >> 34) as u32 }).collect();
        let (mut h, mut a, mut b) = (SlidingMax::with_window(hold), BoxMean::with_len(n1), BoxMean::with_len(n2));
        let (mut h2, mut a2, mut b2) = (SlidingMax::with_window(hold), BoxMean::with_len(n1), BoxMean::with_len(n2));
        let (mut got, mut want) = (vec![0u32; total], vec![0u32; total]);
        let mut at = 0;
        for p in pieces(&mut rng, total) {
            envelope(&mut h, &mut a, &mut b, &input[at..at + p], &mut got[at..at + p]);
            let (mut x, mut y) = (vec![0u32; p], vec![0u32; p]);
            h2.run(&input[at..at + p], &mut x);
            a2.run(&x, &mut y);
            b2.run(&y, &mut want[at..at + p]);
            at += p;
        }
        assert_eq!(got, want, "hold {hold} n1 {n1} n2 {n2}");
    }
}
