//! Every output bit, read-out and figure of the module, held to the golden digests of 5334247,
//! the module before any speed work: `fixtures/perf_5334247.txt` (the runs 9e7aa41 made),
//! `fixtures/perf_5334247_full_holds.txt`, `fixtures/perf_5334247_true_peak.txt` and
//! `fixtures/perf_5334247_hostile_key.txt`, `fixtures/perf_5334247_huge_linear.txt`,
//! `fixtures/perf_5334247_shrunken_windows.txt` (later runs, made by 5334247's source), with this file
//! (`PERF_CAPTURE=1 cargo test --release --test perf_bit_exact -- --nocapture`, the lines that
//! start with `GOLD`) on macOS arm64 and x86_64. Any change of the module's speed must leave
//! every one of them as it is.
//!
//! The deterministic `log10` and `exp` of the owner's ruling 4 stay only where they measured
//! faster in place (ruling C: the compressor's gain, the read-outs of a block's largest level);
//! with them the module gives 5334247's digests in every run here.
//!
//! Two digests a run, FNV-1a: one over the bits of both channels of every block and `latency()`
//! after it, one over `meters()`, `view()` and `lift_db()` after every block. The fixture's lines
//! are: name, audio, read-outs on macOS arm64, read-outs on macOS x86_64.
mod perf_common;

use multiband::{linear, Multiband, LAYOUT, PARAMS, P_BAND_COUNT, P_INPUT, P_OUTPUT, P_XOVER_BASE, P_XOVER_SLOPE, P_ZERO_LATENCY};
use olm_api::Module;
use perf_common::*;

/// The full-hold takeover runs of 5334247, made after the archive's first 266 rows.
const FULL_HOLDS_5334247: &str = include_str!("fixtures/perf_5334247_full_holds.txt");
const GOLDEN: [&str; 6] = [
    include_str!("fixtures/perf_5334247.txt"),
    FULL_HOLDS_5334247,
    include_str!("fixtures/perf_5334247_true_peak.txt"),
    include_str!("fixtures/perf_5334247_hostile_key.txt"),
    include_str!("fixtures/perf_5334247_huge_linear.txt"),
    include_str!("fixtures/perf_5334247_shrunken_windows.txt"),
];

const RATES: [f32; 7] = [22_050.0, 44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0, 384_000.0];
const BLOCKS: [usize; 5] = [1, 32, 64, 512, 4096];
const MIXED: [usize; 7] = [1, 7, 64, 3, 256, 33, 128];

/// The fixture's column with the read-out digest of this platform. The filters are designed with
/// the platform's `sin`, `cos` and `tan`, whose last bit differs between platforms, and
/// `max(+0, -0)` gives either zero: the read-outs are held per platform, where the fixture was
/// made; the audio (column 1) is held everywhere.
const SAID_COLUMN: Option<usize> = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some(2)
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some(3)
} else {
    None
};

fn check(got: &[(String, [u64; 2])]) {
    check_against(&GOLDEN, SAID_COLUMN, got);
}

/// `said` is the fixture's read-out column of this platform, or none to hold the audio only.
fn check_against(golden: &[&str], said_column: Option<usize>, got: &[(String, [u64; 2])]) {
    if std::env::var_os("PERF_CAPTURE").is_some() {
        for (name, [audio, said]) in got {
            println!("GOLD {name} {audio:016x} {said:016x}");
        }
        return;
    }
    let mut failures = Vec::new();
    for (name, [audio, said]) in got {
        let Some(line) = golden.iter().flat_map(|text| text.lines()).find(|line| line.split(' ').next() == Some(name)) else {
            failures.push(format!("{name}: no golden digest of this name"));
            continue;
        };
        let column = |index: usize| line.split(' ').nth(index).and_then(|hex| u64::from_str_radix(hex.trim(), 16).ok());
        if column(1) != Some(*audio) {
            failures.push(format!("{name}: audio {audio:016x}, golden {:016x}", column(1).unwrap_or(0)));
        }
        if let Some(index) = said_column {
            if column(index) != Some(*said) {
                failures.push(format!("{name}: read-outs {said:016x}, golden {:016x}", column(index).unwrap_or(0)));
            }
        }
    }
    assert!(failures.is_empty(), "{} of {} differ from the golden digests:\n{}", failures.len(), got.len(), failures.join("\n"));
}

fn phase(linear: bool) -> &'static str {
    if linear { "linear" } else { "minimum" }
}

/// Long enough for the linear-phase crossover's bands to be programme at any rate.
fn length(rate: f32) -> usize {
    linear::latency_at(rate) * 3 / 2 + 6000
}

fn plain(rate: f32) {
    let n = length(rate);
    let mut got = Vec::new();
    for linear in [false, true] {
        for (config, setup) in [("defaults", Vec::new()), ("all_on", all_on())] {
            for block in BLOCKS {
                let mut module = module(linear, &setup, rate, block);
                let (mut left, mut right) = (programme(n, 1), programme(n, 2));
                let digest = play(&mut module, &[block], &[], &mut left, &mut right, None);
                got.push((format!("plain/{rate}/{}/{config}/{block}", phase(linear)), digest));
            }
        }
    }
    check(&got);
}

/// The decompressors' true-peak ceilings on, at their level and with the input 12 dB up, in
/// blocks of 1, 64, 512 and mixed, and mixed with Zero Latency written on and off.
#[test]
fn true_peak_ceilings() {
    let mut got = Vec::new();
    for rate in [48_000.0f32, 384_000.0] {
        let n = length(rate);
        for linear in [false, true] {
            for lift in [false, true] {
                for (name, blocks, writes) in [
                    ("1", &[1usize][..], Vec::new()),
                    ("64", &[64][..], Vec::new()),
                    ("512", &[512][..], Vec::new()),
                    ("mixed", &MIXED[..], Vec::new()),
                    ("mixed_zero", &MIXED[..], vec![(n / 3, P_ZERO_LATENCY, 1.0), (2 * n / 3, P_ZERO_LATENCY, 0.0)]),
                ] {
                    let mut module = module(linear, &true_peak_on(lift), rate, 512);
                    let (mut left, mut right) = (programme(n, 5), programme(n, 6));
                    let digest = play(&mut module, blocks, &writes, &mut left, &mut right, None);
                    let level = if lift { "lifted" } else { "level" };
                    got.push((format!("true_peak/{rate}/{}/{level}/{name}", phase(linear)), digest));
                }
            }
        }
    }
    check(&got);
}

#[test]
fn plain_blocks_at_22050() {
    plain(22_050.0);
}

#[test]
fn plain_blocks_at_44100() {
    plain(44_100.0);
}

#[test]
fn plain_blocks_at_48000() {
    plain(48_000.0);
}

#[test]
fn plain_blocks_at_88200() {
    plain(88_200.0);
}

#[test]
fn plain_blocks_at_96000() {
    plain(96_000.0);
}

#[test]
fn plain_blocks_at_192000() {
    plain(192_000.0);
}

#[test]
fn plain_blocks_at_384000() {
    plain(384_000.0);
}

/// Zero Latency, band count, slope, split frequency, gain, solo, mute, bypass writes and a
/// `reset`, some while the switch before is still under way.
fn switch_writes(rate: f32) -> (Vec<WriteAt>, usize) {
    let ms = |t: f32| (t * 1e-3 * rate) as usize;
    let band = &LAYOUT.bands;
    let writes = vec![
        (ms(30.0), P_ZERO_LATENCY, 1.0),
        (ms(45.0), P_BAND_COUNT, 2.0),
        (ms(47.0), P_XOVER_SLOPE, 2.0),
        (ms(70.0), P_ZERO_LATENCY, 0.0),
        (ms(72.0), P_ZERO_LATENCY, 1.0),
        (ms(90.0), P_XOVER_BASE + 1, 1200.0),
        (ms(96.0), P_INPUT, -3.0),
        (ms(96.0), band[0].gain, 4.0),
        (ms(100.0), band[1].solo, 1.0),
        (ms(104.0), band[1].solo, 0.0),
        (ms(104.0), band[2].mute, 1.0),
        (ms(106.0), band[0].bypass, 1.0),
        (ms(110.0), P_BAND_COUNT, 5.0),
        (ms(125.0), band[0].bypass, 0.0),
        (ms(125.0), band[2].mute, 0.0),
        (ms(140.0), P_XOVER_SLOPE, 0.0),
        (ms(170.0), P_ZERO_LATENCY, 0.0),
        (ms(200.0), RESET, 0.0),
        (ms(215.0), P_ZERO_LATENCY, 1.0),
        (ms(216.0), P_BAND_COUNT, 3.0),
        (ms(240.0), P_OUTPUT, 2.0),
        (ms(250.0), P_XOVER_BASE, 300.0),
    ];
    (writes, ms(300.0))
}

fn switches(rate: f32) {
    let (writes, n) = switch_writes(rate);
    let setup = all_on_auto();
    let mut got = Vec::new();
    for linear in [false, true] {
        for (name, blocks) in [("64", &[64usize][..]), ("mixed", &MIXED[..])] {
            let mut module = module(linear, &setup, rate, 256);
            let (mut left, mut right) = (programme(n, 3), programme(n, 4));
            let digest = play(&mut module, blocks, &writes, &mut left, &mut right, None);
            got.push((format!("switches/{rate}/{}/{name}", phase(linear)), digest));
        }
    }
    check(&got);
}

#[test]
fn switches_at_22050() {
    switches(22_050.0);
}

#[test]
fn switches_at_48000() {
    switches(48_000.0);
}

#[test]
fn switches_at_96000() {
    switches(96_000.0);
}

#[test]
fn switches_at_384000() {
    switches(384_000.0);
}

/// Sections that go off before a Zero Latency write (at the write, inside their fade, on its
/// last blocks, long after it), are written while off, and go on again 0, 1 or 5 blocks after
/// the write, with Auto Attack and Auto Release on everywhere.
fn sections_off(rate: f32, linear: bool, got: &mut Vec<(String, [u64; 2])>) {
    const BLOCK: usize = 64;
    let ms = |t: f32| (t * 1e-3 * rate) as usize;
    let setup = all_on_auto();
    let at = ms(60.0) / BLOCK * BLOCK;
    let off = ["b1.deexp.on", "b2.decomp.on", "b3.gate.on", "b4.comp.on", "b5.deexp.on", "b6.decomp.on", "b1.decomp.on", "limit.on"].map(param);
    let touched = [
        ("b1.deexp.threshold", -20.0),
        ("b1.deexp.attack", 5.0),
        ("b2.decomp.threshold", -30.0),
        ("b2.decomp.release", 40.0),
        ("b3.gate.threshold", -30.0),
        ("b4.comp.threshold", -30.0),
        ("b5.deexp.release", 60.0),
        ("b6.decomp.attack", 2.0),
        ("b1.decomp.autoRelease", 0.0),
        ("limit.ceiling", -3.0),
    ];
    let again = [("b1.deexp.attack", 1.0), ("b2.decomp.release", 90.0), ("b5.deexp.autoAttack", 0.0), ("b1.decomp.autoRelease", 1.0), ("b6.decomp.attack", 7.0)];
    for before in [0.0f32, 3.0, 9.5, 30.0] {
        for written in [false, true] {
            for after in [0usize, 1, 5] {
                let mut writes: Vec<WriteAt> = off.iter().map(|&index| (at - ms(before), index, 0.0)).collect();
                if written {
                    writes.extend(touched.iter().map(|&(id, value)| (at, param(id), value)));
                }
                writes.push((at, P_ZERO_LATENCY, 1.0));
                if written {
                    writes.extend(again.iter().map(|&(id, value)| (at + BLOCK, param(id), value)));
                }
                writes.extend(off.iter().map(|&index| (at + after * BLOCK, index, 1.0)));
                writes.push((at + ms(25.0), P_ZERO_LATENCY, 0.0));
                writes.sort_by_key(|write| write.0);
                let n = at + ms(60.0);
                let mut module = module(linear, &setup, rate, BLOCK);
                let (mut left, mut right) = (programme(n, 5), programme(n, 6));
                let digest = play(&mut module, &[BLOCK], &writes, &mut left, &mut right, None);
                got.push((format!("sections_off/{rate}/{}/{before}/{written}/{after}", phase(linear)), digest));
            }
        }
    }
}

#[test]
fn sections_off_and_written_at_a_takeover() {
    let mut got = Vec::new();
    for linear in [false, true] {
        sections_off(48_000.0, linear, &mut got);
    }
    sections_off(384_000.0, false, &mut got);
    check(&got);
}

/// Silence, NaN, infinities, denormals and values near the largest, in the middle of programme.
fn hostile_input(n: usize, seed: u32) -> Vec<f32> {
    let mut x = programme(n, seed);
    let at = 3000 + 37 * seed as usize;
    x[at..at + 1500].fill(0.0);
    x[at + 2000..at + 2010].fill(f32::NAN);
    x[at + 2100] = f32::INFINITY;
    x[at + 2101] = f32::NEG_INFINITY;
    for (i, value) in x[at + 2200..at + 2400].iter_mut().enumerate() {
        *value = match i % 4 {
            0 => f32::from_bits(1),
            1 => -1e-40,
            2 => f32::MIN_POSITIVE,
            _ => -f32::from_bits(0x0000_ffff),
        };
    }
    for (i, value) in x[at + 2500..at + 2510].iter_mut().enumerate() {
        *value = if i % 2 == 0 { 1e30 } else { -1e30 };
    }
    x[at + 2600] = f32::MAX;
    x[at + 2601] = f32::MIN;
    let late = n * 2 / 3;
    for (i, value) in x[late..late + 3000].iter_mut().enumerate() {
        *value = if i % 2 == 0 { 3e-39 } else { -2e-42 };
    }
    x[late + 3000..late + 3400].fill(f32::NAN);
    x
}

#[test]
fn hostile_inputs() {
    let mut got = Vec::new();
    for rate in [44_100.0f32, 384_000.0] {
        let n = length(rate) + 12_000;
        for linear in [false, true] {
            for (config, setup) in [("defaults", Vec::new()), ("all_on", all_on_auto())] {
                let mut module = module(linear, &setup, rate, 64);
                let (mut left, mut right) = (hostile_input(n, 7), hostile_input(n, 8));
                let digest = play(&mut module, &[64], &[], &mut left, &mut right, None);
                got.push((format!("hostile/{rate}/{}/{config}", phase(linear)), digest));
            }
        }
    }
    // All silence, and silence after programme, in blocks of one.
    for linear in [false, true] {
        let mut module = module(linear, &all_on(), 48_000.0, 64);
        let (mut left, mut right) = (vec![0.0f32; 9000], vec![0.0f32; 9000]);
        got.push((format!("hostile/silence/{}", phase(linear)), play(&mut module, &[64], &[], &mut left, &mut right, None)));
        let (mut left, mut right) = (programme(9000, 9), programme(9000, 10));
        left[4000..].fill(0.0);
        right[4000..].fill(0.0);
        got.push((format!("hostile/stop/{}", phase(linear)), play(&mut module, &[1], &[], &mut left, &mut right, None)));
    }
    check(&got);
}

/// Every parameter at a value of its own, more writes while it plays, a third of the runs keyed
/// from outside: the detectors, key filters, ceilings and modes the other tests leave at their
/// defaults.
fn random_settings(seed: u32) -> (String, [u64; 2]) {
    let mut rng = Lcg(seed.wrapping_mul(7919).wrapping_add(13));
    let rate = RATES[rng.next() as usize % RATES.len()];
    let linear = rng.next() % 2 == 1;
    let blocks: &[usize] = match rng.next() % 3 {
        0 => &[64],
        1 => &MIXED,
        _ => &[512],
    };
    let keyed = seed.is_multiple_of(3);
    let value = |rng: &mut Lcg, index: usize| {
        let info = &PARAMS[index];
        let unit = if info.id.ends_with(".on") { if rng.next().is_multiple_of(4) { 0.0 } else { 1.0 } } else { rng.unit() };
        info.min + (info.max - info.min) * unit
    };
    let setup: Vec<(usize, f32)> = (0..PARAMS.len()).map(|index| (index, value(&mut rng, index))).collect();
    let n = length(rate) + 3000;
    let mut writes: Vec<WriteAt> = (0..12)
        .map(|_| {
            let index = rng.next() as usize % PARAMS.len();
            (n / 4 + rng.next() as usize % (n / 2), index, value(&mut rng, index))
        })
        .collect();
    writes.sort_by_key(|write| write.0);
    let mut module = module(linear, &setup, rate, 512);
    let (mut left, mut right) = (programme(n, 11 + seed), programme(n, 500 + seed));
    let key = (programme(n, 900 + seed), programme(n, 1300 + seed));
    let digest = play(&mut module, blocks, &writes, &mut left, &mut right, keyed.then_some((&key.0[..], &key.1[..])));
    (format!("random/{seed}"), digest)
}

#[test]
fn random_settings_and_writes() {
    let got: Vec<(String, [u64; 2])> = (0..12).map(random_settings).collect();
    check(&got);
}

#[test]
fn more_random_settings_and_writes() {
    let got: Vec<(String, [u64; 2])> = (12..24).map(random_settings).collect();
    check(&got);
}

/// The programme stops 25 ms before a Zero Latency write and goes on quietly from it, with RMS
/// detectors and every hold at its top: every level falls into the write, so the level hold
/// queues the early path takes over are full (and wrapped in their rings, at three write times),
/// and the quiet programme after it is played with the gains of the levels held, one after another.
#[test]
fn a_takeover_with_full_level_holds() {
    check(&full_hold_digests());
}

/// The same runs held to 5334247's own digests of them: the audio on every platform.
#[test]
fn a_takeover_with_full_level_holds_as_5334247() {
    check_against(&[FULL_HOLDS_5334247], None, &full_hold_digests());
}

fn full_hold_digests() -> Vec<(String, [u64; 2])> {
    let mut got = Vec::new();
    for (rate, linear) in [(48_000.0f32, false), (48_000.0, true), (384_000.0, false)] {
        let ms = |t: f32| (t * 1e-3 * rate) as usize;
        for turn in 0..3 {
            let at = ms(120.0) + turn * ms(4.3);
            let n = at + ms(60.0);
            let mut channels = [programme(n, 41 + turn as u32), programme(n, 51 + turn as u32)];
            for channel in &mut channels {
                channel[at - ms(25.0)..at].fill(0.0);
                channel[at..].iter_mut().for_each(|value| *value *= 0.02);
            }
            let [left, right] = &mut channels;
            let mut module = module(linear, &dearest_takeover(), rate, 64);
            let digest = play(&mut module, &[64, 33], &[(at, P_ZERO_LATENCY, 1.0)], left, right, None);
            got.push((format!("full_holds/{rate}/{}/{turn}", phase(linear)), digest));
        }
    }
    got
}

/// A module prepared again at another rate and block length is the module prepared fresh.
#[test]
fn prepared_again() {
    let mut got = Vec::new();
    for linear in [false, true] {
        let mut module: Multiband = module(linear, &all_on(), 96_000.0, 512);
        let n = length(96_000.0);
        let (mut left, mut right) = (programme(n, 21), programme(n, 22));
        play(&mut module, &[512], &[], &mut left, &mut right, None);
        module.prepare(44_100.0, 32);
        let n = length(44_100.0);
        let (mut left, mut right) = (programme(n, 23), programme(n, 24));
        got.push((format!("prepared_again/{}", phase(linear)), play(&mut module, &[32], &[], &mut left, &mut right, None)));
    }
    check(&got);
}

/// A key as hostile as a host can give it: NaNs of both signs, quiet and signalling, with
/// payloads; infinities; denormals; the largest values. It goes to every section, keyed from
/// outside through its key filters, over a main input with finite samples up to the largest.
fn hostile_key(n: usize, seed: u32) -> Vec<f32> {
    let mut x = programme(n, seed);
    let special = [
        f32::from_bits(0x7fc0_0000),
        f32::from_bits(0xffc0_0000),
        f32::from_bits(0x7fc1_2345),
        f32::from_bits(0xffe0_0042),
        f32::from_bits(0x7f80_0001),
        f32::from_bits(0xff80_dead),
        f32::from_bits(0x7fbf_ffff),
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::from_bits(1),
        -f32::from_bits(0x007f_ffff),
        f32::MAX,
        f32::MIN,
        -0.0,
    ];
    let mut rng = Lcg(seed.wrapping_mul(31).wrapping_add(7));
    let at = n / 3;
    for (i, value) in x[at..at + 4000].iter_mut().enumerate() {
        if i % 3 == 0 || i >= 3000 {
            *value = special[rng.next() as usize % special.len()];
        }
    }
    let late = n * 3 / 4;
    x[late..late + 600].fill(f32::from_bits(0xff9a_bcde));
    x
}

/// Main input with finite samples up to the largest, which make infinities and NaNs inside.
fn huge_main(n: usize, seed: u32) -> Vec<f32> {
    let mut x = programme(n, seed);
    let mut rng = Lcg(seed.wrapping_mul(17).wrapping_add(3));
    let at = n / 2;
    for value in &mut x[at..at + 2000] {
        let r = rng.next();
        let big = match r % 4 {
            0 => f32::MAX,
            1 => 3.0e38,
            2 => 1.0e30,
            _ => 1.0e20,
        };
        *value = if r & 16 == 0 { big } else { -big };
    }
    x
}

#[test]
fn hostile_key_and_huge_main() {
    let mut setup = all_on_auto();
    let index = |end: &str| PARAMS.iter().enumerate().filter(move |(_, p)| p.id.ends_with(end)).map(|(i, _)| i).collect::<Vec<_>>();
    setup.extend(index(".keySource").into_iter().map(|i| (i, 1.0)));
    setup.extend(index(".keyHighPass").into_iter().map(|i| (i, 120.0)));
    setup.extend(index(".keyLowPass").into_iter().map(|i| (i, 6000.0)));
    let mut got = Vec::new();
    for rate in [48_000.0f32, 384_000.0] {
        let n = length(rate) + 12_000;
        for linear in [false, true] {
            let mut module = module(linear, &setup, rate, 64);
            let (mut left, mut right) = (huge_main(n, 41), programme(n, 42));
            let key = (hostile_key(n, 43), hostile_key(n, 44));
            let digest = play(&mut module, &MIXED, &[], &mut left, &mut right, Some((&key.0[..], &key.1[..])));
            got.push((format!("hostile_key/{rate}/{}", phase(linear)), digest));
        }
    }
    check(&got);
}

/// Main input with a block of the largest finite samples, which make infinities and then NaNs in
/// the linear-phase crossover, and later NaNs of both signs, quiet and signalling, with payloads
/// (as an earlier slot can give them; the module zeroes them).
fn huge_and_nan_main(n: usize, seed: u32) -> Vec<f32> {
    let mut x = programme(n, seed);
    let at = n / 4;
    for (i, value) in x[at..at + 512].iter_mut().enumerate() {
        *value = if i % 2 == 0 { f32::MAX } else { f32::MIN };
    }
    let late = n * 5 / 8;
    let nans = [0x7fc0_0000, 0xffc0_0000, 0x7fa1_2345, 0xff80_0042, 0x7fff_ffff, 0xffc0_beef];
    for (i, value) in x[late..late + 64].iter_mut().enumerate() {
        *value = f32::from_bits(nans[(i + seed as usize) % nans.len()]);
    }
    x
}

/// Linear phase with every section and the limiter off, so that the crossover's NaNs reach the
/// output: the bits of every NaN, sign and payload, held to 5334247. Inside the transform NaNs of
/// both signs meet (the inverse's mirror negates), and which one survives is the compiler's
/// choice per form of the code: the transform in lanes gave the other sign on x86_64 (the
/// review's finding 1), so frames that could make one go through eq-core's transform.
#[test]
fn huge_linear() {
    let off: Vec<(usize, f32)> = PARAMS.iter().enumerate().filter(|(_, p)| p.id.ends_with(".on")).map(|(i, _)| (i, 0.0)).collect();
    let mut got = Vec::new();
    for rate in [22_050.0f32, 48_000.0] {
        let n = length(rate) + 12_000;
        for (config, bands) in [("defaults", None), ("six", Some(5.0))] {
            let mut setup = off.clone();
            setup.extend(bands.map(|count| (P_BAND_COUNT, count)));
            for (blocks, name) in [(&[512][..], "512"), (&MIXED[..], "mixed")] {
                let mut module = module(true, &setup, rate, 512);
                let (mut left, mut right) = (huge_and_nan_main(n, 51), huge_and_nan_main(n, 52));
                let digest = play(&mut module, blocks, &[], &mut left, &mut right, None);
                let nans = left.iter().chain(&right).filter(|v| v.is_nan()).count();
                assert!(nans > 0, "huge_linear/{rate}/{config}/{name}: no NaN reached the output");
                got.push((format!("huge_linear/{rate}/{config}/{name}"), digest));
            }
        }
    }
    check(&got);
}

/// Every look-ahead written shorter and longer while the module plays, in blocks long enough for
/// the sliding maximum's two-stack form (windows of 64 values or more): a window that shrinks
/// must let its oldest values go at once (the review's planted fault 3 passed every other golden case).
#[test]
fn shrunken_windows() {
    let looks: Vec<usize> = PARAMS.iter().enumerate().filter(|(_, p)| p.id.ends_with(".lookahead")).map(|(i, _)| i).collect();
    let mut setup = all_on();
    setup.extend(looks.iter().map(|&i| (i, 10.0)));
    let mut got = Vec::new();
    for rate in [48_000.0f32, 96_000.0] {
        let n = length(rate) + 12_000;
        let step = n / 6;
        let mut writes: Vec<WriteAt> = Vec::new();
        for (k, ms) in [4.0f32, 7.0, 2.0, 9.0, 1.5].into_iter().enumerate() {
            writes.extend(looks.iter().map(|&i| ((k + 1) * step + 37 * k, i, ms)));
        }
        for linear in [false, true] {
            for block in [64usize, 512] {
                let mut module = module(linear, &setup, rate, block);
                let (mut left, mut right) = (programme(n, 61), programme(n, 62));
                let digest = play(&mut module, &[block], &writes, &mut left, &mut right, None);
                got.push((format!("shrunken_windows/{rate}/{}/{block}", phase(linear)), digest));
            }
        }
    }
    check(&got);
}
