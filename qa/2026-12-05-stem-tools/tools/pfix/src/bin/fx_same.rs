//! "Does anything else in the EQ's sound change" between two commits: random EQ states with every Phase at 0, the real vocals
//! through them with no reset in the render, written to OUTDIR for tools/pfix_compare.py. Crate alone in each of the five modes
//! (20 states each; in Mix and Analog ZL half of the states with the bands placed, which 4f1da3f changes on purpose), and the whole
//! stem module (Linear Phase) with 40 random states of its PrecisionEQ.
//!
//!   fx_same STEMS_DIR OUTDIR IN.wav MODEL.onnx
use olm_api::Module;
use pfix::*;
use stem_master::StemMaster;

const RATE: f32 = 48_000.0;

fn u01(n: &mut Noise) -> f32 {
    0.5 * (n.next() + 1.0)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (stems_dir, out_dir) = (&a[1], &a[2]);
    std::fs::create_dir_all(out_dir).expect("dir");
    let vocals = read_raw(&format!("{stems_dir}/stem-vocals.f32"));
    let n = vocals[0].len();
    let mut notes = String::new();
    for mode in 0..5usize {
        for k in 0..20usize {
            let mut rng = Noise(0x9e37_79b9 ^ (mode as u32 * 7919) ^ (k as u32 * 104_729) | 1);
            let placed = k % 2 == 1;
            let mut e = eq_new(RATE);
            eq_set(&mut e, "processingMode", mode as f32);
            eq_set(&mut e, "linearPhaseQuality", (u01(&mut rng) * 3.99).floor());
            eq_set(&mut e, "windowShape", (u01(&mut rng) * 5.99).floor());
            eq_set(&mut e, "windowParameter", u01(&mut rng) * 100.0);
            eq_set(&mut e, "outputGain", (u01(&mut rng) - 0.5) * 6.0);
            eq_set(&mut e, "autoGain", f32::from(u01(&mut rng) > 0.5));
            let mut any_placement = false;
            for band in 1..=8 {
                let on = u01(&mut rng) < 0.6;
                eq_set(&mut e, &format!("b{band}On"), f32::from(on));
                eq_set(&mut e, &format!("b{band}Type"), (u01(&mut rng) * 47.99).floor());
                eq_set(&mut e, &format!("b{band}Freq"), 20.0 * 1000f32.powf(u01(&mut rng)));
                eq_set(&mut e, &format!("b{band}Gain"), (u01(&mut rng) - 0.5) * 24.0);
                eq_set(&mut e, &format!("b{band}Q"), 0.1 * 100f32.powf(u01(&mut rng)));
                eq_set(&mut e, &format!("b{band}Slope"), u01(&mut rng) * 100.0);
                let (pl, pan) = ((u01(&mut rng) * 5.99).floor(), (u01(&mut rng) - 0.5) * 200.0);
                // in Mix and Analog ZL only the states with k odd are placed; everywhere else the placement is free
                let free = placed || mode < 3;
                eq_set(&mut e, &format!("b{band}Placement"), if free { pl } else { 0.0 });
                eq_set(&mut e, &format!("b{band}Pan"), if free { pan } else { 0.0 });
                any_placement |= on && free && (pl != 0.0 || pan.abs() > 1.0);
                eq_set(&mut e, &format!("b{band}Phase"), 0.0);
            }
            eq_settle(&mut e, RATE, 1.0);
            let (mut l, mut r) = (vocals[0].clone(), vocals[1].clone());
            for s in (0..n).step_by(BLOCK) {
                let end = (s + BLOCK).min(n);
                e.process(&mut l[s..end], &mut r[s..end]);
            }
            l.extend(r);
            write_raw(&format!("{out_dir}/crate-m{mode}-{k:02}.f32"), &l);
            notes += &format!("crate-m{mode}-{k:02}\tmode {mode}\tplaced {}\n", any_placement && (mode >= 3 || true));
        }
        println!("   crate alone, mode {mode}: 20 states written");
    }
    let mut rig = Rig::new(StemMaster::default(), &a[3], None, &a[4]);
    let mut rng = 0x2545_f491u32;
    let mut base = context(&rig, "peq");
    base[rig.at("vocalsSolo")] = 1.0;
    for k in 0..40usize {
        let mut v = random_state(&rig, &base, "peq", &mut rng);
        for band in 1..=8 {
            v[rig.at(&format!("peqB{band}Phase"))] = 0.0;
        }
        v[rig.at("peqStem")] = 0.0;
        v[rig.at("peqOn")] = 1.0;
        let out = rig.render(&v);
        let mut data = vec![out.latency as f32];
        data.extend_from_slice(&out.data);
        write_raw(&format!("{out_dir}/module-{k:02}.f32"), &data);
        notes += &format!("module-{k:02}\tmodule\tplaced -\n");
    }
    println!("   stem module: 40 states written");
    std::fs::write(format!("{out_dir}/notes.tsv"), notes).expect("notes");
}
