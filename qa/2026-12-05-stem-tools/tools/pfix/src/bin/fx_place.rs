//! Fix 2, 4f1da3f "Placement and Pan work in the modes with a designed filter". A +12 dB bell at 1 kHz on band 1 with each
//! placement; the 2x2 transfer at 1 kHz from impulses in the left and in the right input (crate alone), in Linear Phase,
//! Analog, Mix and Analog ZL, with every Phase at 0 and with another band (flat, 5 kHz) at Phase +50, against what the
//! placement says (the band's matrix at the bell's gain). Then the whole stem module (Linear Phase) on the real vocals:
//! Placement and Pan with a Phase on a band, and the identities Left = Stereo at Pan -100, Right = Stereo at Pan +100,
//! Mid Side = Stereo at Pan 0.
//!
//!   fx_place IN.wav MODEL.onnx
use eq_parametric::ParametricEq;
use olm_api::Module;
use pfix::*;
use stem_master::StemMaster;

const RATE: f32 = 48_000.0;
const MODE_NAMES: [&str; 5] = ["Zero Latency", "Linear Phase", "Analog", "Mix", "Analog ZL"];
const PLACEMENTS: [&str; 6] = ["Stereo", "Mid", "Side", "Left", "Right", "Mid Side"];

/// The matrix of a band of gain `h` (linear) at the placement and pan, as the crate defines it (ll, lr, rl, rr).
fn expected(h: f64, placement: usize, pan: f64) -> [f64; 4] {
    let (wa, wb) = ((1.0 - pan).min(1.0), (1.0 + pan).min(1.0));
    match placement {
        0 => [wa * h + (1.0 - wa), 0.0, 0.0, wb * h + (1.0 - wb)],
        1 => [0.5 * h + 0.5, 0.5 * h - 0.5, 0.5 * h - 0.5, 0.5 * h + 0.5],
        2 => [0.5 + 0.5 * h, 0.5 - 0.5 * h, 0.5 - 0.5 * h, 0.5 + 0.5 * h],
        3 => [h, 0.0, 0.0, 1.0],
        4 => [1.0, 0.0, 0.0, h],
        _ => {
            let (mid, side) = (wa * h + (1.0 - wa), wb * h + (1.0 - wb));
            [0.5 * (mid + side), 0.5 * (mid - side), 0.5 * (mid - side), 0.5 * (mid + side)]
        }
    }
}

/// The four magnitudes (ll, lr, rl, rr) in dB at `f`, from the impulse responses.
fn matrix(mode: usize, placement: usize, pan: f32, phase_elsewhere: bool) -> ([f64; 4], usize) {
    let mut e: ParametricEq = eq_new(RATE);
    eq_set(&mut e, "processingMode", mode as f32);
    eq_set(&mut e, "linearPhaseQuality", 1.0);
    for (id, v) in [("b1On", 1.0f32), ("b1Type", 0.0), ("b1Freq", 1000.0), ("b1Gain", 12.0), ("b1Q", 1.0), ("b1Placement", placement as f32), ("b1Pan", pan)] {
        eq_set(&mut e, id, v);
    }
    if phase_elsewhere {
        for (id, v) in [("b2On", 1.0f32), ("b2Type", 0.0), ("b2Freq", 5000.0), ("b2Gain", 0.0), ("b2Q", 1.0), ("b2Phase", 50.0)] {
            eq_set(&mut e, id, v);
        }
    }
    eq_settle(&mut e, RATE, 1.0);
    let latency = e.latency();
    let from_l = eq_ir(&mut e, RATE, 0, 20_000);
    let from_r = eq_ir(&mut e, RATE, 1, 20_000);
    // The delay of a centred kernel is taken out; a causal one (Analog ZL) has none.
    let delay = if mode == 4 || mode == 0 { 0 } else { latency };
    let g = |ir: &Vec<f32>| 10f64.powf(dft(ir, 1000.0, f64::from(RATE), delay).0 / 20.0);
    ([g(&from_l[0]), g(&from_r[0]), g(&from_l[1]), g(&from_r[1])], latency)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let h = 10f64.powf(12.0 / 20.0);
    println!("== crate alone: the band's 2x2 gain at 1 kHz (dB) from impulses; measured / expected from the placement; FAIL when they are more than 0.5 dB apart");
    for mode in [1usize, 2, 3, 4] {
        for phase_elsewhere in [false, true] {
            let mut fails = Vec::new();
            let mut detail = Vec::new();
            for (placement, pan) in [(3usize, 0.0f32), (4, 0.0), (1, 0.0), (2, 0.0), (0, -100.0), (0, 100.0), (5, -100.0), (5, 0.0)] {
                let (m, _latency) = matrix(mode, placement, pan, phase_elsewhere);
                let ex = expected(h, placement, f64::from(pan) / 100.0);
                let name = format!("{}{}", PLACEMENTS[placement], if pan != 0.0 { format!(" Pan {pan:+.0}") } else { String::new() });
                let db_of = |x: f64| 20.0 * x.abs().max(1e-6).log10();
                let worst = (0..4).map(|k| (m[k] - ex[k].abs()).abs().min(1e9)).fold(0.0f64, f64::max);
                let wrong = (0..4).any(|k| (db_of(m[k]) - db_of(ex[k])).abs() > 0.5 && (m[k] - ex[k].abs()).abs() > 0.02);
                detail.push(format!("{name}: ll {:+.1} lr {:+.1} rl {:+.1} rr {:+.1} (expected {:+.1} {:+.1} {:+.1} {:+.1})", db_of(m[0]), db_of(m[1]), db_of(m[2]), db_of(m[3]), db_of(ex[0]), db_of(ex[1]), db_of(ex[2]), db_of(ex[3])));
                if wrong {
                    fails.push(name);
                }
                let _ = worst;
            }
            println!("   {:12} {:28}: {} of 8 placements as the placement says{}", MODE_NAMES[mode], if phase_elsewhere { "a band at Phase +50 elsewhere" } else { "every Phase at 0" }, 8 - fails.len(), if fails.is_empty() { String::new() } else { format!("; FAIL: {}", fails.join(", ")) });
            if !fails.is_empty() {
                detail.iter().filter(|d| fails.iter().any(|f| d.starts_with(f.as_str()))).for_each(|d| println!("        {d}"));
            }
        }
    }

    println!("\n== the stem module (Linear Phase), real vocals alone, a +12 dB bell at 1 kHz on band 1: differences between placements (largest sample difference, dBFS)");
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[2]);
    for phase_elsewhere in [false, true] {
        let vals = |rig: &Rig, placement: f32, pan: f32| -> Vec<f32> {
            let mut v = rig.defaults.clone();
            v[rig.at("vocalsSolo")] = 1.0;
            v[rig.at("peqOn")] = 1.0;
            for k in 1..=8 {
                v[rig.at(&format!("peqB{k}On"))] = f32::from(u8::from(k == 1 || (phase_elsewhere && k == 2)));
            }
            for (id, x) in [("Type", 0.0), ("Freq", 1000.0), ("Gain", 12.0), ("Q", 0.5), ("Placement", placement), ("Pan", pan)] {
                v[rig.at(&format!("peqB1{id}"))] = x;
            }
            if phase_elsewhere {
                for (id, x) in [("Type", 0.0), ("Freq", 5000.0), ("Gain", 0.0), ("Q", 1.0), ("Phase", 50.0)] {
                    v[rig.at(&format!("peqB2{id}"))] = x;
                }
            }
            v
        };
        let r = |rig: &mut Rig, pl: f32, pan: f32| rig.render(&vals(rig, pl, pan));
        let (stereo_m, ms_m, stereo_p, left0, right0, stereo0, ms0) = (r(&mut rig, 0.0, -100.0), r(&mut rig, 5.0, -100.0), r(&mut rig, 0.0, 100.0), r(&mut rig, 3.0, 0.0), r(&mut rig, 4.0, 0.0), r(&mut rig, 0.0, 0.0), r(&mut rig, 5.0, 0.0));
        let d = |rig: &Rig, x: &Audio, y: &Audio| db(rig.diff(x, y, 4800));
        println!("   {}: Stereo vs Mid Side at Pan -100 {:.1}; Pan -100 vs +100 {:.1}; identities Left/Stereo Pan -100 {:.1}, Right/Stereo Pan +100 {:.1}, Mid Side/Stereo at 0 {:.1}",
            if phase_elsewhere { "a band at Phase +50 elsewhere" } else { "every Phase at 0" }, d(&rig, &stereo_m, &ms_m), d(&rig, &stereo_m, &stereo_p), d(&rig, &left0, &stereo_m), d(&rig, &right0, &stereo_p), d(&rig, &ms0, &stereo0));
    }
}
