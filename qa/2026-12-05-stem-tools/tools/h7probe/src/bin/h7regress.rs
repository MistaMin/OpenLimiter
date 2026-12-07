//! Does anything else change between 3769584 and dc2a558 in how the keyed tools are fed? The nine cases of h3keys (the five keyed
//! tools, some behind another tool on the same stem), each in these scenarios: Internal detector, tool off, Ext Key Sidechain with no
//! sidechain, with a silent one, with noise, each of the four stem keys, and a stem key with noise in the sidechain. The raw outputs go
//! to OUTDIR for tools/keys_compare.py, which sets the two builds side by side bit for bit. The Suppressor's Floor is set to -80 dB so
//! that its new default (07d50dc) does not hide anything else.
//!
//!   h7regress IN.wav SIDE.wav MODEL.onnx OUTDIR
use h7probe::*;
use stem_master::StemMaster;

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
        Case { name: "Suppressor on vocals", tool: "supp", stem: 0, internal: internal(&supp, "Sidechain"), external: supp, front: vec![s("suppFloor", -80.0)] },
    ]
}

fn save(dir: &str, name: &str, a: &Audio) {
    let mut b = (a.latency as u32).to_le_bytes().to_vec();
    a.data.iter().for_each(|v| b.extend(v.to_le_bytes()));
    std::fs::write(format!("{dir}/{name}.f32"), b).expect("write");
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let noise = read(&a[2]).0;
    let dir = &a[4];
    std::fs::create_dir_all(dir).expect("dir");
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[3]);
    let n = rig.len();
    let zeros: Stereo = [vec![0.0; n], vec![0.0; n]];
    for (k, case) in cases().into_iter().enumerate() {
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
        let mut scenarios: Vec<(String, Vec<f32>, Option<&Stereo>)> = vec![
            ("internal".into(), build(&rig, &case.internal, 0.0, true), None),
            ("off".into(), build(&rig, &case.external, 0.0, false), None),
            ("none".into(), build(&rig, &case.external, 0.0, true), None),
            ("silent".into(), build(&rig, &case.external, 0.0, true), Some(&zeros)),
            ("noise".into(), build(&rig, &case.external, 0.0, true), Some(&noise)),
        ];
        for x in 0..4 {
            scenarios.push((format!("stem{x}"), build(&rig, &case.external, (x + 1) as f32, true), None));
        }
        scenarios.push(("stem0-noise".into(), build(&rig, &case.external, 1.0, true), Some(&noise)));
        // the tool on its own detector with a sidechain connected: the key is handed over and must not be used
        scenarios.push(("internal-noise".into(), build(&rig, &case.internal, 0.0, true), Some(&noise)));
        for (name, v, side) in scenarios {
            rig.side = side.cloned();
            let out = rig.render(&v);
            save(dir, &format!("case{k}-{name}"), &out);
        }
        println!("case {k}: {} done", case.name);
    }
    rig.side = None;
    println!("{} renders", rig.renders);
}
