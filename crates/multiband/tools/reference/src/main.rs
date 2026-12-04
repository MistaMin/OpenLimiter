use openmultiband::{OpenMultiband, INFO, LAYOUT};
use openplugin::prelude::*;
use std::path::Path;

const BLOCKS: &[usize] = &[1, 7, 64, 3, 256, 33, 128];

#[derive(Clone, Copy)]
struct Event {
    frame: usize,
    param_index: usize,
    value: f32,
}

struct Scenario {
    name: &'static str,
    sample_rate: f32,
    max_block: usize,
    values: Vec<f32>,
    initial_latency: usize,
    final_latency: usize,
    events: Vec<Event>,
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

fn event(frame: usize, id: &str, value: f32) -> Event {
    let param_index = INFO.params.iter().position(|param| param.id == id).expect("source parameter");
    Event { frame, param_index, value }
}

fn signal(frames: usize, sample_rate: f32, keyed: bool) -> ([Vec<f32>; 2], Option<[Vec<f32>; 2]>) {
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    let mut key_left = Vec::with_capacity(frames);
    let mut key_right = Vec::with_capacity(frames);
    for i in 0..frames {
        let t = i as f32 / sample_rate;
        let burst = if i % 4096 < 640 { 1.8 } else { 0.55 };
        left.push(burst * (0.19 * (t * 731.0).sin() + 0.11 * (t * 1913.0).sin() + 0.06 * (t * 71.0).cos()));
        right.push(burst * (0.17 * (t * 677.0).cos() + 0.10 * (t * 2351.0).sin() + 0.05 * (t * 83.0).sin()));
        key_left.push(0.7 * (t * 397.0).sin());
        key_right.push(0.6 * (t * 431.0).cos());
    }
    ([left, right], keyed.then_some([key_left, key_right]))
}

fn scenario(
    name: &'static str,
    sample_rate: f32,
    max_block: usize,
    frames: usize,
    keyed: bool,
    configure: impl Fn(&mut OpenMultiband),
    events: Vec<Event>,
) -> Scenario {
    let mut plugin = OpenMultiband::default();
    configure(&mut plugin);
    plugin.prepare(sample_rate, max_block, 2);
    let initial_latency = plugin.latency();
    let values = INFO.params.iter().map(|param| plugin.param(param.id).unwrap_or(param.default)).collect();
    let (input, key) = signal(frames, sample_rate, keyed);
    let mut output = [input[0].clone(), input[1].clone()];
    let mut start = 0;
    let mut block_index = 0;
    let mut event_index = 0;
    while start < frames {
        while event_index < events.len() && events[event_index].frame <= start {
            let event = events[event_index];
            plugin.set_param_index(event.param_index, event.value);
            event_index += 1;
        }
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
    let final_latency = plugin.latency();
    Scenario { name, sample_rate, max_block, values, initial_latency, final_latency, events, input, key, output }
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
    out.extend_from_slice(b"OMBREF02");
    push_u32(&mut out, INFO.params.len() as u32);
    push_u32(&mut out, scenarios.len() as u32);
    for scenario in scenarios {
        push_u32(&mut out, scenario.name.len() as u32);
        out.extend_from_slice(scenario.name.as_bytes());
        push_f32(&mut out, scenario.sample_rate);
        push_u32(&mut out, scenario.max_block as u32);
        push_u32(&mut out, scenario.input[0].len() as u32);
        push_u32(&mut out, scenario.initial_latency as u32);
        push_u32(&mut out, scenario.final_latency as u32);
        push_u32(&mut out, u32::from(scenario.key.is_some()));
        push_u32(&mut out, scenario.events.len() as u32);
        for &value in &scenario.values {
            push_f32(&mut out, value);
        }
        for event in &scenario.events {
            push_u32(&mut out, event.frame as u32);
            push_u32(&mut out, event.param_index as u32);
            push_f32(&mut out, event.value);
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

/// Widely spaced topology changes, recorded for `switches.bin`: the module follows the source
/// again after each of its cross-fades, and these leave room to compare that bit for bit. The
/// de-expanders and decompressors run with Auto Attack and Auto Release, whose timing survives
/// the source's reset. Times in ms; three changes in one go ask for a switch during a fade.
fn switching(name: &'static str, sample_rate: f32, max_block: usize, keyed: bool) -> Scenario {
    const EVENTS: &[(f32, &str, f32)] = &[
        (60.0, "bandCount", 5.0),
        (70.0, "xover1", 190.0),
        (120.0, "xoverSlope", 2.0),
        (180.0, "zeroLatency", 1.0),
        (240.0, "zeroLatency", 0.0),
        (250.0, "b2.deexp.threshold", -30.0),
        (300.0, "bandCount", 0.0),
        // A second switch while the first one fades in, and a third before the second sounds.
        (360.0, "bandCount", 3.0),
        (377.0, "xoverSlope", 0.0),
        (383.0, "bandCount", 2.0),
        // A switch while the new one still fills.
        (460.0, "bandCount", 4.0),
        (468.0, "zeroLatency", 1.0),
        (540.0, "zeroLatency", 0.0),
        (548.0, "xoverSlope", 1.0),
        // Asked for and taken back before the source gets to it.
        (620.0, "zeroLatency", 1.0),
        (622.0, "zeroLatency", 0.0),
    ];
    let frames = (0.69 * sample_rate) as usize;
    scenario(
        name,
        sample_rate,
        max_block,
        frames,
        keyed,
        |plugin| {
            for band in 1..=6 {
                for section in ["deexp", "decomp"] {
                    plugin.set_param(&format!("b{band}.{section}.on"), 1.0);
                    plugin.set_param(&format!("b{band}.{section}.autoAttack"), 1.0);
                    plugin.set_param(&format!("b{band}.{section}.autoRelease"), 1.0);
                    plugin.set_param(&format!("b{band}.{section}.threshold"), -34.0);
                }
                plugin.set_param(&format!("b{band}.comp.autoRelease"), 1.0);
            }
            plugin.set_param("b1.gate.on", 1.0);
        },
        EVENTS.iter().map(|&(ms, id, value)| event((ms * 1e-3 * sample_rate) as usize, id, value)).collect(),
    )
}

fn main() {
    let switches_only = std::env::args().any(|argument| argument == "switches");
    let scenarios = vec![
        scenario("default", 48_000.0, 256, 8192, false, |_| {}, Vec::new()),
        scenario(
            "all_sections_keyed",
            48_000.0,
            256,
            16_384,
            true,
            |plugin| {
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
            },
            Vec::new(),
        ),
        scenario(
            "zero_latency",
            48_000.0,
            256,
            8192,
            false,
            |plugin| {
                plugin.set_param("zeroLatency", 1.0);
                plugin.set_param("b1.solo", 1.0);
                plugin.set_param("b2.comp.threshold", -28.0);
                plugin.set_param("b4.gain", 4.0);
            },
            Vec::new(),
        ),
        scenario(
            "single_band_signal",
            48_000.0,
            256,
            4096,
            false,
            |plugin| {
                plugin.set_param("bandCount", 0.0);
                plugin.set_param("xoverSlope", 0.0);
                plugin.set_param("b1.gain", 3.0);
                plugin.set_param("limit.on", 0.0);
                for band in &LAYOUT.bands {
                    for section in &band.sections {
                        plugin.set_param_index(section.on, 0.0);
                    }
                }
                plugin.set_param("b1.comp.on", 1.0);
                plugin.set_param("b1.comp.threshold", -24.0);
            },
            Vec::new(),
        ),
        scenario(
            "automation_48",
            48_000.0,
            64,
            16_384,
            false,
            |_| {},
            vec![
                event(500, "b2.comp.threshold", -32.0),
                event(1000, "b4.gate.on", 1.0),
                event(1500, "b4.gate.threshold", -42.0),
                event(2000, "b1.solo", 1.0),
                event(2500, "b1.solo", 0.0),
                event(2600, "b2.mute", 1.0),
                event(3000, "b2.mute", 0.0),
                event(3500, "bandCount", 1.0),
                event(4500, "xoverSlope", 2.0),
                event(6500, "zeroLatency", 1.0),
                event(8000, "bandCount", 5.0),
                event(9500, "xoverSlope", 0.0),
                event(11_000, "zeroLatency", 0.0),
                event(13_000, "b3.comp.threshold", -24.0),
            ],
        ),
        scenario(
            "automation_441",
            44_100.0,
            96,
            12_000,
            false,
            |plugin| {
                plugin.set_param("b3.deexp.on", 1.0);
                plugin.set_param("b3.deexp.threshold", -36.0);
            },
            vec![
                event(700, "b3.deexp.threshold", -28.0),
                event(1400, "b2.solo", 1.0),
                event(2200, "b2.solo", 0.0),
                event(2300, "b4.mute", 1.0),
                event(2900, "b4.mute", 0.0),
                event(3600, "bandCount", 2.0),
                event(5200, "xoverSlope", 0.0),
                event(7000, "zeroLatency", 1.0),
                event(9000, "zeroLatency", 0.0),
                event(10_000, "bandCount", 3.0),
            ],
        ),
        scenario(
            "automation_96",
            96_000.0,
            128,
            16_000,
            false,
            |plugin| {
                plugin.set_param("bandCount", 2.0);
                plugin.set_param("xoverSlope", 2.0);
                plugin.set_param("b1.decomp.on", 1.0);
                plugin.set_param("b1.decomp.threshold", -25.0);
            },
            vec![
                event(900, "b1.decomp.threshold", -18.0),
                event(1800, "b3.solo", 1.0),
                event(2600, "b3.solo", 0.0),
                event(2700, "b1.mute", 1.0),
                event(3400, "b1.mute", 0.0),
                event(4300, "bandCount", 4.0),
                event(6100, "xoverSlope", 0.0),
                event(7600, "zeroLatency", 1.0),
                event(9800, "zeroLatency", 0.0),
                event(11_500, "bandCount", 1.0),
                event(13_000, "xoverSlope", 2.0),
            ],
        ),
    ];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    std::fs::create_dir_all(&root).expect("fixture directory");
    let scenarios = if switches_only {
        // The source must still be the one the other fixtures came from.
        assert!(std::fs::read(root.join("audio.bin")).expect("audio fixture") == audio(&scenarios), "the source engine has changed");
        let switches = vec![
            switching("switches_441_keyed", 44_100.0, 96, true),
            switching("switches_48", 48_000.0, 64, false),
            switching("switches_96", 96_000.0, 128, false),
        ];
        std::fs::write(root.join("switches.bin"), audio(&switches)).expect("switch fixture");
        switches
    } else {
        std::fs::write(root.join("params.tsv"), metadata()).expect("parameter fixture");
        std::fs::write(root.join("audio.bin"), audio(&scenarios)).expect("audio fixture");
        scenarios
    };
    for scenario in scenarios {
        let peak = scenario.output[0].iter().chain(&scenario.output[1]).fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        println!(
            "{}: {} Hz, {} frames, {} events, latency {} -> {}, peak {peak}",
            scenario.name,
            scenario.sample_rate,
            scenario.input[0].len(),
            scenario.events.len(),
            scenario.initial_latency,
            scenario.final_latency,
        );
    }
}
