//! The idle shortcut must not be heard or seen. With nothing set, nothing ramping and no dynamic
//! band the module skips its control work; every scenario here crosses one edge of that shortcut,
//! and its digest (every output bit, the band read-outs, the meters and the latency after every
//! block) must equal the one captured from the code as it was before the shortcut existed.
//! `PERF_GOLDEN_PRINT=1` prints the table instead of checking it.

use eq_dynamic::DynamicEq;
use olm_api::Module;

// GOLDEN-AARCH64-BEGIN
const GOLDEN_MACOS_AARCH64: &[(&str, u64)] = &[
    ("set_after_idle", 0x43dc643f0b515ba0),
    ("same_value", 0x2d3d61455d8b72b0),
    ("band_ramps", 0xde82f63165580ee9),
    ("automation", 0x8833961f86c388ae),
    ("reset_prepare", 0xa5217ef42900f383),
    ("non_finite", 0xc43e8309c9362fc8),
    ("block_1", 0xaba711745e78af50),
    ("ragged", 0x6be2042a4a96fd02),
    ("dynamic_on_off", 0xdcb1f7ac01b50500),
    ("lookahead", 0xf8e0e3dbc38b6cc2),
];
// GOLDEN-AARCH64-END

// GOLDEN-AARCH64-DEBUG-BEGIN
const GOLDEN_MACOS_AARCH64_DEBUG: &[(&str, u64)] = &[
    ("set_after_idle", 0x43dc643f0b515ba0),
    ("same_value", 0x2d3d61455d8b72b0),
    ("band_ramps", 0xde82f63165580ee9),
    ("automation", 0xcc69a9f069e4906b),
    ("reset_prepare", 0xa5217ef42900f383),
    ("non_finite", 0xc43e8309c9362fc8),
    ("block_1", 0xaba711745e78af50),
    ("ragged", 0x6be2042a4a96fd02),
    ("dynamic_on_off", 0xdcb1f7ac01b50500),
    ("lookahead", 0xf8e0e3dbc38b6cc2),
];
// GOLDEN-AARCH64-DEBUG-END

// GOLDEN-X86_64-BEGIN
const GOLDEN_MACOS_X86_64: &[(&str, u64)] = &[
    ("set_after_idle", 0x43dc643f0b515ba0),
    ("same_value", 0x2d3d61455d8b72b0),
    ("band_ramps", 0xde82f63165580ee9),
    ("automation", 0x2547d37cb7ecd1f6),
    ("reset_prepare", 0xa5217ef42900f383),
    ("non_finite", 0xc43e8309c9362fc8),
    ("block_1", 0xaba711745e78af50),
    ("ragged", 0x6be2042a4a96fd02),
    ("dynamic_on_off", 0xdcb1f7ac01b50500),
    ("lookahead", 0xf8e0e3dbc38b6cc2),
];
// GOLDEN-X86_64-END

fn golden_table() -> Option<&'static [(&'static str, u64)]> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64", not(debug_assertions))) {
        Some(GOLDEN_MACOS_AARCH64)
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64", debug_assertions)) {
        Some(GOLDEN_MACOS_AARCH64_DEBUG)
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64", not(debug_assertions))) {
        Some(GOLDEN_MACOS_X86_64)
    } else {
        None
    }
}

fn fnv(h: &mut u64, v: u64) {
    for b in v.to_le_bytes() {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// Noise in -0.25..0.25 without a library call, so the input is the same everywhere.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32 / (1u32 << 24) as f32 - 0.5) * 0.5
    }
}

fn set(m: &mut DynamicEq, id: &str, v: f32) {
    let i = DynamicEq::param_index(id).unwrap_or_else(|| panic!("unknown {id}"));
    m.set_param(i, v);
}

/// `blocks` blocks of noise, sized by `sizes` in turn; every third block is keyed. `before(k,
/// module, left, right)` runs ahead of block `k` and may set parameters, reset, prepare or
/// change the block's input.
fn run(sizes: &[usize], blocks: usize, mut before: impl FnMut(usize, &mut DynamicEq, &mut [f32], &mut [f32])) -> u64 {
    let mut m = DynamicEq::default();
    m.prepare(48000.0, 512);
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for k in 0..blocks {
        let n = sizes[k % sizes.len()];
        let mut l: Vec<f32> = (0..n).map(|_| rng.next()).collect();
        let mut r: Vec<f32> = (0..n).map(|_| rng.next()).collect();
        before(k, &mut m, &mut l, &mut r);
        if k % 3 == 2 {
            let key: Vec<f32> = (0..n).map(|_| 2.0 * rng.next()).collect();
            m.process_keyed(&mut l, &mut r, &key, &key);
        } else {
            m.process(&mut l, &mut r);
        }
        for v in l.iter().chain(r.iter()) {
            fnv(&mut h, v.to_bits() as u64);
        }
        for i in 0..4 {
            fnv(&mut h, m.band_gain_db(i).to_bits() as u64);
            fnv(&mut h, m.envelope_db(i).to_bits() as u64);
            fnv(&mut h, m.threshold_db(i).to_bits() as u64);
        }
        fnv(&mut h, m.meters().reduction_db.to_bits() as u64);
        fnv(&mut h, m.latency() as u64);
    }
    h
}

/// A parameter set after a long idle stretch is taken up.
fn set_after_idle() -> u64 {
    run(&[64], 500, |k, m, _, _| {
        if k == 400 {
            set(m, "b2Gain", 6.0);
        }
    })
}

/// Setting a parameter to the value it has changes nothing, and wakes the module for nothing.
fn same_value() -> u64 {
    run(&[64], 300, |k, m, _, _| {
        if k == 100 || k == 101 || k == 250 {
            set(m, "b1Gain", 0.0);
            set(m, "b3On", 1.0);
            set(m, "lookaheadOn", 0.0);
        }
    })
}

/// Band ramps (25 ms, 75 blocks of 16) run to their end with nothing set meanwhile.
fn band_ramps() -> u64 {
    run(&[16], 1300, |k, m, _, _| match k {
        100 => set(m, "b1Freq", 1000.0),
        300 => set(m, "b1Gain", -9.0),
        500 => set(m, "b2Q", 4.0),
        700 => set(m, "b3On", 0.0),
        900 => set(m, "b3On", 1.0),
        1000 => set(m, "b2Placement", 5.0),
        1100 => set(m, "b1Solo", 1.0),
        1200 => set(m, "b1Solo", 0.0),
        _ => {}
    })
}

/// A parameter moved before every block, then left alone.
fn automation() -> u64 {
    run(&[64], 500, |k, m, _, _| {
        if k < 350 {
            set(m, "b1Gain", ((k * 7) % 25) as f32 - 12.0);
            set(m, "b2Freq", 200.0 + 13.0 * (k % 50) as f32);
        }
    })
}

/// `reset`, `prepare` and a change of sample rate while idle.
fn reset_prepare() -> u64 {
    run(&[64], 550, |k, m, _, _| match k {
        100 | 400 => m.reset(),
        200 => m.prepare(48000.0, 512),
        250 => set(m, "b1Gain", 4.0),
        300 => m.prepare(96000.0, 512),
        450 => m.prepare(44100.0, 512),
        _ => {}
    })
}

/// NaN, infinity and an overflow at the input after idle stretches.
fn non_finite() -> u64 {
    run(&[64], 500, |k, m, l, r| match k {
        10 => {
            set(m, "b1Gain", 24.0);
            set(m, "b2Gain", 24.0);
            set(m, "b3Gain", 24.0);
        }
        200 => {
            l[3] = f32::NAN;
            r[5] = f32::INFINITY;
        }
        300 => {
            l.fill(f32::MAX);
            r.fill(-f32::MAX);
        }
        301 => {
            l.fill(1.0e30);
            r.fill(1.0e30);
        }
        400 => {
            l.fill(f32::NAN);
            r.fill(f32::NEG_INFINITY);
        }
        _ => {}
    })
}

/// One sample per block.
fn block_1() -> u64 {
    run(&[1], 6000, |k, m, _, _| {
        if k == 3000 || k == 3001 {
            set(m, "b1Gain", 5.0);
        }
    })
}

/// Ragged blocks, with empty ones and ones of several segments.
fn ragged() -> u64 {
    run(&[7, 64, 1, 300, 0, 33, 513, 129, 2, 1024, 2000], 220, |k, m, _, _| match k {
        60 => set(m, "b2Gain", -6.0),
        120 => set(m, "b3On", 0.0),
        180 => set(m, "b1Freq", 3000.0),
        _ => {}
    })
}

/// A band turns dynamic and static again: the control slices come and go.
fn dynamic_on_off() -> u64 {
    run(&[64], 800, |k, m, _, _| match k {
        100 => {
            set(m, "b1Dyn", 1.0);
            set(m, "b1Thresh", -40.0);
        }
        300 => set(m, "b1Source", 5.0),
        450 => set(m, "b1Dyn", 0.0),
        600 => set(m, "b1Thresh", -30.0),
        _ => {}
    })
}

/// The look-ahead delay switches in and out (fade, switch, fade) around idle stretches.
fn lookahead() -> u64 {
    run(&[64], 800, |k, m, _, _| match k {
        100 => set(m, "lookaheadOn", 1.0),
        350 => set(m, "lookaheadMs", 10.0),
        500 => set(m, "lookaheadOn", 0.0),
        _ => {}
    })
}

type Scenario = fn() -> u64;
const SCENARIOS: &[(&str, Scenario)] = &[
    ("set_after_idle", set_after_idle),
    ("same_value", same_value),
    ("band_ramps", band_ramps),
    ("automation", automation),
    ("reset_prepare", reset_prepare),
    ("non_finite", non_finite),
    ("block_1", block_1),
    ("ragged", ragged),
    ("dynamic_on_off", dynamic_on_off),
    ("lookahead", lookahead),
];

#[test]
fn idle_shortcut_keeps_every_bit() {
    let table = golden_table().filter(|_| std::env::var_os("PERF_GOLDEN_PRINT").is_none());
    let mut failures = Vec::new();
    for &(name, scenario) in SCENARIOS {
        let got = scenario();
        match table {
            None => println!("GOLDEN (\"{name}\", 0x{got:016x}),"),
            Some(t) => match t.iter().find(|(n, _)| *n == name) {
                Some(&(_, want)) if want == got => {}
                Some(&(_, want)) => failures.push(format!("{name}: 0x{got:016x} differs from the baseline 0x{want:016x}")),
                None => failures.push(format!("{name}: no baseline digest")),
            },
        }
    }
    assert!(failures.is_empty(), "{} of {} scenarios differ:\n{}", failures.len(), SCENARIOS.len(), failures.join("\n"));
}

/// Setting a value the module already has must give the same output as not setting it.
#[test]
fn same_value_is_as_no_set() {
    assert_eq!(same_value(), run(&[64], 300, |_, _, _, _| {}));
}
