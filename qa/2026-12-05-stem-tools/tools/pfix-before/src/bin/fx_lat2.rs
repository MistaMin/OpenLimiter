//! Fix 4, fe52dda "the latency is told when the audio has it", at the resolution of 32 samples (the fix is about the
//! 5 ms of the EQ's own fade, which blocks of 512 hide). Noise through the flat EQ in real time, a write that moves the
//! latency at a block boundary; per block of 32 samples the latency the EQ (or the stem module) tells, and which delay
//! the audio has: the old one (the old output, perhaps fading: a normalised correlation of 0.999 or more at the old lag), the
//! new one, silent (the fade between), or mixed (the kernels crossfading). "Told ahead" = told the new figure while the audio is
//! still at the old delay; "told behind" = still the old figure while the audio has the new delay.
//!
//!   fx_lat2
use std::time::Duration;

use eq_parametric::ParametricEq;
use olm_api::Module;
use pfix::*;
use stem_master::StemMaster;

const SMALL: usize = 32;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Audio_ {
    Old,
    New,
    Silent,
    Mixed,
}

fn corr(inp: &[f32], out: &[f32], t0: usize, t1: usize, lag: usize) -> f64 {
    let (mut ab, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
    for t in t0..t1 {
        let (a, b) = (f64::from(out[t]), if t >= lag { f64::from(inp[t - lag]) } else { 0.0 });
        ab += a * b;
        aa += a * a;
        bb += b * b;
    }
    ab / (aa * bb).sqrt().max(1e-30)
}

fn class(inp: &[f32], out: &[f32], t0: usize, t1: usize, old: usize, new: usize) -> Audio_ {
    let rms = ((t0..t1).map(|t| f64::from(out[t]).powi(2)).sum::<f64>() / (t1 - t0) as f64).sqrt();
    if rms < 1e-3 {
        return Audio_::Silent;
    }
    let (co, cn) = (corr(inp, out, t0, t1, old), corr(inp, out, t0, t1, new));
    // the delay is the one whose lag fits (a gain that moves during a fade lowers the correlation a little)
    if co > 0.9 && cn.abs() < 0.3 {
        Audio_::Old
    } else if cn > 0.9 && co.abs() < 0.3 {
        Audio_::New
    } else {
        Audio_::Mixed
    }
}

struct Timeline {
    told: Vec<usize>,
    audio: Vec<Audio_>,
}

fn report(label: &str, old: usize, new: usize, at_write: usize, t: &Timeline) {
    let n = t.told.len();
    let told_ahead = (0..n).filter(|&i| t.told[i] == new && t.audio[i] == Audio_::Old).count() * SMALL;
    let told_behind = (0..n).filter(|&i| t.told[i] == old && t.audio[i] == Audio_::New).count() * SMALL;
    let first_told = t.told.iter().position(|v| *v != old).map(|i| i * SMALL);
    let first_not_old = t.audio.iter().position(|a| *a != Audio_::Old).map(|i| i * SMALL);
    let first_new = t.audio.iter().position(|a| *a == Audio_::New).map(|i| i * SMALL);
    let silent = t.audio.iter().filter(|a| **a == Audio_::Silent).count() * SMALL;
    let mixed = t.audio.iter().filter(|a| **a == Audio_::Mixed).count() * SMALL;
    println!("   {label}: latency {old} -> {new}; told {at_write} at once after the write; the figure moves {first_told:?} samples after it, the audio leaves the old delay {first_not_old:?} and has the new one {first_new:?};");
    println!("        told ahead of the audio for {told_ahead} samples, told behind it for {told_behind}; silent {silent} samples, mixed {mixed}");
}

fn run_crate(label: &str, mode: f32, quality: f32, old: usize, new: usize, write: &dyn Fn(&mut ParametricEq)) {
    let rate = 48_000.0f32;
    let mut e = eq_new(rate);
    eq_set(&mut e, "processingMode", mode);
    eq_set(&mut e, "linearPhaseQuality", quality);
    eq_settle(&mut e, rate, 1.0);
    let mut noise = Noise(5);
    let (mut inp, mut out) = (Vec::new(), Vec::new());
    let write_at = 80 * BLOCK;
    let total = write_at + 400 * BLOCK;
    let mut told = Vec::new();
    let mut at_write = 0;
    let mut t = 0;
    while t < total {
        if t == write_at {
            write(&mut e);
            at_write = e.latency();
        }
        let (mut l, mut r): (Vec<f32>, Vec<f32>) = ((0..SMALL).map(|_| 0.25 * noise.next()).collect(), (0..SMALL).map(|_| 0.25 * noise.next()).collect());
        inp.extend_from_slice(&l);
        e.process(&mut l, &mut r);
        out.extend_from_slice(&l);
        if t >= write_at {
            told.push(e.latency());
        }
        t += SMALL;
        if t % BLOCK == 0 {
            std::thread::sleep(Duration::from_micros(10_667));
        }
    }
    let audio: Vec<Audio_> = (0..told.len()).map(|i| class(&inp, &out, write_at + i * SMALL, write_at + (i + 1) * SMALL, old, new)).collect();
    report(label, old, new, at_write, &Timeline { told, audio });
}

fn run_module(label: &str, quality: f32, to: f32, old: usize, new: usize) {
    let rate = 48_000.0f32;
    let mut m = StemMaster::default();
    m.prepare(rate, BLOCK);
    let at = |m: &StemMaster, id: &str| m.params().iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no {id}"));
    let (on, q) = (at(&m, "peqOn"), at(&m, "peqLinearPhaseQuality"));
    m.set_param(q, quality);
    m.set_param(on, 1.0);
    let mut noise = Noise(9);
    let (mut inp, mut out) = (Vec::new(), Vec::new());
    let mut pos = 0usize;
    let write_at = 160 * BLOCK;
    let total = write_at + 400 * BLOCK;
    let mut told = Vec::new();
    let mut at_write = 0;
    let mut t = 0;
    while t < total {
        if t == write_at {
            m.set_param(q, to);
            at_write = m.latency();
        }
        let (mut l, mut r): (Vec<f32>, Vec<f32>) = ((0..SMALL).map(|_| 0.25 * noise.next()).collect(), (0..SMALL).map(|_| 0.25 * noise.next()).collect());
        inp.extend_from_slice(&l);
        m.set_transport(true, pos as i64);
        m.process(&mut l, &mut r);
        pos += SMALL;
        out.extend_from_slice(&l);
        if t >= write_at {
            told.push(m.latency());
        }
        t += SMALL;
        if t % BLOCK == 0 {
            std::thread::sleep(Duration::from_micros(10_667));
        }
    }
    let audio: Vec<Audio_> = (0..told.len()).map(|i| class(&inp, &out, write_at + i * SMALL, write_at + (i + 1) * SMALL, old, new)).collect();
    report(label, old, new, at_write, &Timeline { told, audio });
}

fn main() {
    println!("== crate alone, flat, noise in real time, blocks of {SMALL} samples; times in samples after the write (239 samples are 5 ms at 48 kHz)");
    run_crate("quality Medium -> Maximum (Linear Phase)", 1.0, 1.0, 2048, 8192, &|e| eq_set(e, "linearPhaseQuality", 3.0));
    run_crate("quality Maximum -> Low (Linear Phase)", 1.0, 3.0, 8192, 1024, &|e| eq_set(e, "linearPhaseQuality", 0.0));
    run_crate("quality Low -> High (Linear Phase)", 1.0, 0.0, 1024, 4096, &|e| eq_set(e, "linearPhaseQuality", 2.0));
    run_crate("mode Linear Phase -> Zero Latency", 1.0, 1.0, 2048, 0, &|e| eq_set(e, "processingMode", 0.0));
    run_crate("mode Zero Latency -> Linear Phase (Medium)", 0.0, 1.0, 0, 2048, &|e| eq_set(e, "processingMode", 1.0));
    println!("\n== the stem module (no model), PrecisionEQ on the vocals, flat: the whole output against the input");
    run_module("quality Medium -> Maximum", 1.0, 3.0, 2048, 8192);
    run_module("quality Maximum -> Low", 3.0, 0.0, 8192, 1024);
}
