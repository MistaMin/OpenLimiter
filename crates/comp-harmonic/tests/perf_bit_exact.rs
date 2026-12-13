//! Bit-exactness against the reference build (commit 5334247, before the speed work).
//!
//! Every case runs a signal (programme, silence-settle, quiet, hostile: NaN (quiet and signalling), infinities, -0.0,
//! subnormals, huge values) through the module with one setting, a block size (or a ragged
//! sequence of sizes) and a schedule of parameter changes and resets, and folds the bits of every
//! output sample, `meters()`, `view()` and `latency()` after every block into one 64-bit FNV-1a
//! digest. NaN is hashed as it is, sign and payload included (no canonical folding).
//!
//! Two files per target and profile in `tests/perf_bit_exact/` (`-debug` for builds without
//! optimisation: the reference build's NaN bits, and some of its maths, differ between the two):
//! * `<arch>-<os>.txt`: the digests of the reference build, never edited by hand. They are recorded
//!   by running this file on the reference sources (commit 99ce8de, whose audio code is 5334247's);
//!   the second recording added a signalling NaN on one channel to the hostile signal.
//! * `<arch>-<os>-ruled.txt`: the cases whose output was changed on purpose by the owner's ruling 1
//!   (the algebraic rail limiter and the idle bypass of the harmonic stage), with their new
//!   digests. A case marked exact (all four harmonic amounts 0 throughout, and the `kernel-` cases
//!   that run the oversampling chains alone) may never appear there: since Round 3 every gain path
//!   calls the system `powf`, `log10f` and `expf` again, so those cases prove the modes, the
//!   transient designer, the resampler, the dry and reference chains and the block plumbing
//!   bit-identical.
//!
//! Record the reference (only on the reference build):
//! `PERF_BIT_EXACT_RECORD=1 cargo test --release --test perf_bit_exact`.
//! Record the ruled file: `PERF_BIT_EXACT_RULED=1 cargo test --release --test perf_bit_exact`.

use olm_api::Module;
use comp_harmonic::*;

const RATES: [f32; 3] = [44_100.0, 48_000.0, 96_000.0];
/// Block sizes; 0 is the ragged sequence `RAGGED`.
const BLOCKS: [usize; 6] = [1, 32, 64, 512, 4096, 0];
const RAGGED: [usize; 11] = [1, 7, 64, 3, 512, 129, 2, 1000, 31, 4096, 5];

#[derive(Clone, Copy)]
enum Ev {
    Set(usize, f32),
    Reset,
}

#[derive(Clone, Copy, PartialEq)]
enum Sig {
    Mix,
    /// Programme for the first 40 %, then silence (tails and subnormal decay).
    Settle,
    /// Sines around 0.01 and their sums.
    Quiet,
    Hostile,
}

struct Case {
    name: String,
    rate: f32,
    block: usize,
    secs: f64,
    sets: Vec<(usize, f32)>,
    events: Vec<(f64, Ev)>,
    signal: Sig,
    /// No owner-ruled function on the path: must keep the reference digest.
    exact: bool,
}

struct Fnv(u64);
impl Fnv {
    fn word(&mut self, w: u64) {
        for i in 0..8 {
            self.0 ^= (w >> (8 * i)) & 0xff;
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    fn f(&mut self, v: f32) {
        self.word(v.to_bits() as u64);
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

/// A sine from IEEE-754 operations only (no libm), so the test signal is the same on every
/// platform: reduction to [-pi, pi], then the Taylor series to x^27.
fn dsin(x: f64) -> f64 {
    let tau = 2.0 * std::f64::consts::PI;
    let r = x - (x / tau).round() * tau;
    let r2 = r * r;
    let mut term = r;
    let mut sum = r;
    for k in 1..14 {
        term = -term * r2 / ((2 * k) as f64 * (2 * k + 1) as f64);
        sum += term;
    }
    sum
}

fn signal(kind: Sig, n: usize, rate: f64, seed: u64) -> (Vec<f32>, Vec<f32>) {
    let mut rng = Rng(seed | 1);
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    let tau = 2.0 * std::f64::consts::PI;
    for i in 0..n {
        let t = i as f64 / rate;
        let env = 0.25 + 0.75 * (0.5 + 0.5 * dsin(tau * 2.0 * t));
        let noise = 0.3 * env * rng.next();
        let burst = if (t * 2.0).fract() < 0.05 { 2.5 } else { 1.0 };
        let tone = 0.35 * dsin(tau * 55.0 * t) + 0.25 * dsin(tau * 1234.0 * t);
        let hi = 0.2 * dsin(tau * (0.43 * rate).min(20_500.0) * t);
        let base_l = burst * (noise + tone + hi);
        let base_r = burst * (0.8 * noise - 0.6 * tone + 0.5 * hi);
        let (a, b) = match kind {
            Sig::Mix => (base_l, base_r),
            Sig::Settle => {
                if i * 10 < n * 4 {
                    (base_l, base_r)
                } else {
                    (0.0, 0.0)
                }
            }
            Sig::Quiet => {
                let amp = [0.0099, 0.0100, 0.0101, 0.0102, 0.0105, 0.012][(i * 6 / n.max(1)).min(5)];
                (amp * dsin(tau * 440.0 * t), -amp * dsin(tau * 3001.0 * t + 0.5 * std::f64::consts::PI))
            }
            Sig::Hostile => {
                let seg = i * 16 / n.max(1);
                match seg {
                    0 => (0.0, -0.0),
                    1 => (-0.0, -0.0),
                    2 => (1.0e-41 * if i % 2 == 0 { 1.0 } else { -1.0 }, -3.0e-39),
                    3 => (0.01 * dsin(tau * 440.0 * t), 0.0101),
                    4 => {
                        let v = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.5][i % 4];
                        (v, if i % 7 == 0 { 0.9 } else { v })
                    }
                    5 => (0.0, 0.0),
                    6 => (base_l, base_r),
                    7 => (1.0e20 * if i % 3 == 0 { 1.0 } else { -1.0 }, -3.0e38),
                    8 => (base_l * 8.0, -base_r * 8.0),
                    10 => (f64::NAN, base_r),
                    11 => (base_l, f64::INFINITY),
                    12 => (f32::MIN_POSITIVE as f64 / 4.0, -(f32::MIN_POSITIVE as f64)),
                    _ => (base_l, base_r),
                }
            }
        };
        l[i] = a as f32;
        r[i] = b as f32;
        // Signalling NaN, both signs, on one channel at a time (segments 9 and 13). Stored as bits:
        // a conversion from f64 would quiet it.
        if kind == Sig::Hostile && i % 5 == 0 {
            let snan = f32::from_bits([0x7fa0_1234, 0xff80_0001][i / 5 % 2]);
            match i * 16 / n.max(1) {
                9 => l[i] = snan,
                13 => r[i] = snan,
                _ => {}
            }
        }
    }
    (l, r)
}

fn module_digest(c: &Case) -> u64 {
    let n = (c.secs * c.rate as f64) as usize;
    let (mut l, mut r) = signal(c.signal, n, c.rate as f64, 0x5eed ^ c.rate as u64);
    let mut m = HarmonicCompressor::default();
    for &(i, v) in &c.sets {
        m.set_param(i, v);
    }
    let max_block = if c.block == 0 { 4096 } else { c.block };
    m.prepare(c.rate, max_block);
    let mut h = Fnv(0xcbf2_9ce4_8422_2325);
    h.word(m.latency() as u64);
    let mut view = [0.0f32; 32];
    let (mut pos, mut ev, mut k) = (0usize, 0usize, 0usize);
    while pos < n {
        while ev < c.events.len() && (c.events[ev].0 * c.rate as f64) as usize <= pos {
            match c.events[ev].1 {
                Ev::Set(i, v) => m.set_param(i, v),
                Ev::Reset => m.reset(),
            }
            ev += 1;
        }
        let size = if c.block == 0 {
            k += 1;
            RAGGED[(k - 1) % RAGGED.len()]
        } else {
            c.block
        };
        let e = (pos + size).min(n);
        m.process(&mut l[pos..e], &mut r[pos..e]);
        for i in pos..e {
            h.f(l[i]);
            h.f(r[i]);
        }
        let mt = m.meters();
        h.f(mt.reduction_db);
        for v in mt.band_reduction_db {
            h.f(v);
        }
        let kv = m.view(&mut view);
        h.word(kv as u64);
        for v in &view[..kv] {
            h.f(*v);
        }
        h.word(m.latency() as u64);
        pos = e;
    }
    h.0
}

fn idle() -> Vec<(usize, f32)> {
    Vec::new()
}

/// The heavy preset of the baseline profile (Optical, 8x linear phase, harmonics 50 %).
fn heavy() -> Vec<(usize, f32)> {
    let mut v = vec![(idx::MODE, 5.0), (idx::THRESHOLD, -30.0), (idx::RATIO, 8.0), (idx::SC_ENABLED, 1.0), (idx::OS_MODE, 3.0), (idx::OS_FILTER, 1.0)];
    v.extend([(idx::H2, 50.0), (idx::H3, 50.0), (idx::H4, 50.0), (idx::H5, 50.0)]);
    v.extend([(idx::TRANSIENT_ENABLED, 1.0), (idx::TRANSIENT_ATTACK, 50.0), (idx::TRANSIENT_SUSTAIN, -30.0)]);
    v.extend([(idx::AUTO_GAIN, 1.0), (idx::AUTO_ATTACK, 1.0), (idx::AUTO_RELEASE, 1.0), (idx::MIX, 80.0)]);
    v
}

/// The second variant of the profile: Class-A, 8x, harmonics 50 %.
fn class_a_8x() -> Vec<(usize, f32)> {
    let mut v = vec![(idx::MODE, 0.0), (idx::THRESHOLD, -30.0), (idx::RATIO, 8.0), (idx::OS_MODE, 3.0)];
    v.extend([(idx::H2, 50.0), (idx::H3, 50.0), (idx::H4, 50.0), (idx::H5, 50.0), (idx::AUTO_ATTACK, 1.0), (idx::AUTO_RELEASE, 1.0)]);
    v
}

/// Fast FET (no libm in its gain path), no harmonics, no transient designer: no ruled function on
/// the audio path, so the oversampling chains, the dry and reference chains, the mix, Auto Gain,
/// Delta and the gain stages must stay bit-identical.
fn fet(os: f32, filter: f32) -> Vec<(usize, f32)> {
    let mut v = vec![(idx::MODE, 4.0), (idx::THRESHOLD, -30.0), (idx::RATIO, 8.0), (idx::SC_ENABLED, 1.0), (idx::OS_MODE, os), (idx::OS_FILTER, filter)];
    v.extend([(idx::AUTO_GAIN, 1.0), (idx::MIX, 80.0), (idx::INPUT_GAIN, 3.0), (idx::OUTPUT_GAIN, -2.0)]);
    v
}

/// Whether the case keeps the ruled harmonic stage off the path: all four harmonic amounts 0
/// throughout. Kernel cases are exact.
fn exact_of(name: &str, sets: &[(usize, f32)], events: &[(f64, Ev)]) -> bool {
    if name.starts_with("kernel-") {
        return true;
    }
    let all: Vec<(usize, f32)> = sets.iter().copied().chain(events.iter().filter_map(|e| if let Ev::Set(i, v) = e.1 { Some((i, v)) } else { None })).collect();
    let mut ok = true;
    for &(i, v) in &all {
        if matches!(i, idx::H2 | idx::H3 | idx::H4 | idx::H5) {
            ok &= v == 0.0;
        }
    }
    ok
}

fn case(name: String, rate: f32, block: usize, secs: f64, sets: Vec<(usize, f32)>, events: Vec<(f64, Ev)>, signal: Sig) -> Case {
    let exact = exact_of(&name, &sets, &events);
    Case { name, rate, block, secs, sets, events, signal, exact }
}

/// The oversampling chains on their own: up, a fixed curve at the high rate, down, and the matched
/// dry and reference chains, for every factor and filter.
fn kernel_digest(c: &Case) -> u64 {
    use comp_harmonic::resampler::{Multirate, OsFilter, OsMode};
    let n = (c.secs * c.rate as f64) as usize;
    let (src_l, src_r) = signal(c.signal, n, c.rate as f64, 0x5eed ^ c.rate as u64);
    let os = c.sets.iter().find(|s| s.0 == idx::OS_MODE).map_or(1.0, |s| s.1);
    let filter = c.sets.iter().find(|s| s.0 == idx::OS_FILTER).map_or(0.0, |s| s.1);
    let max_block = if c.block == 0 { 4096 } else { c.block };
    let mut m = Multirate::new(max_block);
    m.set_config(OsMode::from_index(os as i32), OsFilter::from_index(filter as i32));
    let mut h = Fnv(0xcbf2_9ce4_8422_2325);
    let (mut pos, mut k) = (0usize, 0usize);
    let (mut l, mut r) = (vec![0.0f32; max_block], vec![0.0f32; max_block]);
    let (mut dl, mut dr, mut rl, mut rr) = (vec![0.0f32; max_block], vec![0.0f32; max_block], vec![0.0f32; max_block], vec![0.0f32; max_block]);
    while pos < n {
        let size = if c.block == 0 {
            k += 1;
            RAGGED[(k - 1) % RAGGED.len()]
        } else {
            c.block
        };
        let e = (pos + size).min(n);
        let len = e - pos;
        l[..len].copy_from_slice(&src_l[pos..e]);
        r[..len].copy_from_slice(&src_r[pos..e]);
        dl[..len].copy_from_slice(&src_l[pos..e]);
        dr[..len].copy_from_slice(&src_r[pos..e]);
        rl[..len].copy_from_slice(&src_r[pos..e]);
        rr[..len].copy_from_slice(&src_l[pos..e]);
        let with_ref = k % 3 != 1;
        m.align_dry((&mut dl[..len], &mut dr[..len]), (&mut rl[..len], &mut rr[..len]), true, with_ref);
        let os_len = m.upsample(&l[..len], &r[..len]);
        h.word(os_len as u64);
        {
            let (ol, or) = m.os_block();
            for i in 0..os_len {
                h.f(ol[i]);
                h.f(or[i]);
                ol[i] = ol[i] * 0.75 - 0.2 * ol[i] * ol[i].abs();
                or[i] = or[i] * 0.5 + 0.1 * or[i] * or[i];
            }
        }
        m.downsample(&mut l[..len], &mut r[..len]);
        for i in 0..len {
            h.f(l[i]);
            h.f(r[i]);
            h.f(dl[i]);
            h.f(dr[i]);
            if with_ref {
                h.f(rl[i]);
                h.f(rr[i]);
            }
        }
        if k % 50 == 49 {
            m.reset();
        }
        pos = e;
    }
    h.0
}

fn digest(c: &Case) -> u64 {
    if c.name.starts_with("kernel-") {
        kernel_digest(c)
    } else {
        module_digest(c)
    }
}

fn moves() -> Vec<(f64, Ev)> {
    vec![
        (0.02, Ev::Set(idx::THRESHOLD, -40.0)),
        (0.03, Ev::Set(idx::MIX, 50.0)),
        (0.04, Ev::Set(idx::INPUT_GAIN, 6.0)),
        (0.05, Ev::Set(idx::OS_MODE, 2.0)),
        (0.06, Ev::Set(idx::OS_FILTER, 0.0)),
        (0.07, Ev::Set(idx::DELTA, 1.0)),
        (0.09, Ev::Set(idx::AUTO_GAIN, 0.0)),
        (0.10, Ev::Set(idx::SC_LISTEN, 1.0)),
        (0.11, Ev::Set(idx::SC_LISTEN, 0.0)),
        (0.12, Ev::Set(idx::DELTA, 0.0)),
        (0.13, Ev::Set(idx::OUTPUT_GAIN, 4.0)),
        (0.14, Ev::Reset),
        (0.15, Ev::Set(idx::MIX, 100.0)),
        (0.16, Ev::Set(idx::OS_MODE, 0.0)),
        (0.18, Ev::Set(idx::OS_MODE, 3.0)),
    ]
}

/// Harmonics switched on and off: the idle bypass and its re-priming.
fn harmonic_moves() -> Vec<(f64, Ev)> {
    vec![
        (0.03, Ev::Set(idx::H2, 40.0)),
        (0.05, Ev::Set(idx::H3, 25.0)),
        (0.07, Ev::Set(idx::H2, 0.0)),
        (0.08, Ev::Set(idx::H3, 0.0)),
        (0.11, Ev::Set(idx::H5, 100.0)),
        (0.12, Ev::Set(idx::H4, 60.0)),
        (0.14, Ev::Set(idx::H5, 0.0)),
        (0.141, Ev::Set(idx::H4, 0.0)),
        (0.16, Ev::Reset),
        (0.17, Ev::Set(idx::H2, 100.0)),
    ]
}

fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    let bname = |b: usize| if b == 0 { "ragged".to_string() } else { b.to_string() };
    for (pname, sets) in [("idle", idle()), ("heavy", heavy()), ("classa8x", class_a_8x()), ("fet8xlin", fet(3.0, 1.0))] {
        for rate in RATES {
            for block in BLOCKS {
                out.push(case(format!("{pname}-{}-{}", rate as u32, bname(block)), rate, block, 0.2, sets.clone(), vec![], Sig::Mix));
            }
            out.push(case(format!("{pname}-{}-settle", rate as u32), rate, 64, 0.3, sets.clone(), vec![], Sig::Settle));
            out.push(case(format!("{pname}-{}-hostile", rate as u32), rate, 0, 0.2, sets.clone(), vec![], Sig::Hostile));
            out.push(case(format!("{pname}-{}-quiet", rate as u32), rate, 64, 0.1, sets.clone(), vec![], Sig::Quiet));
        }
    }
    for os in 0..4 {
        for filter in 0..2 {
            for (rate, block) in [(48_000.0f32, 64usize), (44_100.0, 0), (96_000.0, 512)] {
                let sets = vec![(idx::OS_MODE, os as f32), (idx::OS_FILTER, filter as f32)];
                out.push(case(format!("kernel-os{os}-f{filter}-{}-{}", rate as u32, bname(block)), rate, block, 0.15, sets, vec![], Sig::Mix));
                out.push(case(format!("fet-os{os}-f{filter}-{}-{}", rate as u32, bname(block)), rate, block, 0.12, fet(os as f32, filter as f32), vec![], Sig::Mix));
            }
            let sets = vec![(idx::OS_MODE, os as f32), (idx::OS_FILTER, filter as f32)];
            out.push(case(format!("kernel-os{os}-f{filter}-48000-hostile"), 48_000.0, 32, 0.1, sets, vec![], Sig::Hostile));
        }
    }
    // Fast FET with nothing ahead of the detector (no input gain, no key filter): the raw input,
    // signalling NaN included, reaches the detector
    for (os, filter) in [(0.0f32, 0.0f32), (1.0, 0.0), (3.0, 1.0)] {
        let sets = vec![(idx::MODE, 4.0), (idx::THRESHOLD, -30.0), (idx::RATIO, 8.0), (idx::SC_ENABLED, 0.0), (idx::OS_MODE, os), (idx::OS_FILTER, filter)];
        out.push(case(format!("fetraw-os{os}-f{filter}-48000-hostile"), 48_000.0, 0, 0.2, sets, vec![], Sig::Hostile));
    }
    for mode in 0..7 {
        for (os, filter) in [(1.0f32, 0.0f32), (3.0, 1.0)] {
            let mut sets = vec![(idx::MODE, mode as f32), (idx::THRESHOLD, -36.0), (idx::RATIO, 12.0), (idx::OS_MODE, os), (idx::OS_FILTER, filter)];
            out.push(case(format!("mode{mode}-os{os}-48000-ragged"), 48_000.0, 0, 0.12, sets.clone(), vec![], Sig::Mix));
            sets.extend([(idx::AUTO_ATTACK, 1.0), (idx::AUTO_RELEASE, 1.0), (idx::H3, 30.0), (idx::KNEE, 12.0)]);
            out.push(case(format!("mode{mode}-os{os}-auto-h3-44100-hostile"), 44_100.0, 32, 0.12, sets, vec![], Sig::Hostile));
        }
    }
    for (name, h) in [("h2", [100.0f32, 0.0, 0.0, 0.0]), ("h3", [0.0, 100.0, 0.0, 0.0]), ("h4", [0.0, 0.0, 100.0, 0.0]), ("h5", [0.0, 0.0, 0.0, 100.0]), ("hmix", [10.0, 20.0, 5.0, 1.0])] {
        let mut sets = fet(2.0, 0.0);
        sets.extend([(idx::H2, h[0]), (idx::H3, h[1]), (idx::H4, h[2]), (idx::H5, h[3]), (idx::INPUT_GAIN, 12.0)]);
        out.push(case(format!("harm-{name}-48000-64"), 48_000.0, 64, 0.12, sets.clone(), vec![], Sig::Mix));
        out.push(case(format!("harm-{name}-48000-quiet"), 48_000.0, 0, 0.1, sets, vec![], Sig::Quiet));
    }
    for (name, extra) in [
        ("listen", vec![(idx::SC_LISTEN, 1.0)]),
        ("delta", vec![(idx::DELTA, 1.0)]),
        ("delta-auto", vec![(idx::DELTA, 1.0), (idx::AUTO_GAIN, 1.0)]),
        ("transient", vec![(idx::TRANSIENT_ENABLED, 1.0), (idx::TRANSIENT_ATTACK, -80.0), (idx::TRANSIENT_SUSTAIN, 90.0), (idx::TRANSIENT_SPEED, 2.0)]),
    ] {
        for (pname, base) in [("fet", fet(1.0, 1.0)), ("idle", idle())] {
            let sets = [base, extra.clone()].concat();
            out.push(case(format!("{name}-{pname}-48000-ragged"), 48_000.0, 0, 0.12, sets, vec![], Sig::Mix));
        }
    }
    for (pname, sets) in [("heavy", heavy()), ("fet", fet(3.0, 1.0)), ("idle", idle())] {
        for block in [1usize, 64, 0] {
            out.push(case(format!("moves-{pname}-48000-{}", bname(block)), 48_000.0, block, 0.2, sets.clone(), moves(), Sig::Mix));
        }
    }
    for (pname, sets) in [("fet", fet(1.0, 0.0)), ("idle", idle()), ("fet8xlin", fet(3.0, 1.0))] {
        for (rate, block) in [(48_000.0f32, 64usize), (96_000.0, 0), (44_100.0, 1)] {
            out.push(case(format!("hmoves-{pname}-{}-{}", rate as u32, bname(block)), rate, block, 0.2, sets.clone(), harmonic_moves(), Sig::Mix));
        }
        out.push(case(format!("hmoves-{pname}-48000-settle"), 48_000.0, 32, 0.3, sets.clone(), harmonic_moves(), Sig::Settle));
    }
    out
}

fn key() -> String {
    format!("{}-{}{}", std::env::consts::ARCH, std::env::consts::OS, if cfg!(debug_assertions) { "-debug" } else { "" })
}

#[cfg(all(target_arch = "aarch64", target_os = "macos", not(debug_assertions)))]
const GOLDEN: Option<(&str, &str)> = Some((include_str!("perf_bit_exact/aarch64-macos.txt"), include_str!("perf_bit_exact/aarch64-macos-ruled.txt")));
#[cfg(all(target_arch = "aarch64", target_os = "macos", debug_assertions))]
const GOLDEN: Option<(&str, &str)> = Some((include_str!("perf_bit_exact/aarch64-macos-debug.txt"), include_str!("perf_bit_exact/aarch64-macos-debug-ruled.txt")));
#[cfg(all(target_arch = "x86_64", target_os = "macos", not(debug_assertions)))]
const GOLDEN: Option<(&str, &str)> = Some((include_str!("perf_bit_exact/x86_64-macos.txt"), include_str!("perf_bit_exact/x86_64-macos-ruled.txt")));
#[cfg(all(target_arch = "x86_64", target_os = "macos", debug_assertions))]
const GOLDEN: Option<(&str, &str)> = Some((include_str!("perf_bit_exact/x86_64-macos-debug.txt"), include_str!("perf_bit_exact/x86_64-macos-debug-ruled.txt")));
#[cfg(not(any(all(target_arch = "aarch64", target_os = "macos"), all(target_arch = "x86_64", target_os = "macos"))))]
const GOLDEN: Option<(&str, &str)> = None;

fn parse(text: &str) -> Vec<(&str, &str)> {
    text.lines().filter_map(|l| l.split_once(' ')).collect()
}

#[test]
fn bit_exact_to_the_reference_build() {
    let cases = cases();
    let got: Vec<(String, u64, bool)> = cases.iter().map(|c| (c.name.clone(), digest(c), c.exact)).collect();
    let dir = format!("{}/tests/perf_bit_exact", env!("CARGO_MANIFEST_DIR"));
    if std::env::var_os("PERF_BIT_EXACT_RECORD").is_some() {
        let text: String = got.iter().map(|(n, d, _)| format!("{n} {d:016x}\n")).collect();
        let path = format!("{dir}/{}.txt", key());
        std::fs::write(&path, text).expect("write digests");
        println!("recorded {} digests to {path}", got.len());
        return;
    }
    let Some((reference, ruled)) = GOLDEN else {
        println!("no reference digests for {}: nothing to compare ({} cases ran)", key(), got.len());
        return;
    };
    let reference = parse(reference);
    assert_eq!(reference.len(), got.len(), "case list changed: {} reference digests, {} cases", reference.len(), got.len());
    if std::env::var_os("PERF_BIT_EXACT_RULED").is_some() {
        let text: String = reference
            .iter()
            .zip(&got)
            .filter(|((_, rd), (_, gd, _))| *rd != format!("{gd:016x}"))
            .map(|(_, (n, d, _))| format!("{n} {d:016x}\n"))
            .collect();
        let path = format!("{dir}/{}-ruled.txt", key());
        std::fs::write(&path, &text).expect("write ruled digests");
        println!("recorded {} ruled digests to {path}", text.lines().count());
    }
    let ruled = parse(ruled);
    let mut bad = Vec::new();
    for ((rn, rd), (gn, gd, exact)) in reference.iter().zip(&got) {
        assert_eq!(rn, gn, "case order changed");
        let want = match ruled.iter().find(|(n, _)| n == rn) {
            Some((_, d)) => {
                assert!(!exact, "{rn} has no ruled function on its path but is listed as ruled");
                *d
            }
            None => *rd,
        };
        if want != format!("{gd:016x}") {
            bad.push(format!("{gn}: want {want}, got {gd:016x}{}", if *exact { " (exact case)" } else { "" }));
        }
    }
    assert!(bad.is_empty(), "{} of {} cases differ:\n{}", bad.len(), got.len(), bad.join("\n"));
    let n_exact = got.iter().filter(|g| g.2).count();
    println!("{} cases: {} bit-identical to the reference, {} exact by construction, {} ruled", got.len(), got.len() - ruled.len(), n_exact, ruled.len());
}
