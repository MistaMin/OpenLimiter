//! Check 4: the Suppressor's Unmask. Writes outputs as raw floats for tools/unmask.py:
//! (a) in the module, on the other stem and on the vocals, keyed by eight partials, by silence, with
//! no key, with the Sidechain switch off, at depth 0, by a stem and by its own stem; (b) the crate
//! alone on real stems at two levels and on two different stems with the same key.
//!
//!   h3unmask IN.wav MODEL.onnx OUTDIR
use h7probe::*;
use olm_api::Module;
use reso_suppress::ResonanceSuppressor;
use stem_master::StemMaster;

pub const PARTIALS: [f64; 8] = [344.0, 750.0, 1219.0, 1688.0, 2250.0, 2906.0, 3750.0, 4875.0];

fn save(dir: &str, name: &str, latency: usize, data: &[f32]) {
    let mut b = (latency as u32).to_le_bytes().to_vec();
    data.iter().for_each(|v| b.extend(v.to_le_bytes()));
    std::fs::write(format!("{dir}/{name}.f32"), b).expect("write");
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = &a[3];
    std::fs::create_dir_all(dir).expect("dir");
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[2]);
    let (n, rate) = (rig.len(), f64::from(rig.rate));
    let partials: Stereo = {
        let x: Vec<f32> = (0..n).map(|i| PARTIALS.iter().map(|f| 0.1 * (std::f64::consts::TAU * f * i as f64 / rate).sin()).sum::<f64>() as f32).collect();
        [x.clone(), x]
    };
    let zeros: Stereo = [vec![0.0; n], vec![0.0; n]];
    // (stem choice of the Suppressor, stem index)
    for (choice, target) in [(1.0f32, 3usize), (0.0, 0)] {
        let base = |rig: &Rig, on: bool, extra: &[(&str, f32)]| {
            let mut v = rig.defaults.clone();
            for (id, x) in [("suppOn", f32::from(u8::from(on))), ("suppStem", choice), ("suppSidechain", 1.0), ("suppUnmask", 1.0), ("suppDepth", 100.0), ("suppSharpness", 100.0)].iter().chain(extra) {
                v[rig.at(id)] = *x;
            }
            v[rig.at(&format!("{}Solo", STEMS[target]))] = 1.0;
            v
        };
        let own = (target + 1) as f32;
        let runs: Vec<(&str, bool, Vec<(&str, f32)>, Option<&Stereo>)> = vec![
            ("off", false, vec![], None),
            ("partials", true, vec![], Some(&partials)),
            ("silent-key", true, vec![], Some(&zeros)),
            ("no-key", true, vec![], None),
            ("sidechain-switch-off", true, vec![("suppSidechain", 0.0)], Some(&partials)),
            ("sidechain-switch-off-no-unmask", true, vec![("suppSidechain", 0.0), ("suppUnmask", 0.0)], Some(&partials)),
            ("depth0", true, vec![("suppDepth", 0.0)], Some(&partials)),
            ("keyed-by-vocals", true, vec![("suppExtKey", 1.0)], None),
            ("keyed-by-drums", true, vec![("suppExtKey", 2.0)], None),
            ("keyed-by-vocals-switch-off", true, vec![("suppSidechain", 0.0), ("suppExtKey", 1.0)], None),
            ("keyed-by-vocals-switch-off-unmask-off", true, vec![("suppSidechain", 0.0), ("suppExtKey", 1.0), ("suppUnmask", 0.0)], None),
            ("keyed-by-own", true, vec![("suppExtKey", own)], Some(&partials)),
            ("no-key-unmask-off", true, vec![("suppUnmask", 0.0)], None),
            ("sidechain-on-unmask-off", true, vec![("suppUnmask", 0.0)], Some(&partials)),
            ("keyed-by-own-unmask-off", true, vec![("suppExtKey", own), ("suppUnmask", 0.0)], Some(&partials)),
        ];
        let mut outs = std::collections::BTreeMap::new();
        for (name, on, extra, side) in runs {
            rig.side = side.cloned();
            let v = base(&rig, on, &extra);
            let out = rig.render(&v);
            assert!(rig.render(&v) == out, "{name} did not repeat");
            save(dir, &format!("{}-{name}", STEMS[target]), out.latency, &out.data);
            outs.insert(name, out);
        }
        let d = |x: &str, y: &str| db(rig.diff(&outs[x], &outs[y], 0));
        println!("Suppressor on {}: latency {}", STEMS[target], outs["partials"].latency);
        println!("  silent key vs tool off {:.1} dBFS; depth 0 with a loud key vs off {:.1}", d("silent-key", "off"), d("depth0", "off"));
        println!("  no key vs off {:.1}; sidechain switch off, loud key: unmask on vs unmask off {:.1}", d("no-key", "off"), d("sidechain-switch-off", "sidechain-switch-off-no-unmask"));
        println!("  own stem as key vs no key: unmask on {:.1}, unmask off {:.1} (bit equal: {} / {})", d("keyed-by-own", "no-key"), d("keyed-by-own-unmask-off", "no-key-unmask-off"),
            outs["keyed-by-own"] == outs["no-key"], outs["keyed-by-own-unmask-off"] == outs["no-key-unmask-off"]);
        println!("  Unmask ON, loud key: Sidechain switch off vs on {:.1} dBFS (bit equal: {}); Unmask OFF, loud key: switch off vs on {:.1} dBFS (bit equal: {}); Unmask on vs off with the switch on {:.1}",
            d("sidechain-switch-off", "partials"), outs["sidechain-switch-off"] == outs["partials"], d("sidechain-switch-off-no-unmask", "sidechain-on-unmask-off"), outs["sidechain-switch-off-no-unmask"] == outs["sidechain-on-unmask-off"], d("partials", "sidechain-on-unmask-off"));
        println!("  stem key (vocals), Unmask ON: Sidechain switch off vs on {:.1} dBFS (bit equal: {}); Unmask OFF with the switch off against tool off {:.1} dBFS",
            d("keyed-by-vocals-switch-off", "keyed-by-vocals"), outs["keyed-by-vocals-switch-off"] == outs["keyed-by-vocals"], d("keyed-by-vocals-switch-off-unmask-off", "off"));
        println!("  loud partial key vs off {:.1}; keyed by vocals vs off {:.1}; by drums vs off {:.1}", d("partials", "off"), d("keyed-by-vocals", "off"), d("keyed-by-drums", "off"));
    }
    // (b) The crate alone on real stems, the same partial key.
    let stems: Vec<Stereo> = (0..4).map(|q| rig.stem(q)).collect();
    for (q, s) in stems.iter().enumerate() {
        save(dir, &format!("stem-{}", STEMS[q]), 0, &[s[0].clone(), s[1].clone()].concat());
    }
    let quieter: Stereo = [0, 1].map(|c| stems[3][c].iter().map(|v| v * 0.1).collect());
    for (name, target) in [("crate-other", &stems[3]), ("crate-other-20dB", &quieter), ("crate-vocals", &stems[0])] {
        let mut m = ResonanceSuppressor::default();
        let at = |id: &str, m: &ResonanceSuppressor| m.params().iter().position(|p| p.id == id).expect("param");
        m.prepare(rig.rate, BLOCK);
        for (id, v) in [("sidechain", 1.0), ("depth", 100.0), ("sharpness", 100.0)] {
            let i = at(id, &m);
            m.set_param(i, v);
        }
        m.set_unmask(true);
        m.reset();
        let (mut l, mut r) = (target[0].clone(), target[1].clone());
        for k in (0..n).step_by(BLOCK) {
            let e = (k + BLOCK).min(n);
            m.process_keyed(&mut l[k..e], &mut r[k..e], &partials[0][k..e], &partials[1][k..e]);
        }
        save(dir, name, m.latency(), &[l, r].concat());
        save(dir, &format!("{name}-in"), 0, &[target[0].clone(), target[1].clone()].concat());
    }
    println!("outputs written to {dir}");
}
