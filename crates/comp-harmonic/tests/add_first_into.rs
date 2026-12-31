//! `add_first_into` gives, lane by lane, the bits of the scalar `add_first_f64` in the same order,
//! NaN sign and payload included, for every length (two-lane body and scalar tail).
use comp_harmonic::lanes4::{add_first_f64, add_first_into};

fn values(mut seed: u64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|_| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let payload = (seed >> 13) & 0x000f_ffff_ffff_ffff;
            let sign = (seed >> 63) << 63;
            match seed % 5 {
                // quiet NaN, random payload
                0 => f64::from_bits(sign | 0x7ff8_0000_0000_0000 | payload),
                // signalling NaN, random non-zero payload
                1 => f64::from_bits(sign | 0x7ff0_0000_0000_0000 | (payload & 0x0007_ffff_ffff_ffff).max(1)),
                2 => f64::from_bits(sign | 0x7ff0_0000_0000_0000),
                _ => ((seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 4.0,
            }
        })
        .collect()
}

#[test]
fn add_first_into_matches_the_scalar_add() {
    for n in 0..20 {
        for seed in 0..50u64 {
            let (y, b) = (values(seed * 2 + 1, n), values(seed * 2 + 2, n + 1));
            let (mut yt, mut yf) = (y.clone(), y.clone());
            add_first_into::<true>(&mut yt, &b);
            add_first_into::<false>(&mut yf, &b);
            for i in 0..n {
                assert_eq!(yt[i].to_bits(), add_first_f64(y[i], b[i]).to_bits(), "y first, n {n} i {i}");
                assert_eq!(yf[i].to_bits(), add_first_f64(b[i], y[i]).to_bits(), "b first, n {n} i {i}");
            }
        }
    }
}
