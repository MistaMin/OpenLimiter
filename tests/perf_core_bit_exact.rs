//! The engine's output and everything it publishes, locked bit for bit to the engine of commit
//! 5334247 (before the speed work). Each group plays a set of cases (rates, block sizes, bus
//! layouts, parameters, abnormal input, editor requests) and hashes every output sample, the
//! latency and the editor's readings after every block; the digests below were taken in a release build
//! on macOS arm64 from the unchanged engine, and for the NaN groups on macOS x86_64 too (`GOLDEN_X86`)
//! (they follow the platform's libm and default NaN). A changed digest means a changed bit somewhere: never update one to pass.

use openlimiter::OpenLimiter;
use openplugin::prelude::*;

/// FNV-1a over 32-bit words.
pub struct Fnv(pub u64);

impl Fnv {
    pub fn start() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    pub fn word(&mut self, v: u32) {
        for b in v.to_le_bytes() {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Io {
    Stereo,
    StereoKey,
    MonoKey,
    Mono,
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Param(&'static str, f32),
    LoudReset,
    Watch(usize, Option<usize>),
    Reset,
}

#[derive(Clone, Debug)]
pub struct Case {
    pub sr: f32,
    pub blocks: &'static [usize],
    pub seconds: f32,
    pub io: Io,
    pub params: Vec<(&'static str, f32)>,
    /// `(frame, event)`: applied before the first block that starts at or after the frame.
    pub events: Vec<(usize, Event)>,
    /// Linear gain on the test signal.
    pub level: f32,
    /// NaN, infinities, denormals, -0 and huge values in the input.
    pub abnormal: bool,
    pub seed: u64,
    /// A sidechain key a host may give: NaN of both signs, quiet and signalling, with random
    /// payloads, infinities, denormals and +-MAX among the key's samples (the plug-in cleans the
    /// main input only).
    pub hostile_key: bool,
    /// Runs of huge finite samples in the main input (+-MAX, +-1e38, values around 1.85e19 whose
    /// square overflows): they pass the input cleaning and make infinities and NaN in the chain.
    pub huge: bool,
}

pub const MIXED: &[usize] = &[1, 7, 64, 333, 1024, 4096, 13, 240, 241, 4095, 32, 2];

impl Case {
    pub fn new(sr: f32, blocks: &'static [usize], io: Io) -> Self {
        Self { sr, blocks, seconds: 0.5, io, params: Vec::new(), events: Vec::new(), level: 1.0, abnormal: false, seed: 1, hostile_key: false, huge: false }
    }
    pub fn with(mut self, id: &'static str, v: f32) -> Self {
        self.params.push((id, v));
        self
    }
    pub fn at(mut self, seconds: f32, e: Event) -> Self {
        self.events.push(((seconds * self.sr) as usize, e));
        self
    }
    pub fn secs(mut self, s: f32) -> Self {
        self.seconds = s;
        self
    }
    pub fn level(mut self, l: f32) -> Self {
        self.level = l;
        self
    }
    pub fn abnormal(mut self) -> Self {
        self.abnormal = true;
        self
    }
    pub fn seed(mut self, s: u64) -> Self {
        self.seed = s;
        self
    }
    pub fn hostile_key(mut self) -> Self {
        self.hostile_key = true;
        self
    }
    pub fn huge(mut self) -> Self {
        self.huge = true;
        self
    }
}

/// Huge finite samples for `Case::huge`.
const HUGE: [f32; 10] = [f32::MAX, f32::MIN, 1.0e38, -1.0e38, 1.844_674_4e19, -1.844_674_4e19, 1.85e19, -1.86e19, 1.0e30, 3.0e19];

/// One sample of a hostile key: mostly `v`, now and then a value no audio should hold.
fn hostile(rng: &mut Rng, v: f32) -> f32 {
    let r = rng.next();
    let payload = (r >> 20) as u32 & 0x003f_ffff;
    match r % 40 {
        0 => f32::NAN,
        1 => -f32::NAN,
        2 => f32::from_bits(0x7fc0_0000 | payload),
        3 => f32::from_bits(0xffc0_0000 | payload),
        4 => f32::from_bits(0x7f80_0001 | payload),
        5 => f32::from_bits(0xff80_0001 | payload),
        6 => f32::INFINITY,
        7 => f32::NEG_INFINITY,
        8 => f32::from_bits(payload & 0x807f_ffff),
        9 => f32::MAX,
        10 => f32::MIN,
        _ => v,
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn bipolar(&mut self) -> f32 {
        ((self.next() >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }
}

/// The test signal: segments of noise, tones, silence, hot noise, clicks and a sweep.
fn sample(case: &Case, rng: &mut Rng, frame: usize, ch: usize) -> f32 {
    let t = frame as f32 / case.sr;
    let seg = (t / 0.13) as usize % 6;
    let mut v = match seg {
        0 => 0.25 * rng.bipolar(),
        1 => 0.5 * (std::f32::consts::TAU * 997.0 * t).sin() + 0.3 * (std::f32::consts::TAU * 63.0 * t + ch as f32).sin(),
        2 => 0.0,
        3 => 4.0 * rng.bipolar(),
        4 => {
            if frame % 211 == ch * 7 {
                1.7
            } else {
                1e-3 * rng.bipolar()
            }
        }
        _ => 0.9 * (std::f32::consts::TAU * (20.0 + 8000.0 * (t % 0.13)) * t).sin(),
    } * case.level;
    if case.huge && (frame % 4801 < 9 || frame % 4801 == 2400 || (frame * 31 + ch * 17).is_multiple_of(997)) {
        v = HUGE[(frame * 7 + ch * 3) % HUGE.len()];
    }
    if case.abnormal {
        v = match (frame * 7 + ch * 3) % 401 {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => f32::NEG_INFINITY,
            3 => 1e-40,
            4 => -0.0,
            5 => f32::MAX,
            6 => -1e-39,
            _ => v,
        };
    }
    v
}

/// Plays one case; returns the digest of every block, in order.
pub fn play(case: &Case) -> Vec<u64> {
    let mut p = OpenLimiter::default();
    for &(id, v) in &case.params {
        assert!(p.set_param(id, v), "unknown parameter {id}");
    }
    let max_block = case.blocks.iter().copied().max().unwrap_or(1);
    let channels = if matches!(case.io, Io::Mono) { 1 } else { 2 };
    p.prepare(case.sr, max_block, channels);
    p.reset();
    let total = (case.seconds * case.sr) as usize;
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ case.seed);
    let mut key_rng = Rng(0x2545_F491_4F6C_DD1D ^ case.seed);
    let mut io = vec![vec![0.0f32; max_block]; channels];
    let mut key = vec![vec![0.0f32; max_block]; 2];
    let mut digests = Vec::new();
    let mut words = Vec::new();
    let (mut frame, mut b, mut next_event) = (0usize, 0usize, 0usize);
    while frame < total {
        while next_event < case.events.len() && case.events[next_event].0 <= frame {
            match case.events[next_event].1 {
                Event::Param(id, v) => assert!(p.set_param(id, v), "unknown parameter {id}"),
                Event::LoudReset => p.probe_request_loud_reset(),
                Event::Watch(ch, slot) => p.probe_watch(ch, slot),
                Event::Reset => p.reset(),
            }
            next_event += 1;
        }
        let n = case.blocks[b % case.blocks.len()].min(total - frame);
        b += 1;
        for j in 0..n {
            for (c, buf) in io.iter_mut().enumerate() {
                buf[j] = sample(case, &mut rng, frame + j, c);
            }
            for (c, buf) in key.iter_mut().enumerate() {
                buf[j] = 0.4 * key_rng.bipolar() + if c == 1 { 0.1 } else { 0.0 };
                if case.hostile_key {
                    buf[j] = hostile(&mut key_rng, buf[j]);
                }
            }
        }
        {
            let mut chans: Vec<&mut [f32]> = io.iter_mut().map(|c| &mut c[..n]).collect();
            match case.io {
                Io::Stereo | Io::Mono => p.process(&mut chans, n),
                Io::StereoKey => {
                    let side: Vec<&[f32]> = key.iter().map(|c| &c[..n]).collect();
                    p.process_buses(&mut chans, Some(&side), n);
                }
                Io::MonoKey => {
                    let side: [&[f32]; 1] = [&key[0][..n]];
                    p.process_buses(&mut chans, Some(&side), n);
                }
            }
        }
        let mut h = Fnv::start();
        for c in &io {
            for v in &c[..n] {
                h.word(v.to_bits());
            }
        }
        words.clear();
        p.probe_published(false, &mut words);
        for w in &words {
            h.word(*w);
        }
        digests.push(h.0);
        frame += n;
    }
    words.clear();
    p.probe_published(true, &mut words);
    let mut h = Fnv::start();
    for w in &words {
        h.word(*w);
    }
    digests.push(h.0);
    digests
}

/// One digest over a list of per-block digests.
pub fn fold(digests: &[u64]) -> u64 {
    let mut h = Fnv::start();
    for d in digests {
        h.word(*d as u32);
        h.word((*d >> 32) as u32);
    }
    h.0
}

pub const RATES: [f32; 5] = [44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0];
pub const BLOCKS: [&[usize]; 9] = [&[1], &[16], &[32], &[64], &[256], &[512], &[1024], &[4096], MIXED];
pub const IOS: [Io; 4] = [Io::Stereo, Io::StereoKey, Io::MonoKey, Io::Mono];

/// Default settings at every rate, block size and bus layout, one group per rate.
pub fn matrix(rate: f32) -> Vec<Case> {
    let mut out = Vec::new();
    for (bi, blocks) in BLOCKS.iter().enumerate() {
        for (ii, io) in IOS.iter().enumerate() {
            out.push(Case::new(rate, blocks, *io).seed((bi * 4 + ii) as u64 + 1));
        }
    }
    out
}

/// Every mode of the classic limiter, the requantiser and the listening aids.
pub fn modes() -> Vec<Case> {
    let runs: [(f32, &'static [usize], Io); 3] = [(48_000.0, MIXED, Io::StereoKey), (96_000.0, &[64], Io::Stereo), (44_100.0, &[1, 31], Io::MonoKey)];
    let mut out = Vec::new();
    for (k, (sr, blocks, io)) in runs.into_iter().enumerate() {
        let c = || Case::new(sr, blocks, io).secs(1.2).seed(100 + k as u64);
        out.push(c());
        out.push(c().level(3.0));
        out.push(c().level(3.0).with("upsample", 0.0));
        out.push(c().level(3.0).with("softClip", 24.0));
        out.push(c().level(3.0).with("softClip", -6.0).with("upsample", 0.0));
        out.push(c().with("dither", 16.0));
        out.push(c().with("dither", 8.0).with("upsample", 0.0).with("output", -6.0));
        out.push(c().with("delayL", 3.3).with("delayFineR", 7.0));
        out.push(c().with("delayR", 250.0).with("delayFineL", 100.0).level(2.0));
        out.push(c().level(2.0).with("output", -3.1).with("gainL", 2.5).with("gainR", -6.0).with("phaseL", 1.0));
        out.push(c().level(2.0).with("gainL", 12.0).with("gainR", 6.0).with("phaseR", 1.0).with("output", -12.0));
        out.push(c().level(2.0).with("link", 0.0).with("autoRelease", 0.0).with("releaseM", 50.0));
        out.push(c().level(2.0).with("link", 0.0).with("releaseA", -3.0));
        out.push(c().level(2.0).with("releaseA", 3.0).with("threshold", -6.5));
        out.push(c().level(2.0).with("noLatency", 1.0));
        out.push(c().level(2.0).with("noLatency", 1.0).with("upsample", 0.0).with("softClip", 24.0));
        out.push(c().with("threshold", 0.1));
        out.push(c().with("threshold", 0.1).with("softClip", 24.0).with("output", -120.0));
        out.push(c().with("dither.wordLength", 5.0));
        out.push(c().with("dither.wordLength", 1.0).with("dither.shaping", 7.0).with("dither.shapingDepth", 80.0));
        out.push(c().with("dither.wordLength", 7.0).with("dither.shaping", 13.0).with("dither.autoBlank", 1.0).with("dither.dcFilter", 1.0).with("dither.peakLimit", 4.0).with("dither.keepExact", 1.0));
        out.push(c().with("dither.wordLength", 6.0).with("dither.shaping", 2.0).with("dither.ditherAmount", 0.0));
        out.push(c().with("dither.dcFilter", 1.0));
        out.push(c().with("autogain", 1.0));
        out.push(c().with("delta", 1.0));
        out.push(c().with("autogain", 1.0).with("delta", 1.0).with("inputGainL", -6.0));
        out.push(c().at(0.3, Event::Param("autogain", 1.0)).at(0.6, Event::Param("delta", 1.0)).at(0.8, Event::Param("autogain", 0.0)).at(1.0, Event::Param("delta", 0.0)));
        out.push(c().at(0.2, Event::Param("inputGainL", -3.0)).at(0.4, Event::Param("inputGainR", 6.0)).at(0.7, Event::Param("inputGainL", 0.0)).at(0.9, Event::Param("inputGainR", 0.0)));
        out.push(c().with("inputGainL", 6.0).with("inputGainR", 6.0).at(0.5, Event::Param("inputGainL", 0.0)));
        out.push(c().at(0.45, Event::LoudReset).at(0.8, Event::LoudReset).with("autogain", 1.0));
        out.push(c().at(0.3, Event::LoudReset).at(0.31, Event::Param("inputGainL", 2.0)).at(0.6, Event::Param("inputGainL", 0.0)).at(0.9, Event::LoudReset));
        out.push(c().at(0.4, Event::Reset).at(0.7, Event::LoudReset).at(0.75, Event::Reset));
        out.push(c().at(0.0, Event::Watch(0, Some(0))).at(0.5, Event::Watch(1, Some(3))).with("eq.on", 1.0).with("eq.position", 1.0));
        out.push(c().with("chain0.on", 0.0));
        out.push(c().with("chain0.on", 0.0).with("eq.on", 1.0).at(0.6, Event::Param("chain0.on", 1.0)));
        out.push(c().with("upsample", 0.0).with("softClip", 24.0).with("autoRelease", 0.0).with("link", 0.0));
        out.push(c().abnormal());
        out.push(c().abnormal().level(3.0).with("autogain", 1.0).with("delta", 1.0).with("dither.wordLength", 5.0).with("dither.dcFilter", 1.0));
        out.push(c().abnormal().with("upsample", 0.0).with("dither", 12.0).with("delayL", 1.0));
        out.push(c().level(1e-30));
        out.push(c().level(0.0).with("dither.wordLength", 5.0).with("dither.autoBlank", 1.0));
        out.push(c().level(0.0).with("autogain", 1.0).with("delta", 1.0));
    }
    out
}

/// Long runs: gated integrated loudness, loudness range and the 100 ms histogram ticks.
pub fn long() -> Vec<Case> {
    vec![
        Case::new(48_000.0, &[512], Io::Stereo).secs(7.0),
        Case::new(44_100.0, MIXED, Io::StereoKey).secs(6.0).level(2.0).at(3.5, Event::LoudReset),
        Case::new(96_000.0, &[256], Io::Mono).secs(4.0).with("autogain", 1.0).at(1.7, Event::Param("inputGainL", -4.0)),
        Case::new(192_000.0, &[1024], Io::MonoKey).secs(3.5).level(0.3).abnormal(),
        Case::new(384_000.0, &[4096], Io::Stereo).secs(3.2).with("dither.wordLength", 5.0).with("autogain", 1.0).with("delta", 1.0),
    ]
}

/// Chain slots switched on and off and changed while off, so the latency every slot
/// publishes is followed through each change.
pub fn slots() -> Vec<Case> {
    use Event::{Param, Reset};
    let c = |sr: f32, blocks: &'static [usize], io: Io| Case::new(sr, blocks, io).secs(1.0).level(2.0);
    vec![
        c(48_000.0, MIXED, Io::StereoKey)
            .at(0.10, Param("deq.lookaheadOn", 1.0))
            .at(0.20, Param("deq.lookaheadMs", 7.0))
            .at(0.30, Param("peq.oversample2x", 1.0))
            .at(0.40, Param("peq.processingMode", 2.0))
            .at(0.50, Param("smart.lookahead", 8.0))
            .at(0.60, Param("smart.oversampling", 2.0))
            .at(0.70, Param("deq.b1Lookahead", 12.0))
            .at(0.80, Param("peq.oversample2x", 0.0))
            .at(0.90, Param("deq.lookaheadOn", 0.0)),
        c(48_000.0, &[64], Io::Stereo)
            .with("deq.lookaheadOn", 1.0)
            .at(0.15, Param("deq.on", 1.0))
            .at(0.30, Param("deq.lookaheadMs", 5.0))
            .at(0.45, Param("deq.on", 0.0))
            .at(0.55, Param("deq.lookaheadMs", 12.0))
            .at(0.65, Param("wall.on", 1.0))
            .at(0.75, Param("chain0.on", 0.0))
            .at(0.85, Param("wall.on", 0.0))
            .at(0.90, Reset)
            .at(0.95, Param("chain0.on", 1.0)),
        c(96_000.0, &[1, 31], Io::MonoKey)
            .with("smart.lookahead", 10.0)
            .at(0.20, Param("clear.on", 1.0))
            .at(0.40, Param("smart.lookahead", 3.0))
            .at(0.50, Param("clear.on", 0.0))
            .at(0.60, Param("smart.on", 1.0))
            .at(0.80, Param("smart.on", 0.0))
            .at(0.90, Param("smart.lookahead", 14.0)),
    ]
}

pub fn group_digest(cases: &[Case]) -> u64 {
    let all: Vec<u64> = cases.iter().map(|c| fold(&play(c))).collect();
    fold(&all)
}

/// Digests of the engine at 5334247, taken before any change.
const GOLDEN: &[(&str, u64)] = &[
    // GOLDEN-START
    ("matrix_44k1", 0x7d6d1f116ca0fe45),
    ("matrix_48k", 0x7c2f83c1e6254563),
    ("matrix_96k", 0x6165892fc5c02d10),
    ("matrix_192k", 0x02d1f26e96766a49),
    ("matrix_384k", 0xbe4dcb342926adc3),
    ("modes", 0x8a4b7721a39915f1),
    ("long", 0x1c95e3967f6aa162),
    ("slots", 0xa5544ae2f8a7eeae),
    ("nankey", 0x55d5a35230258512),
    ("hugemain", 0x6a101b6420ed48d4),
    // GOLDEN-END
];

/// The groups that guard NaN bits on macOS x86_64 too (the meter's and the output square sums'
/// pinned adds act there), recorded from the engine at 813660a in an x86_64 release build
/// (Rosetta 2), two runs with the same values.
const GOLDEN_X86: &[(&str, u64)] = &[
    ("nankey", 0x0b64cb972cee58c5),
    ("hugemain", 0x38ef7013f8be53df),
];

fn golden(name: &str) -> u64 {
    GOLDEN.iter().find(|(n, _)| *n == name).map(|(_, d)| *d).unwrap_or_else(|| panic!("no golden digest for {name}"))
}

fn check(name: &str, cases: &[Case]) {
    // The digests were taken in release builds on macOS: every group on arm64, the NaN groups on
    // x86_64. They follow the platform's libm and default NaN, so they hold there only.
    let want = if cfg!(debug_assertions) || !cfg!(target_os = "macos") {
        None
    } else if cfg!(target_arch = "aarch64") {
        Some(golden(name))
    } else if cfg!(target_arch = "x86_64") {
        GOLDEN_X86.iter().find(|(n, _)| *n == name).map(|(_, d)| *d)
    } else {
        None
    };
    let Some(want) = want else {
        eprintln!("{name}: the digests hold for release builds on macOS arm64 (every group) and x86_64 (nankey, hugemain) only");
        return;
    };
    let got = group_digest(cases);
    assert_eq!(got, want, "{name}: the engine's output or readings changed (digest {got:#018x})");
}

/// Slots whose module reads the sidechain key.
const KEYED: [&str; 8] = ["bands", "dual", "decomp", "deexp", "deq", "sup", "mband", "stems"];

/// Whether a parameter chooses what a module listens to (a key source, the sidechain switch).
fn is_key_choice(id: &str) -> bool {
    let tail = id.rsplit('.').next().unwrap_or(id);
    tail == "keySource" || tail == "sidechain" || (tail.starts_with('b') && (tail.ends_with("Source") || tail.ends_with("RelSource")))
}

/// A hostile key through every module that reads the key: the Harmonic Compressor's Sidechain
/// Listen (alone, before the limiter, with Autogain; its key filter off and on), and each other
/// keyed module alone with every key choice at its last entry (External).
pub fn nankey() -> Vec<Case> {
    let mut out = Vec::new();
    for (k, (blocks, io)) in [(MIXED, Io::StereoKey), (&[17usize][..], Io::MonoKey)].into_iter().enumerate() {
        for sc in [0.0, 1.0] {
            for (j, extra) in [&[("chain0.on", 0.0)][..], &[], &[("chain0.on", 0.0), ("autogain", 1.0)]].into_iter().enumerate() {
                let mut c = Case::new(48_000.0, blocks, io).secs(0.75).seed(300 + (k * 8 + j) as u64).hostile_key();
                c = c.with("hcomp.on", 1.0).with("hcomp.keySource", 1.0).with("hcomp.scListen", 1.0).with("hcomp.scEnabled", sc);
                for &(id, v) in extra {
                    c = c.with(id, v);
                }
                out.push(c);
            }
        }
    }
    for (k, key) in KEYED.into_iter().enumerate() {
        let on: &'static str = Box::leak(format!("{key}.on").into_boxed_str());
        let prefix = format!("{key}.");
        for (blocks, io) in [(MIXED, Io::StereoKey), (&[17usize][..], Io::MonoKey)] {
            let mut c = Case::new(44_100.0, blocks, io).secs(0.6).seed(400 + k as u64).hostile_key().with("chain0.on", 0.0).with(on, 1.0);
            for q in openlimiter::INFO.params.iter().filter(|q| q.id.starts_with(&prefix) && is_key_choice(q.id)) {
                c = c.with(q.id, q.max);
            }
            out.push(c);
        }
    }
    out
}

/// Huge finite samples in the main input through each module alone at its defaults, the default
/// chain (also after +24 dB of input gain), Autogain with Delta, and mono.
pub fn hugemain() -> Vec<Case> {
    let mut out = Vec::new();
    // every slot's on switch: "<slot>.on", the classic limiter's is "chain0.on"; not Codec
    // Preview's, whose output follows its encoder thread's pace and is not repeatable, nor the
    // limiter modes', whose gain uses the crate's own exp and log: their last bits differ from
    // the reference build's by design (owner's ruling 4)
    let slots = openlimiter::INFO.params.iter().filter(|q| q.id.ends_with(".on") && q.id.matches('.').count() == 1 && q.id != "codec.on" && q.id != "modes.on");
    for (k, q) in slots.enumerate() {
        let mut c = Case::new(48_000.0, &[256], if k.is_multiple_of(2) { Io::Stereo } else { Io::StereoKey }).secs(0.5).seed(500 + k as u64).huge();
        if q.id != "chain0.on" {
            c = c.with("chain0.on", 0.0).with(q.id, 1.0);
        }
        out.push(c);
    }
    let c = || Case::new(44_100.0, MIXED, Io::Stereo).secs(0.75).huge();
    out.push(c());
    out.push(c().with("inputLink", 0.0).with("inputGainL", 24.0).with("inputGainR", 24.0));
    out.push(c().with("autogain", 1.0).with("delta", 1.0));
    out.push(Case::new(48_000.0, &[17], Io::Mono).secs(0.5).huge());
    out
}

#[test]
fn nankey_all() {
    check("nankey", &nankey());
}

#[test]
fn hugemain_all() {
    check("hugemain", &hugemain());
}

#[test]
fn matrix_44k1() {
    check("matrix_44k1", &matrix(44_100.0));
}

#[test]
fn matrix_48k() {
    check("matrix_48k", &matrix(48_000.0));
}

#[test]
fn matrix_96k() {
    check("matrix_96k", &matrix(96_000.0));
}

#[test]
fn matrix_192k() {
    check("matrix_192k", &matrix(192_000.0));
}

#[test]
fn matrix_384k() {
    check("matrix_384k", &matrix(384_000.0));
}

#[test]
fn modes_all() {
    check("modes", &modes());
}

#[test]
fn long_runs() {
    check("long", &long());
}

#[test]
fn slot_switches() {
    check("slots", &slots());
}
