//! Process cost of the three states against the Custom, both-switches-off path.
//! Run: cargo run --release --example bench_platforms

use codec_preview::*;
use olm_api::Module;
use std::hint::black_box;
use std::time::Instant;

fn run(platform: f32, level: bool, equal: bool, warm_s: f32, timed_s: f32) -> f64 {
    let mut m = CodecPreview::default();
    m.set_param(P_PLATFORM, platform);
    if level { m.set_param(P_PLATFORM_LEVEL, 1.0); }
    if equal { m.set_param(P_LEVEL_MATCH, 1.0); }
    m.prepare(48_000.0, 257);
    let mut l = [0.0f32; 257];
    let mut r = [0.0f32; 257];
    for i in 0..l.len() {
        let t = i as f32 / 48_000.0;
        l[i] = (std::f32::consts::TAU * 997.0 * t).sin() * 0.1;
        r[i] = l[i];
    }
    let warm = (48_000.0 * warm_s) as usize / 257;
    for _ in 0..warm { m.process(&mut l, &mut r); }
    let blocks = (48_000.0 * timed_s) as usize / 257;
    let start = Instant::now();
    for _ in 0..blocks { m.process(black_box(&mut l), black_box(&mut r)); }
    let ns = start.elapsed().as_nanos() as f64 / (blocks * 257) as f64;
    black_box(&l);
    ns
}

fn main() {
    let custom = run(0.0, false, false, 1.0, 5.0);
    let platform = run(3.0, true, false, 12.0, 5.0); // Spotify Very High, Vorbis 320
    let equal = run(0.0, false, true, 4.0, 5.0);
    println!("Custom, both off: {custom:.2} ns/frame (today's path)");
    println!("Spotify Very High + Platform level: {platform:.2} ns/frame ({:.2}x)", platform / custom);
    println!("Custom + Equal loudness: {equal:.2} ns/frame ({:.2}x)", equal / custom);
}
