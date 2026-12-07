//! Check 3: Key Source with Ext Key, on real stems. Route A: a tool keyed by stem X must give the
//! very same output as the tool on Sidechain when the plugin's sidechain is exactly stem X (the
//! module's own stem, as separated), and a different one when that sidechain is one sample late, so
//! the stem key reaches the tool in step. Route B: a tool keyed by its own stem against its own
//! Internal detector. Also: no sidechain, a silent sidechain, and a stem key ignoring the sidechain.
//! Each case also behind another tool on the same stem, so the key has to be delayed.
//!
//!   h3keys IN.wav SIDE.wav MODEL.onnx
use h7probe::*;
use stem_master::StemMaster;

/// 0.25 s: the comparisons are also made from here on (the gate of the stems opens over 5 ms after a reset;
/// a render with a PrecisionEQ in it cannot start from a reset and starts with the sidechain history of the pass before).
const FROM: usize = 12_000;

struct Case {
    name: &'static str,
    tool: &'static str,
    stem: usize,
    /// Settings that make the tool depend strongly on its external key.
    external: Vec<(String, f32)>,
    /// What "its own detector" is: settings that replace the external ones.
    internal: Vec<(String, f32)>,
    /// Another tool on the same stem in front of it (id, value).
    front: Vec<(String, f32)>,
}

fn s(id: &str, v: f32) -> (String, f32) {
    (id.to_owned(), v)
}

fn cases() -> Vec<Case> {
    let comp: Vec<_> = [s("voxCompKeySource", 1.0), s("voxCompThreshold1", -40.0), s("voxCompThreshold2", -40.0), s("voxCompRatio1", 8.0), s("voxCompRatio2", 8.0)].into();
    let restore: Vec<_> = [s("drumRestoreKeySource", 1.0)].into();
    let mut multi = Vec::new();
    for b in 1..=4 {
        multi.extend([s(&format!("mbandB{b}CompKeySource"), 1.0), s(&format!("mbandB{b}CompThreshold"), -40.0), s(&format!("mbandB{b}CompRatio"), 8.0)]);
    }
    let deq: Vec<_> = [s("deqB1On", 1.0), s("deqB1Dyn", 1.0), s("deqB1Thresh", -40.0), s("deqB1Range", -18.0), s("deqB1Freq", 200.0), s("deqB1Q", 0.4), s("deqB1Source", 5.0)].into();
    let supp: Vec<_> = [s("suppSidechain", 1.0), s("suppDepth", 100.0), s("suppSharpness", 100.0)].into();
    let internal = |ids: &[(String, f32)], key: &str| ids.iter().map(|(i, v)| if i.ends_with(key) { (i.clone(), 0.0) } else { (i.clone(), *v) }).collect::<Vec<_>>();
    let front_supp = vec![s("suppOn", 1.0), s("suppDepth", 0.0), s("suppStem", 0.0)];
    let front_peq = vec![s("peqOn", 1.0), s("peqStem", 1.0)];
    let mut deq_vocals = deq.clone();
    deq_vocals.push(s("deqStem", 0.0));
    let deq_bass = {
        let mut v = deq.clone();
        v.push(s("deqStem", 2.0));
        v
    };
    vec![
        Case { name: "compressor on vocals", tool: "voxComp", stem: 0, internal: internal(&comp, "KeySource"), external: comp.clone(), front: vec![] },
        Case { name: "compressor behind a Suppressor", tool: "voxComp", stem: 0, internal: internal(&comp, "KeySource"), external: comp, front: front_supp.clone() },
        Case { name: "Dynamics Restore on drums", tool: "drumRestore", stem: 1, internal: internal(&restore, "KeySource"), external: restore.clone(), front: vec![] },
        Case { name: "Dynamics Restore behind PrecisionEQ", tool: "drumRestore", stem: 1, internal: internal(&restore, "KeySource"), external: restore, front: front_peq.clone() },
        Case { name: "Multiband on drums", tool: "mband", stem: 1, internal: internal(&multi, "KeySource"), external: multi.clone(), front: vec![] },
        Case { name: "Multiband behind PrecisionEQ", tool: "mband", stem: 1, internal: internal(&multi, "KeySource"), external: multi, front: front_peq },
        Case { name: "DynEQ on bass", tool: "deq", stem: 2, internal: internal(&deq_bass, "Source"), external: deq_bass, front: vec![] },
        Case { name: "DynEQ on vocals behind a Suppressor", tool: "deq", stem: 0, internal: internal(&deq_vocals, "Source"), external: deq_vocals, front: front_supp },
        Case { name: "Suppressor on vocals", tool: "supp", stem: 0, internal: internal(&supp, "Sidechain"), external: supp, front: vec![] },
    ]
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let noise = read(&a[2]).0;
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[3]);
    let n = rig.len();
    let stems: Vec<Stereo> = (0..4).map(|q| rig.stem(q)).collect();
    let sum_error = (0..2).fold(0.0f32, |w, c| (0..n).fold(w, |w, i| w.max((rig.input[c][i] - stems.iter().map(|s| s[c][i]).sum::<f32>()).abs())));
    println!("stems taken from the module: their sum differs from the input by {:.1} dBFS at most", db(sum_error));
    let late = |x: &Stereo| -> Stereo { [0, 1].map(|c| std::iter::once(0.0).chain(x[c][..n - 1].iter().copied()).collect()) };
    let zeros: Stereo = [vec![0.0; n], vec![0.0; n]];
    for case in cases() {
        let build = |rig: &Rig, settings: &[(String, f32)], ext: f32, on: bool| {
            let mut v = rig.defaults.clone();
            for (id, x) in case.front.iter().chain(settings) {
                v[rig.at(id)] = *x;
            }
            v[rig.at(&format!("{}On", case.tool))] = f32::from(u8::from(on));
            if case.tool == "mband" {
                v[rig.at("mbandBandCount")] = 4.0;
            }
            v[rig.at(&format!("{}ExtKey", case.tool))] = ext;
            v[rig.at(&format!("{}Solo", STEMS[case.stem]))] = 1.0;
            v
        };
        let mut run = |rig: &mut Rig, v: &[f32], side: Option<&Stereo>| {
            rig.side = side.cloned();
            let out = rig.render(v);
            assert!(rig.render(v) == out, "{}: a render did not repeat", case.name);
            out
        };
        let on_sidechain = build(&rig, &case.external, 0.0, true);
        let (internal_values, off_values) = (build(&rig, &case.internal, 0.0, true), build(&rig, &case.external, 0.0, false));
        let internal = run(&mut rig, &internal_values, None);
        let off = run(&mut rig, &off_values, None);
        let none = run(&mut rig, &on_sidechain, None);
        let silent = run(&mut rig, &on_sidechain, Some(&zeros));
        let noisy = run(&mut rig, &on_sidechain, Some(&noise));
        let d = |x: &Audio, y: &Audio| db(rig.diff(x, y, 0));
        println!("\n== {} ({}), latency {}", case.name, case.tool, noisy.latency);
        println!("  Internal against tool off {:.1} dBFS", d(&internal, &off));
        println!("  External, Ext Key Sidechain: no sidechain vs off {:.1}, vs internal {:.1}, vs silent sidechain {:.1} | silent sidechain vs off {:.1}, vs internal {:.1} | noise sidechain vs internal {:.1}, vs no sidechain {:.1}",
            d(&none, &off), d(&none, &internal), d(&none, &silent), d(&silent, &off), d(&silent, &internal), d(&noisy, &internal), d(&noisy, &none));
        let mut by_stem = Vec::new();
        for x in 0..4 {
            let keyed = build(&rig, &case.external, (x + 1) as f32, true);
            let by_name = run(&mut rig, &keyed, None);
            let with_noise = run(&mut rig, &keyed, Some(&noise));
            let by_side = run(&mut rig, &on_sidechain, Some(&stems[x]));
            let one_late = run(&mut rig, &on_sidechain, Some(&late(&stems[x])));
            let d = |x: &Audio, y: &Audio| db(rig.diff(x, y, 0));
            let late = |x: &Audio, y: &Audio| db(rig.diff(x, y, FROM));
            let mut line = format!("  key {:6}: vs sidechain = that stem {:7.1} dBFS, one sample late {:6.1} | with a sidechain present too {:7.1} | vs tool off {:6.1} | from 0.25 s: {:.1} / {:.1}",
                STEMS[x], d(&by_name, &by_side), d(&by_name, &one_late), d(&by_name, &with_noise), d(&by_name, &off), late(&by_name, &by_side), late(&by_name, &one_late));
            if x == case.stem {
                line += &format!(" | own stem: vs Internal {:.1} (from 0.25 s {:.1}, from 0.5 s {:.1}), vs no key {:.1}", d(&by_name, &internal), late(&by_name, &internal), db(rig.diff(&by_name, &internal, 2 * FROM)), d(&by_name, &none));
            }
            println!("{line}");
            by_stem.push(by_name);
        }
        let mut same = Vec::new();
        for x in 0..4 {
            for y in x + 1..4 {
                if db(rig.diff(&by_stem[x], &by_stem[y], 0)) <= -100.0 {
                    same.push(format!("{}={}", STEMS[x], STEMS[y]));
                }
            }
        }
        println!("  stem keys that give the same output: {}", if same.is_empty() { "none".into() } else { same.join(", ") });
    }
    println!("\n{} renders", rig.renders);
}
