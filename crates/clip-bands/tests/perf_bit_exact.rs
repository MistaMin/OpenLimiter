//! Bit-exactness against the reference build (commit 5334247, before the speed work).
//!
//! Every case runs a hard signal (noise, tones near Nyquist, loud bursts, silence, subnormals,
//! NaN, infinities, huge values) through the module with one setting, a block size and a
//! schedule of parameter changes, Zero Latency and linear-phase switches and resets, and folds
//! the bits of every output sample, `meters()`, `view()` and `latency()` of every block into one
//! 64-bit digest. The digests of the reference build are kept per target in
//! `tests/perf_bit_exact/<arch>-<os>.txt`; this test demands them to the bit.
//!
//! Record (only from the reference build): `PERF_BIT_EXACT_RECORD=1 cargo test --release --test perf_bit_exact`.

use clip_bands::*;
use olm_api::Module;

const RATES: [f32; 5] = [44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0];
const BLOCKS: [usize; 5] = [1, 32, 64, 512, 4096];

#[derive(Clone, Copy)]
enum Ev {
    Set(usize, f32),
    Reset,
    Zero(bool),
    Linear(bool),
}

struct Case {
    name: String,
    rate: f32,
    block: usize,
    secs: f64,
    /// Calls of `process` this long (may differ from the prepared block).
    call: usize,
    linear: bool,
    top: Option<usize>,
    sets: Vec<(usize, f32)>,
    events: Vec<(f64, Ev)>,
    signal: Sig,
}

#[derive(Clone, Copy, PartialEq)]
enum Sig {
    Mix,
    Silence,
    Subnormal,
    NotFinite,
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

fn signal(kind: Sig, n: usize, rate: f64, seed: u64) -> (Vec<f32>, Vec<f32>) {
    let mut rng = Rng(seed | 1);
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    let tau = 2.0 * std::f64::consts::PI;
    for i in 0..n {
        let t = i as f64 / rate;
        let seg = i * 16 / n.max(1);
        let (a, b) = match kind {
            Sig::Silence => (0.0, 0.0),
            Sig::Subnormal => {
                let s = if i % 3 == 0 { 1.0e-41 } else { -3.0e-39 };
                (s, -s * 0.5)
            }
            Sig::NotFinite => {
                let v = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.5][i % 4];
                (v, if i % 7 == 0 { 0.9 } else { v })
            }
            Sig::Mix => {
                let env = 0.25 + 0.75 * (0.5 + 0.5 * (tau * 1.3 * t).sin());
                let noise = 0.35 * env * rng.next();
                let tone = 0.4 * (tau * 997.0 * t).sin() + 0.3 * (tau * 61.0 * t).sin();
                let hi = 0.45 * (tau * (0.43 * rate).min(20_500.0) * t).sin();
                let base_l = noise + tone + hi;
                let base_r = 0.8 * noise - 0.6 * tone + 0.7 * hi * (tau * 0.7 * t).cos();
                match seg {
                    3 => (0.0, 0.0),
                    4 => (1.0e-41 * if i % 2 == 0 { 1.0 } else { -1.0 }, 2.0e-39),
                    6 => (3.0 * base_l, 2.5 * base_r),
                    9 => {
                        let burst = if (i / 97) % 5 == 0 { 4.0 } else { 0.05 };
                        (burst * base_l, -burst * base_r)
                    }
                    11 => (base_l, 0.0),
                    13 => (base_l * 0.001, base_r * 0.001),
                    _ => (base_l, base_r),
                }
            }
        };
        l[i] = a as f32;
        r[i] = b as f32;
    }
    if kind == Sig::Mix && n > 64 {
        l[n / 5] = f32::NAN;
        r[n / 5 + 3] = f32::NAN;
        l[n / 3] = f32::INFINITY;
        r[n / 2 + 7] = f32::NEG_INFINITY;
        l[2 * n / 3] = 1.0e20;
        r[2 * n / 3 + 1] = -3.0e38;
        l[3 * n / 4] = f32::MIN_POSITIVE / 4.0;
    }
    (l, r)
}

fn hot() -> Vec<(usize, f32)> {
    vec![(P_ALL_DRIVE, 12.0), (P_INPUT, 3.0)]
}

fn case(name: &str, rate: f32, block: usize, sets: Vec<(usize, f32)>) -> Case {
    Case { name: name.to_string(), rate, block, secs: 0.25, call: block, linear: false, top: None, sets, events: Vec::new(), signal: Sig::Mix }
}

fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    // every algorithm with every anti-aliasing method, 4 bands
    for a in 0..6 {
        for aa in 0..3 {
            let mut s = hot();
            s.extend([(P_ALGORITHM, a as f32), (P_AA, aa as f32), (P_SHAPE, [80.0, 20.0, 55.0][aa]), (P_CHARACTER, [0.0, 70.0, 35.0][aa])]);
            out.push(case(&format!("a{a}-aa{aa}"), 48_000.0, BLOCKS[(a + aa) % 5], s));
        }
    }
    // oversampling factors
    for (k, os) in [1.0f32, 2.0, 3.0, 4.0, 5.0].into_iter().enumerate() {
        for a in [0usize, 2, 4] {
            let mut s = hot();
            s.extend([(P_ALGORITHM, a as f32), (P_OVERSAMPLING, os), (P_AA, (k % 3) as f32), (P_BAND_COUNT, if k < 2 { 5.0 } else { 1.0 })]);
            let mut c = case(&format!("a{a}-os{os}"), 48_000.0, 512, s);
            c.secs = if os >= 4.0 { 0.06 } else { 0.15 };
            out.push(c);
        }
    }
    // band counts and slopes, every rate
    for bands in 0..6 {
        for slope in 0..3 {
            let mut s = hot();
            s.extend([(P_BAND_COUNT, bands as f32), (P_XOVER_SLOPE, slope as f32), (P_ALGORITHM, ((bands + slope) % 6) as f32)]);
            let rate = RATES[(bands + slope) % 5];
            let mut c = case(&format!("b{bands}-s{slope}"), rate, BLOCKS[(bands * 3 + slope) % 5], s);
            c.secs = if rate > 100_000.0 { 0.08 } else { 0.2 };
            out.push(c);
        }
    }
    // output ceiling, blend, mix, single path, curve, band switches
    let mut s = hot();
    s.push((P_OUT_CEILING_ON, 0.0));
    out.push(case("ceiling-off", 48_000.0, 64, s));
    let mut s = hot();
    s.extend([(P_OUT_CEILING, -6.0), (P_OUTPUT, 4.0)]);
    out.push(case("ceiling-low", 96_000.0, 512, s));
    let mut s = hot();
    s.extend([(P_BLEND, 40.0), (P_MIX, 70.0), (P_SINGLE_DRIVE, 9.0), (P_SINGLE_CEILING, -3.0)]);
    out.push(case("blend-mix", 48_000.0, 32, s));
    let mut s = hot();
    s.extend([(P_BLEND, 0.0), (P_MIX, 100.0), (P_SINGLE_DRIVE, 18.0), (P_ALGORITHM, 3.0)]);
    out.push(case("single-only", 44_100.0, 512, s));
    let mut s = hot();
    s.extend([(P_CURVE_ON, 1.0), (P_CURVE_BASE + 3, 20.0), (P_CURVE_BASE + 9, 60.0)]);
    out.push(case("curve", 48_000.0, 64, s));
    let mut s = hot();
    s.extend([
        (band_param(0, B_DRIVE), 6.0),
        (band_param(1, B_CEILING), -9.0),
        (band_param(2, B_GAIN), -6.0),
        (band_param(3, B_BYPASS), 1.0),
        (P_ALL_CEILING, -2.0),
        (P_ALL_GAIN, 2.0),
    ]);
    out.push(case("band-settings", 48_000.0, 512, s));
    let mut c = case("band-switches", 48_000.0, 64, hot());
    c.secs = 0.4;
    c.events = vec![
        (0.03, Ev::Set(band_param(1, B_SOLO), 1.0)),
        (0.08, Ev::Set(band_param(2, B_MUTE), 1.0)),
        (0.12, Ev::Set(band_param(1, B_SOLO), 0.0)),
        (0.15, Ev::Set(band_param(0, B_BYPASS), 1.0)),
        (0.2, Ev::Set(band_param(0, B_BYPASS), 0.0)),
        (0.24, Ev::Set(band_param(3, B_BYPASS), 1.0)),
        (0.3, Ev::Set(band_param(2, B_MUTE), 0.0)),
    ];
    out.push(c);
    // glides and switches while playing
    let sched = |a: f64| -> Vec<(f64, Ev)> {
        vec![
            (0.02 * a, Ev::Set(P_ALL_DRIVE, 20.0)),
            (0.03 * a, Ev::Set(P_ALL_CEILING, -6.0)),
            (0.04 * a, Ev::Set(P_ALGORITHM, 2.0)),
            (0.06 * a, Ev::Set(P_SHAPE, 10.0)),
            (0.07 * a, Ev::Set(P_ALGORITHM, 4.0)),
            (0.08 * a, Ev::Set(P_AA, 1.0)),
            (0.10 * a, Ev::Set(P_OVERSAMPLING, 1.0)),
            (0.12 * a, Ev::Zero(true)),
            (0.13 * a, Ev::Set(P_BAND_COUNT, 5.0)),
            (0.15 * a, Ev::Set(P_XOVER_SLOPE, 2.0)),
            (0.16 * a, Ev::Set(P_XOVER_BASE + 1, 400.0)),
            (0.17 * a, Ev::Zero(false)),
            (0.18 * a, Ev::Set(P_OUT_CEILING_ON, 0.0)),
            (0.19 * a, Ev::Set(P_BLEND, 30.0)),
            (0.20 * a, Ev::Set(P_INPUT, -6.0)),
            (0.21 * a, Ev::Set(P_OUT_CEILING_ON, 1.0)),
            (0.22 * a, Ev::Reset),
            (0.23 * a, Ev::Set(P_ALGORITHM, 5.0)),
            (0.24 * a, Ev::Set(P_MIX, 50.0)),
            (0.25 * a, Ev::Set(P_CHARACTER, 90.0)),
            (0.26 * a, Ev::Set(P_OUTPUT, -3.0)),
            (0.27 * a, Ev::Set(P_BAND_COUNT, 0.0)),
            (0.28 * a, Ev::Set(P_OVERSAMPLING, 0.0)),
        ]
    };
    for (k, (rate, block, call)) in [(48_000.0f32, 64usize, 64usize), (96_000.0, 32, 32), (44_100.0, 4096, 4096), (192_000.0, 512, 700), (48_000.0, 1, 1)].into_iter().enumerate() {
        let mut c = case(&format!("switch{k}"), rate, block, hot());
        c.secs = if block == 4096 { 1.2 } else { 0.32 };
        c.call = call;
        c.events = sched(c.secs / 0.3);
        out.push(c);
    }
    // the linear-phase crossover
    for (k, (bands, slope, rate, block)) in [(0.0f32, 1.0f32, 48_000.0f32, 512usize), (5.0, 2.0, 48_000.0, 64), (3.0, 0.0, 96_000.0, 4096), (2.0, 1.0, 44_100.0, 32)].into_iter().enumerate() {
        let mut s = hot();
        s.extend([(P_BAND_COUNT, bands), (P_XOVER_SLOPE, slope), (P_ALGORITHM, k as f32)]);
        let mut c = case(&format!("linear{k}"), rate, block, s);
        c.linear = true;
        c.secs = if block == 4096 { 0.6 } else { 0.25 };
        if k == 1 {
            c.events = vec![(0.06, Ev::Set(P_BAND_COUNT, 2.0)), (0.12, Ev::Set(P_XOVER_SLOPE, 0.0)), (0.15, Ev::Zero(true)), (0.2, Ev::Linear(false))];
        }
        if k == 3 {
            c.events = vec![(0.05, Ev::Set(P_XOVER_BASE, 300.0)), (0.1, Ev::Reset), (0.15, Ev::Linear(false)), (0.2, Ev::Linear(true))];
        }
        out.push(c);
    }
    // a smaller top oversampling
    for (k, top) in [0usize, 2].into_iter().enumerate() {
        let mut s = hot();
        s.extend([(P_OVERSAMPLING, 3.0), (P_AA, 1.0)]);
        let mut c = case(&format!("top{k}"), 48_000.0, 512, s);
        c.top = Some(top);
        c.secs = 0.1;
        out.push(c);
    }
    // zero latency from the start
    for a in 0..6 {
        let mut s = hot();
        s.extend([(P_ZERO_LATENCY, 1.0), (P_ALGORITHM, a as f32), (P_BAND_COUNT, 5.0)]);
        out.push(case(&format!("zero-a{a}"), 48_000.0, BLOCKS[a % 5], s));
    }
    // hostile input only
    for (k, sig) in [Sig::Silence, Sig::Subnormal, Sig::NotFinite].into_iter().enumerate() {
        for a in [0usize, 3, 5] {
            let mut s = hot();
            s.extend([(P_ALGORITHM, a as f32), (P_AA, (a % 3) as f32)]);
            let mut c = case(&format!("sig{k}-a{a}"), 48_000.0, BLOCKS[(k + a) % 5], s);
            c.secs = 0.08;
            c.signal = sig;
            out.push(c);
        }
    }
    out
}

fn digest(c: &Case) -> u64 {
    let mut m = ClipBands::default();
    if let Some(top) = c.top {
        m.set_top_oversampling(top);
    }
    for (i, v) in &c.sets {
        m.set_param(*i, *v);
    }
    if c.linear {
        m.set_linear_phase(true);
    }
    m.prepare(c.rate, c.block);
    let n = (c.rate as f64 * c.secs) as usize;
    let (mut l, mut r) = signal(c.signal, n, c.rate as f64, 0x51ed_270b ^ n as u64);
    let mut h = Fnv(0xcbf2_9ce4_8422_2325);
    h.word(m.latency() as u64);
    let mut ev = 0;
    let mut view = [0.0f32; 512];
    let mut pos = 0;
    while pos < n {
        while ev < c.events.len() && (c.events[ev].0 * c.rate as f64) as usize <= pos {
            match c.events[ev].1 {
                Ev::Set(i, v) => m.set_param(i, v),
                Ev::Reset => m.reset(),
                Ev::Zero(o) => m.set_zero_latency(o),
                Ev::Linear(o) => m.set_linear_phase(o),
            }
            ev += 1;
        }
        let e = (pos + c.call).min(n);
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
        let k = m.view(&mut view);
        h.word(k as u64);
        for v in &view[..k] {
            h.f(*v);
        }
        h.word(m.latency() as u64);
        pos = e;
    }
    h.0
}

fn key() -> String {
    format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS)
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
const GOLDEN: Option<&str> = Some(include_str!("perf_bit_exact/aarch64-macos.txt"));
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
const GOLDEN: Option<&str> = Some(include_str!("perf_bit_exact/x86_64-macos.txt"));
#[cfg(not(any(all(target_arch = "aarch64", target_os = "macos"), all(target_arch = "x86_64", target_os = "macos"))))]
const GOLDEN: Option<&str> = None;

#[test]
fn bit_exact_to_the_reference_build() {
    let cases = cases();
    let got: Vec<(String, u64)> = cases.iter().map(|c| (c.name.clone(), digest(c))).collect();
    let text: String = got.iter().map(|(n, d)| format!("{n} {d:016x}\n")).collect();
    if std::env::var_os("PERF_BIT_EXACT_RECORD").is_some() {
        let path = format!("{}/tests/perf_bit_exact/{}.txt", env!("CARGO_MANIFEST_DIR"), key());
        std::fs::write(&path, &text).expect("write digests");
        println!("recorded {} digests to {path}", got.len());
        return;
    }
    let Some(golden) = GOLDEN else {
        println!("no reference digests for {}: nothing to compare ({} cases ran)", key(), got.len());
        return;
    };
    let want: Vec<(&str, &str)> = golden.lines().filter_map(|l| l.split_once(' ')).collect();
    assert_eq!(want.len(), got.len(), "case list changed: {} reference digests, {} cases", want.len(), got.len());
    let bad: Vec<String> = want
        .iter()
        .zip(&got)
        .filter(|((wn, wd), (gn, gd))| *wn != gn || *wd != format!("{gd:016x}"))
        .map(|((wn, wd), (gn, gd))| format!("{wn} {wd} != {gn} {gd:016x}"))
        .collect();
    assert!(bad.is_empty(), "{} of {} cases differ from the reference build:\n{}", bad.len(), got.len(), bad.join("\n"));
}
