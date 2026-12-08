//! Parameter counts, latency, memory and cost of the tools on the stems, for `REPORT.md`.
//! `cargo run --release --example budget` measures the tools one by one. With an argument:
//! a tool name (clipper, shaper, overtones, deq, peq, suppressor, wall) or `all` lists that tool's
//! parameters; `ids` lists the module's parameter ids in order (`tests/fixtures/parameters.txt`);
//! `memory [minutes]` measures what one instance of the module holds at 48 kHz, with its tools
//! off, each tool on alone and all of them on; `switch [rate]` measures how long a tool takes from
//! its switch to its chain while the host plays in real time (the figures `LATENCY_SETTLE_WALL_MS`
//! is derived from).
use olm_api::Module;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size(), Relaxed);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn noise(n: usize, seed: u32) -> Vec<f32> {
    let mut s = seed;
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((s >> 8) as f32 / 8_388_608.0 - 1.0) * 0.25
        })
        .collect()
}

fn set(module: &mut dyn Module, id: &str, value: f32) {
    let index = module.params().iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
    module.set_param(index, value);
}

/// ns per stereo frame, best of 5, 512-sample blocks.
fn cost(module: &mut dyn Module, rate: f32) -> f64 {
    const BLOCK: usize = 512;
    module.prepare(rate, BLOCK);
    let (l0, r0) = (noise(BLOCK * 96, 1), noise(BLOCK * 96, 2));
    // Tools that design filters on a worker of their own get wall-clock time to settle.
    for _ in 0..80 {
        let (mut l, mut r) = (l0[..BLOCK].to_vec(), r0[..BLOCK].to_vec());
        module.process(&mut l, &mut r);
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    let mut best = f64::MAX;
    for _ in 0..5 {
        let (mut l, mut r) = (l0.clone(), r0.clone());
        let t = Instant::now();
        for (l, r) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)) {
            module.process(l, r);
        }
        best = best.min(t.elapsed().as_secs_f64() * 1e9 / l0.len() as f64);
    }
    best
}

type Make = fn() -> Box<dyn Module>;

fn row(name: &str, make: Make, settings: &[(&str, f32)]) {
    let before = LIVE.load(Relaxed);
    let mut module = make();
    for (id, value) in settings {
        set(module.as_mut(), id, *value);
    }
    let ns = cost(module.as_mut(), 48_000.0);
    let bytes = LIVE.load(Relaxed).saturating_sub(before);
    let l48 = module.latency();
    // A second instance, to tell what an instance holds from tables the process holds once.
    let before = LIVE.load(Relaxed);
    let mut second = make();
    for (id, value) in settings {
        set(second.as_mut(), id, *value);
    }
    second.prepare(48_000.0, 512);
    let next = LIVE.load(Relaxed).saturating_sub(before);
    drop(second);
    module.prepare(96_000.0, 512);
    let l96 = module.latency();
    println!("{name:44} {:5} {:7.1} ns  latency {l48:6} / {l96:6}  {:7.1} kB  {:7.1} kB", module.params().len(), ns, bytes as f64 / 1024.0, next as f64 / 1024.0);
}

/// What one instance of the module holds at 48 kHz: prepared and never processed (its slot is
/// off), processed with nothing captured, and with a song of `minutes` captured and analysed
/// (the toy model: the stems take the room real ones would).
fn memory(minutes: f64) {
    use stem_master::{StemMaster, STATE_READY, VIEW_LEN, VIEW_READY_S, VIEW_STATE};
    const BLOCK: usize = 512;
    let mb = |bytes: usize| bytes as f64 / (1024.0 * 1024.0);
    let before = LIVE.load(Relaxed);
    let held = || LIVE.load(Relaxed).saturating_sub(before);
    let mut m = StemMaster::default();
    let made = held();
    m.set_model(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../stems/tests/fixtures/toy_demucs.onnx"));
    m.prepare(48_000.0, BLOCK);
    std::thread::sleep(std::time::Duration::from_millis(300));
    println!("{} parameters; made, not prepared: {:.1} MB", m.params().len(), mb(made));
    println!("prepared, never processed (slot off): {:.1} MB", mb(held()));
    let (mut l, mut r) = (noise(BLOCK, 1), noise(BLOCK, 2));
    for _ in 0..200 {
        m.set_transport(false, 0);
        m.process(&mut l, &mut r);
    }
    println!("processed, nothing captured: {:.1} MB", mb(held()));
    m.set_offline(true);
    let blocks = (minutes * 60.0 * 48_000.0) as usize / BLOCK;
    let start = Instant::now();
    for k in 0..blocks {
        let (mut l, mut r) = (noise(BLOCK, k as u32 * 2 + 3), noise(BLOCK, k as u32 * 2 + 4));
        m.set_transport(true, (k * BLOCK) as i64);
        m.process(&mut l, &mut r);
    }
    println!("{minutes} min captured in {:.1} s: {:.1} MB", start.elapsed().as_secs_f64(), mb(held()));
    let mut view = [0.0; VIEW_LEN];
    let mut peak = 0;
    while start.elapsed().as_secs() < 1800 {
        m.set_transport(false, 0);
        m.process(&mut l, &mut r);
        m.view(&mut view);
        peak = peak.max(held());
        if view[VIEW_STATE] == STATE_READY as f32 && f64::from(view[VIEW_READY_S]) > minutes * 60.0 - 1.0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    println!("{minutes} min analysed after {:.1} s ({:.1} s of stems): {:.1} MB, {:.1} MB at the most while analysing", start.elapsed().as_secs_f64(), view[VIEW_READY_S], mb(held()), mb(peak));
}

/// The module prepared at 48 kHz with the given tools switched on and made; returns it with the
/// names of all its tools.
fn with_tools_on(on: &[usize]) -> (stem_master::StemMaster, Vec<String>) {
    let mut m = stem_master::StemMaster::default();
    m.prepare(48_000.0, 512);
    let names: Vec<String> = (0..).map_while(|tool| m.tool_on(tool)).map(|index| m.params()[index].id.trim_end_matches("On").to_string()).collect();
    for tool in on {
        m.set_param(m.tool_on(*tool).unwrap(), 1.0);
    }
    let start = Instant::now();
    while on.iter().any(|tool| !m.tool_state(*tool).0) && start.elapsed().as_secs() < 30 {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    (m, names)
}

/// What an instance holds with its tools off, with each tool on alone and with all of them on.
fn tool_memory() {
    let mb = |bytes: usize| bytes as f64 / (1024.0 * 1024.0);
    let held = |on: &[usize]| {
        let before = LIVE.load(Relaxed);
        let (m, names) = with_tools_on(on);
        std::thread::sleep(std::time::Duration::from_millis(200));
        let bytes = LIVE.load(Relaxed).saturating_sub(before);
        drop(m);
        (bytes, names)
    };
    // The first instance of a process also makes the parameter table, which is not an instance's.
    held(&[]);
    let (off, names) = held(&[]);
    println!("every tool off: {:.2} MB", mb(off));
    for (tool, name) in names.iter().enumerate() {
        println!("  {name:12} on alone: {:6.2} MB, the tool {:6.2} MB", mb(held(&[tool]).0), mb(held(&[tool]).0.saturating_sub(off)));
    }
    let all: Vec<usize> = (0..names.len()).collect();
    println!("every tool on: {:.2} MB", mb(held(&all).0));
}

/// A tool switched on while the host plays in real time (512 samples every 10.7 ms): when it is
/// made (at once, unless tools are made on demand), when it is in its chain, and when it is
/// heard: after its chain has run in (the latency, 50 ms and a block; 0.75 s in place of the
/// 50 ms for the PrecisionEQ) and the 5 ms fade.
fn switch_times(rate: f32) {
    const BLOCK: usize = 512;
    let period = std::time::Duration::from_secs_f64(BLOCK as f64 / f64::from(rate));
    let (_, names) = with_tools_on(&[]);
    println!("at {rate} Hz, blocks of {BLOCK}:");
    println!("{:12} {:>10} {:>10} {:>10} {:>9}", "tool", "made ms", "in ms", "heard ms", "latency");
    for (tool, name) in names.iter().enumerate() {
        let (mut m, _) = with_tools_on(&[]);
        m.prepare(rate, BLOCK);
        let (mut made, mut live) = (None, None);
        let mut switched = Instant::now();
        for k in 0..400 {
            let block = Instant::now();
            if k == 40 {
                m.set_param(m.tool_on(tool).unwrap(), 1.0);
                switched = Instant::now();
            }
            let (mut l, mut r) = (noise(BLOCK, k as u32 * 2 + 3), noise(BLOCK, k as u32 * 2 + 4));
            m.set_transport(true, (k * BLOCK) as i64);
            m.process(&mut l, &mut r);
            let state = m.tool_state(tool);
            made = made.or(state.0.then(|| switched.elapsed()));
            live = live.or(state.1.then(|| switched.elapsed()));
            if live.is_some() {
                break;
            }
            std::thread::sleep(period.saturating_sub(block.elapsed()));
        }
        let ms = |t: Option<std::time::Duration>| t.map_or(f64::NAN, |t| t.as_secs_f64() * 1000.0);
        let run_in = if name.starts_with("peq") { 750.0 } else { 50.0 };
        // The send is in no chain: its return only fades in.
        let heard = ms(live) + 5.0 + if name.starts_with("voxVerb") { 0.0 } else { run_in + (BLOCK + m.latency()) as f64 * 1000.0 / f64::from(rate) };
        println!("{name:12} {:10.1} {:10.1} {heard:10.1} {:9}", ms(made), ms(live), m.latency());
    }
}

fn main() {
    let list = std::env::args().nth(1);
    match list.as_deref() {
        Some("switch") => return switch_times(std::env::args().nth(2).and_then(|rate| rate.parse().ok()).unwrap_or(48_000.0)),
        Some("ids") => return stem_master::StemMaster::default().params().iter().for_each(|d| println!("{}", d.id)),
        Some("memory") => {
            tool_memory();
            return memory(std::env::args().nth(2).and_then(|a| a.parse().ok()).unwrap_or(4.0));
        }
        _ => {}
    }
    let clip: Make = || Box::<clip_bands::ClipBands>::default();
    let shaper: Make = || Box::<shaper::Shaper>::default();
    let harm: Make = || Box::<harmonics::Harmonics>::default();
    let deq: Make = || Box::<eq_dynamic::DynamicEq>::default();
    let peq: Make = || Box::<eq_parametric::ParametricEq>::default();
    let sup: Make = || Box::<reso_suppress::ResonanceSuppressor>::default();
    let wall: Make = || Box::<limiter_wall::WallLimiter>::default();
    if let Some(list) = list {
        let all: [(&str, Make); 7] = [("clipper", clip), ("shaper", shaper), ("overtones", harm), ("deq", deq), ("peq", peq), ("suppressor", sup), ("wall", wall)];
        for (name, make) in all {
            if name == list || list == "all" {
                println!("{name}");
                for (i, d) in make().params().iter().enumerate() {
                    println!("  {i:4} {:28} {:28} {:>9} {:>9} {:>9} {:?}", d.id, d.name, d.min, d.max, d.default, d.kind);
                }
            }
        }
        return;
    }
    println!("{:44} {:>5} {:>10}  latency 48 kHz / 96 kHz  memory at 48 kHz: first instance, each further one", "tool and setting", "count", "cost");
    row("clipper, defaults", clip, &[]);
    row("clipper, 4 bands, drive 6 dB", clip, &[("allDrive", 6.0)]);
    row("clipper, drive 6 dB, 4x oversampling", clip, &[("allDrive", 6.0), ("oversampling", 1.0)]);
    row("clipper, drive 6 dB, 8x oversampling", clip, &[("allDrive", 6.0), ("oversampling", 2.0)]);
    row("clipper, drive 6 dB, no ADAA", clip, &[("allDrive", 6.0), ("aa", 2.0)]);
    row("clipper, drive 6 dB, zero latency", clip, &[("allDrive", 6.0), ("zeroLatency", 1.0)]);
    row("clipper, 6 bands, drive 6 dB", clip, &[("allDrive", 6.0), ("bandCount", 5.0)]);
    let linear_clip: Make = || {
        let mut clipper = clip_bands::ClipBands::default();
        clipper.set_linear_phase(true);
        Box::new(clipper)
    };
    row("clipper, linear phase, 4 bands, drive 6 dB", linear_clip, &[("allDrive", 6.0), ("outCeilingOn", 0.0)]);
    row("clipper, linear phase, 6 bands, drive 6 dB", linear_clip, &[("allDrive", 6.0), ("outCeilingOn", 0.0), ("bandCount", 5.0)]);
    row("clipper, 4 bands, drive 6 dB, ceiling off", clip, &[("allDrive", 6.0), ("outCeilingOn", 0.0)]);
    row("punch & energy, defaults (curve off)", shaper, &[]);
    row("punch & energy, dense medium, 4x", shaper, &[("curve", 2.0), ("drive", 6.0)]);
    row("punch & energy, dense medium, 1x", shaper, &[("curve", 2.0), ("drive", 6.0), ("oversample", 0.0)]);
    row("punch & energy, transient 100 %, upward 3", shaper, &[("curve", 2.0), ("transient", 100.0), ("upward", 3.0)]);
    row("overtones, defaults (ADAA)", harm, &[]);
    row("overtones, ADAA2", harm, &[("antiAlias", 1.0)]);
    row("overtones, oversample 2x", harm, &[("antiAlias", 2.0)]);
    row("overtones, oversample 4x", harm, &[("antiAlias", 3.0)]);
    row("overtones, none", harm, &[("antiAlias", 4.0)]);
    row("DynEQ, defaults (3 bands on, flat)", deq, &[]);
    row("DynEQ, 1 band dynamic", deq, &[("b1Gain", -3.0), ("b1Dyn", 1.0)]);
    row(
        "DynEQ, 8 bands dynamic",
        deq,
        &[
            ("b1Gain", -3.0), ("b1Dyn", 1.0), ("b2Gain", -3.0), ("b2Dyn", 1.0), ("b3Gain", -3.0), ("b3Dyn", 1.0), ("b4Gain", -3.0), ("b4Dyn", 1.0),
            ("b5Gain", -3.0), ("b5Dyn", 1.0), ("b6Gain", -3.0), ("b6Dyn", 1.0), ("b7Gain", -3.0), ("b7Dyn", 1.0), ("b8Gain", -3.0), ("b8Dyn", 1.0),
        ],
    );
    row("DynEQ, 1 band dynamic, lookahead 20 ms", deq, &[("b1Gain", -3.0), ("b1Dyn", 1.0), ("lookaheadOn", 1.0), ("lookaheadMs", 20.0)]);
    row("PrecisionEQ, defaults (zero latency, flat)", peq, &[]);
    row("PrecisionEQ, 4 bands, zero latency", peq, &[("b1Gain", -3.0), ("b2Gain", 3.0), ("b3Gain", -3.0), ("b4Gain", 3.0)]);
    for (quality, label) in ["Low", "Medium", "High", "Maximum"].into_iter().enumerate() {
        let name = format!("PrecisionEQ, 4 bands, linear phase {label}");
        row(&name, peq, &[("b1Gain", -3.0), ("b2Gain", 3.0), ("b3Gain", -3.0), ("b4Gain", 3.0), ("processingMode", 1.0), ("linearPhaseQuality", quality as f32)]);
    }
    row("suppressor, defaults (depth 0)", sup, &[]);
    row("suppressor, depth 50 %", sup, &[("depth", 50.0)]);
    row("final wall, defaults", wall, &[]);
    row("final wall, soft clip on, drive 6", wall, &[("softClip", 1.0), ("drive", 6.0), ("softClipThreshold", -6.0)]);
    row("compressor / de-esser, defaults", || Box::<comp_dual::CompDual>::default(), &[]);
    row("DualSone, defaults", || Box::<comp_sone::DualSone>::default(), &[]);
    row("dynamics restore, defaults", || Box::<dyn_decompress::Decompressor>::default(), &[]);
    row("multiband, defaults (Linkwitz-Riley)", || Box::<multiband::Multiband>::default(), &[]);
    row(
        "multiband, linear-phase crossover",
        || {
            let mut m = multiband::Multiband::default();
            m.set_linear_phase(true);
            Box::new(m)
        },
        &[],
    );
}
