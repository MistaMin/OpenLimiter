//! The idle shortcut must not be heard or seen. With nothing set and nothing ramping the module
//! skips its control work; every scenario here crosses one edge of that shortcut, and its digest
//! (every output bit, the view, the latency and the design count after every block) must equal
//! the one captured from the code as it was before the shortcut existed.
//! `PERF_GOLDEN_PRINT=1` prints the table instead of checking it.

use eq_parametric::ParametricEq;
use olm_api::Module;

// GOLDEN-AARCH64-BEGIN
const GOLDEN_MACOS_AARCH64: &[(&str, u64)] = &[
    ("set_after_idle", 0x0adb0d168373b8ec),
    ("same_value", 0x8f38ff852c7e2dcd),
    ("band_ramps", 0xd6add0d210f65ce9),
    ("global_ramps", 0xa60d7319010c9e5f),
    ("automation", 0xf5c7da7ed248a041),
    ("reset_prepare", 0x1e9b5609f34ab6e0),
    ("non_finite", 0x93b0452ac98ab412),
    ("block_1", 0x20fbfdf4277082ad),
    ("ragged", 0x82d69f6260ceb8a3),
    ("split_round_trip", 0x1d0c5afe27823a45),
    ("oversample_round_trip", 0xda86e82c6b510417),
    ("auto_gain", 0x277e28b538e333e6),
    ("precision", 0xb392b4a808b9e88c),
    ("from_linear_phase", 0xcb44c8f06b958138),
];
// GOLDEN-AARCH64-END

// GOLDEN-AARCH64-DEBUG-BEGIN
const GOLDEN_MACOS_AARCH64_DEBUG: &[(&str, u64)] = &[
    ("set_after_idle", 0x0adb0d168373b8ec),
    ("same_value", 0x8f38ff852c7e2dcd),
    ("band_ramps", 0xd6add0d210f65ce9),
    ("global_ramps", 0xa60d7319010c9e5f),
    ("automation", 0x165d999d22effa50),
    ("reset_prepare", 0x1e9b5609f34ab6e0),
    ("non_finite", 0x93b0452ac98ab412),
    ("block_1", 0x20fbfdf4277082ad),
    ("ragged", 0x82d69f6260ceb8a3),
    ("split_round_trip", 0x1d0c5afe27823a45),
    ("oversample_round_trip", 0xda86e82c6b510417),
    ("auto_gain", 0x277e28b538e333e6),
    ("precision", 0xb392b4a808b9e88c),
    ("from_linear_phase", 0xcb44c8f06b958138),
];
// GOLDEN-AARCH64-DEBUG-END

// GOLDEN-X86_64-BEGIN
const GOLDEN_MACOS_X86_64: &[(&str, u64)] = &[
    ("set_after_idle", 0x0adb0d168373b8ec),
    ("same_value", 0x8f38ff852c7e2dcd),
    ("band_ramps", 0xd6add0d210f65ce9),
    ("global_ramps", 0xe97f43c097161264),
    ("automation", 0x165d999d22effa50),
    ("reset_prepare", 0x1e9b5609f34ab6e0),
    ("non_finite", 0x93b0452ac98ab412),
    ("block_1", 0x20fbfdf4277082ad),
    ("ragged", 0x82d69f6260ceb8a3),
    ("split_round_trip", 0xed54dff135864dc3),
    ("oversample_round_trip", 0xda86e82c6b510417),
    ("auto_gain", 0x277e28b538e333e6),
    ("precision", 0xb392b4a808b9e88c),
    ("from_linear_phase", 0xcb44c8f06b958138),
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

fn set(m: &mut ParametricEq, id: &str, v: f32) {
    let i = ParametricEq::param_index(id).unwrap_or_else(|| panic!("unknown {id}"));
    m.set_param(i, v);
}

fn hash_block(h: &mut u64, m: &ParametricEq, l: &[f32], r: &[f32]) {
    for v in l.iter().chain(r.iter()) {
        fnv(h, v.to_bits() as u64);
    }
    let mut view = [0.0f32; 8];
    let c = m.view(&mut view);
    for v in &view[..c] {
        fnv(h, v.to_bits() as u64);
    }
    fnv(h, m.latency() as u64);
    fnv(h, m.design_updates());
}

/// `blocks` blocks of noise, sized by `sizes` in turn. `before(k, module, left, right)` runs
/// ahead of block `k` and may set parameters, reset, prepare or change the block's input.
fn run_on(m: &mut ParametricEq, sizes: &[usize], blocks: usize, mut before: impl FnMut(usize, &mut ParametricEq, &mut [f32], &mut [f32])) -> u64 {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for k in 0..blocks {
        let n = sizes[k % sizes.len()];
        let mut l: Vec<f32> = (0..n).map(|_| rng.next()).collect();
        let mut r: Vec<f32> = (0..n).map(|_| rng.next()).collect();
        before(k, m, &mut l, &mut r);
        m.process(&mut l, &mut r);
        hash_block(&mut h, m, &l, &r);
    }
    h
}

fn run(sizes: &[usize], blocks: usize, before: impl FnMut(usize, &mut ParametricEq, &mut [f32], &mut [f32])) -> u64 {
    let mut m = ParametricEq::default();
    m.prepare(48000.0, 512);
    run_on(&mut m, sizes, blocks, before)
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
            set(m, "outputGain", 0.0);
            set(m, "b3On", 1.0);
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

/// The ramps and switches outside the band engine, the bypass and a latency change.
fn global_ramps() -> u64 {
    run(&[32], 1500, |k, m, _, _| match k {
        100 => set(m, "outputGain", -6.0),
        200 => set(m, "bypass", 1.0),
        400 => set(m, "bypass", 0.0),
        500 => set(m, "stereoWidth", 50.0),
        600 => set(m, "outputPan", 30.0),
        700 => set(m, "sideGain", -3.0),
        800 => set(m, "inputGain", 3.0),
        900 => set(m, "polarity", 1.0),
        1000 => set(m, "gainScale", 50.0),
        1100 => set(m, "drive", 40.0),
        1300 => set(m, "drive", 0.0),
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

/// Ragged blocks, with empty ones and ones of several segments; the bypass settles inside one.
fn ragged() -> u64 {
    run(&[7, 64, 1, 300, 0, 33, 513, 129, 2, 1024, 2000], 220, |k, m, _, _| match k {
        60 => set(m, "b2Gain", -6.0),
        100 => set(m, "bypass", 1.0),
        140 => set(m, "bypass", 0.0),
        180 => set(m, "b1Freq", 3000.0),
        _ => {}
    })
}

/// The transient/tonal split comes and goes: two band banks, a latency change, then idle again.
fn split_round_trip() -> u64 {
    run(&[64], 900, |k, m, _, _| match k {
        100 => {
            set(m, "b1Split", 1.0);
            set(m, "b1SplitTrans", 3.0);
        }
        500 => set(m, "b1Split", 0.0),
        _ => {}
    })
}

/// 2x oversampling on and off: the path is prepared again at the other rate.
fn oversample_round_trip() -> u64 {
    run(&[64], 700, |k, m, _, _| match k {
        100 => set(m, "oversample2x", 1.0),
        400 => set(m, "oversample2x", 0.0),
        _ => {}
    })
}

/// Auto gain is a function of the settings: it follows them after idle stretches.
fn auto_gain() -> u64 {
    run(&[64], 600, |k, m, _, _| match k {
        50 => set(m, "autoGain", 1.0),
        200 => set(m, "b1Gain", 6.0),
        400 => set(m, "b2On", 0.0),
        _ => {}
    })
}

/// 117-bit precision and Digital+ set while idle; Digital+ shows at the next redesign only.
fn precision() -> u64 {
    run(&[64], 700, |k, m, _, _| match k {
        100 => set(m, "ultraPrecision", 1.0),
        250 => set(m, "digitalPlus", 2.0),
        400 => set(m, "b1Gain", 3.0),
        550 => set(m, "ultraPrecision", 0.0),
        _ => {}
    })
}

/// From a kernel mode back to Zero Latency, then idle, then a parameter. The kernel is waited
/// for on silence first, so the digest does not depend on the worker's timing.
fn from_linear_phase() -> u64 {
    let mut m = ParametricEq::default();
    set(&mut m, "processingMode", 1.0);
    set(&mut m, "linearPhaseQuality", 0.0);
    set(&mut m, "b1Gain", 4.0);
    m.prepare(48000.0, 512);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let silence = |m: &mut ParametricEq| {
        let (mut a, mut b) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        m.process(&mut a, &mut b);
    };
    while !m.kernel_ready() && std::time::Instant::now() < deadline {
        silence(&mut m);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(m.kernel_ready(), "no kernel");
    for _ in 0..40 {
        silence(&mut m);
    }
    run_on(&mut m, &[64], 700, |k, m, _, _| match k {
        100 => set(m, "processingMode", 0.0),
        500 => set(m, "b2Gain", -5.0),
        _ => {}
    })
}

type Scenario = fn() -> u64;
const SCENARIOS: &[(&str, Scenario)] = &[
    ("set_after_idle", set_after_idle),
    ("same_value", same_value),
    ("band_ramps", band_ramps),
    ("global_ramps", global_ramps),
    ("automation", automation),
    ("reset_prepare", reset_prepare),
    ("non_finite", non_finite),
    ("block_1", block_1),
    ("ragged", ragged),
    ("split_round_trip", split_round_trip),
    ("oversample_round_trip", oversample_round_trip),
    ("auto_gain", auto_gain),
    ("precision", precision),
    ("from_linear_phase", from_linear_phase),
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
