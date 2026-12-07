//! Check 3, the multiband on drums keyed by its own stem against its Internal detector (-23 dBFS apart in
//! h3keys, from the start to the end). Is the key out of step, or does an external key skip what comes
//! before the compressor in the band (gate, de-expander)? Three settings: as h3keys has them; with the
//! other sections of the band off; and, on those, the key a few samples early and late.
//!
//!   h3mbkey IN.wav MODEL.onnx
use h7probe::*;
use stem_master::StemMaster;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[2]);
    let n = rig.len();
    let drums = rig.stem(1);
    let shifted = |k: i64| -> Stereo { [0, 1].map(|c| (0..n as i64).map(|i| if i - k >= 0 && i - k < n as i64 { drums[c][(i - k) as usize] } else { 0.0 }).collect()) };
    let build = |rig: &Rig, others_off: bool, external: bool| {
        let mut v = rig.defaults.clone();
        v[rig.at("mbandOn")] = 1.0;
        v[rig.at("mbandBandCount")] = 4.0;
        v[rig.at("drumsSolo")] = 1.0;
        v[rig.at("mbandStem")] = 1.0;
        for b in 1..=4 {
            v[rig.at(&format!("mbandB{b}CompKeySource"))] = f32::from(u8::from(external));
            v[rig.at(&format!("mbandB{b}CompThreshold"))] = -40.0;
            v[rig.at(&format!("mbandB{b}CompRatio"))] = 8.0;
            v[rig.at(&format!("mbandB{b}CompOn"))] = 1.0;
            if others_off {
                for s in ["Gate", "Decomp", "Deexp"] {
                    v[rig.at(&format!("mbandB{b}{s}On"))] = 0.0;
                }
            }
        }
        if others_off {
            v[rig.at("mbandLimitOn")] = 0.0;
        }
        if external {
            v[rig.at("mbandExtKey")] = 2.0;
        }
        v
    };
    for (label, others_off) in [("as h3keys has it", false), ("gate, de-expander, limiter off", true)] {
        rig.side = None;
        let internal = rig.render(&build(&rig, others_off, false));
        let own = rig.render(&build(&rig, others_off, true));
        let from = 12_000;
        println!("{label}: Internal against tool off... own stem as key vs Internal {:.1} dBFS (from 0.25 s {:.1})", db(rig.diff(&own, &internal, 0)), db(rig.diff(&own, &internal, from)));
        if others_off {
            // The same key through the plugin sidechain, shifted: which shift matches the Internal detector best?
            let mut v = build(&rig, others_off, true);
            v[rig.at("mbandExtKey")] = 0.0;
            for k in [-3047i64, -1024, -256, -64, -16, -4, -2, -1, 0, 1, 2, 4, 16, 64, 256, 1024, 3047] {
                rig.side = Some(shifted(k));
                let out = rig.render(&v);
                println!("   sidechain = own stem shifted by {k:+5} samples: vs Internal {:.1} dBFS (from 0.25 s {:.1})", db(rig.diff(&out, &internal, 0)), db(rig.diff(&out, &internal, from)));
            }
            rig.side = None;
        }
    }
}
