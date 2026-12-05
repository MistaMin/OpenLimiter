//! Does the OpenClip module's gain-reduction meter report reduction on a signal nothing can clip?
//! Noise bursts (250 ms on, 250 ms off) at several peak levels, module defaults, blocks of 512.
use clip_bands::ClipBands;
use olm_api::Module;

fn run(zero_latency: bool, peak_db: f32) {
    let mut m = ClipBands::default();
    m.prepare(48_000.0, 512);
    m.set_zero_latency(zero_latency);
    let amp = 10f32.powf(peak_db / 20.0);
    let mut seed = 1u32;
    let (mut worst, mut over, mut blocks, mut in_peak, mut out_peak) = (0.0f32, 0usize, 0usize, 0.0f32, 0.0f32);
    let mut t = 0usize;
    let (mut in_sq, mut out_sq) = (0.0f64, 0.0f64);
    for _ in 0..(48_000 * 4 / 512) {
        let mut l = [0.0f32; 512];
        for v in l.iter_mut() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let n = (seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
            *v = if (t / 12_000) % 2 == 1 { n * amp } else { 0.0 };
            t += 1;
        }
        let mut r = l;
        in_peak = l.iter().fold(in_peak, |a, v| a.max(v.abs()));
        in_sq += l.iter().map(|v| f64::from(*v * *v)).sum::<f64>();
        m.process(&mut l, &mut r);
        out_sq += l.iter().map(|v| f64::from(*v * *v)).sum::<f64>();
        out_peak = l.iter().fold(out_peak, |a, v| a.max(v.abs()));
        let gr = m.meters().reduction_db;
        worst = worst.max(gr);
        over += usize::from(gr > 1.0);
        blocks += 1;
    }
    let db = |v: f32| 20.0 * v.max(1e-9).log10();
    println!(
        "input peak {:6.1} dBFS, zero latency {:5}, latency {:3}: meter worst {:5.1} dB, {:2} of {} blocks above 1 dB; output peak {:6.1} dBFS; rms out/in {:+.2} dB",
        db(in_peak), zero_latency, m.latency(), worst, over, blocks, db(out_peak), 10.0 * (out_sq / in_sq).log10()
    );
}

fn main() {
    for level in [-30.0, -12.0] {
        run(false, level);
        run(true, level);
    }
}
