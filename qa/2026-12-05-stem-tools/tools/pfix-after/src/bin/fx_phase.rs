//! Fix 3, ce92581 "a Phase on one band no longer changes the phase of the others". Crate alone.
//! Part A: band 1 a +12 dB bell at 1 kHz at Phase 0, band 2 a flat bell (0 dB) at 5 kHz at Phase 0 or +50: the phase of band 1's
//! response (the delay of the centred kernel taken out) at some frequencies, and the magnitude.
//! Part B: writes what a comparison between the two commits needs (`tools/pfix_compare.py`): impulse responses and the
//! real vocals through the EQ, for a few plausible sessions with a Phase on one band, in `OUTDIR`.
//!
//!   fx_phase STEMS_DIR OUTDIR
use olm_api::Module;
use pfix::*;

const RATE: f32 = 48_000.0;
const FREQS: [f64; 9] = [100.0, 200.0, 400.0, 700.0, 1000.0, 1500.0, 2500.0, 5000.0, 10000.0];

struct Band {
    ty: f32,
    freq: f32,
    gain: f32,
    q: f32,
    phase: f32,
}

fn build(mode: usize, quality: f32, bands: &[Band]) -> eq_parametric::ParametricEq {
    let mut e = eq_new(RATE);
    eq_set(&mut e, "processingMode", mode as f32);
    eq_set(&mut e, "linearPhaseQuality", quality);
    for k in 1..=8 {
        eq_set(&mut e, &format!("b{k}On"), 0.0);
    }
    for (i, b) in bands.iter().enumerate() {
        let k = i + 1;
        eq_set(&mut e, &format!("b{k}On"), 1.0);
        for (id, v) in [("Type", b.ty), ("Freq", b.freq), ("Gain", b.gain), ("Q", b.q), ("Phase", b.phase)] {
            eq_set(&mut e, &format!("b{k}{id}"), v);
        }
    }
    eq_settle(&mut e, RATE, 1.0);
    e
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (stems_dir, out_dir) = (&a[1], &a[2]);
    std::fs::create_dir_all(out_dir).expect("dir");
    println!("== A: band 1 (+12 dB bell, 1 kHz, Q 1, Phase 0) with band 2 a flat bell at 5 kHz: phase (degrees, delay out) and magnitude (dB) of the left-to-left response");
    for mode in [1usize, 2, 3] {
        let name = ["", "Linear Phase", "Analog", "Mix"][mode];
        let mut rows: Vec<Vec<(f64, f64)>> = Vec::new();
        for phase2 in [0.0f32, 50.0] {
            let bands = [Band { ty: 0.0, freq: 1000.0, gain: 12.0, q: 1.0, phase: 0.0 }, Band { ty: 0.0, freq: 5000.0, gain: 0.0, q: 1.0, phase: phase2 }];
            let mut e = build(mode, 1.0, &bands);
            let latency = e.latency();
            let ir = eq_ir(&mut e, RATE, 0, 20_000);
            rows.push(FREQS.iter().map(|f| dft(&ir[0], *f, f64::from(RATE), latency)).collect());
        }
        println!("   {name}:");
        println!("      f (Hz)        {}", FREQS.iter().map(|f| format!("{f:8.0}")).collect::<Vec<_>>().join(" "));
        println!("      phase, band 2 at 0   {}", rows[0].iter().map(|x| format!("{:8.1}", x.1)).collect::<Vec<_>>().join(" "));
        println!("      phase, band 2 at +50 {}", rows[1].iter().map(|x| format!("{:8.1}", x.1)).collect::<Vec<_>>().join(" "));
        println!("      phase moved          {}", rows[0].iter().zip(&rows[1]).map(|(x, y)| format!("{:8.1}", y.1 - x.1)).collect::<Vec<_>>().join(" "));
        println!("      magnitude moved (dB) {}", rows[0].iter().zip(&rows[1]).map(|(x, y)| format!("{:8.2}", y.0 - x.0)).collect::<Vec<_>>().join(" "));
    }

    println!("\n== B: impulse responses and the vocals through the EQ for the sessions of the comparison, in {out_dir}");
    let vocals = read_raw(&format!("{stems_dir}/stem-vocals.f32"));
    let b = |ty: f32, freq: f32, gain: f32, q: f32, phase: f32| Band { ty, freq, gain, q, phase };
    let sessions: Vec<(&str, usize, Vec<Band>)> = vec![
        ("neighbour-phase50", 1, vec![b(0.0, 1000.0, 12.0, 1.0, 0.0), b(0.0, 5000.0, 0.0, 1.0, 50.0)]),
        ("neighbour-phase100-on-band1", 1, vec![b(0.0, 1000.0, 12.0, 1.0, 100.0), b(0.0, 5000.0, 0.0, 1.0, 50.0)]),
        ("no-phase", 1, vec![b(0.0, 1000.0, 12.0, 1.0, 0.0), b(0.0, 5000.0, 0.0, 1.0, 0.0)]),
        ("neighbour-phase50-analog", 2, vec![b(0.0, 1000.0, 12.0, 1.0, 0.0), b(0.0, 5000.0, 0.0, 1.0, 50.0)]),
        ("neighbour-phase100-on-band1-analog", 2, vec![b(0.0, 1000.0, 12.0, 1.0, 100.0), b(0.0, 5000.0, 0.0, 1.0, 50.0)]),
        ("S1-highpass80-min-phase", 1, vec![b(3.0, 80.0, 0.0, 0.7, 100.0), b(0.0, 2500.0, 4.0, 1.0, 0.0), b(2.0, 10000.0, 2.0, 0.7, 0.0)]),
        ("S2-highshelf-phase50", 1, vec![b(0.0, 250.0, -4.0, 1.5, 0.0), b(2.0, 8000.0, 3.0, 0.7, 50.0)]),
        ("S3-four-bands-inverse-phase", 1, vec![b(1.0, 100.0, 2.0, 0.7, 0.0), b(0.0, 400.0, -2.0, 1.0, 0.0), b(0.0, 3000.0, 1.5, 1.0, -100.0), b(2.0, 10000.0, 2.0, 0.7, 0.0)]),
        ("S4-mild-phase25", 1, vec![b(0.0, 1000.0, 3.0, 0.7, 0.0), b(0.0, 4000.0, -3.0, 0.7, 25.0)]),
        ("S2-highshelf-phase50-analog", 2, vec![b(0.0, 250.0, -4.0, 1.5, 0.0), b(2.0, 8000.0, 3.0, 0.7, 50.0)]),
        // the advice for the release notes: the same sessions with the Phase of every band that was at 0 set to 100
        ("S1-others-at-100", 1, vec![b(3.0, 80.0, 0.0, 0.7, 100.0), b(0.0, 2500.0, 4.0, 1.0, 100.0), b(2.0, 10000.0, 2.0, 0.7, 100.0)]),
        ("S2-others-at-100", 1, vec![b(0.0, 250.0, -4.0, 1.5, 100.0), b(2.0, 8000.0, 3.0, 0.7, 50.0)]),
        ("S3-others-at-100", 1, vec![b(1.0, 100.0, 2.0, 0.7, 100.0), b(0.0, 400.0, -2.0, 1.0, 100.0), b(0.0, 3000.0, 1.5, 1.0, -100.0), b(2.0, 10000.0, 2.0, 0.7, 100.0)]),
        ("S4-others-at-100", 1, vec![b(0.0, 1000.0, 3.0, 0.7, 100.0), b(0.0, 4000.0, -3.0, 0.7, 25.0)]),
        ("S2-others-at-100-analog", 2, vec![b(0.0, 250.0, -4.0, 1.5, 100.0), b(2.0, 8000.0, 3.0, 0.7, 50.0)]),
        // Mix keeps its behaviour (the commit says): the same sessions in Mix
        ("neighbour-phase50-mix", 3, vec![b(0.0, 1000.0, 12.0, 1.0, 0.0), b(0.0, 5000.0, 0.0, 1.0, 50.0)]),
        ("S2-highshelf-phase50-mix", 3, vec![b(0.0, 250.0, -4.0, 1.5, 0.0), b(2.0, 8000.0, 3.0, 0.7, 50.0)]),
        ("S4-mild-phase25-mix", 3, vec![b(0.0, 1000.0, 3.0, 0.7, 0.0), b(0.0, 4000.0, -3.0, 0.7, 25.0)]),
    ];
    for (name, mode, bands) in &sessions {
        let mut e = build(*mode, 1.0, bands);
        let latency = e.latency();
        let ir = eq_ir(&mut e, RATE, 0, 20_000);
        let mut flat = ir[0].clone();
        flat.extend_from_slice(&ir[1]);
        write_raw(&format!("{out_dir}/ir-{name}.f32"), &flat);
        // the vocals through it, from a settled filter, in blocks of 512
        let n = vocals[0].len();
        let (mut l, mut r) = (vocals[0].clone(), vocals[1].clone());
        for k in (0..n).step_by(BLOCK) {
            let end = (k + BLOCK).min(n);
            e.process(&mut l[k..end], &mut r[k..end]);
        }
        l.extend(r);
        write_raw(&format!("{out_dir}/out-{name}.f32"), &l);
        println!("   {name:40} mode {mode}, latency {latency}: written");
    }
}
