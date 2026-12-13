//! `Fft::forward_padded` against `Fft::forward` of the zero-padded buffer: the same bits for
//! every order, length and kind of value (zeros of either sign, subnormals, infinities, NaNs).

use eq_core::cx::C32;
use eq_core::fft::Fft;

fn values(kind: usize, len: usize, seed: u32) -> Vec<C32> {
    let mut s = seed.wrapping_mul(2654435761).wrapping_add(1);
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        s
    };
    let special = [0.0f32, -0.0, f32::INFINITY, f32::NEG_INFINITY, f32::NAN, f32::from_bits(0x7f80_0001), f32::from_bits(0xffc0_1234), 1.0e-40, -3.0e-39, 3.0e38, -1.0];
    (0..len)
        .map(|i| {
            let r = next();
            let x = (r >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
            match kind {
                0 => C32::new(x, -x * 0.7 + 0.01),
                // Audio-like: one channel silent now and then.
                1 => C32::new(if r % 5 == 0 { 0.0 } else { x }, if r % 7 == 0 { -0.0 } else { x * 0.5 }),
                // Every special value in both parts.
                2 => C32::new(special[(r as usize) % special.len()], special[(r as usize / 11) % special.len()]),
                3 => C32::new(if i % 2 == 0 { 0.0 } else { x }, 1.0),
                _ => C32::new(x, f32::from_bits(r & 0x807f_ffff)),
            }
        })
        .collect()
}

#[test]
fn forward_padded_is_forward_of_the_padded_buffer() {
    let mut checked = 0;
    for order in 3..=15u32 {
        let fft = Fft::new(order);
        let n = 1usize << order;
        let mut lens = vec![0, 1, 2, 3, 5, 7, 8, 9, 63, 64, 65, 100, 512, n / 2, n - 1, n];
        lens.retain(|&l| l <= n);
        for &len in &lens {
            for kind in 0..5 {
                let x = values(kind, len, order * 131 + len as u32 * 7 + kind as u32);
                let mut want = vec![C32::ZERO; n];
                want[..len].copy_from_slice(&x);
                fft.forward(&mut want);
                // Stale values in the output buffer must not matter.
                let mut got = vec![C32::new(f32::NAN, -7.0); n];
                fft.forward_padded(&x, &mut got);
                for (k, (a, b)) in want.iter().zip(&got).enumerate() {
                    assert!(
                        a.re.to_bits() == b.re.to_bits() && a.im.to_bits() == b.im.to_bits(),
                        "order {order} len {len} kind {kind} bin {k}: {a:?} vs {b:?}"
                    );
                }
                checked += 1;
            }
        }
    }
    assert!(checked > 600);
}
