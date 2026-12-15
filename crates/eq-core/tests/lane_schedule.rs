//! Direct lane and schedule checks against the scalar path: the two-lane wavefront behind
//! `EqBand::process` and `process_pair` must match a per-sample, per-stage scalar cascade
//! (same operations, same grouping, same block-end state snap). Planting a fault in band
//! pairing, the wavefront schedule, the cached lane coefficients or the identity guard breaks
//! one of these checks (see the report).
//!
//! Bits are compared raw. Where two NaNs meet, which one survives is the compiler's choice per
//! build (COMMON), so the hostile pass allows the two builds of the same operation to disagree
//! on NaN payload and sign only where both results are NaN; every other bit is raw.

use eq_core::band::{EqBand, CHUNK};
use eq_core::engine::BandState;
use eq_core::response::{Norm, NORM_UNITY};
use eq_core::types::{FilterType, FILTER_TYPE_COUNT};

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        let mut r = Rng(seed | 1);
        for _ in 0..3 {
            r.next();
        }
        r
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn f32(&mut self) -> f32 {
        self.unit() as f32
    }
}

/// NaNs of both signs and payloads (quiet and signalling), infinities, subnormals, -0, huge.
fn hostile(rng: &mut Rng) -> f32 {
    let b = rng.next();
    let sign = ((b & 1) as u32) << 31;
    let quiet = if b & 2 != 0 { 0x0040_0000 } else { 0 };
    let payload = ((b >> 8) as u32 & 0x003f_ffff) | 1;
    match (b >> 3) % 14 {
        0 | 1 => f32::from_bits(sign | 0x7f80_0000 | quiet | payload),
        2 => f32::INFINITY,
        3 => f32::NEG_INFINITY,
        4 => f32::MAX,
        5 => -f32::MAX,
        6 => 1.0e-41,
        7 => -3.0e-39,
        8 => -0.0,
        9 => 0.0,
        10 => 3.0e38,
        11 => -3.0e38,
        12 => f32::from_bits(sign | 0x7f7f_ffff),
        _ => (rng.f32() * 2.0 - 1.0) * 0.75,
    }
}

fn sample(rng: &mut Rng, kind: u64, i: usize) -> f32 {
    let normal = (rng.f32() * 2.0 - 1.0) * 0.5;
    match kind {
        0 => normal,
        1 => {
            if i % 97 == 13 {
                hostile(rng)
            } else {
                normal
            }
        }
        2 => {
            if i % 8 == 3 {
                hostile(rng)
            } else {
                normal
            }
        }
        _ => hostile(rng),
    }
}

/// The scalar path: one stage after another, one sample at a time, with the same operations and
/// grouping as the wavefront's tick (`y = x*b0 + s1`, `s1 = x*b1 - y*a1 + s2`, `s2 = x*b2 - y*a2`,
/// no fused multiply-add), and the same state snap at `CHUNK` ends. `state[s] = [s1, s2]`.
fn scalar(stages: &[Norm], state: &mut [[f64; 2]], data: &mut [f32]) {
    for chunk in data.chunks_mut(CHUNK) {
        for v in chunk.iter_mut() {
            let mut x = *v as f64;
            for (s, c) in stages.iter().enumerate() {
                let z = state[s];
                let y = x * c[0] + z[0];
                let s2 = z[1];
                state[s] = [x * c[1] - y * c[3] + s2, x * c[2] - y * c[4]];
                x = y;
            }
            *v = x as f32;
        }
        for z in state.iter_mut() {
            for v in z.iter_mut() {
                // The wavefront's snap: magnitudes at or below 1e-8 (and NaN) end at +0.
                if !(*v < -1.0e-8 || *v > 1.0e-8) {
                    *v = 0.0;
                }
            }
        }
    }
}

fn band_for(sr: f64, ty: FilterType, f: f32, gain: f32, q: f32, slope: f32, dplus: usize) -> EqBand {
    let mut b = EqBand::default();
    b.prepare(sr);
    b.set_digital_plus(dplus);
    b.apply_if_changed(ty, f, gain, q, BandState::slope_for(ty, slope));
    b
}

fn assert_bits(a: &[f32], b: &[f32], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}: lengths");
    for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
        assert_eq!(
            x.to_bits(),
            y.to_bits(),
            "{what}: sample {i} bits {:08x} != {:08x}",
            x.to_bits(),
            y.to_bits()
        );
    }
}

/// Raw bits except where both results are NaN: there the surviving sign and payload are the
/// compiler's choice per build. Returns the count of both-NaN positions.
fn assert_bits_or_nan_choice(a: &[f32], b: &[f32], what: &str) -> u64 {
    assert_eq!(a.len(), b.len(), "{what}: lengths");
    let mut choice = 0u64;
    for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
        if x.is_nan() && y.is_nan() {
            choice += 1;
        } else {
            assert_eq!(
                x.to_bits(),
                y.to_bits(),
                "{what}: sample {i} bits {:08x} != {:08x}",
                x.to_bits(),
                y.to_bits()
            );
        }
    }
    choice
}

const SIZES: [usize; 9] = [1, 7, 63, 511, 512, 513, 1023, 1024, 1300];

fn run_case(case: u64, kind: u64, hostile_nan_choice: bool) -> u64 {
    let sr = [22_050.0, 48_000.0, 192_000.0][(case as usize) % 3];
    let mut rng = Rng::new(case.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x51ed_270b_1234_5678);
    let ty = FilterType::from_index(rng.below(FILTER_TYPE_COUNT as u64) as usize);
    let f = (20.0 * 1000f64.powf(rng.unit())) as f32;
    let gain = (rng.unit() * 60.0 - 30.0) as f32;
    let q = (0.05 * 800f64.powf(rng.unit())) as f32;
    let slope = rng.unit() as f32;
    let dplus = (case % 5) as usize;
    let size = SIZES[(case as usize) % SIZES.len()];
    // Two process calls when the size allows, so state carries and the snap runs twice.
    let block = if case.is_multiple_of(2) { size } else { size.div_ceil(2) };
    let base = band_for(sr, ty, f, gain, q, slope, dplus);
    let stages = base.stages().to_vec();
    let (mut pair, mut lane) = (base.clone(), base.clone());
    let (mut sa, mut sb) = (vec![[0.0; 2]; stages.len()], vec![[0.0; 2]; stages.len()]);
    let mut rng2 = Rng::new(case.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x243f_6a88_85a3_08d3);
    let mut choice = 0u64;
    let mut at = 0;
    while at < size {
        let n = block.min(size - at);
        let x: Vec<f32> = (0..n).map(|i| sample(&mut rng2, kind, at + i)).collect();
        let y: Vec<f32> = (0..n).map(|i| sample(&mut rng2, kind, at + i + 7)).collect();
        let (mut p0, mut p1) = (x.clone(), y.clone());
        let (mut l0, mut l1) = (x.clone(), y.clone());
        let (mut r0, mut r1) = (x.clone(), y.clone());
        pair.process_pair(&mut p0, &mut p1);
        lane.process(&mut l0, 0);
        lane.process(&mut l1, 1);
        scalar(&stages, &mut sa, &mut r0);
        scalar(&stages, &mut sb, &mut r1);
        if hostile_nan_choice {
            choice += assert_bits_or_nan_choice(&p0, &l0, "pair lane 0 vs process lane 0");
            choice += assert_bits_or_nan_choice(&p1, &l1, "pair lane 1 vs process lane 1");
            choice += assert_bits_or_nan_choice(&p0, &r0, "pair lane 0 vs scalar");
            choice += assert_bits_or_nan_choice(&p1, &r1, "pair lane 1 vs scalar");
        } else {
            assert_bits(&p0, &l0, "pair lane 0 vs process lane 0");
            assert_bits(&p1, &l1, "pair lane 1 vs process lane 1");
            assert_bits(&p0, &r0, "pair lane 0 vs scalar");
            assert_bits(&p1, &r1, "pair lane 1 vs scalar");
        }
        at += n;
    }
    choice
}

/// Band pairing (the two lanes of `process_pair`), the wavefront schedule and the cached lane
/// coefficients against the scalar path, on inputs with no NaN: raw bits throughout.
#[test]
fn pair_and_single_lanes_match_the_scalar_path() {
    for case in 0..120u64 {
        run_case(case, 0, false);
    }
}

/// The same comparison on hostile input: raw bits except where both results are NaN (the
/// compiler's choice). A pairing, schedule or cache fault still fails on the finite samples.
#[test]
fn hostile_input_matches_the_scalar_path() {
    let mut total_choice = 0u64;
    for case in 0..120u64 {
        for kind in 1..4u64 {
            total_choice += run_case(200 + case, kind, true);
        }
    }
    // The report states this count beside the raw one, never in its place.
    println!("hostile_input_matches_the_scalar_path: {total_choice} both-NaN positions");
}

/// A band whose design is the unity stage passes plain input through unchanged (the shortcut's
/// contract), and its bits for -0 and a signalling NaN at rest match the scalar path exactly —
/// the cases the shortcut's guard must not swallow.
#[test]
fn identity_shortcut_matches_the_scalar_path() {
    let sr = 48_000.0;
    let mut design = None;
    for t in 0..FILTER_TYPE_COUNT {
        let ty = FilterType::from_index(t);
        let b = band_for(sr, ty, 1000.0, 0.0, 1.0, 0.0, 0);
        if b.stage_count() == 1 && b.stages()[0] == NORM_UNITY {
            design = Some(ty);
            break;
        }
    }
    let ty = design.expect("some 0 dB design is the unity stage");
    let base = band_for(sr, ty, 1000.0, 0.0, 1.0, 0.0, 0);
    let stages = base.stages().to_vec();
    let snan = f32::from_bits(0x7f80_0001); // signalling, payload 1
    let qnan = f32::from_bits(0x7fc0_0002); // quiet, payload 2
    for (name, lead) in [("neg_zero", -0.0f32), ("snan", snan), ("qnan", qnan), ("pos_zero", 0.0)] {
        let mut band = base.clone();
        let mut state = vec![[0.0; 2]; stages.len()];
        // Block 0 starts at rest: the guard's decision on `lead` is raw-visible either way.
        let x: Vec<f32> = std::iter::once(lead)
            .chain((0..64).map(|i| (i as f32 * 0.001 - 0.03).abs() * 0.5))
            .collect();
        let (mut got, mut want) = (x.clone(), x.clone());
        band.process(&mut got, 0);
        scalar(&stages, &mut state, &mut want);
        assert_bits(&got, &want, "identity band vs scalar");
        if name == "pos_zero" {
            assert_bits(&got, &x, "identity band passes plain input");
        }
        // A second block keeps whatever state the first left: still the same bits.
        let y: Vec<f32> = (0..17).map(|i| i as f32 * 0.13 - 0.4).collect();
        let (mut got2, mut want2) = (y.clone(), y.clone());
        band.process(&mut got2, 0);
        scalar(&stages, &mut state, &mut want2);
        assert_bits(&got2, &want2, "identity band block 2 vs scalar");
    }
    // The pair path takes the same shortcut and the same bits as the single lanes.
    let mut rng = Rng::new(0x1234_5678);
    let x: Vec<f32> = (0..512).map(|i| sample(&mut rng, 0, i)).collect();
    let y: Vec<f32> = (0..512).map(|i| sample(&mut rng, 0, i + 3)).collect();
    let (mut a, mut b) = (x.clone(), y.clone());
    let (mut band, mut lane) = (base.clone(), base.clone());
    band.process_pair(&mut a, &mut b);
    let (mut l0, mut l1) = (x.clone(), y.clone());
    lane.process(&mut l0, 0);
    lane.process(&mut l1, 1);
    assert_bits(&a, &l0, "identity pair lane 0");
    assert_bits(&b, &l1, "identity pair lane 1");
}
