//! Check 3, how the key meets the audio: a burst of noise in the plugin sidechain at 0.9 s keys each tool
//! on its stem (settings under which the tool follows its key strongly); the stem's gain against the same
//! stem with the tool off, in input time (output aligned by the reported latency), says when the tool
//! starts to react relative to the burst, and when it lets go. Negative = before the burst.
//!
//!   h3onset IN.wav MODEL.onnx
use h7probe::*;
use stem_master::StemMaster;

fn s(id: &str, v: f32) -> (String, f32) {
    (id.to_owned(), v)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[2]);
    let n = rig.len();
    let rate = rig.rate as usize;
    let t0 = rate * 9 / 10;
    let burst_len = rate / 50;
    let mut rng = 0x1357_9bdfu32;
    let burst: Stereo = [0, 1].map(|_| {
        (0..n)
            .map(|i| {
                rng ^= rng << 13;
                rng ^= rng >> 17;
                rng ^= rng << 5;
                if i >= t0 && i < t0 + burst_len { 0.5 * ((rng >> 8) as f32 / 8_388_608.0 - 1.0) } else { 0.0 }
            })
            .collect()
    });
    let mut multi = vec![s("mbandBandCount", 4.0)];
    for b in 1..=4 {
        multi.extend([s(&format!("mbandB{b}CompKeySource"), 1.0), s(&format!("mbandB{b}CompThreshold"), -40.0), s(&format!("mbandB{b}CompRatio"), 8.0)]);
    }
    let cases: Vec<(&str, &str, usize, Vec<(String, f32)>, usize)> = vec![
        ("compressor", "voxComp", 0, vec![s("voxCompKeySource", 1.0), s("voxCompThreshold1", -40.0), s("voxCompThreshold2", -40.0), s("voxCompRatio1", 8.0), s("voxCompRatio2", 8.0)], 0),
        ("Dynamics Restore", "drumRestore", 1, vec![s("drumRestoreKeySource", 1.0)], 0),
        ("multiband", "mband", 1, multi.clone(), 0),
        ("multiband, key delayed by its latency", "mband", 1, multi, 3047),
        ("DynEQ", "deq", 2, vec![s("deqB1On", 1.0), s("deqB1Dyn", 1.0), s("deqB1Thresh", -40.0), s("deqB1Range", -18.0), s("deqB1Freq", 200.0), s("deqB1Q", 0.4), s("deqB1Source", 5.0), s("deqStem", 2.0)], 0),
        ("Suppressor, Unmask", "supp", 0, vec![s("suppSidechain", 1.0), s("suppUnmask", 1.0), s("suppDepth", 100.0), s("suppSharpness", 100.0)], 0),
        ("Suppressor, Unmask, Floor set to -80", "supp", 0, vec![s("suppSidechain", 1.0), s("suppUnmask", 1.0), s("suppDepth", 100.0), s("suppSharpness", 100.0), s("suppFloor", -80.0)], 0),
        ("Suppressor, Unmask, Floor set to -60", "supp", 0, vec![s("suppSidechain", 1.0), s("suppUnmask", 1.0), s("suppDepth", 100.0), s("suppSharpness", 100.0), s("suppFloor", -60.0)], 0),
    ];
    for (name, tool, stem, settings, key_shift) in cases {
        let mut off_v = rig.defaults.clone();
        off_v[rig.at(&format!("{}Solo", STEMS[stem]))] = 1.0;
        let mut on_v = off_v.clone();
        on_v[rig.at(&format!("{tool}On"))] = 1.0;
        on_v[rig.at(&format!("{tool}ExtKey"))] = 0.0;
        for (id, v) in &settings {
            on_v[rig.at(id)] = *v;
        }
        rig.side = Some(if key_shift == 0 { burst.clone() } else { [0, 1].map(|c| (0..n).map(|i| if i >= key_shift { burst[c][i - key_shift] } else { 0.0 }).collect()) });
        let off = rig.render(&off_v);
        let on = rig.render(&on_v);
        rig.side = None;
        let win = 32usize;
        let e = |x: &Audio, i: usize| -> f64 { (0..2).map(|c| (0..win).map(|k| f64::from(x.data[c * n + i + k + x.latency]).powi(2)).sum::<f64>()).sum::<f64>() + 1e-30 };
        let len = n - on.latency.max(off.latency) - win;
        let gain: Vec<f64> = (0..len).step_by(win).map(|i| 10.0 * (e(&on, i) / e(&off, i)).log10()).collect();
        let first = gain.iter().enumerate().find(|(w, g)| *w * win + win >= rate / 10 && g.abs() > 1.5).map(|(w, _)| w * win);
        let (min_w, min_g) = gain.iter().enumerate().skip(rate / 10 / win).fold((0, 0.0f64), |m, (w, g)| if g.abs() > m.1.abs() { (w, *g) } else { m });
        let last = gain.iter().enumerate().rev().find(|(_, g)| g.abs() > 1.5).map(|(w, _)| w * win);
        let rel = |x: Option<usize>| x.map_or("none".to_owned(), |x| format!("{:+}", x as i64 - t0 as i64));
        println!("{name:20} on stem {:6}: latency {:5}; gain beyond 1.5 dB first at {} samples from the burst (burst {} samples long), largest change {:.1} dB at {}, last at {}",
            STEMS[stem], on.latency, rel(first), burst_len, min_g, rel(Some(min_w * win)), rel(last));
    }
}
