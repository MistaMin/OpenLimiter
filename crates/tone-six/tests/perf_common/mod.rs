//! Shared by `perf_bit_exact.rs` and `perf_bench.rs`: test signals made with IEEE add and
//! multiply only (the same bits on every platform), the digest of a run, the comparison with the
//! reference digests of this target, and the process counters of the speed table.
#![allow(dead_code)]

use olm_api::Module;

mod cases;
mod preset;
#[allow(unused_imports)]
pub use cases::*;
pub use preset::*;

pub const RATES: [f32; 3] = [44_100.0, 48_000.0, 96_000.0];
/// One run each at the ends of the supported range.
pub const EDGE_RATES: [f32; 2] = [22_050.0, 384_000.0];
pub const BLOCKS: [usize; 5] = [1, 32, 64, 512, 4096];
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
        self.word(v.to_bits() as u64);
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
    /// Two tones and noise with a burst eight times a second: peaks near -1 dBFS, body near -11.
    Program,
    /// The same far over full scale, with a tone near the top of the band (peaks between samples).
    Hot,
    /// The same 34 dB down.
    Quiet,
    /// Zeros of both signs.
    Silence,
    Subnormal,
    /// Program with NaN (three payloads), both infinities, -0.0, huge and subnormal values in it.
    NotFinite,
    /// Program with runs of finite samples at ±`f32::MAX` in it (they overflow inside a module).
    Huge,
    /// Program, then silence, then program again.
    Settle,
    /// A sine sweep with a few strong steady tones over it (resonances to find).
    Tones,
    /// A signalling NaN and +inf in the first three right samples, the programme after.
    Poison,
    /// The programme, then -0.0 from the middle on.
    ZeroTail,
}

/// A parabola per half period of a wrapping 32-bit phase: a tone without the maths library.
fn wave(phase: u32) -> f64 {
    let x = phase as i32 as f64 / 2_147_483_648.0;
    4.0 * x * (1.0 - x.abs())
}

fn inc(hz: f64, rate: f64) -> u32 {
    (hz / rate * 4_294_967_296.0) as u32
}

pub fn signal(kind: Sig, n: usize, rate: f64, seed: u64) -> (Vec<f32>, Vec<f32>) {
    let mut rng = Rng(seed | 1);
    let (i1, i2, i3) = (inc(55.0, rate), inc(1234.0, rate), inc((0.43 * rate).min(20_500.0), rate));
    let (i4, i5) = (inc(3150.0, rate), inc(7777.0, rate));
    let (mut p1, mut p2, mut p3, mut p4, mut p5, mut p6) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
    let period = ((rate / 8.0) as usize).max(10);
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    for i in 0..n {
        p1 = p1.wrapping_add(i1);
        p2 = p2.wrapping_add(i2);
        p3 = p3.wrapping_add(i3);
        p4 = p4.wrapping_add(i4);
        p5 = p5.wrapping_add(i5);
        // a sweep: the increment grows linearly with time
        p6 = p6.wrapping_add(inc(40.0 + 15_000.0 * i as f64 / n.max(1) as f64, rate));
        let env = if i % period < period / 10 { 1.0 } else { 0.3 };
        let (nl, nr) = (rng.next(), rng.next());
        let a = env * (0.45 * wave(p1) + 0.3 * wave(p2) + 0.15 * nl);
        let b = env * (0.45 * wave(p1) - 0.25 * wave(p2) + 0.2 * nr);
        let hi = 0.5 * wave(p3);
        let (a, b) = match kind {
            Sig::Program | Sig::NotFinite | Sig::Huge | Sig::Poison => (a, b),
            Sig::ZeroTail => {
                if i < n / 2 {
                    (a, b)
                } else {
                    (-0.0, -0.0)
                }
            }
            Sig::Hot => (2.0 * a + hi, 1.6 * b - hi),
            Sig::Quiet => (0.02 * a, 0.02 * b),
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
            Sig::Settle => {
                if (4..8).contains(&(i * 10 / n.max(1))) {
                    (0.0, 0.0)
                } else {
                    (a, b)
                }
            }
            Sig::Tones => {
                let t = 0.25 * wave(p6) + 0.3 * wave(p4) + 0.2 * wave(p5) + 0.05 * nl;
                (t + 0.2 * wave(p2), t - 0.1 * wave(p1) + 0.05 * nr)
            }
        };
        l[i] = a as f32;
        r[i] = b as f32;
    }
    if kind == Sig::NotFinite && n > 600 {
        let bad = [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -0.0,
            1.0e20,
            -3.0e38,
            f32::MIN_POSITIVE / 4.0,
            f32::from_bits(0xffc0_0000),
            f32::from_bits(0x7fa0_0001),
        ];
        for (k, i) in (0..n).step_by(397).enumerate() {
            l[i] = bad[k % bad.len()];
            r[(i + 3).min(n - 1)] = bad[(k + 4) % bad.len()];
        }
        for (k, v) in bad.iter().enumerate() {
            let at = n / 2 + 40 * k;
            for i in at..(at + 25).min(n) {
                l[i] = *v;
                if k % 2 == 0 {
                    r[i] = *v;
                }
            }
        }
    }
    if kind == Sig::Poison {
        r[0] = f32::from_bits(0x7fa3_ba5b);
        r[2] = f32::INFINITY;
    }
    if kind == Sig::Huge {
        // Six of ±MAX within 48 samples on the left, three of +MAX within 200 on the right.
        for at in (n / 7..n).step_by(n / 5 + 1) {
            for k in 0..6 {
                if let Some(v) = l.get_mut(at + 8 * k) {
                    *v = if k % 2 == 0 { f32::MAX } else { -f32::MAX };
                }
            }
            for k in 0..3 {
                if let Some(v) = r.get_mut(at + 90 * k) {
                    *v = f32::MAX;
                }
            }
        }
    }
    (l, r)
}

#[derive(Clone, Copy)]
pub enum Ev {
    Set(usize, f32),
    Reset,
    /// Calls the crate's own hook (see `preset::hook`) with this number.
    Hook(u32),
}

#[derive(Clone, Copy)]
pub enum Calls {
    Fixed(usize),
    Ragged,
}

pub struct Case {
    pub name: String,
    pub rate: f32,
    pub calls: Calls,
    pub secs: f64,
    pub sets: Vec<(usize, f32)>,
    /// (time in seconds, what happens before the first call at or after it)
    pub events: Vec<(f64, Ev)>,
    /// Before every call: parameter `.0` set to `.1` on even calls and `.2` on odd ones.
    pub alternate: Option<(usize, f32, f32)>,
    pub sig: Sig,
    /// Runs through `process_keyed` with a second signal as the key.
    pub keyed: bool,
    /// The key signal of a keyed run.
    pub key_sig: Sig,
    /// The crate's hook (see `preset::hook`) before `prepare`.
    pub setup: Option<u32>,
}

pub fn case(name: &str, rate: f32, calls: Calls, sets: &[(usize, f32)], sig: Sig) -> Case {
    Case {
        name: name.to_string(),
        rate,
        calls,
        secs: SECS,
        sets: sets.to_vec(),
        events: Vec::new(),
        alternate: None,
        sig,
        keyed: false,
        key_sig: Sig::Hot,
        setup: None,
    }
}

/// Two digests of one run: the audio (every output sample of both channels and `latency()` after
/// every call), and everything (the audio, and `meters()`, `lift_db()` and the `view()` slots the
/// crate's `view_slots` names after every call).
pub fn digest(c: &Case) -> (u64, u64) {
    let mut m = Unit::default();
    for (i, v) in &c.sets {
        m.set_param(*i, *v);
    }
    if let Some(h) = c.setup {
        hook(&mut m, h);
    }
    m.prepare(c.rate, if let Calls::Fixed(b) = c.calls { b } else { 4096 });
    let n = (c.rate as f64 * c.secs) as usize;
    let (mut l, mut r) = signal(c.sig, n, c.rate as f64, 0x51ed_270b ^ n as u64);
    let (kl, kr) = signal(c.key_sig, n, c.rate as f64, 0x0bad_5eed ^ n as u64);
    let mut audio = Fnv::start();
    let mut all = Fnv::start();
    audio.word(m.latency() as u64);
    let mut view = [0.0f32; 512];
    let slots = view_slots(c);
    let (mut pos, mut turn, mut ev) = (0, 0, 0);
    while pos < n {
        while ev < c.events.len() && (c.events[ev].0 * c.rate as f64) as usize <= pos {
            match c.events[ev].1 {
                Ev::Set(i, v) => m.set_param(i, v),
                Ev::Reset => m.reset(),
                Ev::Hook(h) => hook(&mut m, h),
            }
            ev += 1;
        }
        if let Some((i, a, b)) = c.alternate {
            m.set_param(i, if turn % 2 == 0 { a } else { b });
        }
        let len = if let Calls::Fixed(b) = c.calls { b } else { RAGGED[turn % RAGGED.len()] };
        turn += 1;
        let e = (pos + len).min(n);
        if c.keyed {
            m.process_keyed(&mut l[pos..e], &mut r[pos..e], &kl[pos..e], &kr[pos..e]);
        } else {
            m.process(&mut l[pos..e], &mut r[pos..e]);
        }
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
        all.f(m.lift_db());
        let k = m.view(&mut view);
        all.word(k as u64);
        for (i, v) in view[..k].iter().enumerate() {
            if slots.is_none_or(|s| s.contains(&i)) {
                all.f(*v);
            }
        }
        pos = e;
    }
    all.word(audio.0);
    (audio.0, all.0)
}

pub fn target() -> String {
    format!("{}-{}{}", std::env::consts::ARCH, std::env::consts::OS, PROFILE)
}

/// The digests for this target and profile. They hang on the system's maths library (filter
/// design, time constants, per-bin conversions), and the NaN bits on the build (which NaN survives
/// an operation on two is the compiler's choice), so they are kept per target and profile; a
/// target without a file runs the cases and compares nothing.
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

/// With `PERF_BIT_EXACT_RECORD` set, writes the digests of this target to `file` in
/// `tests/perf_bit_exact/` and returns true (only ever done from the build the file documents).
pub fn record(manifest_dir: &str, file: &str, text: &str) -> bool {
    if std::env::var_os("PERF_BIT_EXACT_RECORD").is_none() {
        return false;
    }
    let path = format!("{manifest_dir}/tests/perf_bit_exact/{file}");
    std::fs::write(&path, text).expect("write digests");
    println!("recorded {} lines to {path}", text.lines().count());
    true
}

/// Demands the reference digests of this target to the bit (or records them, see `record`).
pub fn check(manifest_dir: &str, text: &str) {
    if record(manifest_dir, &format!("{}.txt", target()), text) {
        return;
    }
    let got: Vec<&str> = text.lines().collect();
    let Some(reference) = REFERENCE else {
        println!("no reference digests for {}: nothing to compare ({} cases ran)", target(), got.len());
        return;
    };
    let want: Vec<&str> = reference.lines().collect();
    assert_eq!(want.len(), got.len(), "case list changed: {} reference digests, {} cases", want.len(), got.len());
    let bad: Vec<String> = want.iter().zip(&got).filter(|(w, g)| w != g).map(|(w, g)| format!("{w} != {g}")).collect();
    assert!(bad.is_empty(), "{} of {} cases differ from the reference build:\n{}", bad.len(), got.len(), bad.join("\n"));
}

/// Runs every case and checks the digests.
pub fn run_all() {
    let mut got: Vec<(String, (u64, u64))> = cases().iter().map(|c| (c.name.clone(), digest(c))).collect();
    got.extend(extra());
    check(env!("CARGO_MANIFEST_DIR"), &lines(&got));
}

// ---------------------------------------------------------------------------------------------
// Speed table
// ---------------------------------------------------------------------------------------------

/// Instructions retired and cycles of this process so far (macOS `proc_pid_rusage`, flavor
/// `RUSAGE_INFO_V4`); zeros elsewhere. Stable on a loaded machine, where wall time is not.
#[cfg(target_os = "macos")]
pub fn counters() -> (u64, u64) {
    extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    }
    // 16 bytes of UUID, then 64-bit fields; ri_instructions and ri_cycles are fields 29 and 30
    let mut buf = [0u64; 64];
    // SAFETY: the buffer is larger than `rusage_info_v4`.
    let ok = unsafe { proc_pid_rusage(std::process::id() as i32, 4, buf.as_mut_ptr()) } == 0;
    if ok {
        (buf[2 + 29], buf[2 + 30])
    } else {
        (0, 0)
    }
}
#[cfg(not(target_os = "macos"))]
pub fn counters() -> (u64, u64) {
    (0, 0)
}

/// The programme signal of the module baseline (`dsp_cost`): a bass tone, a mid tone and noise,
/// with a burst twice a second; peaks near -1 dBFS, body near -10 dBFS.
pub fn programme(sr: f32, n: usize, mut seed: u32, gain: f32) -> Vec<f32> {
    (0..n)
        .map(|i| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let t = i as f32 / sr;
            let env = if (t * 2.0).fract() < 0.1 { 1.0 } else { 0.35 };
            let tones = 0.5 * (t * 55.0 * std::f32::consts::TAU).sin() + 0.25 * (t * 1234.0 * std::f32::consts::TAU).sin();
            gain * env * (tones + 0.3 * (seed as f32 / u32::MAX as f32 - 0.5))
        })
        .collect()
}

pub struct Cost {
    /// Microseconds per block (wall time of the fastest pass).
    pub us: f64,
    /// The 99th-percentile block of the fastest pass, microseconds.
    pub p99: f64,
    /// Per stereo sample, from the pass with the fewest cycles.
    pub cycles: f64,
    pub instructions: f64,
}

/// A fresh module with `sets`, one second of warm-up, then `secs` of the programme signal at
/// `gain`, block by block; the best of three passes.
/// Microseconds of the calling thread's CPU time: a row named `bounce...` waits (sleeps) on the
/// codec's thread, which is not the audio thread's cost.
#[cfg(target_os = "macos")]
fn thread_us() -> f64 {
    extern "C" {
        fn clock_gettime_nsec_np(clock: u32) -> u64;
    }
    // SAFETY: a system call with no pointer argument; 16 is CLOCK_THREAD_CPUTIME_ID.
    unsafe { clock_gettime_nsec_np(16) as f64 / 1e3 }
}
#[cfg(not(target_os = "macos"))]
fn thread_us() -> f64 {
    f64::NAN
}

pub fn measure(row: &str, sets: &[(usize, f32)], rate: f32, block: usize, secs: f64, gain: f32) -> Cost {
    let cpu = row.starts_with("bounce");
    let n = ((rate as f64 * secs) as usize / block).max(1) * block;
    let warm = (rate as usize / block).max(1) * block;
    let src_l = programme(rate, n + warm, 0x2545_f491, gain);
    let src_r = programme(rate, n + warm, 0x1b87_3593, gain);
    let mut best = Cost { us: f64::INFINITY, p99: 0.0, cycles: f64::INFINITY, instructions: 0.0 };
    let mut times = Vec::with_capacity(n / block);
    for _ in 0..3 {
        let mut m = Unit::default();
        for (i, v) in sets {
            m.set_param(*i, *v);
        }
        m.prepare(rate, block);
        let (mut l, mut r) = (src_l.clone(), src_r.clone());
        let (wl, tl) = l.split_at_mut(warm);
        let (wr, tr) = r.split_at_mut(warm);
        let mut k = 0;
        for (a, b) in wl.chunks_mut(block).zip(wr.chunks_mut(block)) {
            between(&mut m, row, k);
            k += 1;
            m.process(a, b);
        }
        times.clear();
        let c0 = counters();
        let mut busy = 0.0;
        for (a, b) in tl.chunks_mut(block).zip(tr.chunks_mut(block)) {
            between(&mut m, row, k);
            k += 1;
            let (before, t0) = (std::time::Instant::now(), if cpu { thread_us() } else { 0.0 });
            m.process(a, b);
            let took = if cpu { thread_us() - t0 } else { before.elapsed().as_secs_f64() * 1e6 };
            times.push(took);
            busy += took;
        }
        let us = busy / (n / block) as f64;
        let c1 = counters();
        std::hint::black_box(&l);
        std::hint::black_box(&r);
        if us < best.us {
            best.us = us;
            times.sort_by(f64::total_cmp);
            best.p99 = times[(times.len() * 99 / 100).min(times.len() - 1)];
        }
        let cycles = (c1.1 - c0.1) as f64 / n as f64;
        if cycles < best.cycles {
            best.cycles = cycles;
            best.instructions = (c1.0 - c0.0) as f64 / n as f64;
        }
    }
    best
}

/// A row of the speed table: preset name, parameter writes, gain of the programme signal.
pub type Row<'a> = (&'a str, Vec<(usize, f32)>, f32);

/// The three configurations of the baseline: (name, rate, block).
pub const CONFIGS: [(&str, f32, usize); 3] = [("48k/64", 48_000.0, 64), ("48k/512", 48_000.0, 512), ("96k/512", 96_000.0, 512)];

/// Prints (and with `PERF_OUT=<file>` writes) one row per preset and configuration.
/// `PERF_ONLY=<text>` keeps the rows whose name contains it, `PERF_SECS` sets the audio length
/// per pass (default 2 s). p99 is the 99th-percentile block as a share of the block's budget.
pub fn speed_table(unit: &str, rows: &[Row]) {
    let only = std::env::var("PERF_ONLY").unwrap_or_default();
    let secs: f64 = std::env::var("PERF_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let mut text = String::from("unit | preset | config | us/block | p99 us | p99 % budget | cycles/sample | instr/sample | IPC\n");
    print!("{text}");
    for (name, sets, gain) in rows {
        if !name.contains(only.as_str()) {
            continue;
        }
        for (config, rate, block) in CONFIGS {
            let c = measure(name, sets, rate, block, secs, *gain);
            let ipc = if c.cycles > 0.0 { c.instructions / c.cycles } else { 0.0 };
            let budget = block as f64 / rate as f64 * 1e6;
            let line = format!(
                "{unit} | {name} | {config} | {:.2} | {:.2} | {:.2} | {:.1} | {:.1} | {ipc:.2}\n",
                c.us,
                c.p99,
                100.0 * c.p99 / budget,
                c.cycles,
                c.instructions
            );
            print!("{line}");
            text.push_str(&line);
        }
    }
    if let Ok(path) = std::env::var("PERF_OUT") {
        std::fs::write(path, text).expect("write table");
    }
}

/// One row of a stage table: cycles and instructions of `f` per `units` (the best of three runs
/// after one to warm up), printed and appended to `text`.
pub fn stage(text: &mut String, name: &str, units: f64, mut f: impl FnMut()) {
    f();
    let mut best = (f64::INFINITY, 0.0);
    for _ in 0..3 {
        let c0 = counters();
        f();
        let c1 = counters();
        let cycles = (c1.1 - c0.1) as f64 / units;
        if cycles < best.0 {
            best = (cycles, (c1.0 - c0.0) as f64 / units);
        }
    }
    let line = format!("{name} | {:.1} | {:.1}\n", best.0, best.1);
    print!("{line}");
    text.push_str(&line);
}

/// Ends a stage table: with `PERF_STAGES_OUT=<file>` writes it there.
pub fn stage_done(text: &str) {
    if let Ok(path) = std::env::var("PERF_STAGES_OUT") {
        std::fs::write(path, text).expect("write table");
    }
}
