//! Splits a WAV file into stems: `cargo run --release --example split -- song.wav out_dir [model.onnx]`.
//! Writes one 32-bit float WAV per stem at the input's rate; mono input is used on both sides.

use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, out_dir, rest @ ..] = args.as_slice() else {
        return Err("usage: split <in.wav> <out_dir> [model.onnx]".into());
    };
    let model = rest.first().map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("build/4stems.onnx"));

    let mut reader = hound::WavReader::open(input)?;
    let spec = reader.spec();
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            reader.samples::<i32>().map(|s| s.map(|v| v as f32 * scale)).collect::<Result<_, _>>()?
        }
    };
    let ch = spec.channels as usize;
    let left: Vec<f32> = samples.chunks_exact(ch).map(|f| f[0]).collect();
    let right: Vec<f32> = samples.chunks_exact(ch).map(|f| f[1.min(ch - 1)]).collect();
    drop(samples);
    println!("{input}: {:.1} s at {} Hz", left.len() as f64 / spec.sample_rate as f64, spec.sample_rate);

    let start = Instant::now();
    let job = stems::Job::start(&model, left, right, spec.sample_rate as f64);
    while !job.is_finished() {
        print!("\r{:5.1} %", 100.0 * job.progress());
        std::io::Write::flush(&mut std::io::stdout())?;
        std::thread::sleep(Duration::from_millis(200));
    }
    let stems = job.join()?;
    println!("\rdone in {:.1} s", start.elapsed().as_secs_f64());

    std::fs::create_dir_all(out_dir)?;
    let out_spec = hound::WavSpec { channels: 2, sample_rate: spec.sample_rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    for (name, [l, r]) in stems.names.iter().zip(&stems.audio) {
        let path = PathBuf::from(out_dir).join(format!("{name}.wav"));
        let mut w = hound::WavWriter::create(&path, out_spec)?;
        for (a, b) in l.iter().zip(r) {
            w.write_sample(*a)?;
            w.write_sample(*b)?;
        }
        w.finalize()?;
        println!("{}", path.display());
    }
    Ok(())
}
