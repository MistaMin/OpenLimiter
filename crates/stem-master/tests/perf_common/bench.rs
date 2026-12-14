//! The speed table. Built with `--features probe`, it splits a row's cost into the module's own
//! code and its tools' (the hosted crates) by the time the tools take in `process`.
use super::*;

/// Instructions and cycles of the calling thread (`thread_selfcounts`), if the system gives them.
#[cfg(target_os = "macos")]
pub fn thread_counts() -> Option<(u64, u64)> {
    extern "C" {
        fn thread_selfcounts(kind: i32, buf: *mut u64, size: usize) -> i32;
    }
    let mut buf = [0u64; 2];
    // SAFETY: the buffer holds the two counters asked for.
    let ok = unsafe { thread_selfcounts(1, buf.as_mut_ptr(), 16) } == 0;
    (ok && buf[1] > 0).then_some((buf[0], buf[1]))
}
#[cfg(not(target_os = "macos"))]
pub fn thread_counts() -> Option<(u64, u64)> {
    None
}

#[cfg(target_os = "macos")]
pub fn load() -> f64 {
    let mut avg = [0.0f64; 3];
    // SAFETY: room for the three averages asked for.
    let got = unsafe { libc::getloadavg(avg.as_mut_ptr(), 3) };
    if got > 0 { avg[0] } else { f64::NAN }
}
#[cfg(not(target_os = "macos"))]
pub fn load() -> f64 {
    f64::NAN
}

#[cfg(feature = "probe")]
fn tool_nanos() -> u64 {
    stem_master::probe::tool_nanos()
}
#[cfg(not(feature = "probe"))]
fn tool_nanos() -> u64 {
    0
}

/// The three configurations of the baseline: (name, rate, block).
pub const CONFIGS: [(&str, f32, usize); 3] = [("48k/64", 48_000.0, 64), ("48k/512", 48_000.0, 512), ("96k/512", 96_000.0, 512)];

pub struct Cost {
    /// Microseconds per block, wall time.
    pub us: f64,
    /// Per stereo sample, from the thread's counters.
    pub cycles: f64,
    pub instructions: f64,
    /// The share of the wall time spent in the tools (`probe`); 0 without the feature.
    pub tools: f64,
}

/// A module of `row` at `rate`/`block`, its timeline analysed for `secs`, played in real-time
/// mode from position 0, five passes after one to warm up; the pass with the fewest cycles counts.
pub fn measure(stems: Stems, sets: &[(&'static str, f32)], rate: f32, block: usize, secs: f64) -> Cost {
    let mut c = case("bench", rate, Calls::Fixed(block), stems, sets);
    c.offline = false;
    let n = ((rate as f64 * secs) as usize / block).max(1) * block;
    c.secs = n as f64 / rate as f64;
    let (mut m, _) = ready(&c, n);
    let (src_l, src_r) = signal(Sig::Program, n.div_ceil(PAGE) * PAGE, rate as f64, 0x51ed_270b);
    let mut best = Cost { us: f64::INFINITY, cycles: f64::INFINITY, instructions: 0.0, tools: 0.0 };
    for pass in 0..6 {
        let (mut l, mut r) = (src_l[..n].to_vec(), src_r[..n].to_vec());
        let (k0, t0, w0) = (thread_counts(), tool_nanos(), Instant::now());
        for (k, (a, b)) in l.chunks_mut(block).zip(r.chunks_mut(block)).enumerate() {
            m.set_transport(true, (k * block) as i64);
            m.process(a, b);
        }
        let (k1, t1, wall) = (thread_counts(), tool_nanos(), w0.elapsed().as_nanos() as f64);
        std::hint::black_box((&l, &r));
        if pass == 0 {
            continue;
        }
        let (cycles, instructions) = match (k0, k1) {
            (Some(a), Some(b)) => ((b.1 - a.1) as f64 / n as f64, (b.0 - a.0) as f64 / n as f64),
            _ => (f64::NAN, f64::NAN),
        };
        if cycles < best.cycles || best.cycles.is_nan() {
            best = Cost { us: wall / 1e3 / (n / block) as f64, cycles, instructions, tools: (t1 - t0) as f64 / wall };
        }
    }
    best
}

/// Prints (and with `PERF_OUT=<file>` writes) one line per row and configuration: the whole
/// module, and with `--features probe` its own code (the whole less the tools' share).
/// `PERF_ONLY=<text>` keeps the rows whose name contains it, `PERF_SECS` sets the audio length
/// per pass (default 2 s).
pub fn speed_table() {
    let only = std::env::var("PERF_ONLY").unwrap_or_default();
    let secs: f64 = std::env::var("PERF_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let mut text = format!("load {:.1}\nrow | config | us/block | cycles/sample | instr/sample | tools % | own cycles/sample | own us/block\n", load());
    print!("{text}");
    for (name, stems, sets) in rows() {
        if !name.contains(only.as_str()) {
            continue;
        }
        for (config, rate, block) in CONFIGS {
            let c = measure(stems, &sets, rate, block, secs);
            let own = 1.0 - c.tools;
            let line = format!("{name} | {config} | {:.2} | {:.1} | {:.1} | {:.1} | {:.1} | {:.2}\n", c.us, c.cycles, c.instructions, 100.0 * c.tools, c.cycles * own, c.us * own);
            print!("{line}");
            text.push_str(&line);
        }
    }
    text.push_str(&format!("load {:.1}\n", load()));
    if let Ok(path) = std::env::var("PERF_OUT") {
        std::fs::write(path, text).expect("write table");
    }
}
