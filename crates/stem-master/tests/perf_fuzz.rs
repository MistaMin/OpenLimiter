//! Differential fuzz: random cases (rates, block sizes and ragged runs, stems or none, random
//! tools and parameter writes with NaN and out-of-range values, automation, resets, seeks, stops,
//! hostile keys and hostile or huge main input) digested like `perf_bit_exact`. The same seeds run
//! on two builds give the same lines when the module is bit-exact. Ignored by default:
//! `PERF_FUZZ_SEEDS=200 PERF_FUZZ_OUT=<file> cargo test --release --test perf_fuzz -- --ignored`.
//! With `PERF_FUZZ_HOSTILE=1` the same seeds also get stems the model made of hostile audio, two
//! tools that can give NaN on two stems, the send, and flush-to-zero.
//!
//! Left out, because they are not repeatable in one build: the linear-phase EQ (its kernels come
//! from a thread of its own), the DualSone tools (in the reference build too, two outcomes for one
//! seed in four runs: a reset, stops or hostile input on their stem; `cases.rs`, "auto-reset"),
//! hostile input with stems before the last call (the worker drops pages at a time of its own)
//! and audio at places with no stems (it is analysed when the worker finds the time).

mod perf_common;
use perf_common::*;
use olm_api::Module;
use stem_master::StemMaster;

fn pick<T: Copy>(rng: &mut Rng, from: &[T]) -> T {
    from[(rng.bits() % from.len() as u64) as usize]
}

fn value(rng: &mut Rng, min: f32, max: f32) -> f32 {
    match rng.bits() % 12 {
        0 => f32::NAN,
        1 => min - 1.0 - (rng.next().abs() as f32) * 100.0,
        2 => max + 1.0 + (rng.next().abs() as f32) * 100.0,
        3 => min,
        4 => max,
        5 => f32::INFINITY,
        _ => min + (max - min) * (0.5 + 0.5 * rng.next() as f32),
    }
}

fn random_case(seed: u64) -> Case {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let table = StemMaster::default().params();
    let rate = pick(&mut rng, &[44_100.0, 48_000.0, 48_000.0, 96_000.0, 22_050.0, 88_200.0, 192_000.0, 384_000.0, 8_000.0, f32::NAN, 0.0, 30_000.0]);
    let calls = if rng.bits().is_multiple_of(4) { Calls::Ragged } else { Calls::Fixed(pick(&mut rng, &[1, 16, 64, 64, 100, 512, 512, 1024, 4096])) };
    let stems = if rng.bits() % 10 < 7 { Stems::Analysed } else { Stems::None };
    let mut c = case(&format!("fuzz-{seed}"), rate, calls, stems, &[]);
    c.secs = 0.08 + 0.12 * (0.5 + 0.5 * rng.next());
    if rng.bits().is_multiple_of(4) {
        c.max_block = pick(&mut rng, &[1, 33, 256, 700]);
    }
    let resets = rng.bits().is_multiple_of(3);
    let allowed = |id: &str| !matches!(id, "peqOn" | "drumSoneOn" | "voxSoneOn");
    let _ = resets;
    for on in TOOLS.iter().filter(|on| allowed(on)) {
        if rng.bits().is_multiple_of(3) {
            c.sets.extend(tool(on));
        }
    }
    let param = |rng: &mut Rng| loop {
        let d = pick(rng, table);
        if allowed(d.id) {
            return (d.id, value(rng, d.min, d.max));
        }
    };
    for _ in 0..rng.bits() % 12 {
        let p = param(&mut rng);
        c.sets.push(p);
    }
    let mut t = 0.0;
    for _ in 0..rng.bits() % 7 {
        t += c.secs / 8.0 * (0.5 + 0.5 * rng.next());
        let ev = match rng.bits() % 9 {
            0..=2 => {
                let (id, v) = param(&mut rng);
                Ev::Set(id, v)
            }
            3 => {
                let on = pick(&mut rng, &TOOLS);
                if !allowed(on) {
                    continue;
                }
                Ev::Set(on, (rng.bits() % 2) as f32)
            }
            4 if resets => Ev::Reset,
            5 => Ev::Seek((rng.bits() % 30_000) as i64 - 2_000),
            6 => Ev::Stop((rng.bits() % 5) as usize),
            7 => Ev::ZeroLatency(rng.bits().is_multiple_of(2)),
            _ => continue,
        };
        c.events.push((t, ev));
    }
    c.key = match rng.bits() % 4 {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    };
    c.sig = pick(&mut rng, &[Sig::Program, Sig::Program, Sig::Program, Sig::NotFinite, Sig::Huge, Sig::Subnormal, Sig::Silence, Sig::Other]);
    // Other audio under analysed stems has the worker drop pages at a time of its own.
    if c.stems == Stems::Analysed && matches!(c.sig, Sig::Subnormal | Sig::Silence | Sig::Other) {
        c.sig = Sig::Program;
    }
    if rng.bits().is_multiple_of(5) {
        c.start = -((rng.bits() % 3000) as i64);
    }
    // From a generator of its own, so that a run without it keeps its cases.
    if std::env::var_os("PERF_FUZZ_HOSTILE").is_some() {
        let mut h = Rng(seed.wrapping_mul(0xd1b5_4a32_d192_ed03) | 1);
        if c.stems == Stems::Analysed {
            c.song = pick(&mut h, &[Sig::Loud, Sig::Loud, Sig::Huge, Sig::Tiny, Sig::Program]);
        }
        if !h.bits().is_multiple_of(3) {
            c.sets.extend(tool("suppOn"));
            c.sets.extend(tool("drumRestoreOn"));
            c.sets.extend([("suppStem", (h.bits() % 2) as f32), ("suppExtKey", 0.0), ("suppSidechain", 1.0), ("drumRestoreExtKey", 0.0), ("drumRestoreKeySource", 1.0)]);
            c.key = c.key.or(Some(false));
        }
        if h.bits().is_multiple_of(2) {
            c.sets.extend(tool("voxVerbOn"));
        }
        c.ftz = h.bits().is_multiple_of(2);
    }
    c
}

#[test]
#[ignore]
fn fuzz() {
    let seeds: u64 = std::env::var("PERF_FUZZ_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(50);
    let first: u64 = std::env::var("PERF_FUZZ_FIRST").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut text = String::new();
    for seed in first..first + seeds {
        let c = random_case(seed);
        if std::env::var_os("PERF_FUZZ_SHOW").is_some() {
            println!("{c:?}");
        }
        // Hostile audio can fail the model's analysis, and the harness then stops the case: in
        // the hostile mode that is a line of its own, to be the same on both builds.
        if std::env::var_os("PERF_FUZZ_HOSTILE").is_some() {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| digest(&c))) {
                Ok((a, b)) => text.push_str(&format!("{} {a:016x} {b:016x}\n", c.name)),
                Err(_) => text.push_str(&format!("{} stopped\n", c.name)),
            }
            continue;
        }
        let (a, b) = digest(&c);
        text.push_str(&format!("{} {a:016x} {b:016x}\n", c.name));
    }
    print!("{text}");
    if let Ok(path) = std::env::var("PERF_FUZZ_OUT") {
        std::fs::write(path, text).expect("write fuzz digests");
    }
}
