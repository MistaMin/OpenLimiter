//! Unmask Floor study, route A: the Suppressor module on the Other stem keyed by the vocal stem, over a
//! whole song, at several Depths and Floors. The stems come from the real model (stems crate, `split`
//! example); the module is the one the stem tool wraps, with the Sidechain switch on and Unmask on,
//! as in the committed head. The key and the stem are in step, as the stem module feeds them.
//! Writes raw floats for tools/floor_analyze.py: `latency u32` then left, right.
//!
//!   h3floor OTHER.wav VOCALS.wav OUTDIR
use h7probe::BLOCK;
use olm_api::Module;
use reso_suppress::ResonanceSuppressor;

fn read_float(path: &str) -> ([Vec<f32>; 2], u32) {
    let mut reader = hound::WavReader::open(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let spec = reader.spec();
    assert_eq!(spec.sample_format, hound::SampleFormat::Float, "{path} is not a float WAV");
    let all: Vec<f32> = reader.samples::<f32>().map(|s| s.expect("sample")).collect();
    ([all.chunks(2).map(|f| f[0]).collect(), all.chunks(2).map(|f| f[1]).collect()], spec.sample_rate)
}

fn run(other: &[Vec<f32>; 2], key: &[Vec<f32>; 2], rate: f32, depth: f32, floor: f32, unmask: bool) -> (usize, Vec<f32>) {
    let mut m = ResonanceSuppressor::default();
    m.prepare(rate, BLOCK);
    for (id, v) in [("sidechain", 1.0), ("depth", depth), ("floor", floor)] {
        let i = m.params().iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no {id}"));
        m.set_param(i, v);
    }
    m.set_unmask(unmask);
    m.reset();
    let n = other[0].len();
    let (mut l, mut r) = (other[0].clone(), other[1].clone());
    for k in (0..n).step_by(BLOCK) {
        let e = (k + BLOCK).min(n);
        m.process_keyed(&mut l[k..e], &mut r[k..e], &key[0][k..e], &key[1][k..e]);
    }
    let latency = m.latency();
    l.extend(r);
    (latency, l)
}

fn save(dir: &str, name: &str, latency: usize, data: &[f32]) {
    let mut b = (latency as u32).to_le_bytes().to_vec();
    data.iter().for_each(|v| b.extend(v.to_le_bytes()));
    std::fs::write(format!("{dir}/{name}.f32"), b).expect("write");
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (other, rate) = read_float(&a[1]);
    let (vocals, rate2) = read_float(&a[2]);
    assert_eq!(rate, rate2);
    assert_eq!(other[0].len(), vocals[0].len());
    let dir = &a[3];
    std::fs::create_dir_all(dir).expect("dir");
    let defaults = ResonanceSuppressor::default();
    let default_depth = defaults.params().iter().find(|p| p.id == "depth").expect("depth").default;
    println!("{} samples at {rate} Hz; the Suppressor's default Depth is {default_depth} %, Floor {} dB", other[0].len(),
        defaults.params().iter().find(|p| p.id == "floor").expect("floor").default);
    for depth in [default_depth, 50.0, 100.0] {
        for floor in [-80.0f32, -70.0, -60.0, -50.0] {
            let (latency, data) = run(&other, &vocals, rate as f32, depth, floor, true);
            save(dir, &format!("d{depth:.0}-f{}", floor.abs() as i32), latency, &data);
            println!("depth {depth} floor {floor} done (latency {latency})");
        }
    }
    // Unmask off with the same key and Depth 100: what the Suppressor does with a key otherwise.
    let (latency, data) = run(&other, &vocals, rate as f32, 100.0, -80.0, false);
    save(dir, "unmask-off-d100", latency, &data);
    // Control: a silent key cuts nothing.
    let silent = [vec![0.0; other[0].len()], vec![0.0; other[0].len()]];
    let (latency, data) = run(&other, &silent, rate as f32, 100.0, -80.0, true);
    save(dir, "silent-key-d100-f80", latency, &data);
    println!("done");
}
