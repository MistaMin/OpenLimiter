//! The reverb engine's own tail: a second of noise into the plate as the send sets it, then
//! silence. `cargo run --release --example verbtail`
use sp9ce_engine::{Engine, Mode, ParamId};

fn main() {
    let rate = 48_000.0f32;
    let mut engine = Engine::new(Mode::Plate);
    engine.load_defaults(Mode::Plate);
    for (id, value) in [(ParamId::Mix, 1.0), (ParamId::Predelay, 0.04), (ParamId::ReverbTime, 1.4), (ParamId::HfDamp, 6000.0), (ParamId::Width, 1.0)] {
        engine.set_param(id, value);
    }
    engine.activate(rate);
    engine.reset();
    let mut seed = 1u32;
    let (mut silent_out, mut peak_fresh) = ([0.0f32; 512], 0.0f32);
    let (zeros, mut other) = ([0.0f32; 512], [0.0f32; 512]);
    for _ in 0..200 {
        engine.process(&zeros, &zeros, &mut silent_out, &mut other);
        peak_fresh = silent_out.iter().chain(&other).fold(peak_fresh, |a, v| a.max(v.abs()));
    }
    println!("fresh, silence in for 2 s: largest output {peak_fresh:e}");
    let mut level = Vec::new();
    for block in 0..(30.0 * rate) as usize / 512 {
        let input: [f32; 512] = std::array::from_fn(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if block < 94 { ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * 0.1 } else { 0.0 }
        });
        let (mut l, mut r) = ([0.0f32; 512], [0.0f32; 512]);
        engine.process(&input, &input, &mut l, &mut r);
        level.push(l.iter().chain(&r).map(|v| f64::from(*v).powi(2)).sum::<f64>() / 1024.0);
    }
    let db = |from: usize, to: usize| 10.0 * (level[from..to].iter().sum::<f64>() / (to - from) as f64 + 1e-60).log10();
    let second = (rate / 512.0) as usize;
    println!("while the noise plays: {:.1} dBFS", db(40, 94));
    for s in [1, 2, 3, 4, 5, 6, 8, 10, 15, 20, 28] {
        println!("  {s:2} s after it stops: {:.1} dBFS", db(94 + s * second, 94 + s * second + second / 2));
    }
}
