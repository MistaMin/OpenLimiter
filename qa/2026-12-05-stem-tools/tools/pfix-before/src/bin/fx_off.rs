//! Fix 5, 3769584 "a setting made while a tool is off is told at the switch" (stem module). Blocks of 4096 (the largest the module is
//! prepared for): for each parameter of each tool that moves the latency, to the value that moves it, in three orders: written while the
//! tool is off and the tool then switched on; written right after the switch; written while the tool runs. The latency the module tells
//! right after the write, after one sample, and after each of three blocks of 4096; "at the write" = the figure it ends with, told at
//! once; "in the block" = told by the end of one sample; "late" = it moves after that. No model: the latency is the module's.
//!
//!   fx_off
use olm_api::Module;
use pfix::*;
use stem_master::StemMaster;

const LARGEST: usize = 4096;
const TOOL_IDS: [&str; 14] = ["voxComp", "voxSone", "drumSone", "drumRestore", "mband", "drumPunch", "drumClip", "bassOver", "drumOver", "voxOver", "supp", "deq", "peq", "voxVerb"];

fn module() -> StemMaster {
    let mut m = StemMaster::default();
    m.prepare(48_000.0, LARGEST);
    m
}

fn play(m: &mut StemMaster, frames: &mut usize, sizes: &[usize]) -> Vec<usize> {
    sizes
        .iter()
        .map(|size| {
            m.set_transport(true, *frames as i64);
            m.process(&mut vec![0.0; *size], &mut vec![0.0; *size]);
            *frames += size;
            m.latency()
        })
        .collect()
}

fn idx(m: &StemMaster, id: &str) -> usize {
    m.params().iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no {id}"))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum When {
    AtTheWrite,
    InTheBlock,
    Late,
}

fn classify(at_once: usize, told: &[usize]) -> When {
    let settled = *told.last().unwrap_or(&at_once);
    if at_once == settled && told.iter().all(|t| *t == settled) {
        When::AtTheWrite
    } else if told[0] == settled && told.iter().all(|t| *t == settled) {
        When::InTheBlock
    } else {
        When::Late
    }
}

fn main() {
    let mut totals = [[0usize; 3]; 3];
    let mut late_lines: Vec<String> = Vec::new();
    let mut movers_total = 0;
    for tool in TOOL_IDS {
        let mut m = module();
        let on = idx(&m, &format!("{tool}On"));
        let ids: Vec<(usize, &'static str, f32, f32, f32)> = m.params().iter().enumerate().filter(|(_, p)| p.id.starts_with(tool) && p.id != format!("{tool}On")).map(|(i, p)| (i, p.id, p.min, p.max, p.default)).collect();
        let mut frames = 0usize;
        m.set_param(on, 1.0);
        play(&mut m, &mut frames, &[LARGEST; 8]);
        let base = m.latency();
        // which parameters move the latency, and to which end
        let mut movers: Vec<(usize, &'static str, f32, f32, usize)> = Vec::new(); // index, id, value that moves it, default, latency there
        for (i, id, lo, hi, def) in &ids {
            for v in [*lo, *hi] {
                if (v - def).abs() < f32::EPSILON {
                    continue;
                }
                m.set_param(*i, v);
                play(&mut m, &mut frames, &[LARGEST; 8]);
                let l = m.latency();
                if l != base {
                    movers.push((*i, id, v, *def, l));
                }
                m.set_param(*i, *def);
                play(&mut m, &mut frames, &[LARGEST; 8]);
            }
        }
        movers.dedup_by_key(|m| m.0);
        movers_total += movers.len();
        let mut counts = [[0usize; 3]; 3];
        let mut late: Vec<String> = Vec::new();
        for (i, id, value, def, target) in &movers {
            let orders: [(&str, usize); 3] = [("written while the tool is off", 0), ("written right after the switch", 1), ("written while the tool runs", 2)];
            for (name, order) in orders {
                // a clean state: the tool off and settled, every parameter of the tool at its default
                m.set_param(on, 0.0);
                for (j, _, _, _, d) in &ids {
                    m.set_param(*j, *d);
                }
                play(&mut m, &mut frames, &[LARGEST; 8]);
                if order == 2 {
                    m.set_param(on, 1.0);
                    play(&mut m, &mut frames, &[LARGEST; 8]);
                    if m.latency() != base {
                        late.push(format!("{id}: the tool at its defaults tells {} and not {base}", m.latency()));
                    }
                }
                let at_once = match order {
                    0 => {
                        m.set_param(*i, *value);
                        play(&mut m, &mut frames, &[LARGEST]);
                        m.set_param(on, 1.0);
                        m.latency()
                    }
                    1 => {
                        m.set_param(on, 1.0);
                        m.set_param(*i, *value);
                        m.latency()
                    }
                    _ => {
                        m.set_param(*i, *value);
                        m.latency()
                    }
                };
                let told = play(&mut m, &mut frames, &[1, LARGEST, LARGEST, LARGEST]);
                let settled = play(&mut m, &mut frames, &[LARGEST; 6]);
                let class = classify(at_once, &told);
                let k = match class {
                    When::AtTheWrite => 0,
                    When::InTheBlock => 1,
                    When::Late => 2,
                };
                counts[order][k] += 1;
                totals[order][k] += 1;
                if class == When::Late || *settled.last().unwrap_or(&0) != *target {
                    late.push(format!("{id} {name}: at once {at_once}, then {told:?}, settled {:?} (target {target})", settled.last()));
                }
            }
        }
        if !movers.is_empty() {
            println!("   {tool:12} {} parameters move the latency (base {base}); at the write / in the block of the write / late: while off {:?}, right after the switch {:?}, while running {:?}", movers.len(), counts[0], counts[1], counts[2]);
            late.iter().for_each(|l| println!("        LATE {l}"));
        } else {
            println!("   {tool:12} no parameter moves the latency (base {base})");
        }
        late_lines.extend(late);
    }
    println!("\n   {movers_total} parameters move the latency; at the write / in the block of the write / late: while the tool is off {:?}, right after the switch {:?}, while it runs {:?}", totals[0], totals[1], totals[2]);
    println!("   {} cases late or not ending at the figure the tool has", late_lines.len());
}
