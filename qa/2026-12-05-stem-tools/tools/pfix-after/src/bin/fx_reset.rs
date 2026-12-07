//! Fix 1, 06eae77 "no audio is lost after a reset in the modes with a latency". The EQ flat in Linear Phase at each
//! quality, noise through it, a reset, more noise: after the reset and the latency the output must be the input,
//! delayed. Counted: the samples where it is not (a hole), where the first and the last are, and whether two
//! trials of the same case are bit equal (a bounce twice). Crate alone, as fast as the machine goes (an offline
//! bounce) and in real time (10.7 ms of waiting per block of 512), then the whole stem module on the real vocals.
//!
//!   fx_reset IN.wav MODEL.onnx
use std::time::Duration;

use eq_parametric::ParametricEq;
use olm_api::Module;
use pfix::*;
use stem_master::StemMaster;

struct Trial {
    holes: usize,
    first: Option<usize>,
    last: Option<usize>,
    latency: usize,
    bits: Vec<f32>,
}

fn trial(rate: f32, quality: f32, realtime: bool, seed: u32) -> Trial {
    let mut e: ParametricEq = eq_new(rate);
    eq_set(&mut e, "processingMode", 1.0);
    eq_set(&mut e, "linearPhaseQuality", quality);
    eq_settle(&mut e, rate, 1.0);
    let mut noise = Noise(seed);
    let wait = |on: bool| {
        if on {
            std::thread::sleep(Duration::from_micros(10_667));
        }
    };
    for _ in 0..rate as usize / BLOCK {
        let (mut l, mut r): (Vec<f32>, Vec<f32>) = ((0..BLOCK).map(|_| 0.25 * noise.next()).collect(), (0..BLOCK).map(|_| 0.25 * noise.next()).collect());
        e.process(&mut l, &mut r);
        wait(realtime);
    }
    e.reset();
    let blocks = 3 * rate as usize / BLOCK;
    let (mut in_l, mut in_r, mut out_l, mut out_r) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for _ in 0..blocks {
        let (mut l, mut r): (Vec<f32>, Vec<f32>) = ((0..BLOCK).map(|_| 0.25 * noise.next()).collect(), (0..BLOCK).map(|_| 0.25 * noise.next()).collect());
        in_l.extend_from_slice(&l);
        in_r.extend_from_slice(&r);
        e.process(&mut l, &mut r);
        out_l.extend_from_slice(&l);
        out_r.extend_from_slice(&r);
        wait(realtime);
    }
    let latency = e.latency();
    let bad: Vec<usize> = (latency..in_l.len()).filter(|&t| (out_l[t] - in_l[t - latency]).abs() > 1e-4 || (out_r[t] - in_r[t - latency]).abs() > 1e-4).collect();
    out_l.extend(out_r);
    Trial { holes: bad.len(), first: bad.first().map(|t| t - latency), last: bad.last().map(|t| t - latency), latency, bits: out_l }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let rate = 48_000.0f32;
    println!("== crate alone, Linear Phase, flat: noise, a reset, noise; holes = samples after the reset and the latency that are not the delayed input");
    for (label, realtime, trials) in [("as fast as it goes (an offline bounce)", false, 4usize), ("in real time", true, 3)] {
        println!("-- {label}");
        for (qi, q) in ["Low", "Medium", "High", "Maximum"].iter().enumerate() {
            let runs: Vec<Trial> = (0..trials).map(|_| trial(rate, qi as f32, realtime, 0x1234_5678)).collect();
            let same = runs.iter().all(|t| t.bits == runs[0].bits);
            let apart = runs.iter().skip(1).map(|t| t.bits.iter().zip(&runs[0].bits).fold(0.0f32, |w, (a, b)| w.max((a - b).abs()))).fold(0.0f32, f32::max);
            let line: Vec<String> = runs.iter().map(|t| format!("{} holes (first {:?}, last {:?})", t.holes, t.first, t.last)).collect();
            println!("   {q:8} (latency {:5}): {}; all {trials} trials bit equal: {same} (largest difference between trials {:.1} dBFS)", runs[0].latency, line.join(" | "), db(apart));
        }
    }

    println!("\n== the stem module, the real vocals: PrecisionEQ on the vocals, flat, vocals alone; reset, then a pass at once; against the vocals with the tool off, aligned by the reported latency, from 0.1 s");
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[2]);
    let n = rig.len();
    let mut off_v = rig.defaults.clone();
    off_v[rig.at("vocalsSolo")] = 1.0;
    let off = rig.render(&off_v);
    let mut on_v = off_v.clone();
    on_v[rig.at("peqOn")] = 1.0;
    for (label, pause_ms) in [("a pass right after the reset (an offline bounce)", 0u64), ("a pass 1.5 s after the reset", 1500)] {
        rig.apply(&on_v);
        let mut outs: Vec<Audio> = Vec::new();
        for _ in 0..4 {
            rig.m.reset();
            std::thread::sleep(Duration::from_millis(pause_ms));
            let data = rig.pass();
            outs.push(Audio { latency: rig.m.latency(), data });
        }
        let same = outs.iter().all(|o| o.data == outs[0].data);
        let apart = outs.iter().skip(1).map(|o| rig.diff(o, &outs[0], 4800)).fold(0.0f32, f32::max);
        let line: Vec<String> = outs
            .iter()
            .map(|o| {
                let len = n - o.latency;
                let bad: Vec<usize> = (4800..len).filter(|&i| (0..2).any(|c| (o.data[c * n + i + o.latency] - off.data[c * n + i]).abs() > 1e-4)).collect();
                format!("{} samples off (first {:?}, last {:?}), largest {:.1} dBFS", bad.len(), bad.first(), bad.last(), db(rig.diff(o, &off, 4800)))
            })
            .collect();
        println!("   {label}: latency {}; four passes: {}; bit equal to each other: {same} (largest difference between the passes {:.1} dBFS)", outs[0].latency, line.join(" | "), db(apart));
    }
}
