use multiband::{Multiband, PARAM_COUNT, PARAMS};
use olm_api::{Kind, Module};

const BLOCKS: &[usize] = &[1, 7, 64, 3, 256, 33, 128];

struct ReferenceParam {
    id: String,
    name: String,
    unit: u8,
    log: bool,
    steps: u32,
    choices: String,
    min: f32,
    max: f32,
    default: f32,
}

fn reference_params() -> Vec<ReferenceParam> {
    include_str!("fixtures/params.tsv")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            assert_eq!(fields.len(), 9, "bad parameter fixture line: {line}");
            ReferenceParam {
                id: fields[0].to_string(),
                name: fields[1].to_string(),
                unit: fields[2].parse().unwrap(),
                log: fields[3] == "1",
                steps: fields[4].parse().unwrap(),
                choices: fields[5].to_string(),
                min: f32::from_bits(fields[6].parse().unwrap()),
                max: f32::from_bits(fields[7].parse().unwrap()),
                default: f32::from_bits(fields[8].parse().unwrap()),
            }
        })
        .collect()
}

fn omitted(id: &str) -> bool {
    matches!(id, "autoGain" | "delta")
}

#[test]
fn every_parameter_matches_the_reference() {
    let mut module_index = 0;
    let mut omitted_ids = Vec::new();
    for reference in reference_params() {
        if omitted(&reference.id) {
            omitted_ids.push(reference.id);
            continue;
        }
        let actual = PARAMS.get(module_index).unwrap_or_else(|| panic!("missing {}", reference.id));
        assert_eq!(actual.id, reference.id);
        assert_eq!(actual.name, reference.name);
        assert_eq!(actual.min.to_bits(), reference.min.to_bits(), "{}", actual.id);
        assert_eq!(actual.max.to_bits(), reference.max.to_bits(), "{}", actual.id);
        assert_eq!(actual.default.to_bits(), reference.default.to_bits(), "{}", actual.id);
        assert_eq!(actual.log, reference.log, "{}", actual.id);
        assert_eq!(actual.steps, reference.steps, "{}", actual.id);
        let (unit, choices) = match actual.kind {
            Kind::Plain => (0, String::new()),
            Kind::Db => (1, String::new()),
            Kind::Hz => (2, String::new()),
            Kind::Ms => (3, String::new()),
            Kind::Percent => (4, String::new()),
            Kind::Ratio => (5, String::new()),
            Kind::Toggle => (6, String::new()),
            Kind::Choice(labels) => (7, labels.join("|")),
        };
        assert_eq!(unit, reference.unit, "{}", actual.id);
        assert_eq!(choices, reference.choices, "{}", actual.id);
        module_index += 1;
    }
    assert_eq!(module_index, PARAM_COUNT);
    assert_eq!(omitted_ids, ["autoGain", "delta"]);
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] {
        let end = self.position.checked_add(n).filter(|&end| end <= self.bytes.len()).expect("truncated fixture");
        let out = &self.bytes[self.position..end];
        self.position = end;
        out
    }

    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().unwrap())
    }

    fn f32(&mut self) -> f32 {
        f32::from_bits(self.u32())
    }

    fn samples(&mut self, n: usize) -> Vec<f32> {
        (0..n).map(|_| self.f32()).collect()
    }
}

#[derive(Clone, Copy)]
struct Event {
    frame: usize,
    param_index: usize,
    value: f32,
}

struct Scenario {
    name: String,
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

fn scenarios() -> Vec<Scenario> {
    let mut reader = Reader { bytes: include_bytes!("fixtures/audio.bin"), position: 0 };
    assert_eq!(reader.take(8), b"OMBREF02");
    let param_count = reader.u32() as usize;
    assert_eq!(param_count, 592);
    let scenario_count = reader.u32() as usize;
    let mut scenarios = Vec::with_capacity(scenario_count);
    for _ in 0..scenario_count {
        let name_len = reader.u32() as usize;
        let name = String::from_utf8(reader.take(name_len).to_vec()).unwrap();
        let sample_rate = reader.f32();
        let max_block = reader.u32() as usize;
        let frames = reader.u32() as usize;
        let initial_latency = reader.u32() as usize;
        let final_latency = reader.u32() as usize;
        let keyed = reader.u32() != 0;
        let event_count = reader.u32() as usize;
        let values = reader.samples(param_count);
        let events = (0..event_count)
            .map(|_| Event { frame: reader.u32() as usize, param_index: reader.u32() as usize, value: reader.f32() })
            .collect();
        let input = [reader.samples(frames), reader.samples(frames)];
        let key = keyed.then(|| [reader.samples(frames), reader.samples(frames)]);
        let output = [reader.samples(frames), reader.samples(frames)];
        scenarios.push(Scenario { name, sample_rate, max_block, values, initial_latency, final_latency, events, input, key, output });
    }
    assert_eq!(reader.position, reader.bytes.len());
    scenarios
}

#[test]
fn audio_is_bit_identical_to_the_reference_engine() {
    let references = reference_params();
    let index_map: Vec<Option<usize>> = references
        .iter()
        .map(|reference| {
            if omitted(&reference.id) {
                None
            } else {
                Some(PARAMS.iter().position(|param| param.id == reference.id).unwrap())
            }
        })
        .collect();

    for scenario in scenarios() {
        let mut module = Multiband::default();
        for (source_index, &value) in scenario.values.iter().enumerate() {
            if let Some(index) = index_map[source_index] {
                module.set_param(index, value);
            }
        }
        module.prepare(scenario.sample_rate, scenario.max_block);
        assert_eq!(module.latency(), scenario.initial_latency, "{} initial latency", scenario.name);
        assert!(scenario.output.iter().any(|channel| channel.iter().any(|sample| *sample != 0.0)), "{} is silent", scenario.name);

        let mut actual = [scenario.input[0].clone(), scenario.input[1].clone()];
        let mut start = 0;
        let mut block_index = 0;
        let mut event_index = 0;
        while start < actual[0].len() {
            while event_index < scenario.events.len() && scenario.events[event_index].frame <= start {
                let event = scenario.events[event_index];
                let index = index_map[event.param_index].expect("event targets a module parameter");
                module.set_param(index, event.value);
                event_index += 1;
            }
            let n = BLOCKS[block_index % BLOCKS.len()].min(actual[0].len() - start);
            let end = start + n;
            let [left, right] = &mut actual;
            if let Some(key) = &scenario.key {
                module.process_keyed(
                    &mut left[start..end],
                    &mut right[start..end],
                    &key[0][start..end],
                    &key[1][start..end],
                );
            } else {
                module.process(&mut left[start..end], &mut right[start..end]);
            }
            start = end;
            block_index += 1;
        }
        assert_eq!(module.latency(), scenario.final_latency, "{} final latency", scenario.name);

        for (channel, (actual, expected)) in actual.iter().zip(&scenario.output).enumerate() {
            for (sample, (actual, expected)) in actual.iter().zip(expected).enumerate() {
                assert_eq!(
                    actual.to_bits(),
                    expected.to_bits(),
                    "{} channel {channel} sample {sample}: actual {actual} expected {expected}",
                    scenario.name,
                );
            }
        }
    }
}
