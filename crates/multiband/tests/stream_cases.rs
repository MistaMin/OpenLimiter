//! The reviewer's differential stream driver: the same seeded stream of parameter writes,
//! takeovers, resets, prepares and hostile audio through the module, one record a block (raw
//! bits). `golden_cases` holds chosen cases to 5334247's digests
//! (`fixtures/perf_5334247_stream_cases.txt`); `dump_streams` (ignored) writes records for a
//! comparison of two builds.
//! REVIEW_OUT: the record file's stem. REVIEW_CASES, REVIEW_FIRST, REVIEW_THREADS.
//! REVIEW_DRIVER: `stream` (default), `stress` (mostly linear phase, sections and limiter mostly
//! off, huge main input, 2 to 5 bands) or `stress-min` (the same in minimum phase, NaN main input).
//! REVIEW_DUMP: a case number, whose every word is written to `<stem>.words` instead.
// The driver as the review wrote it, so that its streams stay the ones recorded.
#![allow(clippy::manual_is_multiple_of, clippy::needless_range_loop)]
use multiband::{Multiband, PARAMS, P_BAND_COUNT, P_XOVER_BASE, P_XOVER_SLOPE, P_ZERO_LATENCY};
use olm_api::Module;
use std::io::Write;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 32) as u32
    }
    fn below(&mut self, n: u32) -> u32 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, per_mille: u32) -> bool {
        self.below(1000) < per_mille
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 8) as f32 * (1.0 / 16_777_216.0)
    }
}

#[derive(Default, Clone, Copy)]
struct Source {
    kind: u32,
    left: usize,
    low: f32,
    level: f32,
    held: f32,
    at: usize,
}

fn special(rng: &mut Rng) -> f32 {
    let payload = rng.next() & 0x003f_ffff;
    let sign = rng.next() & 0x8000_0000;
    match rng.below(16) {
        0 => f32::from_bits(sign | 0x7fc0_0000 | payload),
        1 => f32::from_bits(sign | 0x7f80_0000 | payload.max(1)),
        2 => f32::from_bits(sign | 0x7fc0_0000),
        3 => f32::INFINITY,
        4 => f32::NEG_INFINITY,
        5 => f32::from_bits(sign | (rng.next() & 0x007f_ffff)),
        6 => f32::MAX,
        7 => f32::MIN,
        8 => -0.0,
        9 => 0.0,
        10 => f32::from_bits(sign | 0x7f7f_ffff),
        11 => f32::from_bits(sign | (0x7000_0000 + (rng.next() % 0x0f7f_ffff))),
        _ => f32::from_bits(rng.next()),
    }
}

/// `hostile`: kinds 8 and 9 (specials) and 6, 7 (huge) may be chosen.
fn sample(rng: &mut Rng, s: &mut Source, hostile: u32) -> f32 {
    if s.left == 0 {
        s.kind = rng.below(if hostile >= 2 { 12 } else if hostile == 1 { 9 } else { 6 });
        s.left = match rng.below(4) {
            0 => 1 + rng.below(40) as usize,
            1 => 1 + rng.below(600) as usize,
            _ => 200 + rng.below(12_000) as usize,
        };
        if matches!(s.kind, 6..=11) && rng.chance(700) {
            s.left = 1 + s.left / 16;
        }
        s.level = [1.0e-5, 0.01, 0.1, 0.5, 1.0, 1.0, 2.0, 8.0][rng.below(8) as usize];
        s.held = if rng.chance(300) { 0.0 } else { (rng.below(9) as f32 - 4.0) * 0.25 };
    }
    s.left -= 1;
    s.at += 1;
    let white = rng.unit() * 2.0 - 1.0;
    s.low += (white - s.low) * 0.03;
    match s.kind {
        0..=2 => s.level * (0.3 * white + 3.0 * s.low),
        3 => 0.0,
        // Ties: few values, many times the same.
        4 => s.level * ((s.low * 24.0).round() * 0.25),
        5 => s.held * if (s.at / 3) % 2 == 0 { 1.0 } else { -1.0 },
        // Huge finite values.
        6 => {
            let big = [f32::MAX, 3.0e38, 1.0e38, 1.0e30, 1.0e20, 1.0e19][rng.below(6) as usize];
            if rng.chance(500) { big } else { -big }
        }
        7 => if rng.chance(30) { if rng.chance(500) { f32::MAX } else { f32::MIN } } else { s.level * white },
        8 => if rng.chance(60) { special(rng) } else { s.level * (0.3 * white + 3.0 * s.low) },
        9 => special(rng),
        10 => f32::from_bits((rng.next() & 0x8000_0000) | (rng.next() & 0x007f_ffff)),
        _ => f32::from_bits(0xff9a_bcde),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Driver {
    Stream,
    Stress,
    StressMin,
}

fn value(rng: &mut Rng, index: usize, lively: bool, driver: Driver) -> f32 {
    let p = &PARAMS[index];
    if p.id.ends_with(".on") && driver != Driver::Stream {
        let per_mille = if rng.chance(500) { 0 } else { 120 };
        return (rng.chance(per_mille)) as u8 as f32;
    }
    if p.id.ends_with(".on") && lively {
        return (rng.chance(850)) as u8 as f32;
    }
    if (p.id.ends_with(".solo") || p.id.ends_with(".mute") || p.id.ends_with(".bypass")) && lively {
        return (rng.chance(80)) as u8 as f32;
    }
    match rng.below(20) {
        0 => p.min,
        1 => p.max,
        2 => p.default,
        3 => f32::NAN,
        4 => p.max * 2.0 + 1.0,
        5 => if rng.chance(500) { f32::INFINITY } else { f32::NEG_INFINITY },
        _ => p.min + rng.unit() * (p.max - p.min),
    }
}

fn rate(rng: &mut Rng) -> f32 {
    match rng.below(14) {
        0 => 22_050.0,
        1 => 44_100.0,
        2 => 48_000.0,
        3 => 88_200.0,
        4 => 96_000.0,
        5 => 176_400.0,
        6 => 192_000.0,
        7 => 352_800.0,
        8 | 9 => 384_000.0,
        _ => 8_000.0 + rng.unit() * 376_000.0,
    }
}

fn max_block(rng: &mut Rng) -> usize {
    match rng.below(14) {
        0 => 1,
        1 => 16,
        2 => 32,
        3 => 63,
        4 => 64,
        5 => 65,
        6 => 128,
        7 => 256,
        8 => 512,
        9 => 1024,
        10 => 4096,
        _ => 1 + rng.below(2048) as usize,
    }
}

struct Fnv(u64);
impl Fnv {
    fn word(&mut self, v: u32) {
        self.0 = (self.0 ^ u64::from(v)).wrapping_mul(0x0000_0100_0000_01b3);
        self.0 ^= self.0 >> 29;
    }
}

#[derive(Default)]
struct Count {
    blocks: u64,
    samples: u64,
    nan_out: u64,
    nan_read: u64,
}

fn run_case(driver: Driver, case: u64, dump: bool, out: &mut Vec<u8>, count: &mut Count) {
    let mut rng = Rng(0x51ed_270b_9f7a_3c11 ^ case.wrapping_mul(0x2545_f491_4f6c_dd1d));
    let mut m = Multiband::default();
    let mut linear = rng.chance(match driver {
        Driver::Stream => 400,
        Driver::Stress => 850,
        Driver::StressMin => 0,
    });
    m.set_linear_phase(linear);
    let lively = rng.chance(850);
    for i in 0..PARAMS.len() {
        if rng.chance(if lively { 700 } else { 300 }) || PARAMS[i].id.ends_with(".on") {
            let v = value(&mut rng, i, lively, driver);
            m.set_param(i, v);
        }
    }
    if driver == Driver::Stream {
        if rng.chance(500) {
            m.set_param(P_BAND_COUNT, 5.0);
        }
    } else if rng.chance(800) {
        let v = 2.0 + rng.below(4) as f32;
        m.set_param(P_BAND_COUNT, v);
    }
    let mut fs = rate(&mut rng);
    let mut mb = max_block(&mut rng);
    m.prepare(fs, mb);
    let hostile_main = match driver {
        Driver::Stream => rng.below(3),
        Driver::Stress => 1 + rng.below(2),
        Driver::StressMin => 2,
    };
    let hostile_key = if rng.chance(600) { 2 } else { 0 };
    // 0: never keyed, 1: always, 2: now and then.
    let keyed = rng.below(3);
    let zero_rate = if rng.chance(300) { 150 } else { 25 };
    let mut sources = [Source::default(); 4];
    let budget: usize = if rng.chance(80) { 600_000 } else { 90_000 };
    let mut done = 0usize;
    let mut turn = 0u32;
    let fixed_block = if rng.chance(250) { Some([32usize, 64, 128, 512][rng.below(4) as usize]) } else { None };
    while done < budget && turn < 3000 {
        // Writes between blocks.
        if rng.chance(250) {
            for _ in 0..1 + rng.below(6) {
                let i = rng.below(PARAMS.len() as u32) as usize;
                let v = value(&mut rng, i, lively, driver);
                m.set_param(i, v);
            }
        }
        if rng.chance(zero_rate) {
            let v = rng.below(2) as f32;
            m.set_param(P_ZERO_LATENCY, v);
        }
        if rng.chance(15) {
            let v = rng.below(6) as f32;
            m.set_param(P_BAND_COUNT, v);
        }
        if rng.chance(8) {
            let v = rng.below(3) as f32;
            m.set_param(P_XOVER_SLOPE, v);
        }
        if rng.chance(20) {
            for k in 0..5 {
                if rng.chance(500) {
                    let v = 20.0 * 1000.0f32.powf(rng.unit());
                    m.set_param(P_XOVER_BASE + k, v);
                }
            }
        }
        if rng.chance(6) {
            m.reset();
        }
        if rng.chance(2) {
            if rng.chance(500) {
                fs = rate(&mut rng);
            }
            if rng.chance(500) {
                mb = max_block(&mut rng);
            }
            if rng.chance(300) {
                linear = !linear;
                m.set_linear_phase(linear);
            }
            m.prepare(fs, mb);
        }
        if rng.chance(2) {
            let v = rng.chance(500);
            m.set_offline(v);
        }
        let n = match (fixed_block, rng.below(10)) {
            (Some(f), 0..=7) => f,
            (_, 0) => 1,
            (_, 1) => 1 + rng.below(16) as usize,
            (_, 2) => 64,
            (_, 3) => 32,
            (_, 4) => mb,
            (_, 5) => 2 * mb + rng.below(70) as usize,
            (_, 6) => 64 + rng.below(200) as usize,
            _ => 1 + rng.below(1500) as usize,
        }
        .min(9000);
        let mut block: [Vec<f32>; 4] = Default::default();
        for (c, b) in block.iter_mut().enumerate() {
            let hostile = if c < 2 { hostile_main } else { hostile_key };
            b.extend((0..n).map(|_| sample(&mut rng, &mut sources[c], hostile)));
        }
        let [mut l, mut r, kl, kr] = block;
        let use_key = keyed == 1 || (keyed == 2 && rng.chance(500));
        if use_key {
            let kn = if rng.chance(50) { rng.below(n as u32 + 1) as usize } else { n };
            m.process_keyed(&mut l, &mut r, &kl[..kn], &kr[..kn]);
        } else {
            m.process(&mut l, &mut r);
        }
        let meters = m.meters();
        let mut view = [0.0f32; multiband::view::LEN];
        let got = m.view(&mut view);
        let mut said = vec![meters.reduction_db.to_bits()];
        said.extend(meters.band_reduction_db.iter().map(|v| v.to_bits()));
        said.push(m.lift_db().to_bits());
        said.push(got as u32);
        said.extend(view.iter().map(|v| v.to_bits()));
        count.blocks += 1;
        count.samples += n as u64;
        count.nan_out += l.iter().chain(r.iter()).filter(|v| v.is_nan()).count() as u64;
        count.nan_read += said.iter().filter(|&&w| f32::from_bits(w).is_nan()).count() as u64;
        if dump {
            for w in [turn, n as u32, m.latency() as u32] {
                out.extend_from_slice(&w.to_le_bytes());
            }
            for w in l.iter().chain(r.iter()).map(|v| v.to_bits()).chain(said.iter().copied()) {
                out.extend_from_slice(&w.to_le_bytes());
            }
        } else {
            let (mut a, mut s) = (Fnv(0xcbf2_9ce4_8422_2325), Fnv(0xcbf2_9ce4_8422_2325));
            l.iter().chain(r.iter()).for_each(|v| a.word(v.to_bits()));
            said.iter().for_each(|&w| s.word(w));
            for w in [case as u32, turn, n as u32, m.latency() as u32] {
                out.extend_from_slice(&w.to_le_bytes());
            }
            out.extend_from_slice(&a.0.to_le_bytes());
            out.extend_from_slice(&s.0.to_le_bytes());
        }
        done += n;
        turn += 1;
    }
}

#[test]
#[ignore = "records for a comparison of two builds; needs REVIEW_OUT"]
fn dump_streams() {
    let var = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let stem = std::env::var("REVIEW_OUT").expect("REVIEW_OUT");
    let driver = match std::env::var("REVIEW_DRIVER").as_deref() {
        Ok("stress") => Driver::Stress,
        Ok("stress-min") => Driver::StressMin,
        _ => Driver::Stream,
    };
    if let Ok(case) = std::env::var("REVIEW_DUMP") {
        let mut out = Vec::new();
        run_case(driver, case.parse().unwrap(), true, &mut out, &mut Count::default());
        std::fs::write(format!("{stem}.words"), out).unwrap();
        return;
    }
    let (first, cases, threads) = (var("REVIEW_FIRST", 0), var("REVIEW_CASES", 100), var("REVIEW_THREADS", 3));
    std::thread::scope(|scope| {
        for t in 0..threads {
            let stem = stem.clone();
            scope.spawn(move || {
                let mut file = std::io::BufWriter::new(std::fs::File::create(format!("{stem}.{t}.rec")).unwrap());
                let mut count = Count::default();
                let mut case = first + t;
                let mut out = Vec::new();
                while case < first + cases {
                    out.clear();
                    run_case(driver, case, false, &mut out, &mut count);
                    file.write_all(&out).unwrap();
                    case += threads;
                }
                println!("thread {t}: blocks {} samples {} nan output samples {} nan read-out words {}", count.blocks, count.samples, count.nan_out, count.nan_read);
            });
        }
    });
}

/// Cases whose NaN bits a build once got wrong on x86_64, held to 5334247 by raw bits: each folds
/// every block's record (turn, length, `latency()`, the audio's digest) into one digest, and the
/// read-outs' digests into another. Both are held per platform: on 5334247 the NaN bits of these
/// streams differ between arm64 and x86_64, audio included. Other platforms have no digests here.
/// - 5241 (linear phase at 22,050 Hz): the transform in lanes gave NaNs of the other sign.
/// - 30561 (linear phase at 294,448 Hz, bands bypassed, soloed and muted, the limiter off): the
///   bands' sum in lanes kept the other of two NaNs (x86_64).
/// - stress-min 130029 (minimum phase, NaN and infinite main input): the settled sum kept the
///   other of two NaNs on aarch64's right channel.
/// - right-burst 154 (`right_burst`): the same on aarch64 in linear phase, finite input.
///
/// `PERF_CAPTURE=1 cargo test --release --test stream_cases -- --nocapture` prints the lines.
#[test]
fn golden_cases() {
    const GOLDEN: &str = include_str!("fixtures/perf_5334247_stream_cases.txt");
    let platform = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "macos-aarch64"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "macos-x86_64"
    } else {
        return;
    };
    let mut failures = Vec::new();
    let cases = [(Driver::Stream, "stream", 5241u64), (Driver::Stream, "stream", 30561), (Driver::StressMin, "stress-min", 130029), (Driver::Stream, "right-burst", 154)];
    for (driver, kind, case) in cases {
        let (audio, said) = if kind == "right-burst" {
            right_burst(case as u32)
        } else {
            let mut out = Vec::new();
            run_case(driver, case, false, &mut out, &mut Count::default());
            let (mut audio, mut said) = (Fnv(0xcbf2_9ce4_8422_2325), Fnv(0xcbf2_9ce4_8422_2325));
            for record in out.as_chunks::<32>().0 {
                let word = |at: usize| u32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]]);
                [word(4), word(8), word(12), word(16), word(20)].into_iter().for_each(|w| audio.word(w));
                [word(24), word(28)].into_iter().for_each(|w| said.word(w));
            }
            (audio.0, said.0)
        };
        let name = format!("{kind}/{case}/{platform}");
        if std::env::var_os("PERF_CAPTURE").is_some() {
            println!("GOLD {name} {audio:016x} {said:016x}");
            continue;
        }
        let Some(line) = GOLDEN.lines().find(|line| line.split(' ').next() == Some(name.as_str())) else {
            failures.push(format!("{name}: no golden digest of this name"));
            continue;
        };
        let column = |index: usize| line.split(' ').nth(index).and_then(|hex| u64::from_str_radix(hex.trim(), 16).ok());
        if column(1) != Some(audio) {
            failures.push(format!("{name}: audio {audio:016x}, golden {:016x}", column(1).unwrap_or(0)));
        }
        if column(2) != Some(said) {
            failures.push(format!("{name}: read-outs {said:016x}, golden {:016x}", column(2).unwrap_or(0)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The review's repro (`review_nanr.rs`) for one seed: linear phase, every section and the limiter
/// off, blocks of 512, both channels 0.25 but a burst of huge finite values on the right from
/// sample 1024. Returns the digests of the left and the right channel's raw bits (seed 154: on
/// aarch64 the right channel's sum met two NaNs).
fn right_burst(seed: u32) -> (u64, u64) {
    fn next(state: &mut u32) -> u32 {
        *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *state >> 8
    }
    let mut s = seed;
    for _ in 0..4 {
        next(&mut s);
    }
    let bands = 2 + next(&mut s) as usize % 3;
    let rate = [48_000.0f32, 44_100.0, 22_050.0][next(&mut s) as usize % 3];
    let burst = [1usize, 2, 8, 64, 512][next(&mut s) as usize % 5];
    let amps: &[f32] = [&[f32::MAX][..], &[f32::MAX, 1.0e20], &[f32::MAX, -f32::MAX], &[f32::MAX, 3.0e38, 1.0e38, 1.0e30, 1.0e20, 1.0e19]][next(&mut s) as usize % 4];
    let signed = next(&mut s) % 2 == 0;
    let mut m = Multiband::default();
    m.set_linear_phase(true);
    for (i, p) in PARAMS.iter().enumerate() {
        if p.id.ends_with(".on") {
            m.set_param(i, 0.0);
        }
    }
    m.set_param(P_BAND_COUNT, (bands - 1) as f32);
    m.prepare(rate, 512);
    let mut digest = [0xcbf2_9ce4_8422_2325u64; 2];
    let mut at = 0usize;
    for _ in 0..80 {
        let mut l = [0.25f32; 512];
        let mut r = [0.25f32; 512];
        for v in r.iter_mut() {
            if at >= 1024 && at < 1024 + burst {
                let x = next(&mut s);
                let big = amps[(x >> 4) as usize % amps.len()];
                *v = if signed && x & 1 == 1 { -big } else { big };
            }
            at += 1;
        }
        m.process(&mut l, &mut r);
        for (c, channel) in [l, r].iter().enumerate() {
            for v in channel {
                digest[c] = (digest[c] ^ u64::from(v.to_bits())).wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    (digest[0], digest[1])
}
