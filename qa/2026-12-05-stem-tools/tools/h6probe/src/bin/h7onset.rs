//! The multiband's external key after e64f296 ("with the linear-phase split a key from outside is as late as the bands").
//! A 20 ms burst in the plugin sidechain at 0.9 s keys the multiband on the drums (compressor sections on the sidechain,
//! threshold -40 dB, ratio 8, as h3onset has it): the stem's gain against the stem with the tool off, in input time (output
//! aligned by the reported latency), says when the multiband starts to react relative to the burst. Negative = before it.
//! The sections of a band run in the order Decompressor, Gate, Compressor, De-Expander, so the compressor sits behind the first
//! two: when the key is as late as the band, the onset does not move with THEIR look-ahead, only with the compressor's own.
//!
//!   h7onset IN.wav MODEL.onnx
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
    let mut base = vec![s("mbandBandCount", 4.0)];
    for b in 1..=4 {
        base.extend([s(&format!("mbandB{b}CompKeySource"), 1.0), s(&format!("mbandB{b}CompThreshold"), -40.0), s(&format!("mbandB{b}CompRatio"), 8.0)]);
    }
    let look = |sections: &[&str], ms: f32| -> Vec<(String, f32)> { (1..=4).flat_map(|b| sections.iter().map(move |sec| s(&format!("mbandB{b}{sec}Lookahead"), ms))).collect() };
    let with = |extra: Vec<(String, f32)>| -> Vec<(String, f32)> { base.iter().cloned().chain(extra).collect() };
    let all = ["Decomp", "Gate", "Comp", "Deexp"];
    let cases: Vec<(&str, Vec<(String, f32)>, usize)> = vec![
        ("as before: defaults, 2 ms look-ahead in every section", with(vec![]), 0),
        ("Decompressor look-ahead 10 ms (in front of the compressor)", with(look(&["Decomp"], 10.0)), 0),
        ("Gate look-ahead 10 ms (in front of the compressor)", with(look(&["Gate"], 10.0)), 0),
        ("Decompressor and Gate 10 ms (both in front)", with(look(&["Decomp", "Gate"], 10.0)), 0),
        ("Decompressor and Gate 0 ms (both in front)", with(look(&["Decomp", "Gate"], 0.0)), 0),
        ("De-Expander 10 ms (behind the compressor)", with(look(&["Deexp"], 10.0)), 0),
        ("Compressor look-ahead 10 ms (its own)", with(look(&["Comp"], 10.0)), 0),
        ("Compressor look-ahead 0 ms (its own)", with(look(&["Comp"], 0.0)), 0),
        ("all four sections 0 ms", with(look(&all, 0.0)), 0),
        ("all four sections 10 ms", with(look(&all, 10.0)), 0),
        ("Zero Latency on (sections without look-ahead; the 2560 split stays)", with(vec![s("mbandZeroLatency", 1.0)]), 0),
        ("key delayed by 1000 samples", with(vec![]), 1000),
        ("key delayed by its latency, 3047 samples", with(vec![]), 3047),
    ];
    let mut off_v = rig.defaults.clone();
    off_v[rig.at("drumsSolo")] = 1.0;
    rig.side = None;
    let off = rig.render(&off_v);
    for (name, settings, key_shift) in cases {
        let mut on_v = off_v.clone();
        on_v[rig.at("mbandOn")] = 1.0;
        on_v[rig.at("mbandExtKey")] = 0.0;
        for (id, v) in &settings {
            on_v[rig.at(id)] = *v;
        }
        rig.side = Some(if key_shift == 0 { burst.clone() } else { [0, 1].map(|c| (0..n).map(|i| if i >= key_shift { burst[c][i - key_shift] } else { 0.0 }).collect()) });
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
        println!("{name:62}: latency {:5}; gain beyond 1.5 dB first at {:>6} samples from the burst, largest change {:6.1} dB at {:>6}, last at {:>6}", on.latency, rel(first), min_g, rel(Some(min_w * win)), rel(last));
    }
}
