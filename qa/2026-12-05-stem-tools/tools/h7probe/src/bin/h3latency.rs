//! Check 5: with every tool on and doing nothing the output is the input, later by the reported
//! latency, and that latency is the measured one: the null at the reported delay against one sample
//! earlier and later, and the best lag by correlation. Cases of the author's latency table (48 kHz).
//! "Do nothing" is stated per tool below; "as they come" (defaults) is measured beside it.
//!
//!   h3latency IN.wav MODEL.onnx
use h7probe::*;
use stem_master::StemMaster;

type Settings = Vec<(String, f32)>;

fn s(id: &str, v: f32) -> (String, f32) {
    (id.to_owned(), v)
}

/// The settings under which a tool passes its stem through unchanged, only later.
fn neutral(rig: &Rig, tool: &str) -> Settings {
    match tool {
        "voxComp" => vec![s("voxCompRatio1", 1.0), s("voxCompRatio2", 1.0), s("voxCompThreshold1", 0.0), s("voxCompThreshold2", 0.0)],
        "voxSone" | "drumSone" | "drumRestore" | "bassOver" | "drumOver" | "voxOver" => vec![s(&format!("{tool}Mix"), 0.0)],
        "mband" => rig.params.iter().filter(|p| p.id.starts_with("mbandB") && ["GateOn", "CompOn", "DecompOn", "DeexpOn"].iter().any(|e| p.id.ends_with(e))).map(|p| s(p.id, 0.0)).chain([s("mbandLimitOn", 0.0)]).collect(),
        _ => vec![],
    }
}

struct Case {
    name: &'static str,
    table: usize,
    tools: &'static [&'static str],
    extra: Settings,
}

fn measure(rig: &Rig, out: &Audio) -> (f32, f32, f32, i64) {
    let n = rig.len();
    let (rate, l) = (rig.rate as usize, out.latency);
    let at = |lag: i64| {
        let (from, to) = (rate / 10, n - l - 70);
        (0..2).fold(0.0f32, |w, c| (from..to).fold(w, |w, i| w.max((out.data[c * n + (i as i64 + lag) as usize] - rig.input[c][i]).abs())))
    };
    let corr = |lag: i64| (0..2).map(|c| (rate / 10..n - l - 70).map(|i| f64::from(out.data[c * n + (i as i64 + lag) as usize]) * f64::from(rig.input[c][i])).sum::<f64>()).sum::<f64>();
    let l = l as i64;
    let best = (l - 64.min(l)..=l + 64).max_by(|a, b| corr(*a).total_cmp(&corr(*b))).expect("lags");
    (db(at(l)), db(at(l - 1.min(l))), db(at(l + 1)), best)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[2]);
    let all: &[&str] = &["voxComp", "voxSone", "drumSone", "drumRestore", "mband", "drumPunch", "drumClip", "bassOver", "drumOver", "voxOver", "supp", "deq", "peq"];
    let cases = vec![
        Case { name: "nothing on", table: 0, tools: &[], extra: vec![] },
        Case { name: "DynEQ", table: 0, tools: &["deq"], extra: vec![] },
        Case { name: "DynEQ, look-ahead 20 ms", table: 960, tools: &["deq"], extra: vec![s("deqLookaheadOn", 1.0), s("deqLookaheadMs", 20.0)] },
        Case { name: "Suppressor", table: 2047, tools: &["supp"], extra: vec![] },
        Case { name: "PrecisionEQ, Low", table: 1024, tools: &["peq"], extra: vec![s("peqLinearPhaseQuality", 0.0)] },
        Case { name: "PrecisionEQ, Medium", table: 2048, tools: &["peq"], extra: vec![s("peqLinearPhaseQuality", 1.0)] },
        Case { name: "PrecisionEQ, High", table: 4096, tools: &["peq"], extra: vec![s("peqLinearPhaseQuality", 2.0)] },
        Case { name: "PrecisionEQ, Maximum", table: 8192, tools: &["peq"], extra: vec![s("peqLinearPhaseQuality", 3.0)] },
        Case { name: "Suppressor and PrecisionEQ on the vocals", table: 4095, tools: &["supp", "peq"], extra: vec![] },
        Case { name: "Suppressor on the vocals, PrecisionEQ on the drums", table: 2048, tools: &["supp", "peq"], extra: vec![s("peqStem", 1.0)] },
        Case { name: "Suppressor, DynEQ, PrecisionEQ, compressor, DualSone on the vocals", table: 6342, tools: &["supp", "deq", "peq", "voxComp", "voxSone"], extra: vec![s("deqStem", 0.0)] },
        Case { name: "drum overtones, Punch & Energy, clipper", table: 2719, tools: &["drumOver", "drumPunch", "drumClip"], extra: vec![] },
        Case { name: "every tool on, each on its start stem", table: 8029, tools: all, extra: vec![] },
        Case { name: "worst case: all on the vocals that can be, PrecisionEQ Maximum, DynEQ look-ahead 20 ms", table: 16494, tools: &["voxComp", "voxSone", "mband", "voxOver", "supp", "deq", "peq"], extra: vec![s("mbandStem", 0.0), s("deqStem", 0.0), s("peqLinearPhaseQuality", 3.0), s("deqLookaheadOn", 1.0), s("deqLookaheadMs", 20.0)] },
    ];
    let build = |rig: &Rig, tools: &[&str], extra: &Settings, do_nothing: bool| {
        let mut v = rig.defaults.clone();
        for t in tools {
            v[rig.at(&format!("{t}On"))] = 1.0;
            if do_nothing {
                for (id, x) in neutral(rig, t) {
                    v[rig.at(&id)] = x;
                }
            }
        }
        for (id, x) in extra {
            v[rig.at(id)] = *x;
        }
        v
    };
    println!("each tool alone: do nothing | as it comes (difference to the delayed input, dBFS)");
    for t in all {
        let v = build(&rig, &[t], &vec![], true);
        let quiet = rig.render(&v);
        let v = build(&rig, &[t], &vec![], false);
        let plain = rig.render(&v);
        println!("  {t:12} latency {:5}: {:7.1} | {:7.1}", quiet.latency, measure(&rig, &quiet).0, measure(&rig, &plain).0);
    }
    println!("\ncases (table = REPORT 9.8 at 48 kHz): reported latency, null at it / one earlier / one later, best lag by correlation");
    for case in cases {
        let v = build(&rig, case.tools, &case.extra, true);
        let out = rig.render(&v);
        let again = rig.render(&v);
        let (null, early, late, best) = measure(&rig, &out);
        let v = build(&rig, case.tools, &case.extra, false);
        let plain = rig.render(&v);
        let ok = out.latency == case.table && null < -100.0 && best == out.latency as i64;
        println!("  {}\n    reported {:5} (table {:5}) | null {:7.1} / {:6.1} / {:6.1} dBFS | best lag {:5} | repeat {} | as they come {:6.1} dBFS -> {}",
            case.name, out.latency, case.table, null, early, late, best, if again == out { "same" } else { "DIFFERS" }, measure(&rig, &plain).0, if ok { "ok" } else { "CHECK" });
    }
}
