use openmultiband::{OpenMultiband, INFO, LAYOUT};
use openplugin::prelude::*;
use std::path::Path;

const BLOCKS: &[usize] = &[1, 7, 64, 3, 256, 33, 128];

struct Scenario {
    name: &'static str,
    sample_rate: f32,
    max_block: usize,
    values: Vec<f32>,
    latency: usize,
    input: [Vec<f32>; 2],
    key: Option<[Vec<f32>; 2]>,
    output: [Vec<f32>; 2],
}

fn unit_code(unit: Unit) -> u8 {
    match unit {
        Unit::None => 0,
        Unit::Db => 1,
        Unit::Hz => 2,
        Unit::Ms => 3,
        Unit::Percent => 4,
        Unit::Ratio => 5,
        Unit::Toggle => 6,
        Unit::Choice => 7,
        _ => 255,
    }
}

fn metadata() -> String {
    let mut out = String::from("# OpenMultiband main 40f58a5\n");
    for param in INFO.params {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            param.id,
            param.name,
            unit_code(param.unit),
            u8::from(matches!(param.taper, Taper::Log)),
            param.steps,
            param.choices.join("|"),
            param.min.to_bits(),
            param.max.to_bits(),
            param.default.to_bits(),
        ));
    }
    out
}

fn signal(frames: usize, keyed: bool) -> ([Vec<f32>; 2], Option<[Vec<f32>; 2]>) {
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    let mut key_left = Vec::with_capacity(frames);
    let mut key_right = Vec::with_capacity(frames);
    for i in 0..frames {
        let t = i as f32 / 48_000.0;
        let burst = if i % 4096 < 640 { 1.8 } else { 0.55 };
        left.push(burst * (0.19 * (t * 731.0).sin() + 0.11 * (t * 1913.0).sin() + 0.06 * (t * 71.0).cos()));
        right.push(burst * (0.17 * (t * 677.0).cos() + 0.10 * (t * 2351.0).sin() + 0.05 * (t * 83.0).sin()));
        key_left.push(0.7 * (t * 397.0).sin());
        key_right.push(0.6 * (t * 431.0).cos());
    }
    ([left, right], keyed.then_some([key_left, key_right]))
}

fn scenario(name: &'static str, frames: usize, keyed: bool, configure: impl Fn(&mut OpenMultiband)) -> Scenario {
    let mut plugin = OpenMultiband::default();
    configure(&mut plugin);
    plugin.prepare(48_000.0, 256, 2);
    let (input, key) = signal(frames, keyed);
    let mut output = [input[0].clone(), input[1].clone()];
    let mut start = 0;
    let mut block_index = 0;
    while start < frames {
        let n = BLOCKS[block_index % BLOCKS.len()].min(frames - start);
        let end = start + n;
        let [out_left, out_right] = &mut output;
        let mut io: [&mut [f32]; 2] = [&mut out_left[start..end], &mut out_right[start..end]];
        if let Some(key) = &key {
            let sidechain: [&[f32]; 2] = [&key[0][start..end], &key[1][start..end]];
            plugin.process_buses(&mut io, Some(&sidechain), n);
        } else {
            plugin.process(&mut io, n);
        }
        start = end;
        block_index += 1;
    }
    let values = INFO.params.iter().map(|param| plugin.param(param.id).unwrap_or(param.default)).collect();
    Scenario { name, sample_rate: 48_000.0, max_block: 256, values, latency: plugin.latency(), input, key, output }
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_f32(out: &mut Vec<u8>, value: f32) {
    push_u32(out, value.to_bits());
}

fn push_samples(out: &mut Vec<u8>, samples: &[f32]) {
    for &sample in samples {
        push_f32(out, sample);
    }
}

fn audio(scenarios: &[Scenario]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"OMBREF01");
    push_u32(&mut out, INFO.params.len() as u32);
    push_u32(&mut out, scenarios.len() as u32);
    for scenario in scenarios {
        push_u32(&mut out, scenario.name.len() as u32);
        out.extend_from_slice(scenario.name.as_bytes());
        push_f32(&mut out, scenario.sample_rate);
        push_u32(&mut out, scenario.max_block as u32);
        push_u32(&mut out, scenario.input[0].len() as u32);
        push_u32(&mut out, scenario.latency as u32);
        push_u32(&mut out, u32::from(scenario.key.is_some()));
        for &value in &scenario.values {
            push_f32(&mut out, value);
        }
        push_samples(&mut out, &scenario.input[0]);
        push_samples(&mut out, &scenario.input[1]);
        if let Some(key) = &scenario.key {
            push_samples(&mut out, &key[0]);
            push_samples(&mut out, &key[1]);
        }
        push_samples(&mut out, &scenario.output[0]);
        push_samples(&mut out, &scenario.output[1]);
    }
    out
}

fn main() {
    let scenarios = vec![
        scenario("default", 8192, false, |_| {}),
        scenario("all_sections_keyed", 16_384, true, |plugin| {
            plugin.set_param("input", -3.0);
            plugin.set_param("output", 2.0);
            plugin.set_param("bandCount", 5.0);
            plugin.set_param("xoverSlope", 2.0);
            for band in &LAYOUT.bands {
                for section in &band.sections {
                    plugin.set_param_index(section.on, 1.0);
                }
            }
            for band in 1..=6 {
                plugin.set_param(&format!("b{band}.gain"), band as f32 - 3.0);
                for section in ["gate", "comp", "deexp", "decomp"] {
                    plugin.set_param(&format!("b{band}.{section}.keySource"), 1.0);
                    plugin.set_param(&format!("b{band}.{section}.lookahead"), 1.0 + band as f32 * 0.5);
                }
                plugin.set_param(&format!("b{band}.comp.threshold"), -30.0 + band as f32);
                plugin.set_param(&format!("b{band}.comp.ratio"), 3.0 + band as f32 * 0.5);
                plugin.set_param(&format!("b{band}.gate.threshold"), -45.0);
                plugin.set_param(&format!("b{band}.deexp.threshold"), -35.0);
                plugin.set_param(&format!("b{band}.decomp.threshold"), -24.0);
            }
            plugin.set_param("b3.bypass", 1.0);
            plugin.set_param("limit.ceiling", -3.0);
        }),
        scenario("zero_latency", 8192, false, |plugin| {
            plugin.set_param("zeroLatency", 1.0);
            plugin.set_param("b1.solo", 1.0);
            plugin.set_param("b2.comp.threshold", -28.0);
            plugin.set_param("b4.gain", 4.0);
        }),
        scenario("single_band_off", 4096, false, |plugin| {
            plugin.set_param("bandCount", 0.0);
            plugin.set_param("xoverSlope", 0.0);
            plugin.set_param("b1.mute", 1.0);
            plugin.set_param("limit.on", 0.0);
            for band in &LAYOUT.bands {
                for section in &band.sections {
                    plugin.set_param_index(section.on, 0.0);
                }
            }
        }),
    ];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    std::fs::create_dir_all(&root).expect("fixture directory");
    std::fs::write(root.join("params.tsv"), metadata()).expect("parameter fixture");
    std::fs::write(root.join("audio.bin"), audio(&scenarios)).expect("audio fixture");
    for scenario in scenarios {
        println!("{}: {} frames, latency {}", scenario.name, scenario.input[0].len(), scenario.latency);
    }
}
