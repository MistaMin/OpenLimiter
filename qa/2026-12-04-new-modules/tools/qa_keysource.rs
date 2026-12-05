// QA test used on a copy of the build 2 source: put it in crates/multiband/tests/ of that copy and run
// `cargo test --release --test qa_keysource -- --ignored --nocapture`.
//! Third route for the sweep's remaining dead rows, all "Key Source": with an external key that
//! differs from the input, External must sound different from Internal in every band's every
//! section. (QA copy of the build 2 source only.)
use multiband::Multiband;
use olm_api::Module;

const N: usize = 48_000;

fn noise(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    (*seed >> 8) as f32 / 8_388_608.0 - 1.0
}

/// Broadband noise: loud in the first half of each second's quarter for the input, in the other
/// half for the key, so the two detectors disagree.
fn signal(seed: u32, loud_first: bool) -> Vec<f32> {
    let mut s = seed;
    (0..N).map(|i| noise(&mut s) * if ((i / 6000) % 2 == 0) == loud_first { 0.5 } else { 0.003 }).collect()
}

fn render(settings: &[(usize, f32)], input: &[f32], key: &[f32]) -> Vec<f32> {
    let mut m = Multiband::default();
    for &(i, v) in settings {
        m.set_param(i, v);
    }
    m.prepare(48_000.0, 512);
    let (mut l, mut r) = (input.to_vec(), input.to_vec());
    for k in (0..N).step_by(512) {
        let e = (k + 512).min(N);
        m.process_keyed(&mut l[k..e], &mut r[k..e], &key[k..e], &key[k..e]);
    }
    l
}

#[test]
#[ignore]
fn qa_key_source_acts() {
    let params = Multiband::default().params();
    let at = |id: &str| params.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
    let (input, key) = (signal(11, true), signal(97, false));
    let mut dead = Vec::new();
    for band in 1..=6 {
        for section in ["gate", "comp", "deexp", "decomp"] {
            let source = at(&format!("b{band}.{section}.keySource"));
            let threshold = at(&format!("b{band}.{section}.threshold"));
            let found = [-50.0f32, -40.0, -30.0, -20.0, -12.0].into_iter().find_map(|t| {
                let base = [(at("bandCount"), params[at("bandCount")].max), (at(&format!("b{band}.{section}.on")), 1.0), (threshold, t)];
                let run = |v: f32| render(&[base.as_slice(), &[(source, v)]].concat(), &input, &key);
                let (a, b) = (run(0.0), run(1.0));
                let worst = a.iter().zip(&b).fold(0.0f32, |w, (x, y)| w.max((x - y).abs()));
                (worst > 1e-4).then_some((t, 20.0 * worst.log10()))
            });
            match found {
                Some((t, db)) => println!("b{band}.{section}.keySource acts (threshold {t} dB, difference {db:.1} dBFS)"),
                None => dead.push(format!("b{band}.{section}")),
            }
        }
    }
    println!("sections where Key Source never acts: {dead:?}");
    assert!(dead.is_empty());
}
