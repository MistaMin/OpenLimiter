//! Check 1: every parameter of the module acts. With the plugin's sidechain as key. A difference
//! counts only if the changed render repeats and the reference still repeats after it (round 1,
//! findings Q3 and Q4). Suspects are retried in up to 40 random states of their tool.
//!
//!   h3sweep IN.wav SIDE.wav MODEL.onnx OUT.tsv [tool,tool...]     the sweep, perhaps of some tools only
//!   h3sweep IN.wav SIDE.wav MODEL.onnx OUT.tsv --targets id...     single suspects, what they need forced on
use std::collections::BTreeMap;

use h7probe::*;
use stem_master::StemMaster;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rig = Rig::new(StemMaster::default(), &a[1], Some(&a[2]), &a[3]);
    let params = rig.params;
    if a.get(5).map(String::as_str) == Some("--targets") {
        return targets(&mut rig, &a[6..]);
    }
    let only: Option<Vec<&str>> = a.get(5).map(|s| s.split(',').collect());
    println!("{} parameters", params.len());
    let mut result: Vec<(usize, &str, String)> = Vec::new();
    let mut suspects: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut by_context: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, p) in params.iter().enumerate() {
        if only.as_ref().is_some_and(|o| !o.contains(&tool_of(p.id))) {
            continue;
        }
        let own_switch = p.id == format!("{}On", tool_of(p.id));
        by_context.entry(if own_switch { "mix".into() } else { group_of(p.id) }).or_default().push(i);
    }
    let mut done = 0;
    let mut unrepeatable = 0;
    for (key, list) in by_context {
        let base = context(&rig, &key);
        let mut reference = rig.render(&base);
        for _ in 0..3 {
            let again = rig.render(&base);
            if again == reference {
                break;
            }
            println!("UNREPEATABLE reference of {key}");
            reference = again;
        }
        for i in list.clone() {
            let p = &params[i];
            let group = group_of(p.id);
            let mut verdict = None;
            for v in [p.min, p.max] {
                let mut values = base.clone();
                values[i] = v;
                let out = rig.render(&values);
                if !Rig::finite(&out) {
                    println!("NON-FINITE output: {} at {v}", p.id);
                }
                if rig.differs(&out, &reference) {
                    if rig.render(&values) == out {
                        verdict = Some(format!("at {v}, {:.1} dBFS", db(rig.diff(&out, &reference, 0))));
                    } else {
                        unrepeatable += 1;
                        println!("did not repeat: {} at {v}", p.id);
                    }
                    break;
                }
            }
            match verdict {
                Some(d) => result.push((i, "acts", d)),
                None => suspects.entry(group).or_default().push(i),
            }
            done += 1;
            if done % 100 == 0 {
                println!("{done} of {} parameters, {} renders", params.len(), rig.renders);
            }
        }
        if rig.render(&base) != reference {
            println!("REFERENCE CHANGED while the parameters of {key} were tried: {:?}", list.iter().map(|&i| params[i].id).collect::<Vec<_>>());
        }
    }
    println!("first pass: {} act, {} suspects", result.len(), suspects.values().map(Vec::len).sum::<usize>());
    for (group, mut left) in suspects {
        let tool = group.split('.').next().unwrap_or("mix").to_owned();
        let mut rng = 0x9e37_79b9u32 ^ left[0] as u32;
        for state in 1..=40 {
            if left.is_empty() {
                break;
            }
            let values = random_state(&rig, &context(&rig, &group), &tool, &mut rng);
            let reference = rig.render(&values);
            if Rig::silent(&reference) || !Rig::finite(&reference) {
                continue;
            }
            if rig.render(&values) != reference {
                unrepeatable += 1;
                continue;
            }
            left.retain(|&i| {
                let acts = [params[i].min, params[i].max].into_iter().any(|t| {
                    let mut v = values.clone();
                    v[i] = t;
                    let out = rig.render(&v);
                    rig.differs(&out, &reference) && rig.render(&v) == out
                });
                if acts {
                    result.push((i, "conditional", format!("state {state}")));
                }
                !acts
            });
        }
        println!("group {group}: {} dead after the retries", left.len());
        for i in left {
            result.push((i, "DEAD", String::new()));
        }
    }
    result.sort_by_key(|r| r.0);
    let mut out = String::from("index\tid\tresult\tdetail\n");
    for (i, r, s) in &result {
        out += &format!("{i}\t{}\t{r}\t{s}\n", params[*i].id);
    }
    std::fs::write(&a[4], out).expect("write");
    let count = |k: &str| result.iter().filter(|r| r.1 == k).count();
    println!("acts {}, conditional {}, DEAD {} of {}; renders that did not repeat: {unrepeatable} ({} renders)", count("acts"), count("conditional"), count("DEAD"), params.len(), rig.renders);
}

/// What a parameter needs to act, forced on, then up to 300 random states of its tool.
fn forced(rig: &Rig, id: &str) -> Vec<(usize, f32)> {
    let tool = tool_of(id);
    let band: String = id[tool.len()..].strip_prefix('B').map(|r| r.chars().take_while(char::is_ascii_digit).collect()).unwrap_or_default();
    let mut f: Vec<(String, f32)> = Vec::new();
    match tool {
        "deq" if !band.is_empty() => {
            f.push((format!("deqB{band}On"), 1.0));
            f.push((format!("deqB{band}Dyn"), 1.0));
            if id.ends_with("RelFreq") || id.ends_with("RelQ") {
                f.push((format!("deqB{band}RelFree"), 1.0));
                f.push((format!("deqB{band}Relative"), 100.0));
            }
        }
        "peq" if !band.is_empty() => f.push((format!("peqB{band}On"), 1.0)),
        "bassOver" => f.extend([("bassOverDrive".to_owned(), 24.0), ("bassOverH2".to_owned(), -6.0), ("bassOverH3".to_owned(), -10.0)]),
        "mband" if id.contains("Ceiling") => {
            let section = &id[..id.rfind("Ceiling").unwrap_or(id.len())];
            f.extend([(format!("{section}CeilingOn"), 1.0), (format!("{section}Ceiling"), rig.params[rig.at(&format!("{section}Ceiling"))].min)]);
        }
        _ => {}
    }
    f.into_iter().filter(|(i, _)| *i != id).map(|(i, v)| (rig.at(&i), v)).collect()
}

fn targets(rig: &mut Rig, ids: &[String]) {
    for id in ids {
        let i = rig.at(id);
        let (tool, group) = (tool_of(id), group_of(id));
        let force = forced(rig, id);
        let mut rng = 0x1234_5678u32 ^ i as u32;
        let mut shown = String::new();
        let found = (1..=300).find(|_| {
            let mut base = context(rig, &group);
            for &(k, v) in &force {
                base[k] = v;
            }
            let mut values = random_state(rig, &base, tool, &mut rng);
            for &(k, v) in &force {
                values[k] = v;
            }
            let reference = rig.render(&values);
            if Rig::silent(&reference) || !Rig::finite(&reference) || rig.render(&values) != reference {
                return false;
            }
            [rig.params[i].min, rig.params[i].max].into_iter().any(|t| {
                let mut v = values.clone();
                v[i] = t;
                let out = rig.render(&v);
                let acts = rig.differs(&out, &reference) && rig.render(&v) == out;
                if acts {
                    // Second route: back to the reference's value, the reference comes back bit for bit.
                    let back = rig.render(&values) == reference;
                    shown = format!("at {t}, {:.1} dBFS from the reference, and back to the reference's value the reference returns: {back}", db(rig.diff(&out, &reference, 0)));
                }
                acts
            })
        });
        println!("{id}: {}", found.map_or("DEAD after 300 states".to_owned(), |s| format!("acts (state {s}) {shown}")));
    }
}
