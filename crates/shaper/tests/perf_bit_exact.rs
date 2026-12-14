//! Bit-exactness against the reference build (commit 5334247, before the speed work).
//!
//! Every case runs a signal (programme, silence-settle, quiet, hostile: NaN (quiet and signalling), infinities, -0.0,
//! subnormals, huge values) through the module with one setting, a block size (or a ragged
//! sequence of sizes) and a schedule of parameter changes and resets, and folds the bits of every
//! output sample, `meters()`, `view()` and `latency()` after every block into one 64-bit FNV-1a
//! digest. NaN is hashed as it is, sign and payload included (no canonical folding), except in
//! x86_64 debug builds, where every NaN hashes as one (`Fnv::f`).
//!
//! Two files per target and profile in `tests/perf_bit_exact/` (`-debug` for builds without
//! optimisation: the reference build's NaN bits, and some of its maths, differ between the two):
//! * `<arch>-<os>.txt`: the digests of the reference build, never edited by hand. They are recorded
//!   by running this file on the reference sources (commit 99ce8de, whose audio code is 5334247's);
//!   the second recording added a signalling NaN on one channel to the hostile signal and the
//!   cases `tralone-*` (transient shaper alone), `idledrive-*`, `idleos0*-*` and `idlemoves-*`. The third added
//!   `mix50-48000-hostile` (hostile input with the mix between dry and wet). `x86_64-macos-debug.txt`
//!   was recorded again with NaN folded as `Fnv::f` does there.
//! * `<arch>-<os>-ruled.txt`: the cases whose output was changed on purpose by an owner ruling,
//!   with their new digests. Empty: since Round 3 the module calls the system `tanh`, `log10` and
//!   `exp` again, so every case is exact and may never appear there.
//!
//! Record the reference (only on the reference build):
//! `PERF_BIT_EXACT_RECORD=1 cargo test --release --test perf_bit_exact`.
//! Record the ruled file: `PERF_BIT_EXACT_RULED=1 cargo test --release --test perf_bit_exact`.

use olm_api::Module;
use shaper::*;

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
        // Coordinator's ruling (F6, 2026-12-14): release binds; in x86_64 debug a NaN equals any NaN.
        #[cfg(all(debug_assertions, target_arch = "x86_64"))]
        let v = if v.is_nan() { f32::NAN } else { v };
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

fn digest(c: &Case) -> u64 {
    let n = (c.secs * c.rate as f64) as usize;
    let (mut l, mut r) = signal(c.signal, n, c.rate as f64, 0x5eed ^ c.rate as u64);
    let mut m = Shaper::default();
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

/// The heavy preset of the baseline profile.
fn heavy() -> Vec<(usize, f32)> {
    vec![(P_CURVE, CURVE_DENSE_HEAVY as f32), (P_THRESHOLD, -12.0), (P_DRIVE, 6.0), (P_OVERSAMPLE, 1.0), (P_UPWARD, 6.0), (P_TRANSIENT, 100.0)]
}

/// Heavy on a quadratic knee, no upward or transient stage.
fn quad_heavy() -> Vec<(usize, f32)> {
    vec![(P_CURVE, CURVE_QUAD_9DB as f32), (P_THRESHOLD, -12.0), (P_DRIVE, 6.0), (P_OVERSAMPLE, 1.0), (P_MIX, 70.0)]
}

fn case(name: String, rate: f32, block: usize, secs: f64, sets: Vec<(usize, f32)>, events: Vec<(f64, Ev)>, signal: Sig) -> Case {
    // no owner-ruled function is left on any path
    let exact = true;
    Case { name, rate, block, secs, sets, events, signal, exact }
}

fn moves() -> Vec<(f64, Ev)> {
    vec![
        (0.03, Ev::Set(P_THRESHOLD, -18.0)),
        (0.05, Ev::Set(P_DRIVE, 12.0)),
        (0.07, Ev::Set(P_MIX, 40.0)),
        (0.09, Ev::Set(P_OVERSAMPLE, 0.0)),
        (0.11, Ev::Set(P_OVERSAMPLE, 1.0)),
        (0.12, Ev::Set(P_THRESHOLD, 3.0)),
        (0.14, Ev::Reset),
        (0.15, Ev::Set(P_MIX, 100.0)),
        (0.17, Ev::Set(P_DRIVE, -6.0)),
    ]
}

fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    let bname = |b: usize| if b == 0 { "ragged".to_string() } else { b.to_string() };
    for (pname, sets) in [("idle", idle()), ("heavy", heavy()), ("quadheavy", quad_heavy())] {
        for rate in RATES {
            for block in BLOCKS {
                out.push(case(format!("{pname}-{}-{}", rate as u32, bname(block)), rate, block, 0.2, sets.clone(), vec![], Sig::Mix));
            }
            out.push(case(format!("{pname}-{}-settle", rate as u32), rate, 64, 0.3, sets.clone(), vec![], Sig::Settle));
            out.push(case(format!("{pname}-{}-hostile", rate as u32), rate, 0, 0.2, sets.clone(), vec![], Sig::Hostile));
            out.push(case(format!("{pname}-{}-quiet", rate as u32), rate, 64, 0.1, sets.clone(), vec![], Sig::Quiet));
        }
    }
    for curve in 1..8usize {
        for os in [1.0f32, 0.0] {
            for block in [64usize, 0] {
                let sets = vec![(P_CURVE, curve as f32), (P_THRESHOLD, -9.0), (P_DRIVE, 4.0), (P_OVERSAMPLE, os)];
                out.push(case(format!("curve{curve}-os{os}-48000-{}", bname(block)), 48_000.0, block, 0.15, sets.clone(), vec![], Sig::Mix));
            }
            let sets = vec![(P_CURVE, curve as f32), (P_THRESHOLD, -24.0), (P_DRIVE, 24.0), (P_OVERSAMPLE, os)];
            out.push(case(format!("curve{curve}-os{os}-hot-44100-hostile"), 44_100.0, 32, 0.1, sets, vec![], Sig::Hostile));
        }
    }
    for mix in [0.0f32, 50.0, 100.0] {
        let sets = vec![(P_CURVE, CURVE_DENSE_MEDIUM as f32), (P_THRESHOLD, -6.0), (P_MIX, mix)];
        out.push(case(format!("mix{mix}-48000-ragged"), 48_000.0, 0, 0.1, sets, vec![], Sig::Mix));
        let sets = vec![(P_CURVE, CURVE_QUAD_2DB as f32), (P_THRESHOLD, -6.0), (P_MIX, mix)];
        out.push(case(format!("quadmix{mix}-48000-ragged"), 48_000.0, 0, 0.1, sets, vec![], Sig::Mix));
    }
    // Hostile input with the mix between dry and wet: both mix adds meet two NaNs.
    let sets = vec![(P_CURVE, CURVE_DENSE_MEDIUM as f32), (P_THRESHOLD, -6.0), (P_MIX, 50.0)];
    out.push(case("mix50-48000-hostile".into(), 48_000.0, 0, 0.1, sets, vec![], Sig::Hostile));
    for rate in RATES {
        let up = vec![(P_CURVE, CURVE_QUAD_6DB as f32), (P_UPWARD, 6.0), (P_UPWARD_THRESHOLD, -20.0)];
        out.push(case(format!("upward-{}-64", rate as u32), rate, 64, 0.2, up.clone(), vec![], Sig::Mix));
        out.push(case(format!("upward-{}-settle", rate as u32), rate, 0, 0.3, up, vec![], Sig::Settle));
        let tr = vec![(P_CURVE, CURVE_QUAD_2DB as f32), (P_TRANSIENT, 150.0)];
        out.push(case(format!("transient-{}-64", rate as u32), rate, 64, 0.2, tr.clone(), vec![], Sig::Mix));
        out.push(case(format!("transient-{}-hostile", rate as u32), rate, 32, 0.2, tr, vec![], Sig::Hostile));
        // the transient shaper alone (curve and upward off, smoothers at rest): never the idle path
        let tr_alone = vec![(P_CURVE, CURVE_OFF as f32), (P_TRANSIENT, 150.0)];
        out.push(case(format!("tralone-{}-64", rate as u32), rate, 64, 0.2, tr_alone.clone(), vec![], Sig::Mix));
        out.push(case(format!("tralone-{}-hostile", rate as u32), rate, 0, 0.2, tr_alone, vec![], Sig::Hostile));
        // the idle path with a drive other than 0 dB, and without 4x
        for (pname, sets) in [("idledrive", vec![(P_DRIVE, 3.0)]), ("idleos0", vec![(P_OVERSAMPLE, 0.0)]), ("idleos0drive", vec![(P_OVERSAMPLE, 0.0), (P_DRIVE, -7.5)])] {
            out.push(case(format!("{pname}-{}-ragged", rate as u32), rate, 0, 0.2, sets.clone(), vec![], Sig::Mix));
            out.push(case(format!("{pname}-{}-hostile", rate as u32), rate, 1, 0.1, sets, vec![], Sig::Hostile));
        }
    }
    for (pname, sets) in [("heavy", heavy()), ("quadheavy", quad_heavy()), ("idle", idle())] {
        for block in [1usize, 64, 0] {
            let mut ev = moves();
            if pname == "idle" {
                ev.insert(0, (0.01, Ev::Set(P_CURVE, CURVE_QUAD_6DB as f32)));
            }
            out.push(case(format!("moves-{pname}-48000-{}", bname(block)), 48_000.0, block, 0.2, sets.clone(), ev, Sig::Mix));
        }
    }
    let ev = vec![
        (0.02, Ev::Set(P_CURVE, CURVE_DENSE_LIGHT as f32)),
        (0.05, Ev::Set(P_CURVE, CURVE_CONTINUOUS as f32)),
        (0.08, Ev::Set(P_UPWARD, 10.0)),
        (0.10, Ev::Set(P_TRANSIENT, 200.0)),
        (0.13, Ev::Set(P_UPWARD, 0.0)),
        (0.15, Ev::Set(P_TRANSIENT, 0.0)),
        (0.17, Ev::Set(P_CURVE, CURVE_OFF as f32)),
    ];
    out.push(case("moves-stages-96000-ragged".into(), 96_000.0, 0, 0.2, quad_heavy(), ev, Sig::Mix));
    let tr_alone = vec![(P_CURVE, CURVE_OFF as f32), (P_TRANSIENT, 150.0), (P_OVERSAMPLE, 0.0), (P_DRIVE, 3.0)];
    out.push(case("tralone-os0-drive-48000-ragged".into(), 48_000.0, 0, 0.2, tr_alone, vec![], Sig::Mix));
    // the idle path between drive moves (smoothing, then resting at 0 dB and at other drives)
    let ev = vec![(0.03, Ev::Set(P_DRIVE, 6.0)), (0.08, Ev::Set(P_DRIVE, 0.0)), (0.12, Ev::Set(P_OVERSAMPLE, 0.0)), (0.14, Ev::Set(P_DRIVE, -3.0)), (0.17, Ev::Set(P_OVERSAMPLE, 1.0))];
    for block in [64usize, 0] {
        out.push(case(format!("idlemoves-48000-{}", bname(block)), 48_000.0, block, 0.2, idle(), ev.clone(), Sig::Mix));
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
