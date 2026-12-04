//! Cost of the two crossovers, ns per stereo sample frame: `cargo run --release --example xover_bench`.
//! The Linkwitz-Riley figure is `Crossover::split_block`, which also runs the phase-reference chain
//! the module itself skips; the module rows are `Multiband::process` with every section off.
use multiband::crossover::{Crossover, Slope, MAX_BANDS};
use multiband::linear::LinearCrossover;
use multiband::{Multiband, PARAMS, P_BAND_COUNT, P_XOVER_SLOPE};
use olm_api::Module;
use std::time::Instant;

const BLOCK: usize = 512;

/// The fastest of five passes over four seconds of noise, in ns per frame.
fn time(rate: f32, mut pass: impl FnMut(&[f32], &[f32])) -> f64 {
    let n = (4.0 * rate) as usize / BLOCK * BLOCK;
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let noise: Vec<f32> = (0..n)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as f32 / (1u64 << 24) as f32 - 0.5
        })
        .collect();
    (0..5)
        .map(|_| {
            let start = Instant::now();
            noise.chunks(BLOCK).for_each(|block| pass(block, block));
            start.elapsed().as_nanos() as f64 / n as f64
        })
        .fold(f64::INFINITY, f64::min)
}

fn main() {
    let bands = || -> [Vec<f32>; MAX_BANDS] { std::array::from_fn(|_| vec![0.0; BLOCK]) };
    println!("rate, bands, slope: Linkwitz-Riley | linear phase (latency) || module LR | module linear phase   [ns per stereo frame]");
    for rate in [48_000.0f32, 96_000.0] {
        for (count, slope, label) in [(2, Slope::Db24, "24 dB"), (4, Slope::Db24, "24 dB"), (6, Slope::Db24, "24 dB"), (6, Slope::Db48, "48 dB")] {
            let (mut out_l, mut out_r, mut ref_l, mut ref_r) = (bands(), bands(), vec![0.0; BLOCK], vec![0.0; BLOCK]);
            let mut iir = Crossover::default();
            iir.prepare(rate);
            iir.set_topology(count, slope);
            let a = time(rate, |l, r| iir.split_block(l, r, &mut out_l, &mut out_r, &mut ref_l, &mut ref_r));
            let mut fir = LinearCrossover::default();
            fir.prepare(rate);
            fir.set_topology(count, slope);
            let b = time(rate, |l, r| fir.split_block(l, r, &mut out_l, &mut out_r));
            let mut module = [0.0f64; 2];
            for (linear, ns) in [false, true].into_iter().zip(&mut module) {
                let mut m = Multiband::default();
                m.set_linear_phase(linear);
                m.set_param(P_BAND_COUNT, (count - 1) as f32);
                m.set_param(P_XOVER_SLOPE, slope as u8 as f32);
                for (index, _) in PARAMS.iter().enumerate().filter(|(_, desc)| desc.id.ends_with(".on")) {
                    m.set_param(index, 0.0);
                }
                m.prepare(rate, BLOCK);
                let (mut x, mut y) = (vec![0.0; BLOCK], vec![0.0; BLOCK]);
                *ns = time(rate, |l, r| {
                    x.copy_from_slice(l);
                    y.copy_from_slice(r);
                    m.process(&mut x, &mut y);
                });
            }
            println!("{rate} Hz, {count} bands, {label}: {a:6.1} | {b:6.1} ({} samples) || {:6.1} | {:6.1}", fir.latency(), module[0], module[1]);
        }
    }
}
