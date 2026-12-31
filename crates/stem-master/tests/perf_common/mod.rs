//! Shared by `perf_bit_exact.rs` and `perf_bench.rs`: test signals made with IEEE add and
//! multiply only, the digest of a run, the comparison with the reference digests of this target
//! and profile, the speed table and a sampler that splits the module's own cost from its tools'.
#![allow(dead_code, clippy::type_complexity)]

use olm_api::Module;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use stem_master::*;

mod cases;
mod bench;
pub use cases::*;
#[allow(unused_imports)]
pub use bench::*;

pub const PAGE: usize = 4096;
/// Call lengths of a ragged run, repeated.
pub const RAGGED: [usize; 12] = [1, 7, 64, 33, 512, 2, 129, 31, 1000, 5, 4096, 257];

/// FNV-1a, 64 bit, over the little-endian bytes of each word.
pub struct Fnv(pub u64);

impl Fnv {
    pub fn start() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    pub fn word(&mut self, w: u64) {
        for i in 0..8 {
            self.0 ^= (w >> (8 * i)) & 0xff;
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    /// The raw bits: a NaN counts with its sign and payload.
    pub fn f(&mut self, v: f32) {
        self.word(u64::from(v.to_bits()));
    }
}

pub struct Rng(pub u64);

impl Rng {
    pub fn bits(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// Uniform in -1 .. 1.
    pub fn next(&mut self) -> f64 {
        (self.bits() >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sig {
    /// A bass tone, a mid tone and noise with a burst eight times a second.
    Program,
    /// Zeros of both signs.
    Silence,
    Subnormal,
    /// Program with NaNs of both signs, quiet and signalling with random payloads, both
    /// infinities, -0.0, huge and subnormal values in it.
    NotFinite,
    /// Program with runs of finite samples up to ±`f32::MAX` in it.
    Huge,
    /// Program 12 dB down and inverted on the right (other audio than the stems were made of).
    Other,
    /// Program scaled to near ±`f32::MAX` (clamped there): every sample huge.
    Loud,
    /// Program scaled into the subnormal range.
    Tiny,
}

/// A parabola per half period of a wrapping 32-bit phase: a tone without the maths library.
fn wave(phase: u32) -> f64 {
    let x = phase as i32 as f64 / 2_147_483_648.0;
    4.0 * x * (1.0 - x.abs())
}

fn inc(hz: f64, rate: f64) -> u32 {
    (hz / rate * 4_294_967_296.0) as u32
}

/// A NaN with this sign, quiet or signalling, and a random payload.
pub fn nan(rng: &mut Rng) -> f32 {
    let b = rng.bits();
    let sign = ((b & 1) as u32) << 31;
    let quiet = if b & 2 != 0 { 0x0040_0000 } else { 0 };
    let payload = ((b >> 8) as u32 & 0x003f_ffff) | 1;
    f32::from_bits(sign | 0x7f80_0000 | quiet | payload)
}

pub fn signal(kind: Sig, n: usize, rate: f64, seed: u64) -> (Vec<f32>, Vec<f32>) {
    let mut rng = Rng(seed | 1);
    let (i1, i2, i3) = (inc(55.0, rate), inc(1234.0, rate), inc(5321.0, rate));
    let (mut p1, mut p2, mut p3) = (0u32, 0u32, 0u32);
    let period = ((rate / 8.0) as usize).max(10);
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    for i in 0..n {
        p1 = p1.wrapping_add(i1);
        p2 = p2.wrapping_add(i2);
        p3 = p3.wrapping_add(i3);
        let env = if i % period < period / 10 { 1.0 } else { 0.3 };
        let (nl, nr) = (rng.next(), rng.next());
        let a = env * (0.45 * wave(p1) + 0.3 * wave(p2) + 0.1 * wave(p3) + 0.15 * nl);
        let b = env * (0.45 * wave(p1) - 0.25 * wave(p2) + 0.2 * nr);
        let (a, b) = match kind {
            Sig::Program | Sig::NotFinite | Sig::Huge => (a, b),
            Sig::Loud => ((a * 3.0e38).clamp(-f32::MAX as f64, f32::MAX as f64), (b * 3.0e38).clamp(-f32::MAX as f64, f32::MAX as f64)),
            Sig::Tiny => (a * 1.0e-39, b * 1.0e-39),
            Sig::Other => (0.25 * a, -0.25 * b),
            Sig::Silence => {
                if (i / 97) % 3 == 1 {
                    (-0.0, 0.0)
                } else {
                    (0.0, -0.0)
                }
            }
            Sig::Subnormal => {
                let s = if i % 3 == 0 { 1.0e-41 } else { -3.0e-39 };
                (s, -0.5 * s)
            }
        };
        l[i] = a as f32;
        r[i] = b as f32;
    }
    spoil(kind, &mut l, &mut r, seed);
    (l, r)
}

/// Puts the hostile values of `kind` into a signal.
pub fn spoil(kind: Sig, l: &mut [f32], r: &mut [f32], seed: u64) {
    let n = l.len().min(r.len());
    let mut rng = Rng(seed ^ 0x5bd1_e995 | 1);
    if kind == Sig::NotFinite && n > 600 {
        let fixed = [f32::INFINITY, f32::NEG_INFINITY, -0.0, 1.0e20, -3.0e38, f32::MIN_POSITIVE / 4.0, -1.0e-42];
        for (k, i) in (0..n).step_by(397).enumerate() {
            l[i] = if k % 3 == 0 { nan(&mut rng) } else { fixed[k % fixed.len()] };
            r[(i + 3).min(n - 1)] = if k % 2 == 0 { nan(&mut rng) } else { fixed[(k + 4) % fixed.len()] };
        }
        for k in 0..9 {
            let at = n / 2 + 40 * k;
            for i in at..(at + 25).min(n) {
                let v = if k % 3 == 2 { fixed[k % fixed.len()] } else { nan(&mut rng) };
                l[i] = v;
                if k % 2 == 0 {
                    r[i] = v;
                }
            }
        }
    }
    if kind == Sig::Huge && n > 10 {
        for at in (n / 7..n).step_by(n / 5 + 1) {
            for k in 0..6 {
                if let Some(v) = l.get_mut(at + 8 * k) {
                    *v = if k % 2 == 0 { f32::MAX } else { -f32::MAX * 0.75 };
                }
            }
            for k in 0..3 {
                if let Some(v) = r.get_mut(at + 90 * k) {
                    *v = f32::MAX;
                }
            }
        }
    }
}

/// The hostile values of `kind` in every third or fourth sample of a short stretch.
pub fn spoil_dense(kind: Sig, l: &mut [f32], r: &mut [f32], seed: u64) {
    let mut rng = Rng(seed | 1);
    let fixed = [f32::INFINITY, f32::NEG_INFINITY, -0.0, 1.0e-42];
    for i in 0..l.len().min(r.len()) {
        match kind {
            Sig::NotFinite if i % 3 == 0 => (l[i], r[i]) = (nan(&mut rng), fixed[(i / 3) % fixed.len()]),
            Sig::NotFinite if i % 3 == 1 => r[i] = nan(&mut rng),
            Sig::Huge if i % 4 == 0 => (l[i], r[i]) = (f32::MAX, -f32::MAX * 0.5),
            Sig::Huge if i % 4 == 2 => l[i] = -3.0e38,
            _ => {}
        }
    }
}

/// A hostile key: program with NaNs of both signs and random payloads, infinities, denormals and
/// ±MAX in it, the more of them the later.
pub fn hostile_key(n: usize, rate: f64, seed: u64) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = signal(Sig::Program, n, rate, seed);
    let mut rng = Rng(seed | 3);
    let fixed = [f32::INFINITY, f32::NEG_INFINITY, f32::MAX, -f32::MAX, 1.0e-40, -1.0e-45, -0.0];
    for i in 0..n {
        let b = rng.bits();
        if b.is_multiple_of(53) {
            l[i] = if b & 0x100 != 0 { nan(&mut rng) } else { fixed[(b >> 9) as usize % fixed.len()] };
        }
        if (b >> 20).is_multiple_of(61) {
            r[i] = if b & 0x200 != 0 { nan(&mut rng) } else { fixed[(b >> 12) as usize % fixed.len()] };
        }
    }
    (l, r)
}

#[derive(Clone, Copy, Debug)]
pub enum Ev {
    /// A parameter by id.
    Set(&'static str, f32),
    Reset,
    /// The host jumps to this timeline position.
    Seek(i64),
    /// The host stops for so many calls (silence, transport stopped), then plays on.
    Stop(usize),
    ZeroLatency(bool),
    /// `prepare` again at this rate and maximum block.
    Prepare(f32, usize),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Calls {
    Fixed(usize),
    Ragged,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stems {
    /// No model: the stems are silent, the tools run on zeros.
    None,
    /// The toy model analysed the signal before the run.
    Analysed,
    /// Analysed by another object and read back from disk: lent pages with their proof.
    Lent,
}

#[derive(Clone, Debug)]
pub struct Case {
    pub name: String,
    pub rate: f32,
    pub max_block: usize,
    pub calls: Calls,
    pub secs: f64,
    pub stems: Stems,
    /// Parameter writes by id before `prepare`.
    pub sets: Vec<(&'static str, f32)>,
    /// (time in seconds from the start of the run, what happens before the call that starts there)
    pub events: Vec<(f64, Ev)>,
    /// What plays: the analysed program or a hostile variant of it.
    pub sig: Sig,
    /// Runs through `process_keyed` with the plugin's sidechain: a program or a hostile key.
    pub key: Option<bool>,
    /// The timeline position of the first sample (negative: pre-roll).
    pub start: i64,
    pub offline: bool,
    /// The audio the stems are made of, which the timeline plays: the program, or a hostile
    /// variant of it, so that the stems are hostile too.
    pub song: Sig,
    /// The audio calls run with flush-to-zero and denormals-are-zero on, as every format entry
    /// of the SDK runs them.
    pub ftz: bool,
}

pub fn case(name: &str, rate: f32, calls: Calls, stems: Stems, sets: &[(&'static str, f32)]) -> Case {
    Case {
        name: name.to_string(),
        rate,
        max_block: if let Calls::Fixed(b) = calls { b } else { 4096 },
        calls,
        secs: 0.25,
        stems,
        sets: sets.to_vec(),
        events: Vec::new(),
        sig: Sig::Program,
        key: None,
        start: 0,
        offline: true,
        song: Sig::Program,
        ftz: false,
    }
}

/// Flush-to-zero and denormals-are-zero on or off for this thread (the module's own threads are
/// not the audio thread's and keep theirs).
#[allow(unsafe_code)]
pub fn ftz(on: bool) {
    #[cfg(target_arch = "aarch64")]
    {
        let mut v: u64;
        // SAFETY: reads and writes this thread's floating-point control register only.
        unsafe { std::arch::asm!("mrs {}, fpcr", out(reg) v) };
        v = if on { v | 1 << 24 } else { v & !(1 << 24) };
        // SAFETY: as above.
        unsafe { std::arch::asm!("msr fpcr, {}", in(reg) v) };
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut s: u32 = 0;
        // SAFETY: stores and loads this thread's MXCSR through a local.
        unsafe { std::arch::asm!("stmxcsr [{}]", in(reg) &mut s) };
        s = if on { s | 0x8040 } else { s & !0x8040 };
        // SAFETY: as above.
        unsafe { std::arch::asm!("ldmxcsr [{}]", in(reg) &s) };
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    let _ = on;
}

/// The rate the module works at for a rate given to `prepare`.
pub fn eff(rate: f32) -> f32 {
    if rate.is_finite() && rate > 0.0 { rate.clamp(8_000.0, 768_000.0) } else { 48_000.0 }
}

pub fn model() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../stems/tests/fixtures/toy_demucs.onnx")
}

pub fn index(m: &dyn Module, id: &str) -> usize {
    m.params().iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"))
}

fn view(m: &StemMaster) -> [f32; VIEW_LEN] {
    let mut out = [0.0; VIEW_LEN];
    m.view(&mut out);
    out
}

fn idle_calls(m: &mut StemMaster, count: usize, pause: Duration) {
    for _ in 0..count {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(pause);
    }
}

/// Blocks with the host stopped until the analysis is done and `pages` pages hold stems.
fn wait_ready(m: &mut StemMaster, rate: f32, pages: usize) {
    let begun = Instant::now();
    let want = (pages * PAGE) as f32 / rate;
    loop {
        idle_calls(m, 1, Duration::from_millis(1));
        let v = view(m);
        if v[VIEW_STATE] == STATE_READY as f32 && (v[VIEW_READY_S] - want).abs() < 1e-3 {
            return;
        }
        assert!(begun.elapsed() < Duration::from_secs(60), "analysis did not finish: view {v:?}, want {want} s");
    }
}

/// Takes in every tool that is switched on and not made yet, with calls of no samples: the
/// worker makes it, and the audio state is left as it is, so the run does not depend on how fast
/// the worker is (an offline render waits for it too, but gives up on a worker that seems hung).
fn made(m: &mut StemMaster) {
    let begun = Instant::now();
    let waiting = |m: &StemMaster| (0..).map_while(|t| m.tool_on(t).map(|i| (t, i))).any(|(t, i)| m.param(i) >= 0.5 && !m.tool_state(t).0);
    while waiting(m) {
        m.process(&mut [], &mut []);
        assert!(begun.elapsed() < Duration::from_secs(60), "a tool was not made");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// How far past the run a seek may take the timeline: so far it is analysed as well.
fn seek_room(c: &Case) -> usize {
    c.events.iter().filter_map(|(_, e)| if let Ev::Seek(to) = e { usize::try_from(*to).ok() } else { None }).max().map_or(0, |to| to + 4096)
}

/// A folder of its own for one run of a lent case, under the build's scratch folder.
fn scratch(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("perf-stem-{name}-{}-{nanos}", std::process::id()))
}

/// A module as the case has it, ready to play its run: parameters, model, `prepare`, stems in
/// place and every tool settled. Returns the module, the clean program it analysed and the
/// folder to remove afterwards (lent cases).
pub fn ready(c: &Case, n: usize) -> (StemMaster, Option<PathBuf>) {
    let rate = eff(c.rate);
    let pages = (c.start.max(0) as usize + n + seek_room(c)).div_ceil(PAGE);
    let total = pages * PAGE;
    let (pl, pr) = signal(c.song, total, rate as f64, 0x51ed_270b);
    let mut home = None;
    let mut identifier = None;
    if c.stems == Stems::Lent {
        let dir = scratch(&c.name.replace('/', "-"));
        let mut first = StemMaster::default();
        first.set_place(Place { home: Some(dir.clone()), ..Place::default() });
        first.set_model(&model());
        first.prepare(c.rate, 512);
        first.set_offline(true);
        assert!(first.supply(0, &pl, &pr));
        wait_ready(&mut first, rate, pages);
        identifier = first.place().identifier;
        let begun = Instant::now();
        let listed = |dir: &Path| std::fs::read_dir(dir).map(|r| r.flatten().any(|e| e.path().to_string_lossy().ends_with(".list"))).unwrap_or(false);
        while !listed(&dir) {
            idle_calls(&mut first, 1, Duration::from_millis(2));
            assert!(begun.elapsed() < Duration::from_secs(20), "no list was written");
        }
        drop(first);
        home = Some(dir);
    }
    let mut m = StemMaster::default();
    if let Some(dir) = &home {
        m.set_place(Place { home: Some(dir.clone()), identifier, ..Place::default() });
    }
    for (id, v) in &c.sets {
        let i = index(&m, id);
        m.set_param(i, *v);
    }
    if c.stems != Stems::None {
        m.set_model(&model());
    }
    m.prepare(c.rate, c.max_block);
    m.set_offline(c.offline);
    if c.stems == Stems::Analysed {
        assert!(m.supply(0, &pl, &pr));
        wait_ready(&mut m, rate, pages);
    }
    // The linear-phase EQ designs its kernels on a thread of its own: it is given the time.
    if c.sets.iter().any(|(id, v)| *id == "peqOn" && *v >= 0.5) || c.events.iter().any(|(_, e)| matches!(e, Ev::Set("peqOn", _))) {
        idle_calls(&mut m, 600, Duration::from_millis(2));
    }
    m.reset();
    (m, home)
}

/// Two digests of one run: the audio (every output sample of both channels and `latency()`
/// after every call), and everything (the audio, `meters()` and the `view()` slots that come
/// from the audio thread alone: Active and Sidechain; the others report the worker's progress
/// and are not the audio's).
pub fn digest(c: &Case) -> (u64, u64) {
    let n = (eff(c.rate) as f64 * c.secs) as usize;
    let c0 = eff(c.rate) as f64;
    let (mut m, home) = ready(c, n);
    let seed = 0x51ed_270b;
    let pages = (c.start.max(0) as usize + n + seek_room(c)).div_ceil(PAGE);
    let (pl, pr) = signal(c.song, pages * PAGE, c0, seed);
    // The song plays as the timeline has it, from the start and after every seek (before 0, the
    // song's end: nothing is captured there).
    let song = matches!(c.sig, Sig::Program | Sig::NotFinite | Sig::Huge);
    let (mut l, mut r) = if song { (vec![0.0; n], vec![0.0; n]) } else { signal(c.sig, n, c0, seed) };
    // With stems, captured audio other than the analysed one has the worker drop its page, at a
    // time the run does not fix: the hostile values go into the last call alone.
    let (mut last, mut p, mut t) = (0, 0, 0);
    while p < n {
        last = p;
        p += if let Calls::Fixed(b) = c.calls { b } else { RAGGED[t % RAGGED.len()] };
        t += 1;
    }
    let play_from = |l: &mut [f32], r: &mut [f32], from: usize, at: i64| {
        if song {
            for (i, (a, b)) in l[from..].iter_mut().zip(&mut r[from..]).enumerate() {
                let p = (at + i as i64).rem_euclid(pl.len() as i64) as usize;
                (*a, *b) = (pl[p], pr[p]);
            }
        }
        if c.stems == Stems::None {
            spoil(c.sig, &mut l[from..], &mut r[from..], seed ^ 0x77);
        } else if last >= from {
            spoil_dense(c.sig, &mut l[last..], &mut r[last..], seed ^ 0x77);
        }
    };
    play_from(&mut l, &mut r, 0, c.start);
    let (kl, kr) = match c.key {
        Some(true) => hostile_key(n, c0, 0x0bad_5eed),
        _ => signal(Sig::Program, n, c0, 0x0bad_5eed),
    };
    let mut audio = Fnv::start();
    let mut all = Fnv::start();
    audio.word(m.latency() as u64);
    ftz(c.ftz);
    let (mut pos, mut turn, mut ev) = (0usize, 0usize, 0usize);
    let mut at = c.start;
    let mut rate = eff(c.rate);
    while pos < n {
        while ev < c.events.len() && (c.events[ev].0 * c0) as usize <= pos {
            match c.events[ev].1 {
                Ev::Set(id, v) => {
                    let i = index(&m, id);
                    m.set_param(i, v);
                }
                Ev::Reset => m.reset(),
                Ev::Seek(to) => {
                    at = to;
                    play_from(&mut l, &mut r, pos, to);
                }
                Ev::Stop(calls) => {
                    for _ in 0..calls {
                        m.set_transport(false, at);
                        let (mut a, mut b) = (vec![0.0f32; 64], vec![0.0f32; 64]);
                        m.process(&mut a, &mut b);
                        for v in a.iter().chain(&b) {
                            audio.f(*v);
                        }
                    }
                }
                Ev::ZeroLatency(on) => m.set_zero_latency(on),
                Ev::Prepare(new_rate, block) => {
                    rate = new_rate;
                    m.prepare(new_rate, block);
                }
            }
            made(&mut m);
            audio.word(m.latency() as u64);
            ev += 1;
        }
        let len = if let Calls::Fixed(b) = c.calls { b } else { RAGGED[turn % RAGGED.len()] };
        turn += 1;
        let e = (pos + len).min(n);
        m.set_transport(true, at);
        if c.key.is_some() {
            m.process_keyed(&mut l[pos..e], &mut r[pos..e], &kl[pos..e], &kr[pos..e]);
        } else {
            m.process(&mut l[pos..e], &mut r[pos..e]);
        }
        at += (e - pos) as i64;
        for i in pos..e {
            audio.f(l[i]);
            audio.f(r[i]);
        }
        audio.word(m.latency() as u64);
        let mt = m.meters();
        all.f(mt.reduction_db);
        for v in mt.band_reduction_db {
            all.f(v);
        }
        let v = view(&m);
        all.f(v[VIEW_ACTIVE]);
        all.f(v[VIEW_SIDECHAIN]);
        pos = e;
    }
    ftz(false);
    let _ = rate;
    if let Ok(dir) = std::env::var("PERF_DUMP") {
        let bytes: Vec<u8> = l.iter().chain(&r).flat_map(|v| v.to_bits().to_le_bytes()).collect();
        std::fs::write(format!("{dir}/{}-{}.bin", c.name, std::process::id()), bytes).expect("dump");
    }
    drop(m);
    if let Some(dir) = home {
        let _ = std::fs::remove_dir_all(dir);
    }
    all.word(audio.0);
    (audio.0, all.0)
}

/// A parameter value as the review's huge-audio run draws it: in range, at an end, past an
/// end, NaN or infinite.
fn huge_value(rng: &mut Rng, min: f32, max: f32) -> f32 {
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

/// Seeds of the review's end-to-end run (`huge_audio`) where the x86_64 build gave other NaN
/// signs than 813660a's when the stems' sum was not pinned (review F1).
pub const HUGE_SEEDS: [u64; 3] = [9, 36, 80];

/// The review's end-to-end run, public API only: finite audio with peaks near `f32::MAX` (or
/// all of it scaled up there) is analysed by the model and played with the Suppressor and
/// Dynamics Restore on, the sidechain a clean program. Where their stems are both NaN, the
/// order of the final sum picks the NaN. Digested as `digest` does.
pub fn huge_audio(seed: u64) -> (u64, u64) {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let (rate, pages) = (48_000.0f32, 8usize);
    let n = pages * PAGE;
    let (mut l, mut r) = signal(Sig::Program, n, 48_000.0, seed);
    let every = [0u64, 0, 97, 701][(rng.bits() % 4) as usize];
    let big = [3.0e37f32, 1.0e38, 3.0e38, f32::MAX][(rng.bits() % 4) as usize];
    for v in l.iter_mut().chain(r.iter_mut()) {
        let h = rng.bits();
        if every == 0 {
            *v = (*v * big).clamp(-f32::MAX, f32::MAX);
        } else if h.is_multiple_of(every) {
            *v = if h & (1 << 40) == 0 { big } else { -big };
        }
    }
    let mut m = StemMaster::default();
    let table = m.params();
    let at = |id: &str| table.iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
    for id in ["suppOn", "drumRestoreOn"] {
        m.set_param(at(id), 1.0);
    }
    for (i, d) in table.iter().enumerate() {
        if (d.id.starts_with("supp") || d.id.starts_with("drumRestore")) && !d.id.ends_with("On") && !d.id.ends_with("Key") && rng.bits().is_multiple_of(3) {
            m.set_param(i, huge_value(&mut rng, d.min, d.max));
        }
    }
    m.set_param(at("suppStem"), (rng.bits() % 2) as f32);
    m.set_model(&model());
    m.prepare(rate, 512);
    m.set_offline(true);
    assert!(m.supply(0, &l, &r));
    wait_ready(&mut m, rate, pages);
    m.reset();
    let (mut audio, mut all) = (Fnv::start(), Fnv::start());
    let (kl, kr) = signal(Sig::Program, n, 48_000.0, 0x0bad_5eed);
    for (k, ((x, y), (kx, ky))) in l.chunks_mut(512).zip(r.chunks_mut(512)).zip(kl.chunks(512).zip(kr.chunks(512))).enumerate() {
        m.set_transport(true, (k * 512) as i64);
        m.process_keyed(x, y, kx, ky);
        for (a, b) in x.iter().zip(y.iter()) {
            audio.f(*a);
            audio.f(*b);
        }
        audio.word(m.latency() as u64);
        let mt = m.meters();
        all.f(mt.reduction_db);
        for v in mt.band_reduction_db {
            all.f(v);
        }
        let v = view(&m);
        all.f(v[VIEW_ACTIVE]);
        all.f(v[VIEW_SIDECHAIN]);
    }
    all.word(audio.0);
    (audio.0, all.0)
}

pub const PROFILE: &str = if cfg!(debug_assertions) { "-debug" } else { "" };

pub fn target() -> String {
    format!("{}-{}{}", std::env::consts::ARCH, std::env::consts::OS, PROFILE)
}

/// The digests for this target and profile: the tools' filter designs and time constants hang
/// on the system's maths library, and the NaN bits on the build, so they are kept per target and
/// profile; a target without a file runs the cases and compares nothing.
#[cfg(all(target_arch = "aarch64", target_os = "macos", not(debug_assertions)))]
pub const REFERENCE: Option<&str> = Some(include_str!("../perf_bit_exact/aarch64-macos.txt"));
#[cfg(all(target_arch = "aarch64", target_os = "macos", debug_assertions))]
pub const REFERENCE: Option<&str> = Some(include_str!("../perf_bit_exact/aarch64-macos-debug.txt"));
#[cfg(all(target_arch = "x86_64", target_os = "macos", not(debug_assertions)))]
pub const REFERENCE: Option<&str> = Some(include_str!("../perf_bit_exact/x86_64-macos.txt"));
#[cfg(all(target_arch = "x86_64", target_os = "macos", debug_assertions))]
pub const REFERENCE: Option<&str> = Some(include_str!("../perf_bit_exact/x86_64-macos-debug.txt"));
#[cfg(not(any(all(target_arch = "aarch64", target_os = "macos"), all(target_arch = "x86_64", target_os = "macos"))))]
pub const REFERENCE: Option<&str> = None;

/// One line per case: `name audio all`, digests in hexadecimal.
pub fn lines(got: &[(String, (u64, u64))]) -> String {
    got.iter().map(|(n, (a, b))| format!("{n} {a:016x} {b:016x}\n")).collect()
}

/// With `PERF_BIT_EXACT_RECORD` set, writes the digests of this target to
/// `tests/perf_bit_exact/<target>.txt` and returns true (only ever done from the build the file
/// documents). With `PERF_BIT_EXACT_OUT=<file>`, writes them there as well.
pub fn record(text: &str) -> bool {
    if let Ok(path) = std::env::var("PERF_BIT_EXACT_OUT") {
        std::fs::write(path, text).expect("write digests");
    }
    if std::env::var_os("PERF_BIT_EXACT_RECORD").is_none() {
        return false;
    }
    let path = format!("{}/tests/perf_bit_exact/{}.txt", env!("CARGO_MANIFEST_DIR"), target());
    std::fs::write(&path, text).expect("write digests");
    println!("recorded {} lines to {path}", text.lines().count());
    true
}

/// Demands the reference digests of this target to the bit (or records them, see `record`).
pub fn check(text: &str) {
    if record(text) {
        return;
    }
    let got: Vec<&str> = text.lines().collect();
    let Some(reference) = REFERENCE.filter(|r| !r.is_empty()) else {
        println!("no reference digests for {}: nothing to compare ({} cases ran)", target(), got.len());
        return;
    };
    let want: Vec<&str> = reference.lines().collect();
    assert_eq!(want.len(), got.len(), "case list changed: {} reference digests, {} cases", want.len(), got.len());
    let bad: Vec<String> = want.iter().zip(&got).filter(|(w, g)| w != g).map(|(w, g)| format!("{w} != {g}")).collect();
    assert!(bad.is_empty(), "{} of {} cases differ from the reference build:\n{}", bad.len(), got.len(), bad.join("\n"));
}

/// Runs every case (those whose name contains `PERF_ONLY`, when set) and checks the digests.
pub fn run_all() {
    let only = std::env::var("PERF_ONLY").ok();
    let mut got: Vec<(String, (u64, u64))> = cases().iter().filter(|c| only.as_deref().is_none_or(|o| c.name.contains(o))).map(|c| (c.name.clone(), digest(c))).collect();
    for seed in HUGE_SEEDS {
        let name = format!("huge-audio-{seed}");
        if only.as_deref().is_none_or(|o| name.contains(o)) {
            got.push((name, huge_audio(seed)));
        }
    }
    if only.is_some() {
        print!("{}", lines(&got));
        return;
    }
    check(&lines(&got));
}
