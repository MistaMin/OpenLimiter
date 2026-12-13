//! Speed table: microseconds per block, cycles and instructions per stereo sample of the idle
//! (default) and the heavy preset on the programme signal, and of both on the same signal 20 dB
//! down, at 48 kHz (blocks of 64 and 512) and 96 kHz (512). Ignored by default; run with
//! `cargo test --release --test perf_bench -- --ignored --nocapture`.

mod perf_common;
use perf_common::*;

#[test]
#[ignore]
fn speed_table() {
    perf_common::speed_table::<Unit>(UNIT, &rows());
}

/// The cost of each stage by difference: rows that add one stage at a time.
#[test]
#[ignore]
fn stage_table() {
    perf_common::speed_table::<Unit>(UNIT, &stages());
}

/// The spread of the cost per block of the heavy preset, link 100 (the two channels part and
/// meet again, and the follower state is copied across when they part) against link 0 (two
/// followers always, nothing copied): median, the 99.9th percentile and the largest block, in
/// microseconds, at 48 and 384 kHz with blocks of 512.
#[test]
#[ignore]
fn worst_block() {
    use olm_api::Module;
    for rate in [48_000.0f32, 384_000.0] {
        for link in [100.0f32, 0.0] {
            let block = 512;
            let n = (rate as usize * 4 / block) * block;
            let src_l = programme(rate, n, 0x2545_f491, 1.0);
            let src_r = programme(rate, n, 0x1b87_3593, 1.0);
            let mut m = Unit::default();
            for (i, v) in heavy().iter().chain([(limiter_modes::P_STEREO_LINK, link)].iter()) {
                m.set_param(*i, *v);
            }
            m.prepare(rate, block);
            let (mut l, mut r) = (src_l.clone(), src_r.clone());
            let mut times: Vec<f64> = Vec::with_capacity(n / block);
            for (a, b) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
                let t = std::time::Instant::now();
                m.process(a, b);
                times.push(t.elapsed().as_secs_f64() * 1e6);
            }
            // the first second warms up
            let mut steady = times[times.len() / 4..].to_vec();
            steady.sort_by(f64::total_cmp);
            let at = |q: f64| steady[((steady.len() - 1) as f64 * q) as usize];
            println!("limiter-modes heavy link {link} {}k/{block}: median {:.2} us, 99.9 % {:.2} us, largest {:.2} us", rate / 1000.0, at(0.5), at(0.999), at(1.0));
        }
    }
}
