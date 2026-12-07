//! Check 6: what only the real model shows. (a) How alike the stems are. (b) One tool on each stem at
//! once: each stem is what its own tool alone makes it. (c) The DynEQ on the bass keyed by the drums
//! or by the vocals follows the stem it was given. (d) Unmask keyed by the vocals on the other stem,
//! where the vocals sing and where they do not (an intro without vocals), against the Floor.
//!
//!   h3real IN.wav INTRO.wav MODEL.onnx
use h7probe::*;
use stem_master::StemMaster;

fn mono(s: &Stereo) -> Vec<f64> {
    s[0].iter().zip(&s[1]).map(|(l, r)| 0.5 * f64::from(l + r)).collect()
}

fn corr(a: &[f64], b: &[f64]) -> f64 {
    let (ma, mb) = (a.iter().sum::<f64>() / a.len() as f64, b.iter().sum::<f64>() / b.len() as f64);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma).powi(2);
        bb += (y - mb).powi(2);
    }
    ab / (aa * bb).sqrt().max(1e-30)
}

/// Mean power in dB of 20 ms windows, left and right, from `latency` on.
fn envelope(x: &[f32], n: usize, latency: usize, rate: usize) -> Vec<f64> {
    let w = rate / 50;
    (0..(n - latency) / w).map(|k| {
        let p: f64 = (0..2).map(|c| x[c * n + latency + k * w..c * n + latency + (k + 1) * w].iter().map(|v| f64::from(*v).powi(2)).sum::<f64>()).sum::<f64>() / (2 * w) as f64;
        10.0 * p.max(1e-14).log10()
    }).collect()
}

fn stem_envelope(s: &Stereo, rate: usize, count: usize) -> Vec<f64> {
    let flat = [s[0].clone(), s[1].clone()].concat();
    envelope(&flat, s[0].len(), 0, rate).into_iter().take(count).collect()
}

fn set(rig: &Rig, v: &mut [f32], pairs: &[(&str, f32)]) {
    for (id, x) in pairs {
        v[rig.at(id)] = *x;
    }
}

fn solo(rig: &Rig, v: &[f32], q: usize) -> Vec<f32> {
    let mut v = v.to_vec();
    v[rig.at(&format!("{}Solo", STEMS[q]))] = 1.0;
    v
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[3]);
    let (n, rate) = (rig.len(), rig.rate as usize);
    let stems: Vec<Stereo> = (0..4).map(|q| rig.stem(q)).collect();
    println!("(a) correlation between the stems (a scaled-copy model gives 1.000 for every pair):");
    for x in 0..4 {
        for y in x + 1..4 {
            println!("    {:6} / {:6} {:+.3}   levels {:6.1} / {:6.1} dBFS rms", STEMS[x], STEMS[y], corr(&mono(&stems[x]), &mono(&stems[y])),
                10.0 * (mono(&stems[x]).iter().map(|v| v * v).sum::<f64>() / n as f64).log10(), 10.0 * (mono(&stems[y]).iter().map(|v| v * v).sum::<f64>() / n as f64).log10());
        }
    }

    println!("(b) one tool on each stem at once: compressor on vocals, clipper on drums, overtones on bass, Suppressor on the rest unmasking for the vocals");
    let tools: [(usize, Vec<(&str, f32)>); 4] = [
        (0, vec![("voxCompOn", 1.0), ("voxCompThreshold1", -40.0), ("voxCompThreshold2", -40.0), ("voxCompRatio1", 8.0), ("voxCompRatio2", 8.0)]),
        (1, vec![("drumClipOn", 1.0), ("drumClipAllDrive", 18.0)]),
        (2, vec![("bassOverOn", 1.0), ("bassOverDrive", 18.0)]),
        (3, vec![("suppOn", 1.0), ("suppStem", 1.0), ("suppSidechain", 1.0), ("suppUnmask", 1.0), ("suppDepth", 100.0), ("suppSharpness", 100.0), ("suppExtKey", 1.0)]),
    ];
    let off: Vec<Audio> = (0..4).map(|q| { let v = solo(&rig, &rig.defaults.clone(), q); rig.render(&v) }).collect();
    let mut every = rig.defaults.clone();
    for (_, t) in &tools {
        set(&rig, &mut every, t);
    }
    for (q, t) in &tools {
        let mut one = rig.defaults.clone();
        set(&rig, &mut one, t);
        let alone = { let v = solo(&rig, &one, *q); rig.render(&v) };
        let together = { let v = solo(&rig, &every, *q); rig.render(&v) };
        let change: f64 = {
            let (x, y) = (envelope(&together.data, n, together.latency, rate), envelope(&off[*q].data, n, off[*q].latency, rate));
            x.iter().zip(&y).map(|(a, b)| a - b).sum::<f64>() / x.len() as f64
        };
        println!("    {:6}: with all four on vs its own tool alone {:7.1} dBFS; vs tools off {:6.1} dBFS, mean level change {:+.1} dB; latency {} vs {} alone",
            STEMS[*q], db(rig.diff(&together, &alone, rate / 10)), db(rig.diff(&together, &off[*q], rate / 10)), change, together.latency, alone.latency);
    }

    println!("(c) DynEQ band at 80 Hz on the bass, dynamic, range -18 dB, threshold -45 dB, keyed by a stem:");
    let base: Vec<(&str, f32)> = vec![("deqOn", 1.0), ("deqStem", 2.0), ("deqB1On", 1.0), ("deqB1Dyn", 1.0), ("deqB1Freq", 80.0), ("deqB1Q", 0.5), ("deqB1Thresh", -45.0), ("deqB1Range", -18.0), ("deqB1Source", 5.0)];
    let envs: Vec<Vec<f64>> = (0..4).map(|q| stem_envelope(&stems[q], rate, 1000)).collect();
    for (key, name) in [(2.0f32, "drums"), (1.0, "vocals")] {
        let mut v = rig.defaults.clone();
        set(&rig, &mut v, &base);
        set(&rig, &mut v, &[("deqExtKey", key)]);
        let out = { let v = solo(&rig, &v, 2); rig.render(&v) };
        let (x, y) = (envelope(&out.data, n, out.latency, rate), envelope(&off[2].data, n, off[2].latency, rate));
        let reduction: Vec<f64> = x.iter().zip(&y).map(|(a, b)| b - a).collect();
        let m = reduction.len();
        let line: Vec<String> = (0..4).map(|q| format!("{} {:+.2}", STEMS[q], corr(&reduction, &envs[q][..m]))).collect();
        println!("    keyed by {name:6}: bass reduction up to {:.1} dB, mean {:.1}; correlation of the reduction with each stem's level: {}",
            reduction.iter().cloned().fold(0.0, f64::max), reduction.iter().sum::<f64>() / m as f64, line.join(", "));
    }

    println!("(d) Suppressor on the rest, Unmask, keyed by the vocals:");
    for (label, input) in [("excerpt with vocals", &a[1]), ("intro without vocals", &a[2])] {
        let mut r = Rig::new(StemMaster::default(), input, None, &a[3]);
        let (n, rate) = (r.len(), r.rate as usize);
        let voc = r.stem(0);
        let voc_env = stem_envelope(&voc, rate, 1000);
        let off = { let v = solo(&r, &r.defaults.clone(), 3); r.render(&v) };
        for floor in [-80.0f32, -60.0] {
            let mut v = r.defaults.clone();
            set(&r, &mut v, &tools[3].1);
            set(&r, &mut v, &[("suppFloor", floor)]);
            let out = { let v = solo(&r, &v, 3); r.render(&v) };
            let (x, y) = (envelope(&out.data, n, out.latency, rate), envelope(&off.data, n, off.latency, rate));
            let cut: Vec<f64> = x.iter().zip(&y).map(|(a, b)| b - a).collect();
            let class = |lo: f64, hi: f64| {
                let c: Vec<f64> = cut.iter().zip(&voc_env).skip(5).filter(|(_, v)| **v >= lo && **v < hi).map(|(c, _)| *c).collect();
                if c.is_empty() { "-".to_owned() } else { format!("{:.1} dB over {} windows", c.iter().sum::<f64>() / c.len() as f64, c.len()) }
            };
            println!("    {label}: vocal stem {:.1} dBFS rms (loudest window {:.1}); Floor {floor} dB: mean cut of the rest where the vocal stem is over -35 dBFS: {}; under -60 dBFS: {}",
                10.0 * (mono(&voc).iter().map(|v| v * v).sum::<f64>() / n as f64).max(1e-20).log10(), voc_env.iter().cloned().fold(-200.0, f64::max), class(-35.0, 200.0), class(-300.0, -60.0));
        }
    }
}
