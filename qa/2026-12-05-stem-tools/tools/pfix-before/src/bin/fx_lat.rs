//! Fix 4, fe52dda "the latency is told when the audio has it". Noise through the EQ (flat), in real time (10.7 ms per block of
//! 512); a write at block 100 that moves the latency; per block the latency the EQ (or the stem module) tells and the delay the audio
//! has (the lag at which the output is the input, exactly, over that block; "mixed" when no lag fits, as in a crossfade).
//! Crate alone: Linear Phase quality Medium to Maximum and Maximum to Low, Linear Phase to Zero Latency and back.
//! Stem module (no model: the output is the input delayed by the module's latency): PrecisionEQ on, the same quality writes.
//!
//!   fx_lat
use std::time::Duration;

use eq_parametric::ParametricEq;
use olm_api::Module;
use pfix::*;
use stem_master::StemMaster;

fn lag_of(inp: &[f32], out: &[f32], from: usize, to: usize, max_lag: usize) -> Option<usize> {
    (0..=max_lag.min(from)).find(|&lag| (from..to).all(|t| (out[t] - inp[t - lag]).abs() < 1e-3))
}

/// Run-length lines of (reported, measured) per block from `first` on.
fn summarize(label: &str, write_block: usize, at_write: usize, before: usize, rows: &[(usize, Option<usize>)]) {
    let mut lines: Vec<String> = Vec::new();
    let mut start = 0;
    for b in 0..=rows.len() {
        if b == rows.len() || rows[b] != rows[start] {
            let (rep, meas) = rows[start];
            lines.push(format!("blocks {}..{}: told {rep}, audio {}", start + write_block - 1, b - 1 + write_block - 1, meas.map_or("mixed".to_owned(), |m| m.to_string())));
            start = b;
        }
    }
    let first_told = rows.iter().position(|r| r.0 != before).map(|b| b + 1);
    let first_audio = rows.iter().position(|r| r.1 != Some(before)).map(|b| b + 1);
    let wrong: usize = rows.iter().filter(|r| r.1.is_some_and(|m| m != r.0)).count();
    let mixed = rows.iter().filter(|r| r.1.is_none()).count();
    println!("   {label}: told at once after the write {at_write} (before {before}); the figure moves {:?} blocks after the write, the audio {:?}; blocks told wrong while the audio had one delay: {wrong}; mixed (crossfade) blocks: {mixed}", first_told, first_audio);
    for l in lines.iter().take(8) {
        println!("        {l}");
    }
}

fn run_crate(label: &str, mode: f32, quality: f32, write: &dyn Fn(&mut ParametricEq)) {
    let rate = 48_000.0f32;
    let mut e = eq_new(rate);
    eq_set(&mut e, "processingMode", mode);
    eq_set(&mut e, "linearPhaseQuality", quality);
    eq_settle(&mut e, rate, 1.0);
    let before = e.latency();
    let mut noise = Noise(7);
    let (mut inp, mut out) = (Vec::new(), Vec::new());
    let mut rows = Vec::new();
    let write_block = 100;
    let mut at_write = before;
    for b in 0..write_block + 120 {
        if b == write_block {
            write(&mut e);
            at_write = e.latency();
        }
        let (mut l, mut r): (Vec<f32>, Vec<f32>) = ((0..BLOCK).map(|_| 0.25 * noise.next()).collect(), (0..BLOCK).map(|_| 0.25 * noise.next()).collect());
        inp.extend_from_slice(&l);
        e.process(&mut l, &mut r);
        out.extend_from_slice(&l);
        if b >= write_block {
            rows.push((e.latency(), lag_of(&inp, &out, b * BLOCK, (b + 1) * BLOCK, 20_000)));
        }
        std::thread::sleep(Duration::from_micros(10_667));
    }
    summarize(label, write_block, at_write, before, &rows);
}

fn run_module(label: &str, quality: f32, to: f32) {
    let rate = 48_000.0f32;
    let mut m = StemMaster::default();
    m.prepare(rate, BLOCK);
    let at = |m: &StemMaster, id: &str| m.params().iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no {id}"));
    let (on, q) = (at(&m, "peqOn"), at(&m, "peqLinearPhaseQuality"));
    m.set_param(q, quality);
    m.set_param(on, 1.0);
    let mut noise = Noise(11);
    let (mut inp, mut out) = (Vec::new(), Vec::new());
    let mut pos = 0usize;
    let mut step = |m: &mut StemMaster, inp: &mut Vec<f32>, out: &mut Vec<f32>| {
        let (mut l, mut r): (Vec<f32>, Vec<f32>) = ((0..BLOCK).map(|_| 0.25 * noise.next()).collect(), (0..BLOCK).map(|_| 0.25 * noise.next()).collect());
        inp.extend_from_slice(&l);
        m.set_transport(true, pos as i64);
        m.process(&mut l, &mut r);
        pos += BLOCK;
        out.extend_from_slice(&l);
        std::thread::sleep(Duration::from_micros(10_667));
    };
    // a second and a half for the filter, the chain and the module to be settled
    for _ in 0..140 {
        step(&mut m, &mut inp, &mut out);
    }
    let before = m.latency();
    let write_block = 140;
    let mut rows = Vec::new();
    let mut at_write = before;
    for b in write_block..write_block + 160 {
        if b == write_block {
            m.set_param(q, to);
            at_write = m.latency();
        }
        step(&mut m, &mut inp, &mut out);
        rows.push((m.latency(), lag_of(&inp, &out, b * BLOCK, (b + 1) * BLOCK, 20_000)));
    }
    summarize(label, 1, at_write, before, &rows);
}

fn main() {
    println!("== crate alone, flat, noise in real time; the write at block 0 of each list");
    run_crate("quality Medium -> Maximum (Linear Phase)", 1.0, 1.0, &|e| eq_set(e, "linearPhaseQuality", 3.0));
    run_crate("quality Maximum -> Low (Linear Phase)", 1.0, 3.0, &|e| eq_set(e, "linearPhaseQuality", 0.0));
    run_crate("quality Low -> High (Linear Phase)", 1.0, 0.0, &|e| eq_set(e, "linearPhaseQuality", 2.0));
    run_crate("mode Linear Phase -> Zero Latency", 1.0, 1.0, &|e| eq_set(e, "processingMode", 0.0));
    run_crate("mode Zero Latency -> Linear Phase (Medium)", 0.0, 1.0, &|e| eq_set(e, "processingMode", 1.0));
    run_crate("mode Linear Phase -> Analog (Medium)", 1.0, 1.0, &|e| eq_set(e, "processingMode", 2.0));
    println!("\n== the stem module (no model), PrecisionEQ on the vocals, flat: the whole output against the input");
    run_module("quality Medium -> Maximum", 1.0, 3.0);
    run_module("quality Maximum -> Low", 3.0, 0.0);
}
