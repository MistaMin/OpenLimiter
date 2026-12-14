//! `F32x4::add_first` gives, lane by lane, the bits of the scalar `add_first` in the same operand
//! order, NaN sign and payload included, for both operand orders.
use comp_harmonic::lanes4::{add_first, F32x4};

fn next(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *seed >> 16
}

fn special(seed: &mut u64) -> f32 {
    let r = next(seed);
    let payload = r as u32 & 0x003f_ffff;
    let bits = match r % 8 {
        // quiet NaN, random payload
        0 => 0x7fc0_0000 | payload,
        // signalling NaN, random non-zero payload
        1 => 0x7f80_0000 | (payload | 1),
        // infinity
        2 => 0x7f80_0000,
        // zero
        3 => 0,
        // subnormal
        4 => payload | 1,
        // the largest finite values
        5 => 0x7f7f_ffff - (payload & 0xff),
        6 => 0x7f7f_ffff,
        _ => (((r >> 8) as u32 & 0x00ff_ffff) as f32 / 16_777_216.0 * 4.0 - 2.0).to_bits(),
    };
    f32::from_bits(bits | (((r >> 40) as u32 & 1) << 31))
}

#[test]
fn f32x4_add_first_matches_the_scalar_add_per_lane() {
    let (mut seed, mut both_nan, mut order_seen) = (0x2545_f491_4f6c_dd1du64, 0u32, 0u32);
    for _ in 0..100_000 {
        let mut a = [0.0f32; 4];
        let mut b = [0.0f32; 4];
        for i in 0..4 {
            a[i] = special(&mut seed);
            b[i] = special(&mut seed);
        }
        let (fa, fb) = (F32x4::from_array(a), F32x4::from_array(b));
        let (ab, ba) = (fa.add_first(fb).to_array(), fb.add_first(fa).to_array());
        for i in 0..4 {
            let (x, y) = (add_first(a[i], b[i]), add_first(b[i], a[i]));
            assert_eq!(ab[i].to_bits(), x.to_bits(), "a first, lane {i}, inputs {:08x} {:08x}", a[i].to_bits(), b[i].to_bits());
            assert_eq!(ba[i].to_bits(), y.to_bits(), "b first, lane {i}, inputs {:08x} {:08x}", b[i].to_bits(), a[i].to_bits());
            both_nan += (a[i].is_nan() && b[i].is_nan()) as u32;
            order_seen += (x.to_bits() != y.to_bits()) as u32;
        }
    }
    assert!(both_nan > 10_000 && order_seen > 1_000, "coverage: {both_nan} both-NaN lanes, {order_seen} order-visible");
}
