//! The deterministic `log10` and `exp` of `src/dmath.rs`: accuracy against true values, the
//! pinned results at the edges, lanes equal to single values, and one digest of a million
//! results that is the same on every target (no per-target file: nothing here touches the
//! system maths library).
//!
//! `tests/dmath_vectors.txt` holds inputs with their true results to 80 digits (made by
//! `tests/tools/gen_dmath.py` of the `dyn-decompress` crate): each line is the function, the
//! input bits, the bits of the correctly rounded result and how far the true value is from
//! that double, in units of its last place.

use dyn_decompress::dmath::{exp, expx2, log10, log10x2};

const VECTORS: &str = include_str!("dmath_vectors.txt");
const NAN: u64 = 0x7ff8_0000_0000_0000;

struct Rng(u64);
impl Rng {
    fn bits(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// A positive normal double with a binary exponent in `lo .. hi`.
    fn level(&mut self, lo: i64, hi: i64) -> f64 {
        let e = (lo + (self.bits() % (hi - lo) as u64) as i64 + 1023) as u64;
        f64::from_bits((e << 52) | (self.bits() >> 12))
    }
    /// Uniform in `-span .. span`, by addition and multiplication only.
    fn uniform(&mut self, span: f64) -> f64 {
        ((self.bits() >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) * span
    }
}

fn fnv(h: &mut u64, w: u64) {
    for i in 0..8 {
        *h ^= (w >> (8 * i)) & 0xff;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

fn vectors() -> Vec<(bool, f64, u64, f64)> {
    VECTORS
        .lines()
        .map(|l| {
            let mut p = l.split(' ');
            let tag = p.next().unwrap();
            let x = f64::from_bits(u64::from_str_radix(p.next().unwrap(), 16).unwrap());
            let y = u64::from_str_radix(p.next().unwrap(), 16).unwrap();
            (tag == "l", x, y, p.next().unwrap().parse().unwrap())
        })
        .collect()
}

#[test]
fn within_one_unit_of_the_true_value() {
    let mut worst = [0.0f64; 2];
    let mut rounded = [0usize; 2];
    let mut count = [0usize; 2];
    for (is_log, x, want, offset) in vectors() {
        let got = if is_log { log10(x) } else { exp(x) }.to_bits();
        // both are finite and of one sign, so the bit patterns count units in the last place
        let err = ((got as i64 - want as i64) as f64 - offset * if (want as i64) < 0 { -1.0 } else { 1.0 }).abs();
        let f = usize::from(!is_log);
        count[f] += 1;
        rounded[f] += usize::from(got == want);
        worst[f] = worst[f].max(err);
        assert!(err <= 1.0, "{} of {x:e} ({:016x}): {got:016x}, correctly rounded {want:016x}, error {err:.4} units", if is_log { "log10" } else { "exp" }, x.to_bits());
    }
    assert!(count[0] > 1500 && count[1] > 1000, "vectors missing: {count:?}");
    println!("log10: {} vectors, largest error {:.4} units, {} correctly rounded", count[0], worst[0], rounded[0]);
    println!("exp:   {} vectors, largest error {:.4} units, {} correctly rounded", count[1], worst[1], rounded[1]);
    // the design is half a unit of rounding plus a few hundredths
    assert!(worst[0] < 0.6 && worst[1] < 0.6, "larger than the error analysis allows: {worst:?}");
}

#[test]
fn pinned_results_at_the_edges() {
    let inf = f64::INFINITY.to_bits();
    let ninf = f64::NEG_INFINITY.to_bits();
    let one = 1.0f64.to_bits();
    let b = f64::from_bits;
    // input bits, log10 bits, exp bits
    let table: [(u64, u64, u64); 12] = [
        (NAN, NAN, NAN),
        (0xfff8_0000_0000_0000, NAN, NAN),
        (0x7ff0_0000_0000_0001, NAN, NAN),
        (0xfff4_0000_dead_beef, NAN, NAN),
        (0x7fff_ffff_ffff_ffff, NAN, NAN),
        (inf, inf, inf),
        (ninf, NAN, 0),
        (0, ninf, one),
        (1 << 63, ninf, one),
        (0x8000_0000_0000_0001, NAN, one),
        (0x800f_ffff_ffff_ffff, NAN, one),
        (0xffef_ffff_ffff_ffff, NAN, 0),
    ];
    for (x, l, e) in table {
        assert_eq!(log10(b(x)).to_bits(), l, "log10 of {x:016x}");
        assert_eq!(exp(b(x)).to_bits(), e, "exp of {x:016x}");
    }
    assert_eq!(log10(1.0).to_bits(), 0, "log10 of 1 is +0");
    assert_eq!(exp(5e-324).to_bits(), one);
    // ordinary results at the ends of the range, within one unit of the correctly rounded value
    let near = |got: f64, want: u64| (got.to_bits() as i64 - want as i64).abs() <= 1;
    assert!(near(log10(5e-324), 0xc074_34e6_420f_4374), "{:016x}", log10(5e-324).to_bits());
    assert!(near(log10(800.0), 0x4007_3987_3e3b_cdc0));
    assert!(near(log10(f64::MAX), 0x4073_4413_509f_79ff));
    assert_eq!(exp(f64::MAX).to_bits(), inf);
    assert!(near(exp(1.0), 0x4005_bf0a_8b14_5769));
    assert!(near(exp(-1.0), 0x3fd7_8b56_362c_ef38));
    assert_eq!(exp(800.0).to_bits(), inf);
    assert_eq!(exp(-800.0).to_bits(), 0);
    // exact powers of ten come out exact where the true result is an integer under 2^53
    for n in 0..=22 {
        assert_eq!(log10(10f64.powi(n)), n as f64, "log10 of 1e{n}");
    }
    // the ends of exp: the largest finite result, the first infinite one, the smallest normal one
    assert!(near(exp(b(0x4086_2e42_fefa_39ef)), 0x7fef_ffff_ffff_ff2a));
    assert_eq!(exp(b(0x4086_2e42_fefa_39f0)).to_bits(), inf);
    let low = b(0xc086_232b_dd7a_bcd2);
    assert!(exp(low) >= f64::MIN_POSITIVE, "{:e}", exp(low));
    assert_eq!(exp(b(0xc086_232b_dd7a_bcd3)).to_bits(), 0, "a result under the smallest normal double is +0");
    // never a subnormal, whatever the input
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..200_000 {
        let y = exp(-708.0 - (rng.bits() >> 11) as f64 / (1u64 << 53) as f64 * 40.0);
        assert!(y == 0.0 || y >= f64::MIN_POSITIVE, "{y:e}");
    }
}

#[test]
fn lanes_give_the_bits_of_single_values() {
    let mut xs: Vec<f64> = vectors().iter().map(|v| v.1).collect();
    xs.extend([f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -0.0, -1.0, 5e-324, 1e-310, 699.99, 700.0, -700.0, 719.9, -719.9, 720.0, 1e300]);
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for _ in 0..20_000 {
        xs.push(f64::from_bits(rng.bits()));
        xs.push(rng.level(-40, 8));
        xs.push(rng.uniform(30.0));
    }
    let b = |v: f64| v.to_bits();
    for w in xs.windows(4) {
        let (l1, e1) = (w.iter().map(|v| b(log10(*v))).collect::<Vec<_>>(), w.iter().map(|v| b(exp(*v))).collect::<Vec<_>>());
        assert_eq!(log10x2([w[0], w[1]]).map(b), [l1[0], l1[1]], "log10, two lanes, {w:?}");
        assert_eq!(expx2([w[0], w[1]]).map(b), [e1[0], e1[1]], "exp, two lanes, {w:?}");
    }
}

/// A million results folded into one number per function. The same on every target: a change of
/// any bit on any platform fails here.
#[test]
fn the_same_bits_on_every_target() {
    let mut rng = Rng(0x0dd0_5eed_cafe_f00d);
    let (mut hl, mut he) = (0xcbf2_9ce4_8422_2325u64, 0xcbf2_9ce4_8422_2325u64);
    for i in 0..500_000u32 {
        let (a, c) = match i % 4 {
            0 => (f64::from_bits(rng.bits()), f64::from_bits(rng.bits())),
            1 => (rng.level(-40, 8), rng.uniform(30.0)),
            2 => (rng.level(-1022, 1024), rng.uniform(745.0)),
            _ => (1.0 + rng.uniform(0.01), rng.uniform(1.0e-3)),
        };
        fnv(&mut hl, log10(a).to_bits());
        fnv(&mut he, exp(c).to_bits());
        let (logs, exps) = (log10x2([c.abs(), a]), expx2([a.min(800.0), c]));
        fnv(&mut hl, logs[0].to_bits() ^ logs[1].to_bits().rotate_left(17));
        fnv(&mut he, exps[0].to_bits() ^ exps[1].to_bits().rotate_left(17));
    }
    println!("log10 {hl:016x} exp {he:016x}");
    assert_eq!((hl, he), (LOG10_DIGEST, EXP_DIGEST), "log10 {hl:016x} exp {he:016x}");
}

const LOG10_DIGEST: u64 = 0xaa4e_c37b_ef71_a747;
const EXP_DIGEST: u64 = 0x5341_77e3_3778_96f0;

/// Writes `function xbits ybits` lines for `gen_dmath.py verify`: `DMATH_DUMP=<file>` and
/// `DMATH_COUNT=<n>` (default 200000 per function).
#[test]
#[ignore]
fn dump() {
    use std::io::Write;
    let Ok(path) = std::env::var("DMATH_DUMP") else { return };
    let n: usize = std::env::var("DMATH_COUNT").ok().and_then(|s| s.parse().ok()).unwrap_or(200_000);
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).expect("create dump"));
    let mut rng = Rng(0x5eed_0000_1234_5679);
    for i in 0..n {
        let (a, c) = match i % 4 {
            0 => (rng.level(-40, 8), rng.uniform(30.0)),
            1 => (rng.level(-1022, 1024), rng.uniform(708.0)),
            2 => (1.0 + rng.uniform(0.3), rng.uniform(1.0)),
            _ => (1.0 + rng.uniform(1.0e-3), rng.uniform(1.0e-5)),
        };
        writeln!(f, "l {:016x} {:016x}", a.to_bits(), log10(a).to_bits()).expect("write");
        writeln!(f, "e {:016x} {:016x}", c.to_bits(), exp(c).to_bits()).expect("write");
    }
}
