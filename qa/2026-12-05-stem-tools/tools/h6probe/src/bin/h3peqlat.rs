//! Check 2, the PrecisionEQ rows that failed in h3route: with the PEQ on the vocals, are the other
//! stems changed, or only delayed by something other than the reported latency? For each Linear
//! Phase Quality (and each window), the reported latency, the difference to tools-off aligned by the
//! reported latency, and the lag at which the two are closest (search +-20000 samples).
//!
//!   h3peqlat IN.wav MODEL.onnx
use h7probe::*;
use olm_api::Kind;
use stem_master::StemMaster;

/// Lag d (samples, out later than ref by d beyond the reported latencies) with the smallest squared error.
fn best_lag(out: &Audio, reference: &Audio, n: usize) -> (i64, f32) {
    let (a0, b0) = (out.latency as i64, reference.latency as i64);
    let (from, len) = (30_000i64, 8192i64);
    let mut best = (0i64, f64::MAX);
    for d in -20_000i64..=20_000 {
        let mut e = 0.0f64;
        for i in from..from + len {
            let (x, y) = ((i + a0 + d) as usize, (i + b0) as usize);
            if x >= n || y >= n {
                e = f64::MAX;
                break;
            }
            e += f64::from(out.data[x] - reference.data[y]).powi(2);
        }
        if e < best.1 {
            best = (d, e);
        }
    }
    let rms = (best.1 / len as f64).sqrt() as f32;
    (best.0, db(rms))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[2]);
    let n = rig.len();
    let solo = |rig: &Rig, base: &[f32], q: usize| {
        let mut v = base.to_vec();
        v[rig.at(&format!("{}Solo", STEMS[q]))] = 1.0;
        v
    };
    let off: Vec<Audio> = (0..4).map(|q| rig.render(&solo(&rig, &rig.defaults.clone(), q))).collect();
    println!("tools off: reported latency {}", off[0].latency);
    let Kind::Choice(qualities) = rig.params[rig.at("peqLinearPhaseQuality")].kind else { panic!("quality") };
    let Kind::Choice(windows) = rig.params[rig.at("peqWindowShape")].kind else { panic!("window") };
    println!("qualities {qualities:?}, windows {windows:?}");
    let mut cases: Vec<(String, Vec<(&str, f32)>)> = (0..qualities.len()).map(|q| (format!("quality {}", qualities[q]), vec![("peqLinearPhaseQuality", q as f32)])).collect();
    cases.push(("default quality, window 1".into(), vec![("peqWindowShape", 1.0)]));
    cases.push(("default quality, tightening 100".into(), vec![("peqWindowParameter", 100.0)]));
    for (label, set) in cases {
        let mut v = rig.defaults.clone();
        for (id, x) in [("peqOn", 1.0), ("peqB1On", 1.0), ("peqB1Freq", 800.0), ("peqB1Q", 0.3), ("peqB1Gain", -18.0)].iter().chain(&set) {
            v[rig.at(id)] = *x;
        }
        for q in 0..4 {
            let out = rig.render(&solo(&rig, &v, q));
            let (lag, rms) = best_lag(&out, &off[q], 2 * n);
            if label == "quality Medium" || label == "quality Maximum" {
                let len = n - out.latency.max(off[q].latency);
                let profile: Vec<String> = (0..len).step_by(8192).map(|k| {
                    let e = (k + 8192).min(len);
                    let w = (0..2).fold(0.0f32, |w, c| (k..e).fold(w, |w, i| w.max((out.data[c * n + i + out.latency] - off[q].data[c * n + i + off[q].latency]).abs())));
                    format!("{:.0}", db(w))
                }).collect();
                println!("{label:32} stem {:6}: difference per 8192 samples from the start, dBFS: {}", STEMS[q], profile.join(" "));
            }
            if label == "quality Medium" && q == 1 {
                let len = n - out.latency.max(off[q].latency);
                let at = |c: usize, i: usize| (out.data[c * n + i + out.latency], off[q].data[c * n + i + off[q].latency]);
                let bad: Vec<usize> = (0..len).filter(|&i| (0..2).any(|c| (at(c, i).0 - at(c, i).1).abs() > 1e-5)).collect();
                println!("drums, Medium: {} samples differ; first {:?}, last {:?} (aligned index); the reported latency is {}", bad.len(), bad.first(), bad.last(), out.latency);
                let prof: Vec<String> = (0..4096).step_by(256).map(|k| format!("{:.0}", db((k..k + 256).fold(0.0f32, |w, i| w.max((at(0, i).0 - at(0, i).1).abs()))))).collect();
                println!("drums, Medium, left channel, per 256 samples of the first 4096: {}", prof.join(" "));
                println!("drums, Medium, first output samples (raw, unaligned) {:?}", &out.data[..6]);
                println!("drums, Medium, first output samples aligned {:?} vs off {:?}", (0..4).map(|i| at(0, i).0).collect::<Vec<_>>(), (0..4).map(|i| at(0, i).1).collect::<Vec<_>>());
            }
            println!("{label:32} stem {:6}: reported latency {:5}, difference to tools off at the reported latency {:6.1} dBFS; closest at {:+5} samples from it (rms error there {:.1} dBFS)",
                STEMS[q], out.latency, db(rig.diff(&out, &off[q], 0)), lag, rms);
        }
    }
}
