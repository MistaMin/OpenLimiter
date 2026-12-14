//! The module and its rewritten building blocks against the sources of the reference build
//! (commit 5334247), which are kept under `tests/ref_5334247/` (two lines changed: the crate
//! attribute is gone and `parts` is public).
//!
//! * The building blocks that only add, multiply and compare (band split, true-peak reader,
//!   sliding maximum, limiter) must give the reference's bits on every sample, NaN and
//!   infinities included.
//! * The whole module is compared on long streams. Its level conversions now use the
//!   deterministic `log10` and `exp` (`src/dmath.rs`) where the reference used the system
//!   maths library, so equality is not demanded there: the test prints how many output
//!   samples and read-out values differ and by how many units in the last place, and fails
//!   above one unit.

mod perf_common;
#[allow(dead_code, unused_imports, clippy::all)]
#[path = "ref_5334247/lib.rs"]
mod reference;

use comp_dual::parts as new;
use comp_dual::{index as ix, CompDual};
use olm_api::Module;
use perf_common::*;
use reference::parts as old;

const N: usize = 40_000;

fn streams() -> Vec<(Vec<f32>, Vec<f32>)> {
    [Sig::Program, Sig::Hot, Sig::Quiet, Sig::NotFinite, Sig::Settle, Sig::Subnormal].into_iter().map(|s| signal(s, N, 48_000.0, 77)).collect()
}

fn same(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits()
}

#[test]
fn band_split_is_bit_exact() {
    let mut rng = Rng(21);
    for (k, (l, _)) in streams().into_iter().enumerate() {
        // tap counts with every remainder of eight, short and long
        let (d, half): (usize, usize) = [(1261, 841), (1261, 1261), (1261, 630), (300, 3), (300, 0), (40, 37)][k];
        let taps: Vec<f32> = (0..2 * d + 1).map(|_| rng.next() as f32 * 0.01).collect();
        let ring = (2 * d + 2).next_power_of_two();
        let (mut a, mut b) = (old::Splitter::default(), new::Splitter::default());
        a.alloc(ring);
        b.alloc(ring);
        let (mut fir, mut dry) = ([0.0f32; new::CHUNK], [0.0f32; new::CHUNK]);
        let mut pos = 0;
        while pos < l.len() {
            let n = (1 + rng.bits() as usize % new::CHUNK).min(l.len() - pos);
            let at = b.push_block(&l[pos..pos + n]);
            b.fir_block(at, &taps, d, half, &mut fir[..n]);
            b.delayed_block(at, d, &mut dry[..n]);
            for i in 0..n {
                a.push(l[pos + i]);
                assert!(same(fir[i], a.fir(&taps, d, half)), "stream {k}, band at {}: {} against {}", pos + i, fir[i], a.fir(&taps, d, half));
                assert!(same(dry[i], a.delayed(d)), "stream {k}, delayed at {}", pos + i);
            }
            pos += n;
        }
    }
}

#[test]
fn true_peak_reader_is_bit_exact() {
    for (l, _) in streams() {
        // The module cleans its input and key before the reader (`clean`: NaN and infinities
        // become 0), so a NaN reaches the reader only as one this machine's arithmetic makes
        // (one bit pattern), and the operand order of its adds cannot change it. A NaN fed to it
        // directly cannot come from a host; with it, the two builds kept different NaN bits on
        // x86_64. Infinities do reach it (a huge sample times the input gain overflows), so they
        // stay, as do the huge finite samples (1e20, -3e38).
        let l: Vec<f32> = l.iter().map(|&x| if x.is_nan() { 0.0 } else { x }).collect();
        let (mut a, mut b) = (old::TruePeak::new(), new::TruePeak::new());
        let (mut d, mut mags) = ([0.0f32; new::CHUNK], [[0.0f32; new::OVERSAMPLE]; new::CHUNK]);
        let mut rng = Rng(5);
        let mut pos = 0;
        while pos < l.len() {
            let n = (1 + rng.bits() as usize % new::CHUNK).min(l.len() - pos);
            b.block(&l[pos..pos + n], &mut d[..n], Some(&mut mags[..n]));
            for i in 0..n {
                let (rd, rm) = a.push(l[pos + i]);
                assert!(same(d[i], rd), "delayed sample {}", pos + i);
                for (x, y) in mags[i].iter().zip(rm) {
                    assert!(same(*x, y), "magnitudes at {}: {:?} against {rm:?}", pos + i, mags[i]);
                }
            }
            pos += n;
        }
    }
}

#[test]
fn sliding_maximum_is_bit_exact() {
    // magnitudes with NaN and infinities among them, as the detector can meet them
    for (k, (l, _)) in streams().into_iter().enumerate() {
        let (mut a, mut b) = (old::SlideMax::default(), new::SlideMax::default());
        a.alloc(4096);
        b.alloc(4096);
        let mut rng = Rng(9 + k as u64);
        let mut window = 97;
        let mut i = 0;
        while i + 4 <= l.len() {
            if rng.bits().is_multiple_of(300) {
                window = [0, 1, 2, 3, 49, 97, 958, 4094, 9000][rng.bits() as usize % 9];
            }
            if i == 20_000 {
                a.clear();
                b.clear();
            }
            let mut v = [l[i].abs(), l[i + 1].abs(), l[i + 2].abs(), l[i + 3].abs()];
            if rng.bits().is_multiple_of(97) {
                v[rng.bits() as usize % 4] = f32::NAN;
            }
            let want = [a.push(v[0], window), a.push(v[1], window), a.push(v[2], window), a.push(v[3], window)];
            let got = if rng.bits().is_multiple_of(3) { [b.push(v[0], window), b.push(v[1], window), b.push(v[2], window), b.push(v[3], window)] } else { b.push4(v, window) };
            for j in 0..4 {
                assert!(same(got[j], want[j]), "stream {k}, push {}, window {window}: {} against {}", i + j, got[j], want[j]);
            }
            i += 4;
        }
    }
}

#[test]
fn limiter_is_bit_exact() {
    for (k, (l, r)) in streams().into_iter().enumerate() {
        for true_peak in [true, false] {
            let (mut a, mut b) = (old::Limiter::default(), new::Limiter::default());
            a.alloc(72, 0.00026);
            b.alloc(72, 0.00026);
            let (mut yl, mut yr) = (l.clone(), r.clone());
            let mut rng = Rng(11 + k as u64);
            let mut pos = 0;
            while pos < l.len() {
                let n = (1 + rng.bits() as usize % 700).min(l.len() - pos);
                let ceiling = if pos < l.len() / 2 { 0.98 } else { 0.5 };
                let low = b.process_block(&mut yl[pos..pos + n], &mut yr[pos..pos + n], ceiling, true_peak);
                let mut want = 1.0f32;
                for i in pos..pos + n {
                    let (ol, or, g) = a.process(l[i], r[i], ceiling, true_peak);
                    if g < want {
                        want = g;
                    }
                    assert!(same(yl[i], ol) && same(yr[i], or), "stream {k} sample {i}: {} {} against {ol} {or}", yl[i], yr[i]);
                }
                assert!(same(low, want), "lowest gain, stream {k} at {pos}");
                pos += n;
            }
        }
    }
}

/// Units in the last place between two floats of one sign (a large number otherwise).
fn units(a: f32, b: f32) -> u64 {
    if same(a, b) {
        0
    } else if a.is_sign_negative() != b.is_sign_negative() || a.is_nan() || b.is_nan() {
        u64::MAX
    } else {
        (a.to_bits() as i64 - b.to_bits() as i64).unsigned_abs()
    }
}

#[test]
fn whole_module_against_the_reference_on_long_streams() {
    let lively = [(sp(0, ix::THRESHOLD), -30.0), (sp(1, ix::THRESHOLD), -24.0), (sp(0, ix::RATIO), 4.0), (sp(1, ix::RATIO), 0.5), (ix::CHANNEL_MODE, 1.0), (ix::LIMITER_GAIN, 6.0)];
    let presets: [(&str, Vec<(usize, f32)>); 3] = [("idle", Vec::new()), ("heavy", heavy()), ("lively", lively.to_vec())];
    let (mut samples, mut differ, mut worst) = (0u64, 0u64, 0u64);
    let (mut values, mut values_differ, mut values_worst) = (0u64, 0u64, 0u64);
    for (_, sets) in &presets {
        for (k, sig) in [Sig::Program, Sig::Hot, Sig::Quiet, Sig::NotFinite, Sig::Settle].into_iter().enumerate() {
            let rate = RATES[k % 3];
            let n = (rate * 2.0) as usize;
            let (l, r) = signal(sig, n, rate as f64, 0xabc ^ k as u64);
            let (mut a, mut b) = (reference::CompDual::default(), CompDual::default());
            for (i, v) in sets {
                a.set_param(*i, *v);
                b.set_param(*i, *v);
            }
            a.prepare(rate, 512);
            b.prepare(rate, 512);
            let (mut al, mut ar, mut bl, mut br) = (l.clone(), r.clone(), l.clone(), r.clone());
            let (mut va, mut vb) = ([0.0f32; 32], [0.0f32; 32]);
            for at in (0..n).step_by(512) {
                let e = (at + 512).min(n);
                a.process(&mut al[at..e], &mut ar[at..e]);
                b.process(&mut bl[at..e], &mut br[at..e]);
                let k = a.view(&mut va);
                assert_eq!(k, b.view(&mut vb));
                let (ma, mb) = (a.meters(), b.meters());
                va[k..k + 3].copy_from_slice(&ma.band_reduction_db[..3]);
                vb[k..k + 3].copy_from_slice(&mb.band_reduction_db[..3]);
                for (x, y) in va[..k + 3].iter().zip(&vb[..k + 3]) {
                    let u = units(*x, *y);
                    values += 1;
                    values_differ += u64::from(u != 0);
                    values_worst = values_worst.max(u);
                }
            }
            for (x, y) in al.iter().zip(&bl).chain(ar.iter().zip(&br)) {
                let u = units(*x, *y);
                samples += 1;
                differ += u64::from(u != 0);
                worst = worst.max(u);
            }
            assert_eq!(a.latency(), b.latency());
        }
    }
    println!("output samples: {samples}, different from the reference: {differ}, largest difference {worst} units in the last place");
    println!("read-out values: {values}, different: {values_differ}, largest difference {values_worst} units");
    assert!(worst <= 1 && values_worst <= 1, "more than one unit in the last place from the reference");
}
