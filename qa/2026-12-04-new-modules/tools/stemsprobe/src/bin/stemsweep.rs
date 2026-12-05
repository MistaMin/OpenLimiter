//! Offline sweep of the build 2 Stem Mastering module with the real model (the host sweep was
//! stopped on a machine overload): one capture of a WAV excerpt, one analysis, then deterministic
//! playback passes.
//!
//! 1. Each tool changes its own stem's solo and no other stem's (default and random tool settings).
//! 2. Every parameter at its ends against a reference of its tool's context (tool on; for the stem
//!    multiband all six bands). Suspects are retried in up to 40 random states of their tool, with
//!    solo, mute and bypass at their defaults and, for the multiband, the section of the group on.
//!
//!   stemsweep IN.wav MODEL.onnx OUT.tsv
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use olm_api::{Kind, Module, ParamDesc};
use stem_master::{StemMaster, VIEW_ERROR, VIEW_LEN, VIEW_STATE};

const BLOCK: usize = 512;
const STEMS: [&str; 4] = ["vocals", "drums", "bass", "other"];
const TOOLS: [(&str, usize); 5] = [("voxComp", 0), ("voxSone", 0), ("drumSone", 1), ("drumRestore", 1), ("mband", 1)];

struct Rig {
    m: StemMaster,
    set: Vec<f32>,
    input: [Vec<f32>; 2],
    renders: usize,
}

type Audio = (usize, Vec<f32>);

impl Rig {
    fn pass(&mut self) -> Vec<f32> {
        let (mut l, mut r) = (self.input[0].clone(), self.input[1].clone());
        for (k, (a, b)) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)).enumerate() {
            self.m.set_transport(true, (k * BLOCK) as i64);
            self.m.process(a, b);
        }
        self.m.set_transport(false, self.input[0].len() as i64);
        l.extend(r);
        l
    }

    /// The settled output with these values: (latency, left then right).
    fn render(&mut self, values: &[f32]) -> Audio {
        for (i, v) in values.iter().enumerate() {
            if self.set[i] != *v {
                self.m.set_param(i, *v);
                self.set[i] = *v;
            }
        }
        self.m.reset();
        self.pass();
        self.m.reset();
        let out = self.pass();
        self.renders += 1;
        (self.m.latency(), out)
    }
}

/// Compared after aligning the latencies, as a host does.
fn differs(n: usize, a: &Audio, b: &Audio) -> bool {
    let len = n - a.0.max(b.0);
    (0..2).any(|c| (0..len).any(|i| (a.1[c * n + i + a.0] - b.1[c * n + i + b.0]).abs() > 1e-5))
}

fn silent(a: &Audio) -> bool {
    a.1.iter().all(|x| x.abs() < 1.6e-5)
}

fn finite(a: &Audio) -> bool {
    a.1.iter().all(|x| x.is_finite())
}

fn value(p: &ParamDesc, n: f32) -> f32 {
    match p.kind {
        Kind::Toggle => f32::from(u8::from(n >= 0.5)),
        Kind::Choice(labels) => (n * labels.len() as f32).floor().min(labels.len() as f32 - 1.0),
        _ if p.steps > 1 => p.min + (n * (p.steps - 1) as f32).round() / (p.steps - 1) as f32 * (p.max - p.min),
        _ if p.log && p.min > 0.0 => p.min * (p.max / p.min).powf(n),
        _ => p.min + n * (p.max - p.min),
    }
}

fn held(id: &str) -> bool {
    id.ends_with("Solo") || id.ends_with("Mute") || id.ends_with("Bypass")
}

/// The tool a parameter belongs to ("mix" for levels, solos and mutes).
fn tool_of(id: &str) -> &'static str {
    TOOLS.iter().map(|t| t.0).find(|t| id.starts_with(t)).unwrap_or("mix")
}

/// "mbandB5GateThreshold" -> "B5Gate", "mbandLimitCeiling" -> "Limit": the section a group needs on.
fn group_of(id: &str) -> String {
    let tool = tool_of(id);
    let rest = &id[if tool == "mix" { 0 } else { tool.len() }..];
    if tool == "mband" {
        if let Some(r) = rest.strip_prefix('B').filter(|r| r.starts_with(|c: char| c.is_ascii_digit())) {
            let band = &r[..1];
            let section = ["Gate", "Comp", "Decomp", "Deexp"].into_iter().find(|s| r[1..].starts_with(s)).unwrap_or("");
            return format!("mband.B{band}{section}");
        }
        if rest.starts_with("Limit") {
            return "mband.Limit".into();
        }
    }
    tool.to_owned()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut reader = hound::WavReader::open(&args[1]).expect("input");
    let spec = reader.spec();
    let scale = 1.0 / (1u32 << (spec.bits_per_sample - 1)) as f32;
    let all: Vec<f32> = reader.samples::<i32>().map(|s| s.expect("sample") as f32 * scale).collect();
    let n = (all.len() / 2).min(2 * spec.sample_rate as usize);
    let input = [all.chunks(2).take(n).map(|f| f[0]).collect(), all.chunks(2).take(n).map(|f| f[1]).collect()];

    let mut m = StemMaster::default();
    m.set_model(std::path::Path::new(&args[2]));
    m.prepare(spec.sample_rate as f32, BLOCK);
    m.set_offline(true);
    let params = m.params();
    let defaults: Vec<f32> = params.iter().map(|p| p.default).collect();
    let mut rig = Rig { m, set: defaults.clone(), input, renders: 0 };
    rig.pass();
    let t0 = Instant::now();
    loop {
        let mut v = [0.0f32; VIEW_LEN];
        rig.m.view(&mut v);
        if v[VIEW_STATE] == 4.0 {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(900), "no stems: state {} error {}", v[VIEW_STATE], v[VIEW_ERROR]);
        std::thread::sleep(Duration::from_millis(500));
    }
    rig.m.set_offline(false);
    println!("{} params, {} samples at {} Hz, stems ready after {:.0} s", params.len(), n, spec.sample_rate, t0.elapsed().as_secs_f32());

    let at = |id: &str| params.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
    // The context of a group: its tool on, the multiband with all bands and the group's section on.
    let context = |group: &str| {
        let mut v = defaults.clone();
        let tool = group.split('.').next().unwrap_or(group);
        if tool != "mix" {
            v[at(&format!("{tool}On"))] = 1.0;
        }
        if tool == "mband" {
            v[at("mbandBandCount")] = params[at("mbandBandCount")].max;
            if let Some(section) = group.strip_prefix("mband.") {
                if let Some(on) = params.iter().position(|p| p.id == format!("mband{section}On")) {
                    v[on] = 1.0;
                }
            }
        }
        v
    };

    // Third route for single suspects: `--targets id...`, up to 300 random states with what the setting
    // needs forced on.
    if args.get(4).map(String::as_str) == Some("--targets") {
        for id in &args[5..] {
            let i = at(id);
            let group = group_of(id);
            let tool = group.split('.').next().unwrap_or("mix").to_owned();
            let mut forced: Vec<(usize, f32)> = Vec::new();
            if let Some(p) = id.strip_suffix("CeilingOn").or_else(|| id.strip_suffix("CeilingType")) {
                let (on, level) = (at(&format!("{p}CeilingOn")), at(&format!("{p}Ceiling")));
                forced.extend([(on, 1.0), (level, params[level].min)].into_iter().filter(|f| f.0 != i));
            }
            if id.starts_with("voxCompRelease") {
                forced.extend(["voxCompAutoRelease1", "voxCompKeySource", "voxCompGangedSet"].map(|n| (at(n), 0.0)));
            }
            let mut rng = 0x1234_5678u32 ^ i as u32;
            let found = (1..=300).find(|_| {
                let mut values = context(&group);
                for (k, p) in params.iter().enumerate() {
                    let held_on = values[k] != defaults[k];
                    if tool_of(p.id) == tool && !held_on && !held(p.id) && p.id != format!("{tool}On") {
                        rng ^= rng << 13;
                        rng ^= rng >> 17;
                        rng ^= rng << 5;
                        values[k] = value(p, (rng >> 8) as f32 / 16_777_216.0);
                    }
                }
                for &(k, v) in &forced {
                    values[k] = v;
                }
                let reference = rig.render(&values);
                !silent(&reference)
                    && finite(&reference)
                    && [params[i].min, params[i].max].into_iter().any(|t| {
                        let mut v = values.clone();
                        v[i] = t;
                        differs(n, &rig.render(&v), &reference)
                    })
            });
            println!("{id}: {}", found.map_or("DEAD after 300 states".to_owned(), |s| format!("acts (state {s})")));
        }
        return;
    }

    // 1. Each tool on its own stem only.
    let off: Vec<Audio> = (0..4)
        .map(|s| {
            let mut v = defaults.clone();
            v[at(&format!("{}Solo", STEMS[s]))] = 1.0;
            rig.render(&v)
        })
        .collect();
    for (tool, target) in TOOLS {
        let mut changed = [0usize; 4];
        let mut rng = 0x2545_f491u32;
        for state in 0..6 {
            let mut v = context(tool);
            if state > 0 {
                for (i, p) in params.iter().enumerate() {
                    if tool_of(p.id) == tool && !p.id.ends_with("On") && !held(p.id) && p.id != "mbandStem" && p.id != "mbandBandCount" {
                        rng ^= rng << 13;
                        rng ^= rng >> 17;
                        rng ^= rng << 5;
                        v[i] = value(p, (rng >> 8) as f32 / 16_777_216.0);
                    }
                }
            }
            for s in 0..4 {
                let mut v = v.clone();
                v[at(&format!("{}Solo", STEMS[s]))] = 1.0;
                changed[s] += usize::from(differs(n, &rig.render(&v), &off[s]));
            }
        }
        let line: Vec<String> = (0..4).map(|s| format!("{} {}/6", STEMS[s], changed[s])).collect();
        let ok = changed[target] > 0 && (0..4).all(|s| s == target || changed[s] == 0);
        println!("tool {tool:12} changes: {} -> {}", line.join(", "), if ok { "only its own stem" } else { "UNEXPECTED" });
    }

    // 2. Every parameter.
    let mut result: Vec<(usize, &str, String)> = Vec::new();
    let mut suspects: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut refs: BTreeMap<String, Audio> = BTreeMap::new();
    for (i, p) in params.iter().enumerate() {
        let group = group_of(p.id);
        let own_switch = p.id == format!("{}On", tool_of(p.id));
        let base = if own_switch { defaults.clone() } else { context(&group) };
        let key = if own_switch { "mix".to_owned() } else { group.clone() };
        if !refs.contains_key(&key) {
            let r = rig.render(&base);
            refs.insert(key.clone(), r);
        }
        let mut acts = false;
        for v in [p.min, p.max] {
            let mut values = base.clone();
            values[i] = v;
            let out = rig.render(&values);
            if !finite(&out) {
                println!("NON-FINITE output: {} at {v}", p.id);
            }
            if differs(n, &out, &refs[&key]) {
                acts = true;
                break;
            }
        }
        if acts {
            result.push((i, "acts", String::new()));
        } else {
            suspects.entry(group).or_default().push(i);
        }
        if i % 100 == 99 {
            println!("{} of {} parameters, {} renders", i + 1, params.len(), rig.renders);
        }
    }
    for (group, mut left) in suspects {
        let tool = group.split('.').next().unwrap_or("mix");
        let mut rng = 0x9e37_79b9u32 ^ left[0] as u32;
        for state in 1..=40 {
            if left.is_empty() {
                break;
            }
            let mut values = context(&group);
            for (i, p) in params.iter().enumerate() {
                let forced = values[i] != defaults[i];
                if tool_of(p.id) == tool && !forced && !held(p.id) && p.id != format!("{tool}On") {
                    rng ^= rng << 13;
                    rng ^= rng >> 17;
                    rng ^= rng << 5;
                    values[i] = value(p, (rng >> 8) as f32 / 16_777_216.0);
                }
            }
            let reference = rig.render(&values);
            if silent(&reference) || !finite(&reference) {
                continue;
            }
            left.retain(|&i| {
                let acts = [params[i].min, params[i].max].into_iter().any(|t| {
                    let mut v = values.clone();
                    v[i] = t;
                    differs(n, &rig.render(&v), &reference)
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
    let mut out = String::from("index\tid\tresult\tstate\n");
    for (i, r, s) in &result {
        out += &format!("{i}\t{}\t{r}\t{s}\n", params[*i].id);
    }
    std::fs::write(&args[3], out).expect("write");
    let count = |k: &str| result.iter().filter(|r| r.1 == k).count();
    println!("acts {}, conditional {}, DEAD {} of {} ({} renders, {:.0} s)", count("acts"), count("conditional"), count("DEAD"), params.len(), rig.renders, t0.elapsed().as_secs_f32());
}
