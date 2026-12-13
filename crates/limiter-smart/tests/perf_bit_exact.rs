//! Bit-exactness against the reference build (commit 5334247, before the speed work).
//!
//! Every case runs a hard signal (noise, tones near Nyquist, loud bursts, silence, subnormals,
//! NaN, infinities, huge values) through the module with one setting, a block size and a
//! schedule of parameter changes, resets and offline switches, and folds the bits of every
//! output sample, `meters()`, `view()`, `latency()` and the gain trace of every block into one
//! 64-bit digest. The digests of the reference build are kept per target in
//! `tests/perf_bit_exact/<arch>-<os>.txt`; this test demands them to the bit.
//!
//! Record (only from the reference build): `PERF_BIT_EXACT_RECORD=1 cargo test --release --test perf_bit_exact`.

use limiter_smart::{idx, SmartLimiter};
use olm_api::Module;

const RATES: [f32; 5] = [44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0];
const BLOCKS: [usize; 5] = [1, 32, 64, 512, 4096];

#[derive(Clone, Copy)]
enum Ev {
    Set(usize, f32),
    Reset,
    Offline(bool),
    Refine(bool),
}

struct Case {
    name: String,
    rate: f32,
    block: usize,
    secs: f64,
    sets: Vec<(usize, f32)>,
    /// (time in seconds, event); applied at the first block that starts at or after it.
    events: Vec<(f64, Ev)>,
    traced: bool,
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

fn heavy() -> Vec<(usize, f32)> {
    vec![(idx::DRIVE, 12.0), (idx::CEILING, -1.0), (idx::RELEASE, 60.0), (idx::LOOKAHEAD, 3.0), (idx::KNEE, 2.0)]
}

fn case(name: &str, rate: f32, block: usize, sets: Vec<(usize, f32)>) -> Case {
    Case { name: name.to_string(), rate, block, secs: 0.3, sets, events: Vec::new(), traced: false, signal: Sig::Mix }
}

fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    // every engine at every rate, heavy limiting, rotating block sizes
    for e in 0..6 {
        for (ri, &rate) in RATES.iter().enumerate() {
            let mut s = heavy();
            s.push((idx::ENGINE, e as f32));
            let mut c = case(&format!("e{e}-heavy-{rate}"), rate, BLOCKS[(e + ri) % 5], s);
            c.traced = (e + ri) % 2 == 0;
            out.push(c);
        }
    }
    // every block size, two engines
    for e in [0usize, 4] {
        for &b in BLOCKS.iter() {
            let mut s = heavy();
            s.push((idx::ENGINE, e as f32));
            out.push(case(&format!("e{e}-block{b}"), 48_000.0, b, s));
        }
    }
    // variants per engine at 48 kHz
    for e in 0..6 {
        let en = (idx::ENGINE, e as f32);
        let b = BLOCKS[e % 5];
        out.push(case(&format!("e{e}-default"), 48_000.0, 512, vec![en]));
        let mut s = heavy();
        s.extend([en, (idx::TRUE_PEAK, 0.0)]);
        out.push(case(&format!("e{e}-tp-off"), 48_000.0, b, s));
        let mut s = heavy();
        s.extend([en, (idx::CHANNEL_MODE, 1.0)]);
        out.push(case(&format!("e{e}-mid-side"), 48_000.0, 64, s));
        let mut s = heavy();
        s.extend([en, (idx::CHANNEL_MODE, 1.0), (idx::TRANSIENT_LINK, 30.0), (idx::RELEASE_LINK, 0.0), (idx::KNEE, 0.0)]);
        out.push(case(&format!("e{e}-ms-links"), 48_000.0, 32, s));
        let mut s = heavy();
        s.extend([en, (idx::TRANSIENT_LINK, 0.0), (idx::RELEASE_LINK, 40.0), (idx::AUTO_RELEASE, 0.0), (idx::KNEE, 0.0), (idx::RELEASE, 5.0)]);
        out.push(case(&format!("e{e}-unlinked"), 48_000.0, 512, s));
        let mut s = heavy();
        s.extend([en, (idx::GAIN_MATCH, 1.0), (idx::LOOKAHEAD, 15.0), (idx::KNEE, 10.0)]);
        let mut c = case(&format!("e{e}-gain-match-delta"), 48_000.0, 64, s);
        c.events = vec![(0.05, Ev::Set(idx::DELTA, 1.0)), (0.2, Ev::Set(idx::DELTA, 0.0))];
        c.traced = true;
        out.push(c);
        let mut s = heavy();
        s.extend([en, (idx::LOOKAHEAD, 0.5), (idx::DRIVE, 24.0), (idx::CEILING, -20.0)]);
        out.push(case(&format!("e{e}-extreme"), 96_000.0, 4096, s));
        let mut s = heavy();
        s.push(en);
        let mut c = case(&format!("e{e}-refine-gated"), 48_000.0, 512, s);
        c.events = vec![(0.0, Ev::Refine(true))];
        out.push(c);
    }
    for e in [0usize, 2, 3] {
        for os in [1.0f32, 2.0] {
            for ms in [0.0f32, 1.0] {
                let mut s = heavy();
                s.extend([(idx::ENGINE, e as f32), (idx::OVERSAMPLING, os), (idx::CHANNEL_MODE, ms)]);
                out.push(case(&format!("e{e}-os{os}-ms{ms}"), 48_000.0, if ms > 0.0 { 64 } else { 512 }, s));
            }
            let mut s = heavy();
            s.extend([(idx::ENGINE, e as f32), (idx::OVERSAMPLING, os), (idx::DELTA, 1.0)]);
            out.push(case(&format!("e{e}-os{os}-delta"), 96_000.0, 512, s));
        }
    }
    // Pure's slow stage
    for (k, extra) in [
        vec![(idx::SLOW_MODE, 1.0), (idx::CREST_HEADROOM, 4.0)],
        vec![(idx::SLOW_WINDOW, 2.0), (idx::PAUSE_HOLD, 0.0), (idx::BODY_SHARE, 90.0)],
        vec![(idx::JOIN_WIDTH, 0.0), (idx::K_WEIGHTING, 0.0), (idx::BASS_HOLD_MAX, 0.0)],
        vec![(idx::SLOW_WINDOW, 0.0), (idx::JOIN_WIDTH, 12.0), (idx::BASS_HOLD_MAX, 20.0), (idx::BODY_SHARE, 0.0)],
    ]
    .into_iter()
    .enumerate()
    {
        let mut s = heavy();
        s.push((idx::ENGINE, 0.0));
        s.extend(extra);
        out.push(case(&format!("pure-slow{k}"), 48_000.0, 64, s));
    }
    // Punch's clipper
    for (k, extra) in [vec![(idx::CLIP_HEADROOM, 0.0), (idx::CLIP_KNEE, 1.0)], vec![(idx::CLIP_HEADROOM, 3.0), (idx::CLIP_KNEE, 0.1), (idx::BODY_SHARE, 100.0)]]
        .into_iter()
        .enumerate()
    {
        let mut s = heavy();
        s.push((idx::ENGINE, 3.0));
        s.extend(extra);
        out.push(case(&format!("punch-clip{k}"), 48_000.0, 32, s));
    }
    // Multiband's crossover and allocation
    for (k, extra) in [
        vec![(idx::CROSSOVER_MODE, 1.0)],
        vec![(idx::CROSSOVER_MODE, 1.0), (idx::CHANNEL_MODE, 1.0), (idx::BAND_FOCUS, 30.0)],
        vec![(idx::SPLIT1, 40.0), (idx::SPLIT2, 2000.0), (idx::SPLIT3, 1500.0), (idx::BAND_FOCUS, 0.0)],
        vec![(idx::CROSSOVER_MODE, 1.0), (idx::SPLIT1, 400.0), (idx::SPLIT2, 250.0), (idx::SPLIT3, 10_000.0)],
    ]
    .into_iter()
    .enumerate()
    {
        let mut s = heavy();
        s.push((idx::ENGINE, 4.0));
        s.extend(extra);
        let rate = [48_000.0, 44_100.0, 192_000.0, 96_000.0][k];
        out.push(case(&format!("multi-x{k}"), rate, BLOCKS[k + 1], s));
    }
    // transitions: engines, oversampling, channel mode, crossover, ceiling and lookahead glides,
    // offline, delta, gain match, reset
    let sched = |a: f64| -> Vec<(f64, Ev)> {
        vec![
            (0.02 * a, Ev::Set(idx::CEILING, -6.0)),
            (0.04 * a, Ev::Set(idx::ENGINE, 3.0)),
            (0.05 * a, Ev::Set(idx::ENGINE, 4.0)),
            (0.07 * a, Ev::Set(idx::LOOKAHEAD, 15.0)),
            (0.09 * a, Ev::Set(idx::DELTA, 1.0)),
            (0.10 * a, Ev::Set(idx::OVERSAMPLING, 2.0)),
            (0.11 * a, Ev::Set(idx::ENGINE, 0.0)),
            (0.13 * a, Ev::Set(idx::CHANNEL_MODE, 1.0)),
            (0.14 * a, Ev::Set(idx::CEILING, -0.1)),
            (0.15 * a, Ev::Offline(true)),
            (0.16 * a, Ev::Set(idx::OVERSAMPLING_OFFLINE, 1.0)),
            (0.17 * a, Ev::Set(idx::GAIN_MATCH, 1.0)),
            (0.18 * a, Ev::Set(idx::ENGINE, 2.0)),
            (0.19 * a, Ev::Set(idx::LOOKAHEAD, 0.5)),
            (0.20 * a, Ev::Offline(false)),
            (0.21 * a, Ev::Set(idx::DELTA, 0.0)),
            (0.22 * a, Ev::Set(idx::ENGINE, 5.0)),
            (0.23 * a, Ev::Set(idx::CROSSOVER_MODE, 1.0)),
            (0.24 * a, Ev::Reset),
            (0.25 * a, Ev::Set(idx::ENGINE, 4.0)),
            (0.26 * a, Ev::Set(idx::DRIVE, 0.0)),
            (0.27 * a, Ev::Set(idx::ENGINE, 1.0)),
            (0.28 * a, Ev::Set(idx::TRUE_PEAK, 0.0)),
        ]
    };
    for (k, (rate, block)) in [(48_000.0f32, 64usize), (96_000.0, 32), (44_100.0, 4096), (384_000.0, 512), (48_000.0, 1)].into_iter().enumerate() {
        let mut c = case(&format!("switch{k}"), rate, block, heavy());
        c.secs = if block == 4096 { 1.2 } else { 0.32 };
        c.events = sched(c.secs / 0.3);
        c.traced = k % 2 == 1;
        out.push(c);
    }
    // hostile input only
    for (k, sig) in [Sig::Silence, Sig::Subnormal, Sig::NotFinite].into_iter().enumerate() {
        for e in 0..6 {
            let mut s = heavy();
            s.push((idx::ENGINE, e as f32));
            let mut c = case(&format!("sig{k}-e{e}"), 48_000.0, BLOCKS[(k + e) % 5], s);
            c.secs = 0.1;
            c.signal = sig;
            out.push(c);
        }
    }
    out
}

fn digest(c: &Case) -> u64 {
    let mut m = SmartLimiter::default();
    for (i, v) in &c.sets {
        m.set_param(*i, *v);
    }
    m.prepare(c.rate, c.block);
    let n = (c.rate as f64 * c.secs) as usize;
    let (mut l, mut r) = signal(c.signal, n, c.rate as f64, 0x9e37_79b9 ^ n as u64);
    let mut h = Fnv(0xcbf2_9ce4_8422_2325);
    h.word(m.latency() as u64);
    let mut ev = 0;
    let mut g = vec![0.0f32; c.block];
    let mut view = [0.0f32; 32];
    let mut pos = 0;
    while pos < n {
        while ev < c.events.len() && (c.events[ev].0 * c.rate as f64) as usize <= pos {
            match c.events[ev].1 {
                Ev::Set(i, v) => m.set_param(i, v),
                Ev::Reset => m.reset(),
                Ev::Offline(o) => m.set_offline(o),
                Ev::Refine(o) => m.set_refine_gated(o),
            }
            ev += 1;
        }
        let e = (pos + c.block).min(n);
        if c.traced {
            g.iter_mut().for_each(|v| *v = 0.0);
            m.process_traced(&mut l[pos..e], &mut r[pos..e], Some(&mut g[..e - pos]));
            for v in &g[..e - pos] {
                h.f(*v);
            }
        } else {
            m.process(&mut l[pos..e], &mut r[pos..e]);
        }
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
