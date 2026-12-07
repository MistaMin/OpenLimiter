//! Check 2, second route, the states where "whole mix change = sum of the stems' changes" was not within
//! rounding in h3route: for each random state of a tool on a stem, the deviation, whether the whole-mix
//! render and the four solo renders repeat, and where in time the deviation is.
//!
//!   h3sum IN.wav SIDE.wav MODEL.onnx TOOL STEM_INDEX STATES
use h7probe::*;
use olm_api::Kind;
use stem_master::StemMaster;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rig = Rig::new(StemMaster::default(), &a[1], Some(&a[2]), &a[3]);
    let (tool, target, states): (&str, usize, usize) = (&a[4], a[5].parse().expect("stem"), a[6].parse().expect("states"));
    let n = rig.len();
    let solo = |rig: &Rig, base: &[f32], q: usize| {
        let mut v = base.to_vec();
        v[rig.at(&format!("{}Solo", STEMS[q]))] = 1.0;
        v
    };
    let defaults = rig.defaults.clone();
    let off: Vec<Audio> = (0..4).map(|q| rig.render(&solo(&rig, &defaults, q))).collect();
    let full_off = rig.render(&defaults);
    let stem_param = rig.has(&format!("{tool}Stem"));
    let mut base = context(&rig, tool);
    if let Some(i) = stem_param {
        let Kind::Choice(labels) = rig.params[i].kind else { panic!("choice") };
        let c = labels.iter().position(|l| l.eq_ignore_ascii_case(STEMS[target])).expect("stem offered");
        base[i] = c as f32;
    }
    let mut rng = 0x2545_f491u32 ^ (target as u32) << 7 ^ tool.len() as u32;
    for state in 0..states {
        let mut values = if state == 0 { base.clone() } else { random_state(&rig, &base, tool, &mut rng) };
        if let Some(i) = stem_param {
            values[i] = base[i];
        }
        let outs: Vec<Audio> = (0..4).map(|q| rig.render(&solo(&rig, &values, q))).collect();
        let again: Vec<bool> = (0..4).map(|q| rig.render(&solo(&rig, &values, q)) == outs[q]).collect();
        let full = rig.render(&values);
        let full_again = rig.render(&values) == full;
        let len = n - outs.iter().map(|o| o.latency).chain([full.latency, full_off.latency]).max().unwrap_or(0);
        let mut worst = (0.0f32, 0usize, 0usize);
        for c in 0..2 {
            for i in 0..len {
                let whole = full.data[c * n + i + full.latency] - full_off.data[c * n + i + full_off.latency];
                let parts: f32 = (0..4).map(|q| outs[q].data[c * n + i + outs[q].latency] - off[q].data[c * n + i + off[q].latency]).sum();
                if (whole - parts).abs() > worst.0 {
                    worst = ((whole - parts).abs(), c, i);
                }
            }
        }
        if db(worst.0) > -100.0 {
            let (c, i0) = (worst.1, worst.2);
            println!("  latencies: solo renders {:?}, whole {}, tools-off whole {}, solo refs {:?}", outs.iter().map(|o| o.latency).collect::<Vec<_>>(), full.latency, full_off.latency, off.iter().map(|o| o.latency).collect::<Vec<_>>());
            for i in i0.saturating_sub(3)..=(i0 + 3).min(len - 1) {
                let whole = full.data[c * n + i + full.latency] - full_off.data[c * n + i + full_off.latency];
                let parts: Vec<f32> = (0..4).map(|q| outs[q].data[c * n + i + outs[q].latency] - off[q].data[c * n + i + off[q].latency]).collect();
                println!("  sample {i}: whole {whole:+.6}; parts {:+.6?}; their sum {:+.6}; full on {:+.6} off {:+.6}", parts, parts.iter().sum::<f32>(), full.data[c * n + i + full.latency], full_off.data[c * n + i + full_off.latency]);
            }
        }
        println!("state {state:2}: deviation {:7.1} dBFS at sample {} (channel {}), latency {}; solo renders repeat {:?}, whole mix repeats {full_again}", db(worst.0), worst.2, worst.1, full.latency, again);
    }
}
