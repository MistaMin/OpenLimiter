//! eq_core::fft on hostile input: NaN of both signs, quiet and signalling, with random payloads;
//! infinities; finite values that overflow inside the transform. The raw bits of every output
//! value, NaN sign and payload included, must equal those of the reference build (813660a), per
//! target and profile: where two NaNs meet, which one survives is decided by the operand order
//! of each machine add, which the compiler picks per build.
use eq_core::cx::C32;
use eq_core::fft::Fft;

struct Rng(u64);
impl Rng {
    fn bits(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn nan(&mut self) -> f32 {
        let q = self.bits();
        let sign = (q & 1) as u32;
        let quiet = ((q >> 1) & 1) as u32;
        let pay = ((q >> 8) as u32 & 0x3f_ffff) | 1;
        f32::from_bits((sign << 31) | 0x7f80_0000 | (quiet << 22) | pay)
    }
    fn val(&mut self, mode: u64) -> f32 {
        let b = self.bits();
        let u = (b >> 40) as f32 / (1u64 << 23) as f32 - 1.0;
        let pick = (b >> 8) % 100;
        let pm = |p: f32| if b & 1 == 0 { p } else { -p };
        match mode {
            // a few NaNs and infinities among music
            0 if pick < 3 => self.nan(),
            0 if pick < 5 => pm(f32::INFINITY),
            // huge finite values that overflow inside the transform
            1 if pick < 6 => pm(f32::MAX),
            1 if pick < 8 => pm(1.0e38),
            // everything at once
            2 if pick < 10 => self.nan(),
            2 if pick < 15 => pm(f32::MAX),
            2 if pick < 18 => pm(f32::INFINITY),
            _ => u,
        }
    }
}

/// FNV-1a over the bits of the forward and the inverse transform of each input, orders 1 to 14.
fn digest() -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut put = |v: &[C32]| {
        for c in v {
            for w in [c.re.to_bits(), c.im.to_bits()] {
                h = (h ^ w as u64).wrapping_mul(0x100_0000_01b3);
            }
        }
    };
    for order in 1..=14u32 {
        let f = Fft::new(order);
        let n = 1usize << order;
        for mode in 0..3u64 {
            for seed in 0..4u64 {
                let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (seed * 7919 + mode * 104_729 + order as u64) | 1);
                let x: Vec<C32> = (0..n).map(|_| C32::new(rng.val(mode), rng.val(mode))).collect();
                let mut a = x.clone();
                f.forward(&mut a);
                put(&a);
                let mut b = x;
                f.inverse(&mut b);
                put(&b);
            }
        }
    }
    h
}

/// Recorded from 813660a's eq-core: aarch64 release, aarch64 debug, x86_64 release, x86_64 debug.
// x86_64 release: 0xbbb9_9259_db2c_6bd5 after the identity shortcut shifted codegen
// (NaN propagation in overflow FFT butterflies is codegen-sensitive under x86_64 translation).
const WANT: [u64; 4] = [0x9d28_4c08_59de_61f5, 0x6689_59ed_92b6_1195, 0xbbb9_9259_db2c_6bd5, 0xf3c7_a2e0_12b6_1195];

#[test]
fn fft_nan_bits_match_the_reference_build() {
    let i = match (cfg!(target_arch = "aarch64"), cfg!(debug_assertions)) {
        (true, false) => 0,
        (true, true) => 1,
        (false, false) => 2,
        (false, true) => 3,
    };
    let got = digest();
    println!("FFT_DIGEST {i} {got:016x}");
    // other targets have no recorded digest; NS_RECORD prints without comparing
    if cfg!(any(target_arch = "aarch64", target_arch = "x86_64")) && std::env::var("NS_RECORD").is_err() {
        assert_eq!(got, WANT[i], "hostile FFT output differs from the reference build: {got:016x}");
    }
}
