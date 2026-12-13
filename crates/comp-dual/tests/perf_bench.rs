//! Speed table: microseconds per block, cycles and instructions per stereo sample of the idle
//! (default) and the heavy preset on the programme signal, at 48 kHz (blocks of 64 and 512) and
//! 96 kHz (512). Ignored by default; run with
//! `cargo test --release --test perf_bench -- --ignored --nocapture`.

mod perf_common;
use comp_dual::CompDual;
use perf_common::*;

#[test]
#[ignore]
fn speed_table() {
    perf_common::speed_table::<CompDual>("comp-dual", &[("idle", Vec::new(), 1.0), ("heavy", heavy(), 1.0)]);
}

/// What each building block costs on its own, per call as the module makes it (cycles and
/// instructions): `cargo test --release --test perf_bench -- --ignored --nocapture stage_table`.
#[test]
#[ignore]
fn stage_table() {
    use comp_dual::dmath;
    use comp_dual::parts::{Delay, Follower, Limiter, SlideMax, Splitter, Timing, TruePeak, CHUNK, OVERSAMPLE};
    use std::hint::black_box;
    const N: usize = 1 << 16;
    let x = programme(48_000.0, N, 0x2545_f491, 1.0);
    let y = programme(48_000.0, N, 0x1b87_3593, 1.0);
    let mut text = String::from("stage | cycles | instructions\n");
    print!("{text}");

    let mut tp = TruePeak::new();
    let (mut d, mut mags) = ([0.0f32; CHUNK], [[0.0f32; OVERSAMPLE]; CHUNK]);
    stage(&mut text, "detector reconstruction, 3 phases x 16 taps (per sample, one channel)", N as f64, || {
        for c in x.chunks(CHUNK) {
            tp.block(c, &mut d[..c.len()], Some(&mut mags[..c.len()]));
        }
        black_box(&mags);
    });
    for (name, window) in [("sliding maximum, window 1 (per push)", 1usize), ("sliding maximum, window 958 (per push)", 958)] {
        let mut sm = SlideMax::default();
        sm.alloc(4096);
        stage(&mut text, name, N as f64, || {
            let mut s = 0.0f32;
            for v in &x {
                s += sm.push(v.abs(), window);
            }
            black_box(s);
        });
    }
    let t = Timing { attack: 0.01, average: 0.02, fast: 0.999, slow: 0.9999, hold: 0, switch: 2.03 };
    let mut fol = Follower::default();
    stage(&mut text, "follower (per step)", N as f64, || {
        let mut s = 0.0;
        for v in &x {
            s += fol.step(v.abs() as f64, &t);
        }
        black_box(s);
    });
    for (name, true_peak) in [("limiter, sample peak (per stereo sample)", false), ("limiter, true peak (per stereo sample)", true)] {
        let mut lim = Limiter::default();
        lim.alloc(72, 0.001);
        let (mut a, mut b) = (x.clone(), y.clone());
        stage(&mut text, name, N as f64, || {
            a.copy_from_slice(&x);
            b.copy_from_slice(&y);
            black_box(lim.process_block(&mut a, &mut b, 0.9, true_peak));
        });
    }
    let mut sp = Splitter::default();
    sp.alloc(4096);
    let taps: Vec<f32> = (0..2523).map(|i| ((i * 7919) % 1000) as f32 * 1.0e-6).collect();
    let mut out = [0.0f32; CHUNK];
    stage(&mut text, "band split, 1683 taps (per sample, one channel)", N as f64, || {
        for c in x.chunks(CHUNK) {
            let at = sp.push_block(c);
            sp.fir_block(at, &taps, 1261, 841, &mut out[..c.len()]);
        }
        black_box(&out);
    });
    let mut dl = Delay::default();
    dl.alloc(512);
    stage(&mut text, "delay line (per push)", N as f64, || {
        let mut s = 0.0f32;
        for v in &x {
            s += dl.push(*v, 248);
        }
        black_box(s);
    });
    let lev: Vec<f64> = x.iter().map(|v| (v.abs() as f64).max(1.0e-6)).collect();
    stage(&mut text, "log10, one value", N as f64, || {
        let mut s = 0.0;
        for v in &lev {
            s += dmath::log10(*v);
        }
        black_box(s);
    });
    stage(&mut text, "log10, a pair", (N / 2) as f64, || {
        let mut s = 0.0;
        for v in lev.as_chunks::<2>().0 {
            let l = dmath::log10x2([v[0], v[1]]);
            s += l[0] + l[1];
        }
        black_box(s);
    });
    stage(&mut text, "exp, a pair", (N / 2) as f64, || {
        let mut s = 0.0;
        for v in x.as_chunks::<2>().0 {
            let l = dmath::expx2([v[0] as f64, v[1] as f64]);
            s += l[0] + l[1];
        }
        black_box(s);
    });
    stage_done(&text);
}
