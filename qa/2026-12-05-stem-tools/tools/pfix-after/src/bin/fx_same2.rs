//! "Does anything else in the EQ's sound change" with EVERY parameter drawn at random (all 32 bands incl. Solo and Split, the
//! split and mix settings, Digital+, Ultra Precision, 2x oversampling, width, side gain, pan, drive, polarity), every Phase at 0,
//! the real vocals through each state with no reset in the render, five modes, 24 states each. Crate alone. Written to OUTDIR
//! for `tools/pfix_compare.py same2`. In Mix and Analog ZL only the odd states have placed bands (4f1da3f changes those on purpose).
//!
//!   fx_same2 STEMS_DIR OUTDIR
use std::collections::HashMap;

use olm_api::{Module, ParamDesc};
use pfix::*;

const RATE: f32 = 48_000.0;
const PER_MODE: usize = 24;

fn u01(n: &mut Noise) -> f32 {
    (0.5 * (n.next() + 1.0)).min(0.999_999)
}

fn draw(p: &ParamDesc, rng: &mut Noise) -> f32 {
    let u = u01(rng);
    if p.steps > 1 {
        p.min + (u * p.steps as f32).floor() * (p.max - p.min) / (p.steps - 1) as f32
    } else if p.log && p.min > 0.0 {
        p.min * (p.max / p.min).powf(u)
    } else {
        p.min + u * (p.max - p.min)
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (stems_dir, out_dir) = (&a[1], &a[2]);
    std::fs::create_dir_all(out_dir).expect("dir");
    let vocals = read_raw(&format!("{stems_dir}/stem-vocals.f32"));
    let n = vocals[0].len();
    let mut notes = String::new();
    for mode in 0..5usize {
        for k in 0..PER_MODE {
            let mut rng = Noise(0x7f4a_7c15 ^ (mode as u32 * 7919) ^ (k as u32 * 104_729) | 1);
            let placed_state = k % 2 == 1;
            let mut e = eq_new(RATE);
            let mut vals: HashMap<&'static str, f32> = HashMap::new();
            let params = e.params();
            for (i, p) in params.iter().enumerate() {
                let id = p.id;
                let band = id.strip_prefix('b').filter(|r| r.starts_with(|c: char| c.is_ascii_digit()));
                let v = if id == "processingMode" {
                    mode as f32
                } else if id == "bypass" {
                    0.0
                } else if id == "splitSolo" {
                    f32::from(u01(&mut rng) < 0.1)
                } else if let Some(rest) = band {
                    match rest.trim_start_matches(|c: char| c.is_ascii_digit()) {
                        "On" => f32::from(u01(&mut rng) < 0.3),
                        "Solo" => f32::from(u01(&mut rng) < 0.01),
                        "Split" => f32::from(u01(&mut rng) < 0.1),
                        "Phase" => 0.0,
                        "Placement" | "Pan" => {
                            let v = draw(p, &mut rng);
                            if placed_state || mode < 3 {
                                v
                            } else {
                                0.0
                            }
                        }
                        _ => draw(p, &mut rng),
                    }
                } else {
                    draw(p, &mut rng)
                };
                e.set_param(i, v);
                vals.insert(id, v);
            }
            let (mut any_placement, mut solos, mut splits) = (false, 0, 0);
            for band in 1..=32 {
                let g = |s: &str| *vals.get(format!("b{band}{s}").as_str()).unwrap_or(&0.0);
                let on = g("On") > 0.5;
                any_placement |= on && (g("Placement") != 0.0 || g("Pan").abs() > 1.0);
                solos += usize::from(on && g("Solo") > 0.5);
                splits += usize::from(on && g("Split") > 0.5);
            }
            let flag = |id: &str| vals[id] > 0.5;
            eq_settle(&mut e, RATE, 1.0);
            let latency = e.latency();
            let (mut l, mut r) = (vocals[0].clone(), vocals[1].clone());
            for s in (0..n).step_by(BLOCK) {
                let end = (s + BLOCK).min(n);
                e.process(&mut l[s..end], &mut r[s..end]);
            }
            let mut data = vec![latency as f32];
            data.extend(l);
            data.extend(r);
            write_raw(&format!("{out_dir}/crate-m{mode}-{k:02}.f32"), &data);
            notes += &format!(
                "crate-m{mode}-{k:02}\tmode {mode}\tplaced {any_placement}\tsolo {solos}\tsplit {splits}\tdigitalPlus {}\tultraPrecision {}\toversample2x {}\tsplitSolo {}\n",
                flag("digitalPlus"),
                flag("ultraPrecision"),
                flag("oversample2x"),
                flag("splitSolo")
            );
        }
        println!("   crate alone, mode {mode}: {PER_MODE} states written");
    }
    std::fs::write(format!("{out_dir}/notes.tsv"), notes).expect("notes");
}
