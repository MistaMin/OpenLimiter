//! Unmask Floor study, route B and the listening examples: the stem module itself (real model) on an
//! excerpt of a song, the Suppressor on the Other stem keyed by the Vocals stem, Sidechain and Unmask on.
//! Writes the module's own stems and its Other-stem renders for tools/floor_analyze.py (the same analysis
//! as route A), checks the module against the Suppressor crate run on the module's own stems, and cuts
//! the listening examples (Other alone and the full mix) from a passage.
//!
//!   h3listen EXCERPT.wav MODEL.onnx OUTDIR LABEL START_S LEN_S
use h4probe::*;
use olm_api::Module;
use reso_suppress::ResonanceSuppressor;
use stem_master::StemMaster;

fn write_float(path: &str, s: &Stereo, rate: u32) {
    let spec = hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(path, spec).expect("create");
    for i in 0..s[0].len() {
        w.write_sample(s[0][i]).expect("write");
        w.write_sample(s[1][i]).expect("write");
    }
    w.finalize().expect("finalize");
}

fn write_24(path: &str, left: &[f32], right: &[f32], rate: u32) {
    let spec = hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 24, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec).expect("create");
    for i in 0..left.len() {
        for v in [left[i], right[i]] {
            w.write_sample((v.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32).expect("write");
        }
    }
    w.finalize().expect("finalize");
}

fn save_raw(dir: &str, name: &str, a: &Audio) {
    let mut b = (a.latency as u32).to_le_bytes().to_vec();
    a.data.iter().for_each(|v| b.extend(v.to_le_bytes()));
    std::fs::write(format!("{dir}/{name}.f32"), b).expect("write");
}

/// The Suppressor on the Other stem, keyed by the key choice (0 sidechain, 1 vocals ...).
fn values(rig: &Rig, on: bool, unmask: bool, depth: f32, floor: f32, key: f32, other_solo: bool) -> Vec<f32> {
    let mut v = rig.defaults.clone();
    for (id, x) in [("suppOn", f32::from(u8::from(on))), ("suppStem", 1.0), ("suppSidechain", 1.0), ("suppUnmask", f32::from(u8::from(unmask))), ("suppDepth", depth), ("suppFloor", floor), ("suppExtKey", key)] {
        v[rig.at(id)] = x;
    }
    v[rig.at("otherSolo")] = f32::from(u8::from(other_solo));
    v
}

fn crate_run(other: &Stereo, key: &Stereo, rate: f32, depth: f32, floor: f32) -> Vec<f32> {
    let mut m = ResonanceSuppressor::default();
    m.prepare(rate, BLOCK);
    for (id, v) in [("sidechain", 1.0), ("depth", depth), ("floor", floor)] {
        let i = m.params().iter().position(|p| p.id == id).expect("param");
        m.set_param(i, v);
    }
    m.set_unmask(true);
    m.reset();
    let n = other[0].len();
    let (mut l, mut r) = (other[0].clone(), other[1].clone());
    for k in (0..n).step_by(BLOCK) {
        let e = (k + BLOCK).min(n);
        m.process_keyed(&mut l[k..e], &mut r[k..e], &key[0][k..e], &key[1][k..e]);
    }
    l.extend(r);
    l
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, label) = (&a[3], &a[4]);
    let (start, len): (f64, f64) = (a[5].parse().expect("start"), a[6].parse().expect("len"));
    std::fs::create_dir_all(format!("{dir}/listen")).expect("dir");
    let mut rig = Rig::new(StemMaster::default(), &a[1], None, &a[2]);
    let (n, rate) = (rig.len(), rig.rate as u32);
    let vocals = rig.stem(0);
    let other = rig.stem(3);
    write_float(&format!("{dir}/vocals.wav"), &vocals, rate);
    write_float(&format!("{dir}/other.wav"), &other, rate);
    let default_depth = rig.params[rig.at("suppDepth")].default;
    let default_floor = rig.params[rig.at("suppFloor")].default;
    println!("{label}: {n} samples at {rate} Hz; module defaults: Depth {default_depth} %, Floor {default_floor} dB");

    let off_other = rig.render(&values(&rig, false, false, 0.0, -80.0, 1.0, true));
    let stem_audio = Audio { latency: 0, data: [other[0].clone(), other[1].clone()].concat() };
    println!("Other solo, tools off, against the stem as separated: {:.1} dBFS from 0.25 s on, {:.1} from the start (the stems' 5 ms gate opens after a reset; latency {})", db(rig.diff(&off_other, &stem_audio, 12_000)), db(rig.diff(&off_other, &stem_audio, 0)), off_other.latency);
    for depth in [default_depth, 50.0, 100.0] {
        for floor in [-80.0f32, -70.0, -60.0, -50.0] {
            let out = rig.render(&values(&rig, true, true, depth, floor, 1.0, true));
            save_raw(dir, &format!("d{depth:.0}-f{}", floor.abs() as i32), &out);
            if depth == 100.0 && (floor == -80.0 || floor == -60.0) {
                let c = Audio { latency: out.latency, data: crate_run(&other, &vocals, rig.rate, depth, floor) };
                println!("module vs the Suppressor crate on the module's own stems, Depth {depth} Floor {floor}: {:.1} dBFS from 0.25 s on, {:.1} from the start (latency {})", db(rig.diff(&out, &c, 12_000)), db(rig.diff(&out, &c, 0)), out.latency);
            }
            println!("depth {depth} floor {floor} done");
        }
    }
    let off = rig.render(&values(&rig, true, false, 100.0, -80.0, 1.0, true));
    save_raw(dir, "unmask-off-d100", &off);
    rig.side = Some([vec![0.0; n], vec![0.0; n]]);
    let silent = rig.render(&values(&rig, true, true, 100.0, -80.0, 0.0, true));
    rig.side = None;
    save_raw(dir, "silent-key-d100-f80", &silent);
    println!("silent plugin sidechain as the key, Depth 100 Floor -80, against tools off: {:.1} dBFS", db(rig.diff(&silent, &off_other, 12_000)));

    // Listening examples from the passage, aligned to the timeline.
    let (t0, count) = ((start * f64::from(rate)) as usize, (len * f64::from(rate)) as usize);
    let configs: [(&str, bool, bool, f32, f32); 6] = [
        ("0_tool-off", false, false, 0.0, -80.0),
        ("1_unmask-off_depth100", true, false, 100.0, -80.0),
        ("2_unmask_floor-80_depth100", true, true, 100.0, -80.0),
        ("3_unmask_floor-60_depth100", true, true, 100.0, -60.0),
        ("4_unmask_floor-80_depth50", true, true, 50.0, -80.0),
        ("5_unmask_floor-60_depth50", true, true, 50.0, -60.0),
    ];
    for (name, on, unmask, depth, floor) in configs {
        for (variant, other_solo) in [("other", true), ("mix", false)] {
            let out = rig.render(&values(&rig, on, unmask, depth, floor, 1.0, other_solo));
            let from = out.latency + t0;
            assert!(from + count <= n, "the passage runs past the excerpt");
            let (l, r) = (&out.data[from..from + count], &out.data[n + from..n + from + count]);
            write_24(&format!("{dir}/listen/{label}_{variant}_{name}.wav"), l, r, rate);
        }
        println!("listening files for {name} written");
    }
}
