//! Check 1, the PrecisionEQ's Placement and Pan, which the sweep found dead in 40 random states.
//! Route A: through the module, one strong band (+12 dB, 1 kHz, wide) on the vocal stem alone.
//! Route B: the PrecisionEQ crate alone in Linear Phase on the same stem, waiting for its own
//! kernel_ready() instead of for the clock.
//! Identities that must hold whatever the material: Left = Stereo with Pan -100, Right = Stereo with
//! Pan +100, Mid Side with Pan 0 = Stereo with Pan 0.
//!
//!   h3peq IN.wav MODEL.onnx
use std::time::{Duration, Instant};

use eq_parametric::ParametricEq;
use h3probe::*;
use olm_api::Module;
use stem_master::StemMaster;

const PLACEMENTS: [&str; 6] = ["Stereo", "Mid", "Side", "Left", "Right", "Mid Side"];

fn module_values(rig: &Rig, band: usize, placement: f32, pan: f32, tool_on: bool, extra: &[(String, f32)]) -> Vec<f32> {
    let mut v = rig.defaults.clone();
    v[rig.at("vocalsSolo")] = 1.0;
    v[rig.at("peqOn")] = f32::from(u8::from(tool_on));
    for k in 1..=8 {
        v[rig.at(&format!("peqB{k}On"))] = f32::from(u8::from(k == band));
    }
    for (id, x) in [("Type", 0.0), ("Freq", 1000.0), ("Gain", 12.0), ("Q", 0.5), ("Placement", placement), ("Pan", pan)] {
        v[rig.at(&format!("peqB{band}{id}"))] = x;
    }
    for (id, x) in extra {
        v[rig.at(id)] = *x;
    }
    v
}

/// The crate alone: settled output of the stem with this band.
fn crate_render(stem: &Stereo, rate: f32, band: usize, placement: f32, pan: f32, extra: &[(String, f32)]) -> (usize, Vec<f32>) {
    let mut e = ParametricEq::default();
    e.prepare(rate, BLOCK);
    e.set_offline(true);
    let params = e.params();
    let at = |id: &str| params.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no {id}"));
    e.set_param(at("processingMode"), 1.0);
    for k in 1..=32 {
        e.set_param(at(&format!("b{k}On")), f32::from(u8::from(k == band)));
    }
    for (id, x) in [("Type", 0.0), ("Freq", 1000.0), ("Gain", 12.0), ("Q", 0.5), ("Placement", placement), ("Pan", pan)] {
        e.set_param(at(&format!("b{band}{id}")), x);
    }
    for (id, x) in extra {
        e.set_param(at(&id.replacen("peq", "", 1).replacen('B', "b", 1)), *x);
    }
    let t0 = Instant::now();
    let mut zeros = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
    let mut ready_blocks = 0;
    while ready_blocks < 400 {
        zeros = ([0.0; BLOCK], [0.0; BLOCK]);
        e.process(&mut zeros.0, &mut zeros.1);
        if e.kernel_ready() {
            ready_blocks += 1;
        } else {
            ready_blocks = 0;
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(t0.elapsed() < Duration::from_secs(60), "kernel never ready");
    }
    let n = stem[0].len();
    let (mut l, mut r) = (stem[0].clone(), stem[1].clone());
    for k in (0..n).step_by(BLOCK) {
        let end = (k + BLOCK).min(n);
        e.process(&mut l[k..end], &mut r[k..end]);
    }
    let latency = e.latency();
    l.extend(r);
    (latency, l)
}

fn cdiff(n: usize, a: &(usize, Vec<f32>), b: &(usize, Vec<f32>)) -> f32 {
    let len = n - a.0.max(b.0);
    (0..2).fold(0.0f32, |w, c| (0..len).fold(w, |w, i| w.max((a.1[c * n + i + a.0] - b.1[c * n + i + b.0]).abs())))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[2]);
    let n = rig.len();
    let stem = rig.stem(0);
    let rms = |x: &[f32]| 20.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt().log10();
    println!("vocal stem: left {:.1} dBFS rms, right {:.1} dBFS rms, side/mid {:.1} dB", rms(&stem[0]), rms(&stem[1]),
        rms(&stem[0].iter().zip(&stem[1]).map(|(l, r)| l - r).collect::<Vec<_>>()) - rms(&stem[0].iter().zip(&stem[1]).map(|(l, r)| l + r).collect::<Vec<_>>()));
    println!("peq type {}", rig.params[rig.at("peqB1Type")].id);
    if let olm_api::Kind::Choice(l) = rig.params[rig.at("peqB1Type")].kind {
        println!("type 0 = {}; placements {:?}", l[0], PLACEMENTS);
    }

    let off = rig.render(&module_values(&rig, 1, 0.0, 0.0, false, &[]));
    println!("-- route A, through the module (band 1 {{ Bell 1 kHz +12 dB Q 0.5 }}); levels are the largest sample difference in dBFS");
    let mut all_ok = true;
    for band in 1..=8usize {
        let r = |rig: &mut Rig, pl: f32, pan: f32| rig.render(&module_values(rig, band, pl, pan, true, &[]));
        let stereo_m100 = r(&mut rig, 0.0, -100.0);
        let mid_side_m100 = r(&mut rig, 5.0, -100.0);
        let stereo_p100 = r(&mut rig, 0.0, 100.0);
        let left0 = r(&mut rig, 3.0, 0.0);
        let right0 = r(&mut rig, 4.0, 0.0);
        let stereo0 = r(&mut rig, 0.0, 0.0);
        let ms0 = r(&mut rig, 5.0, 0.0);
        let d = |rig: &Rig, x: &Audio, y: &Audio| db(rig.diff(x, y, 0));
        println!("band {band}: band on vs tool off {:.1}; Placement Stereo vs Mid Side at Pan -100 {:.1}; Pan -100 vs +100 (Stereo) {:.1}", d(&rig, &stereo0, &off), d(&rig, &stereo_m100, &mid_side_m100), d(&rig, &stereo_m100, &stereo_p100));
        println!("        identities: Left vs Stereo Pan -100 {:.1}; Right vs Stereo Pan +100 {:.1}; Mid Side vs Stereo at Pan 0 {:.1}", d(&rig, &left0, &stereo_m100), d(&rig, &right0, &stereo_p100), d(&rig, &ms0, &stereo0));
        all_ok &= rig.differs(&stereo_m100, &mid_side_m100) && rig.differs(&stereo_m100, &stereo_p100) && rig.differs(&stereo0, &off);
        if band == 1 {
            for (pl, name) in PLACEMENTS.iter().enumerate() {
                let x = r(&mut rig, pl as f32, 0.0);
                println!("        Placement {name:8} (Pan 0) vs Stereo: {:.1} dBFS", d(&rig, &x, &stereo0));
            }
        }
    }
    println!("route A: every band's Placement and Pan act with a strong band: {all_ok}");

    println!("-- route B, the PrecisionEQ crate alone in Linear Phase, on the same stem");
    for band in [1usize, 4, 8] {
        let c = |pl: f32, pan: f32| crate_render(&stem, rig.rate, band, pl, pan, &[]);
        let (s_m, ms_m, s_p, l0, r0, s0, ms0) = (c(0.0, -100.0), c(5.0, -100.0), c(0.0, 100.0), c(3.0, 0.0), c(4.0, 0.0), c(0.0, 0.0), c(5.0, 0.0));
        println!("band {band}: Placement Stereo vs Mid Side at Pan -100 {:.1}; Pan -100 vs +100 {:.1}; identities Left/Stereo-100 {:.1}, Right/Stereo+100 {:.1}, MidSide/Stereo at 0 {:.1} dBFS",
            db(cdiff(n, &s_m, &ms_m)), db(cdiff(n, &s_m, &s_p)), db(cdiff(n, &l0, &s_m)), db(cdiff(n, &r0, &s_p)), db(cdiff(n, &ms0, &s0)));
    }

    // The sweep's random states always had some band with a Phase other than 0.
    println!("-- with a free Phase (Band Phase other than 0) on an audible band");
    for (label, extra) in [
        ("band 1 Phase +50", vec![("peqB1Phase".to_owned(), 50.0)]),
        ("band 1 Phase +0.01", vec![("peqB1Phase".to_owned(), 0.01)]),
        ("band 2 Phase +50 (Bell 3 kHz +3 dB), tested band is 1", vec![("peqB2On".to_owned(), 1.0), ("peqB2Freq".to_owned(), 3000.0), ("peqB2Gain".to_owned(), 3.0), ("peqB2Phase".to_owned(), 50.0)]),
    ] {
        let r = |rig: &mut Rig, pl: f32, pan: f32| rig.render(&module_values(rig, 1, pl, pan, true, &extra));
        let (sm, msm, sp, s0, l0) = (r(&mut rig, 0.0, -100.0), r(&mut rig, 5.0, -100.0), r(&mut rig, 0.0, 100.0), r(&mut rig, 0.0, 0.0), r(&mut rig, 3.0, 0.0));
        let d = |rig: &Rig, x: &Audio, y: &Audio| db(rig.diff(x, y, 0));
        println!("A, {label}: Stereo vs Mid Side at Pan -100 {:.1}; Pan -100 vs +100 {:.1}; Left vs Stereo at Pan 0 {:.1} dBFS (band on vs tool off {:.1})",
            d(&rig, &sm, &msm), d(&rig, &sm, &sp), d(&rig, &l0, &s0), d(&rig, &s0, &off));
        let c = |pl: f32, pan: f32| crate_render(&stem, rig.rate, 1, pl, pan, &extra);
        let (sm, msm, sp, s0, l0) = (c(0.0, -100.0), c(5.0, -100.0), c(0.0, 100.0), c(0.0, 0.0), c(3.0, 0.0));
        println!("B, {label}: Stereo vs Mid Side at Pan -100 {:.1}; Pan -100 vs +100 {:.1}; Left vs Stereo at Pan 0 {:.1} dBFS",
            db(cdiff(n, &sm, &msm)), db(cdiff(n, &sm, &sp)), db(cdiff(n, &l0, &s0)));
    }
}
