//! The build 2 Stem Mastering module with the real model, outside any host: one playing pass over a
//! WAV file, then the module's state and error views until the analysis ends, then a second pass
//! with the vocals soloed.
//!
//!   stemsprobe IN.wav MODEL.onnx
use std::time::{Duration, Instant};

use olm_api::Module;
use stem_master::{StemMaster, VIEW_CAPTURED_S, VIEW_ERROR, VIEW_LEN, VIEW_PROGRESS, VIEW_READY_S, VIEW_STATE};

const BLOCK: usize = 512;

/// One playing pass over the file with the block positions counted from `start`.
fn pass(m: &mut StemMaster, left: &[f32], right: &[f32], start: i64) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (left.to_vec(), right.to_vec());
    for (k, (a, b)) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)).enumerate() {
        m.set_transport(true, start + (k * BLOCK) as i64);
        m.process(a, b);
    }
    // The transport stops: one more block, not playing.
    m.set_transport(false, start + left.len() as i64);
    m.process(&mut [0.0; BLOCK], &mut [0.0; BLOCK]);
    (l, r)
}

fn view(m: &StemMaster) -> [f32; VIEW_LEN] {
    let mut v = [0.0; VIEW_LEN];
    m.view(&mut v);
    v
}

fn rms_db(x: &[f32]) -> f64 {
    let s: f64 = x.iter().map(|v| f64::from(*v).powi(2)).sum();
    10.0 * (s / x.len().max(1) as f64).max(1e-30).log10()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut reader = hound::WavReader::open(&args[1]).expect("input");
    let spec = reader.spec();
    let scale = 1.0 / (1u32 << (spec.bits_per_sample - 1)) as f32;
    let all: Vec<f32> = reader.samples::<i32>().map(|s| s.expect("sample") as f32 * scale).collect();
    let left: Vec<f32> = all.chunks(2).map(|f| f[0]).collect();
    let right: Vec<f32> = all.chunks(2).map(|f| f[1]).collect();

    let mut m = StemMaster::default();
    m.set_model(std::path::Path::new(&args[2]));
    m.prepare(spec.sample_rate as f32, BLOCK);
    // As in a bounce: the module waits for the capture ring, so a faster-than-realtime pass loses nothing.
    m.set_offline(true);
    let t0 = Instant::now();
    pass(&mut m, &left, &right, 0);
    println!("pass 1 done after {:.1} s ({} Hz, {:.1} s of audio)", t0.elapsed().as_secs_f32(), spec.sample_rate, left.len() as f32 / spec.sample_rate as f32);
    let mut last = String::new();
    loop {
        let v = view(&m);
        let line = format!("state {} error {} progress {:.1} captured {:.1} s ready {:.1} s", v[VIEW_STATE], v[VIEW_ERROR], v[VIEW_PROGRESS], v[VIEW_CAPTURED_S], v[VIEW_READY_S]);
        if line != last && (v[VIEW_PROGRESS] * 10.0).round() % 5.0 == 0.0 {
            println!("{:6.1} s  {line}", t0.elapsed().as_secs_f32());
            last = line;
        }
        if v[VIEW_STATE] >= 4.0 || t0.elapsed() > Duration::from_secs(180) {
            println!("{:6.1} s  final: state {} error {} ready {:.1} s", t0.elapsed().as_secs_f32(), v[VIEW_STATE], v[VIEW_ERROR], v[VIEW_READY_S]);
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    // vocalsSolo is parameter 1.
    m.set_param(1, 1.0);
    // The same audio again: at its timeline position (as VST3 reports it), then at positions that kept
    // counting, as a free-running sample counter does (what the CLAP shell of SDK 247999b reports).
    for (label, start) in [("same positions", 0i64), ("counting on", 2 * left.len() as i64), ("same positions", 0)] {
        let (l, _) = pass(&mut m, &left, &right, start);
        let a = 8192.min(l.len());
        println!("vocals solo, {label:15} (start {start:7}): output rms {:7.1} dBFS (input {:.1})", rms_db(&l[a..l.len() - a]), rms_db(&left[a..left.len() - a]));
    }
}
