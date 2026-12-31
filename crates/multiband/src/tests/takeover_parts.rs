//! Where the block of a Zero Latency write at 384 kHz / 32 spends its time: the early path's
//! `follow`, `apply_topology` and `warm_from`, against a whole write block.
use super::*;

fn setup() -> Vec<(usize, f32)> {
    let top = |p: &ParamDesc| [".on", ".lookahead", "Hold", ".hold"].iter().any(|end| p.id.ends_with(end));
    let mut setup: Vec<(usize, f32)> = PARAMS.iter().enumerate().filter(|(_, p)| top(p)).map(|(i, p)| (i, p.max)).collect();
    setup.extend(PARAMS.iter().enumerate().filter(|(_, p)| p.id.ends_with(".detector")).map(|(i, _)| (i, 1.0)));
    setup.push((P_BAND_COUNT, 5.0));
    setup
}

#[test]
#[ignore = "a measurement"]
fn takeover_parts() {
    const RATE: f32 = 384_000.0;
    const BLOCK: usize = 32;
    for linear in [false, true] {
        let mut m = Multiband::default();
        m.set_linear_phase(linear);
        for (index, value) in setup() {
            m.set_param(index, value);
        }
        m.prepare(RATE, BLOCK);
        let mut seed = 7u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 8) as f32 / 16_777_216.0 - 0.5) * 0.5
        };
        let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
        for _ in 0..(linear::latency_at(RATE) * 3 + 96_000) / BLOCK {
            l.iter_mut().chain(r.iter_mut()).for_each(|v| *v = noise());
            m.process(&mut l, &mut r);
        }
        let mut t = [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        for _ in 0..40 {
            let s = std::time::Instant::now();
            let from = m.leading();
            let (bands, slope) = (m.paths[from].bands_active, m.paths[from].slope_active);
            m.early.follow(&m.paths[from], bands, slope);
            let a = s.elapsed().as_secs_f64() * 1e6;
            m.early.apply_topology(true, bands, slope);
            let b = s.elapsed().as_secs_f64() * 1e6;
            m.early.warm_from(&m.paths[from]);
            let c = s.elapsed().as_secs_f64() * 1e6;
            t[0].push(a);
            t[1].push(b - a);
            t[2].push(c - b);
            l.iter_mut().chain(r.iter_mut()).for_each(|v| *v = noise());
            let s = std::time::Instant::now();
            m.set_param(P_ZERO_LATENCY, 1.0);
            m.process(&mut l, &mut r);
            t[3].push(s.elapsed().as_secs_f64() * 1e6);
            for _ in 0..200 {
                l.iter_mut().chain(r.iter_mut()).for_each(|v| *v = noise());
                m.process(&mut l, &mut r);
            }
            m.set_param(P_ZERO_LATENCY, 0.0);
            let s = std::time::Instant::now();
            for _ in 0..100 {
                l.iter_mut().chain(r.iter_mut()).for_each(|v| *v = noise());
                m.process(&mut l, &mut r);
            }
            t[4].push(s.elapsed().as_secs_f64() * 1e6 / 100.0);
            for _ in 0..3000 {
                l.iter_mut().chain(r.iter_mut()).for_each(|v| *v = noise());
                m.process(&mut l, &mut r);
            }
        }
        for v in &mut t {
            v.sort_by(f64::total_cmp);
        }
        let med = |v: &Vec<f64>| v[v.len() / 2];
        println!(
            "PARTS linear {linear}: follow {:.1} us, apply_topology {:.1} us, warm_from {:.1} us, whole write block {:.1} us, blocks after the write back {:.1} us",
            med(&t[0]),
            med(&t[1]),
            med(&t[2]),
            med(&t[3]),
            med(&t[4])
        );
    }
}

/// After a Zero Latency write the early path takes the heard path's crossover state with its tag,
/// and from then on uses the split the heard path made in the block (one split for both).
#[test]
fn the_early_path_takes_the_heard_paths_split() {
    let mut m = Multiband::default();
    for (index, value) in setup() {
        m.set_param(index, value);
    }
    m.prepare(48_000.0, 64);
    let (mut l, mut r) = (vec![0.25f32; 64], vec![-0.25f32; 64]);
    for _ in 0..50 {
        m.process(&mut l, &mut r);
    }
    m.set_param(P_ZERO_LATENCY, 1.0);
    for _ in 0..3 {
        m.process(&mut l, &mut r);
        assert!(m.early_on);
        assert_eq!(m.early.xo_tag, m.paths[m.leading()].xo_tag);
    }
}
