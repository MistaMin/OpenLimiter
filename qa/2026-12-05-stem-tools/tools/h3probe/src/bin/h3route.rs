//! Check 2: each tool changes only the stem it is on; a tool with a Stem choice follows it to every
//! stem offered and leaves the one it left, both when set before playing and when moved while playing.
//!
//!   h3route IN.wav SIDE.wav MODEL.onnx [tool,tool...]
use h3probe::*;
use olm_api::{Kind, Module};
use stem_master::StemMaster;

/// The gate of the stems opens over 5 ms at the start of a render that follows a reset. A PrecisionEQ render
/// cannot start from a reset (its filters are designed again on a thread of its own), so the first 0.1 s
/// is left out of the comparisons with it, as of all the others.
const START: usize = 4800;

fn solo(rig: &Rig, base: &[f32], q: usize) -> Vec<f32> {
    let mut v = base.to_vec();
    v[rig.at(&format!("{}Solo", STEMS[q]))] = 1.0;
    v
}

/// A playing pass in which `param` is set to `to` at the block at `switch` samples.
fn pass_with_change(rig: &mut Rig, param: usize, to: f32, switch: usize) -> Audio {
    let n = rig.len();
    rig.m.reset();
    let (mut l, mut r) = (rig.input[0].clone(), rig.input[1].clone());
    let mut done = false;
    for k in (0..n).step_by(BLOCK) {
        if k >= switch && !done {
            rig.m.set_param(param, to);
            done = true;
        }
        let e = (k + BLOCK).min(n);
        rig.m.set_transport(true, k as i64);
        let s = rig.side.as_ref().expect("sidechain");
        rig.m.process_keyed(&mut l[k..e], &mut r[k..e], &s[0][k..e], &s[1][k..e]);
    }
    rig.m.set_transport(false, n as i64);
    rig.m.process(&mut [0.0; BLOCK], &mut [0.0; BLOCK]);
    l.extend(r);
    Audio { latency: rig.m.latency(), data: l }
}

/// Settings under which the tool changes its stem clearly (for the live move).
fn strong(rig: &Rig, tool: &str) -> Vec<f32> {
    let mut v = context(rig, tool);
    let mut set = |id: &str, x: f32| {
        let i = rig.at(id);
        v[i] = x;
    };
    match tool {
        "mband" => (1..=4).for_each(|b| {
            set(&format!("mbandB{b}CompThreshold"), -50.0);
            set(&format!("mbandB{b}CompRatio"), 20.0);
        }),
        "supp" => set("suppDepth", 100.0),
        "deq" => {
            set("deqB1On", 1.0);
            set("deqB1Freq", 800.0);
            set("deqB1Q", 0.3);
            set("deqB1Gain", -18.0);
        }
        "peq" => {
            set("peqB1On", 1.0);
            set("peqB1Freq", 800.0);
            set("peqB1Q", 0.3);
            set("peqB1Gain", -18.0);
        }
        _ => unreachable!(),
    }
    v
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rig = Rig::new(StemMaster::default(), &a[1], Some(&a[2]), &a[3]);
    let defaults = rig.defaults.clone();
    let off: Vec<Audio> = (0..4)
        .map(|q| {
            let v = solo(&rig, &defaults, q);
            let first = rig.render(&v);
            assert!(rig.render(&v) == first, "tools-off solo {q} does not repeat");
            first
        })
        .collect();
    let full_off = rig.render(&defaults);
    let mut failures = 0;
    let mut movable = Vec::new();
    let only: Option<Vec<&str>> = a.get(4).map(|s| s.split(',').collect());
    for (tool, home) in TOOLS {
        if only.as_ref().is_some_and(|o| !o.contains(&tool)) {
            continue;
        }
        let stem_param = rig.has(&format!("{tool}Stem"));
        let choices: Vec<(Option<f32>, usize)> = match stem_param {
            Some(i) => {
                let Kind::Choice(labels) = rig.params[i].kind else { panic!("{tool}Stem is not a choice") };
                movable.push(tool);
                labels.iter().enumerate().map(|(c, l)| (Some(c as f32), STEMS.iter().position(|s| s.eq_ignore_ascii_case(l)).expect("stem name"))).collect()
            }
            None => vec![(None, home)],
        };
        for (choice, target) in choices {
            let mut base = context(&rig, tool);
            if let (Some(c), Some(i)) = (choice, stem_param) {
                base[i] = c;
            }
            let mut changed = [0usize; 4];
            let mut worst_other = [-240.0f32; 4];
            let mut worst_sum = -240.0f32;
            let mut rng = 0x2545_f491u32 ^ (target as u32) << 7 ^ tool.len() as u32;
            let states = 7;
            for state in 0..states {
                let mut values = if state == 0 { base.clone() } else { random_state(&rig, &base, tool, &mut rng) };
                if let (Some(c), Some(i)) = (choice, stem_param) {
                    values[i] = c;
                }
                let mut outs: Vec<Audio> = Vec::new();
                for q in 0..4 {
                    let out = rig.render(&solo(&rig, &values, q));
                    outs.push(out.clone());
                    let d = db(rig.diff(&out, &off[q], START));
                    if d > -100.0 {
                        changed[q] += 1;
                        if rig.render(&solo(&rig, &values, q)) != out {
                            println!("  did not repeat: {tool} state {state} stem {}", STEMS[q]);
                        }
                    }
                    if q != target {
                        worst_other[q] = worst_other[q].max(d);
                    }
                }
                // Second route: the whole mix with the tool on, less the mix with every tool off, is the
                // sum of what each stem changed on its own, sample for sample.
                let full = rig.render(&values);
                let n = rig.len();
                let len = n - outs.iter().map(|o| o.latency).chain([full.latency, full_off.latency]).max().unwrap_or(0);
                let dev = (0..2).fold(0.0f32, |w, c| (START..len).fold(w, |w, i| {
                    let whole = full.data[c * n + i + full.latency] - full_off.data[c * n + i + full_off.latency];
                    let parts: f32 = (0..4).map(|q| outs[q].data[c * n + i + outs[q].latency] - off[q].data[c * n + i + off[q].latency]).sum();
                    w.max((whole - parts).abs())
                }));
                worst_sum = worst_sum.max(db(dev));
            }
            let ok = changed[target] > 0 && (0..4).all(|q| q == target || changed[q] == 0);
            failures += usize::from(!ok);
            let line: Vec<String> = (0..4).map(|q| if q == target { format!("{} {}/{states}", STEMS[q], changed[q]) } else { format!("{} {}/{states} ({:.0} dB)", STEMS[q], changed[q], worst_other[q]) }).collect();
            println!("{tool:12} on {:7}: changed: {} -> {}; whole mix change = sum of the stems' changes within {:.0} dBFS", STEMS[target], line.join(", "), if ok { "only its own stem" } else { "UNEXPECTED" }, worst_sum);
        }
    }
    // Moves while playing: after the move has finished (from 1.4 s on) only the new stem differs.
    let rate = rig.rate as usize;
    let switch = rate / 2;
    let skip = rate * 14 / 10;
    for tool in movable {
        let stem_param = rig.at(&format!("{tool}Stem"));
        let Kind::Choice(labels) = rig.params[stem_param].kind else { unreachable!() };
        let stems: Vec<usize> = labels.iter().map(|l| STEMS.iter().position(|s| s.eq_ignore_ascii_case(l)).expect("stem")).collect();
        for k in 0..stems.len() {
            let (from, to) = (k, (k + 1) % stems.len());
            let mut values = strong(&rig, tool);
            values[stem_param] = from as f32;
            let mut line = Vec::new();
            let mut ok = true;
            for q in 0..4 {
                let v = solo(&rig, &values, q);
                rig.apply(&v);
                // Give the PrecisionEQ its filter before the pass that moves it.
                let _ = rig.render(&v);
                let out = pass_with_change(&mut rig, stem_param, to as f32, switch);
                rig.m.set_param(stem_param, from as f32);
                let d = db(rig.diff(&out, &off[q], skip));
                let before = db((0..2).fold(0.0f32, |w, c| (rate / 5..switch).fold(w, |w, i| w.max((out.data[c * rig.len() + i + out.latency] - off[q].data[c * rig.len() + i + off[q].latency]).abs()))));
                if q == stems[from] {
                    ok &= before > -100.0 && d <= -100.0;
                } else if q == stems[to] {
                    ok &= before <= -100.0 && d > -100.0;
                } else {
                    ok &= before <= -100.0 && d <= -100.0;
                }
                line.push(format!("{} {:.0}/{:.0}", STEMS[q], before, d));
            }
            failures += usize::from(!ok);
            println!("{tool:12} moved {} -> {} while playing: change against tools off, before / after, dBFS: {} -> {}", STEMS[stems[from]], STEMS[stems[to]], line.join(", "), if ok { "ok" } else { "UNEXPECTED" });
        }
    }
    println!("unexpected cases: {failures} ({} renders)", rig.renders);
}
