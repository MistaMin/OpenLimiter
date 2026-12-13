//! Speed table: microseconds per block, cycles and instructions per stereo sample of the idle
//! (default) and the heavy preset on the programme signal, at 48 kHz (blocks of 64 and 512) and
//! 96 kHz (512). Ignored by default; run with
//! `cargo test --release --test perf_bench -- --ignored --nocapture`.

mod perf_common;
use dyn_deexpand::DeExpander;
use perf_common::*;

#[test]
#[ignore]
fn speed_table() {
    perf_common::speed_table::<DeExpander>("dyn-deexpand", &[("idle", Vec::new(), 1.0), ("heavy", heavy(), 1.0)]);
}

/// What each building block costs on its own, per call as the module makes it (cycles and
/// instructions): `cargo test --release --test perf_bench -- --ignored --nocapture stage_table`.
#[test]
#[ignore]
fn stage_table() {
    use dyn_deexpand::dmath;
    use dyn_deexpand::parts::{Biquad, Delay, Follower, SlideMax};
    use std::hint::black_box;
    const N: usize = 1 << 16;
    let x = programme(48_000.0, N, 0x2545_f491, 1.0);
    let y = programme(48_000.0, N, 0x1b87_3593, 1.0);
    let mut text = String::from("stage | cycles | instructions\n");
    print!("{text}");

    let mut sm = SlideMax::default();
    sm.alloc(484);
    stage(&mut text, "sliding maximum, window 97 (per push)", N as f64, || {
        let mut s = 0.0;
        for v in &x {
            s += sm.push(v.abs() as f64, 97);
        }
        black_box(s);
    });
    let mut fol = Follower::default();
    stage(&mut text, "follower (per step)", N as f64, || {
        let mut s = 0.0;
        for v in &x {
            s += fol.step(v.abs() as f64, 0.02, 0.9997, 0);
        }
        black_box(s);
    });
    let mut bq = Biquad::default();
    bq.design(true, 100.0, 48_000.0, true);
    stage(&mut text, "key filter, both channels (per sample)", N as f64, || {
        let mut s = 0.0;
        for (a, b) in x.iter().zip(&y) {
            let o = bq.run([*a as f64, *b as f64]);
            s += o[0] + o[1];
        }
        black_box(s);
    });
    let mut dl = Delay::default();
    dl.alloc(512);
    stage(&mut text, "delay line (per push)", N as f64, || {
        let mut s = 0.0f32;
        for v in &x {
            s += dl.push(*v, 240);
        }
        black_box(s);
    });
    let lev: Vec<f64> = x.iter().map(|v| (v.abs() as f64).max(1.0e-6)).collect();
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
