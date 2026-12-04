use multiband::{Multiband, PARAM_COUNT, PARAMS, P_BAND_COUNT, P_XOVER_SLOPE, P_ZERO_LATENCY};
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

/// `audio.bin`: the recorded source renders. `switches.bin`: more of them, with the changes of
/// band count, slope and Zero Latency far enough apart to compare in between.
fn scenarios() -> Vec<Scenario> {
    let mut all = read(include_bytes!("fixtures/audio.bin"));
    all.extend(read(include_bytes!("fixtures/switches.bin")));
    all
}

fn read(bytes: &'static [u8]) -> Vec<Scenario> {
    let mut reader = Reader { bytes, position: 0 };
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

/// Where the module differs from the source, on purpose: around a change of band count, slope or
/// Zero Latency, which the source answers with silence and the module with a cross-fade. Outside
/// `from..to` every sample is the source's, bit for bit.
///
/// A window starts with the block that takes the change. The module's path switches where the
/// source's does (after its 5 ms dip, less if the dip has not recovered), fills for the new
/// latency plus 5 ms, and fades in over 10 ms. Changes closer together than that share a window.
struct Window {
    from: usize,
    to: usize,
    /// The cross-fades heard in the window: the sample each starts on, and how many of the
    /// window's changes the path that fades in has taken. None: the change was taken back.
    fades: &'static [(usize, usize)],
}

const fn window(from: usize, to: usize, fades: &'static [(usize, usize)]) -> Window {
    Window { from, to, fades }
}

fn windows(scenario: &str) -> &'static [Window] {
    match scenario {
        "automation_48" => const { &[
            window(3516, 5947, &[(4484, 1), (5468, 2)]),
            window(6727, 7687, &[(7208, 1)]),
            window(8203, 9163, &[(8684, 1)]),
            window(9679, 10639, &[(10160, 1)]),
            window(11155, 12602, &[(12123, 1)]),
        ] },
        "automation_441" => const { &[
            window(3775, 5105, &[(4665, 1)]),
            window(5251, 6581, &[(6141, 1)]),
            window(7219, 8100, &[(7660, 1)]),
            window(9187, 11501, &[(10077, 1), (11061, 2)]),
        ] },
        // Recorded with changes 15 to 25 ms apart: one window.
        "automation_96" => const { &[window(4300, 15986, &[(6203, 1), (8138, 2), (9099, 3), (11743, 4), (13550, 5), (15026, 6)])] },
        "switches_441_keyed" => const { &[
            window(2791, 4121, &[(3681, 1)]),
            window(5412, 6742, &[(6302, 1)]),
            window(7944, 8825, &[(8385, 1)]),
            window(10663, 11993, &[(11553, 1)]),
            window(13284, 14614, &[(14174, 1)]),
            window(16075, 18278, &[(17838, 3)]),
            window(20503, 21384, &[(20944, 2)]),
            window(23947, 25301, &[(24861, 2)]),
            window(27391, 27712, &[]),
        ] },
        "switches_48" => const { &[
            window(2952, 4399, &[(3920, 1)]),
            window(5776, 7223, &[(6744, 1)]),
            window(8695, 9655, &[(9176, 1)]),
            window(11647, 13094, &[(12615, 1)]),
            window(14599, 16046, &[(15567, 1)]),
            window(17292, 19831, &[(18260, 1), (19352, 3)]),
            window(22140, 23280, &[(22801, 2)]),
            window(25948, 27831, &[(27352, 2)]),
            window(29851, 29916, &[]),
        ] },
        "switches_96" => const { &[
            window(5776, 8639, &[(7679, 1)]),
            window(11647, 14510, &[(13550, 1)]),
            window(17292, 19212, &[(18252, 1)]),
            window(23124, 25987, &[(25027, 1)]),
            window(28867, 31730, &[(30770, 1)]),
            window(34771, 39200, &[(36674, 1), (38240, 3)]),
            window(44280, 46886, &[(45926, 2)]),
            window(51991, 55200, &[(54240, 2)]),
            window(59532, 60193, &[]),
        ] },
        _ => &[],
    }
}

/// Runs a scenario through the module, which gets the events `hear` lets through (it is asked
/// with the sample the block that takes them starts on, and the parameter). Returns the output
/// and the starts of the blocks that took a change of topology.
fn render(scenario: &Scenario, index_map: &[Option<usize>], hear: impl Fn(usize, bool) -> bool) -> ([Vec<f32>; 2], Vec<usize>) {
    let mut module = Multiband::default();
    for (source_index, &value) in scenario.values.iter().enumerate() {
        if let Some(index) = index_map[source_index] {
            module.set_param(index, value);
        }
    }
    module.prepare(scenario.sample_rate, scenario.max_block);
    assert_eq!(module.latency(), scenario.initial_latency, "{} initial latency", scenario.name);

    let mut actual = [scenario.input[0].clone(), scenario.input[1].clone()];
    let mut changes = Vec::new();
    let mut heard_all = true;
    let mut start = 0;
    let mut block_index = 0;
    let mut event_index = 0;
    while start < actual[0].len() {
        while event_index < scenario.events.len() && scenario.events[event_index].frame <= start {
            let event = scenario.events[event_index];
            let index = index_map[event.param_index].expect("event targets a module parameter");
            let topology = [P_ZERO_LATENCY, P_BAND_COUNT, P_XOVER_SLOPE].contains(&index);
            if hear(start, topology) {
                module.set_param(index, event.value);
                if topology {
                    changes.push(start);
                }
            } else {
                heard_all = false;
            }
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
    if heard_all {
        assert_eq!(module.latency(), scenario.final_latency, "{} final latency", scenario.name);
    }
    (actual, changes)
}

/// The 10 ms linear cross-fade from `output` into `next` that starts on sample `at`. Returns the
/// first sample that is all `next`.
fn cross_fade(output: &mut [Vec<f32>; 2], next: &[Vec<f32>; 2], at: usize, sample_rate: f32) -> usize {
    let step = 1.0 / (10.0 * 1e-3 * sample_rate);
    let mut mix = 0.0f32;
    let mut end = output[0].len();
    for i in at..output[0].len() {
        mix += step;
        if mix >= 1.0 {
            end = end.min(i);
        }
        for (output, next) in output.iter_mut().zip(next) {
            output[i] = if mix >= 1.0 { next[i] } else { output[i] + (next[i] - output[i]) * mix };
        }
    }
    end
}

/// Static scenarios and everything outside the windows: the source's output, bit for bit. Inside
/// a window nothing has a tolerance either, so none can hide a gap or a click. Until the first
/// fade the output is what the module gives when the window's changes are never asked for (the old
/// path keeps sounding); between two fades, what it gives with only the changes taken so far; and
/// the last fade is a linear one into the source's own output.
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
        assert!(scenario.output.iter().any(|channel| channel.iter().any(|sample| *sample != 0.0)), "{} is silent", scenario.name);
        let (actual, changes) = render(&scenario, &index_map, |_, _| true);
        let windows = windows(&scenario.name);
        for &change in &changes {
            assert!(windows.iter().any(|w| (w.from..w.to).contains(&change)), "{}: no window for the change at {change}", scenario.name);
        }

        let mut expected = scenario.output.clone();
        for w in windows {
            let inside: Vec<usize> = changes.iter().copied().filter(|change| (w.from..w.to).contains(change)).collect();
            assert!(!inside.is_empty(), "{}: nothing changes in the window at {}", scenario.name, w.from);
            let heard = |taken: usize| render(&scenario, &index_map, |at, topology| !topology || at < w.from || inside[..taken].contains(&at)).0;
            let mut output = heard(0);
            let mut done = w.from;
            for (fade, &(at, taken)) in w.fades.iter().enumerate() {
                assert!(at >= done, "{}: fades overlap at {at}", scenario.name);
                if fade + 1 == w.fades.len() {
                    assert_eq!(taken, inside.len(), "{}: the last fade of a window takes every change", scenario.name);
                    done = cross_fade(&mut output, &scenario.output, at, scenario.sample_rate);
                } else {
                    let next = heard(taken);
                    for (output, next) in output.iter_mut().zip(&next) {
                        output[at..].copy_from_slice(&next[at..]);
                    }
                    done = at + (10.0 * 1e-3 * scenario.sample_rate) as usize;
                }
            }
            assert!(done <= w.to, "{}: the window at {} ends before its fade", scenario.name, w.from);
            for (expected, output) in expected.iter_mut().zip(&output) {
                expected[w.from..w.to].copy_from_slice(&output[w.from..w.to]);
            }
        }

        for (channel, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
            for (sample, (actual, expected)) in actual.iter().zip(expected).enumerate() {
                assert_eq!(
                    actual.to_bits(),
                    expected.to_bits(),
                    "{} channel {channel} sample {sample}: actual {actual} expected {expected}",
                    scenario.name,
                );
            }
            for w in windows {
                assert!(actual[w.from..w.to].windows(2).all(|pair| pair != [0.0, 0.0]), "{} channel {channel}: silence in the window at {}", scenario.name, w.from);
            }
        }
    }
}
