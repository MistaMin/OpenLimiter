//! The `Module` contract: parameters, latency, block-size independence, no allocation on the
//! audio thread, reset, other sample rates, and what the module reports to the editor.
mod common;
use common::*;
use olm_api::{Kind, Module};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use stem_master::*;

thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
}

struct Counting;

/// Counts allocations and frees of the thread that armed the counter; the worker thread may allocate.
fn note_allocation() {
    let _ = ALLOCATIONS.try_with(|count| {
        if let Some(value) = count.get() {
            count.set(Some(value + 1));
        }
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note_allocation();
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn parameter_table_is_sound() {
    let m = StemMaster::default();
    let p = m.params();
    println!("{} parameters", p.len());
    for (i, d) in p.iter().enumerate() {
        assert!(d.min < d.max && d.default >= d.min && d.default <= d.max, "{}", d.id);
        assert!(d.id.chars().next().unwrap().is_ascii_lowercase() && d.id.chars().all(|c| c.is_ascii_alphanumeric()), "{}", d.id);
        assert!(p.iter().skip(i + 1).all(|o| o.id != d.id), "duplicate id {}", d.id);
        assert_eq!(m.param(i), d.default);
        if d.log {
            assert!(d.min > 0.0);
        }
    }
    // Level, solo and mute per stem come first, in stem order; then each tool with its On switch, off.
    let ids: Vec<&str> = p.iter().take(2 * STEM_PARAMS).map(|d| d.id).collect();
    assert_eq!(ids, ["vocalsLevel", "vocalsSolo", "vocalsMute", "drumsLevel", "drumsSolo", "drumsMute"]);
    assert_eq!((p[stem_param(OTHER, P_LEVEL)].id, p[stem_param(OTHER, P_LEVEL)].kind), ("otherLevel", Kind::Db));
    let on: Vec<&str> = (0..5).map(|tool| p[m.tool_on(tool).unwrap()]).inspect(|d| assert!(d.kind == Kind::Toggle && d.default == 0.0)).map(|d| d.id).collect();
    assert_eq!(on, ["voxCompOn", "voxSoneOn", "drumSoneOn", "drumRestoreOn", "mbandOn"]);
    assert!(m.tool_on(5).is_none());
    // Only the multiband can move; its stem follows its switch and starts on the drums. The
    // parameters before it keep their places: it is appended.
    assert_eq!((m.tool_on(4), m.tool_stem(4), m.tool_stem(0)), (Some(120), Some(121), None));
    let stem = p[121];
    assert!(stem.id == "mbandStem" && stem.default == DRUMS as f32 && matches!(stem.kind, Kind::Choice(labels) if labels == ["Vocals", "Drums", "Bass", "Other"]));
    assert_eq!(p.len(), 122 + multiband::PARAM_COUNT);
    assert_eq!((p[122].id, p[122].name), ("mbandInput", "MB Input Gain"));
    assert!(p.iter().any(|d| d.id == "mbandB1CompOn") && p.iter().any(|d| d.id == "mbandLimitOn"));
    // A tool's own parameters follow its switch, unchanged but for the prefixes.
    let own = comp_sone::DualSone::default().params();
    let first = m.tool_on(1).unwrap() + 1;
    assert_eq!(m.tool_on(2).unwrap() - first, own.len());
    for (d, o) in p[first..].iter().zip(own) {
        assert_eq!((d.min, d.max, d.default, d.kind, d.log, d.steps), (o.min, o.max, o.default, o.kind, o.log, o.steps));
        assert!(d.id.starts_with("voxSone") && d.id[7..].eq_ignore_ascii_case(o.id) && d.name == format!("VSone {}", o.name));
    }
    // In a host the names start with the plugin's prefix for this module ("Stems") and are cut at
    // 31 characters by Pro Tools: they must still differ.
    let mut seen = std::collections::BTreeSet::new();
    for d in p {
        let cut: String = format!("Stems {}", d.name).chars().take(31).collect();
        assert!(seen.insert(cut), "{:?} is not unique in 31 characters", d.name);
    }
}

#[test]
fn set_param_clamps_and_ignores_unknown() {
    let mut m = StemMaster::default();
    let vocals = stem_param(VOCALS, P_LEVEL);
    m.set_param(vocals, 99.0);
    assert_eq!(m.param(vocals), 12.0);
    m.set_param(vocals, f32::NAN);
    assert_eq!(m.param(vocals), 12.0);
    m.set_param(vocals, -300.0);
    assert_eq!(m.param(vocals), -24.0);
    m.set_param(stem_param(BASS, P_SOLO), 0.7);
    assert_eq!(m.param(stem_param(BASS, P_SOLO)), 1.0);
    let count = m.params().len();
    m.set_param(count, 1.0);
    m.set_param(usize::MAX, 1.0);
    assert_eq!(m.param(count), 0.0);
    // A tool's parameter is clamped to the tool's range and reaches the tool.
    let threshold = m.params().iter().position(|d| d.id == "voxSoneThreshold").unwrap();
    m.set_param(threshold, -999.0);
    assert_eq!(m.param(threshold), m.params()[threshold].min);
    // Parameters survive prepare and reset.
    m.prepare(96_000.0, 64);
    m.reset();
    assert_eq!((m.param(vocals), m.param(threshold), m.param(stem_param(BASS, P_SOLO))), (-24.0, m.params()[threshold].min, 1.0));
}

/// The latency is the longest chain of switched-on tools, playing or stopped, and an impulse
/// comes out exactly that much later. It follows a tool's own look-ahead setting.
#[test]
fn latency_is_the_longest_tool_chain() {
    let tools = vec![(OTHER, DelayTool::boxed(300)), (OTHER, DelayTool::boxed(41)), (VOCALS, DelayTool::boxed(340))];
    let mut m = StemMaster::with_tools(tools);
    m.prepare(RATE, BLOCK);
    assert_eq!(m.latency(), 0);
    (0..3).for_each(|tool| switch(&mut m, tool, true));
    assert_eq!(m.latency(), 341);
    for playing in [false, true] {
        m.reset();
        let mut l = vec![0.0f32; 2048];
        l[100] = 0.5;
        let mut r = l.clone();
        m.set_transport(playing, 0);
        m.process(&mut l, &mut r);
        let at = (0..l.len()).max_by(|a, b| l[*a].abs().partial_cmp(&l[*b].abs()).unwrap()).unwrap();
        assert_eq!((at, l[at], r[at]), (100 + m.latency(), 0.5, 0.5));
    }
    switch(&mut m, 0, false);
    assert_eq!(m.latency(), 340);
    switch(&mut m, 2, false);
    assert_eq!(m.latency(), 41);

    // The real compressor on the vocals: the module's latency is the tool's own, before and after
    // its look-ahead moves, and without look-ahead in zero-latency mode.
    let mut m = StemMaster::default();
    m.prepare(48_000.0, BLOCK);
    let mut alone = comp_dual::CompDual::default();
    alone.prepare(48_000.0, BLOCK);
    switch(&mut m, 0, true);
    assert_eq!((m.latency(), alone.latency()), (87, 87));
    let lookahead = m.params().iter().position(|d| d.id == "voxCompLookahead").unwrap();
    let own = alone.params().iter().position(|d| d.id == "lookahead").unwrap();
    m.set_param(lookahead, 10.0);
    alone.set_param(own, 10.0);
    m.process(&mut [0.0; 64], &mut [0.0; 64]);
    alone.process(&mut [0.0; 64], &mut [0.0; 64]);
    assert!(m.latency() == alone.latency() && m.latency() > 87 + 400, "{} against {}", m.latency(), alone.latency());
    m.set_zero_latency(true);
    alone.set_zero_latency(true);
    m.process(&mut [0.0; 64], &mut [0.0; 64]);
    alone.process(&mut [0.0; 64], &mut [0.0; 64]);
    assert_eq!(m.latency(), alone.latency());
}

#[test]
fn block_size_does_not_change_the_result() {
    let (mut m, l, r) = ready_with(StemMaster::with_tools(vec![(VOCALS, GainTool::boxed(0.5)), (DRUMS, DelayTool::boxed(77))]), 24, 11);
    switch(&mut m, 0, true);
    switch(&mut m, 1, true);
    level(&mut m, BASS, 3.0);
    m.reset();
    let one = play_blocks(&mut m, &l, &r, 0, &[512]);
    m.reset();
    // Blocks longer than `max_block` are split inside.
    let two = play_blocks(&mut m, &l, &r, 0, &[1, 7, 64, 3, 500, 512, 33, 4096, 5000]);
    assert!(one.0 == two.0 && one.1 == two.1);
    assert!(db(&one.0[77..], &l[..l.len() - 77]) > -40.0, "the stems were in use");
    // Empty and unequal slices do not panic.
    m.process(&mut [], &mut []);
    let (mut a, mut b) = ([0.1f32; 8], [0.1f32; 5]);
    m.process(&mut a, &mut b);
}

#[test]
fn reset_clears_state_and_default_is_usable_without_prepare() {
    let (l, r) = music(4 * PAGE, 12);
    let mut m = StemMaster::default(); // no prepare call
    let out = play(&mut m, &l, &r, 0);
    assert!(out.0 == l && out.1 == r);
    assert_eq!(view(&m), [0.0; VIEW_LEN]);

    let (mut m, l, r) = ready(8, 12);
    (0..4).for_each(|tool| switch(&mut m, tool, true));
    level(&mut m, VOCALS, -12.0);
    m.reset();
    let first = play(&mut m, &l, &r, 0);
    m.reset();
    let second = play(&mut m, &l, &r, 0);
    assert!(first == second && first.0.iter().all(|v| v.is_finite()));
    // Reset leaves silence behind: nothing of the last pass is in the delays.
    m.reset();
    let silent = play(&mut m, &vec![0.0; PAGE], &vec![0.0; PAGE], 30 * PAGE as i64);
    assert!(silent.0.iter().chain(&silent.1).all(|v| *v == 0.0));
}

/// Everything the host calls on the audio thread, through a whole life of the module: capture,
/// taking finished pages from the worker, playback with stems, parameter changes, reset.
#[test]
fn no_allocation_on_the_audio_thread() {
    let mut m = module(RATE);
    (0..5).for_each(|tool| switch(&mut m, tool, true));
    let (l, r) = music(24 * PAGE, 13);
    let (mut a, mut b) = (l.clone(), r.clone());
    let mut seen = [0.0; VIEW_LEN];
    let pass = |m: &mut StemMaster, a: &mut [f32], b: &mut [f32], seen: &mut [f32; VIEW_LEN]| {
        for (k, (x, y)) in a.chunks_mut(BLOCK).zip(b.chunks_mut(BLOCK)).enumerate() {
            m.set_transport(true, (k * BLOCK) as i64);
            m.process(x, y);
            let _ = (m.latency(), m.meters(), m.view(seen));
        }
    };
    ALLOCATIONS.with(|count| count.set(Some(0)));
    pass(&mut m, &mut a, &mut b, &mut seen);
    // Stopped: the analysis runs on the worker, and its pages arrive here.
    let start = std::time::Instant::now();
    while !(seen[VIEW_STATE] == STATE_READY as f32 && seen[VIEW_READY_S] > 0.0) && start.elapsed().as_secs() < 30 {
        m.set_transport(false, 0);
        m.process(&mut a[..16], &mut b[..16]);
        m.view(&mut seen);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    a.copy_from_slice(&l);
    b.copy_from_slice(&r);
    pass(&mut m, &mut a, &mut b, &mut seen);
    let active = seen[VIEW_ACTIVE];
    for index in 0..m.params().len() {
        let d = m.params()[index];
        m.set_param(index, d.max);
        m.set_param(index, d.min);
        m.set_param(index, d.default);
    }
    (0..5).for_each(|tool| switch(&mut m, tool, true));
    m.set_param(m.tool_stem(4).unwrap(), BASS as f32);
    m.set_param(stem_param(DRUMS, P_SOLO), 1.0);
    m.set_param(stem_param(BASS, P_MUTE), 1.0);
    m.set_param(stem_param(OTHER, P_LEVEL), -7.0);
    m.set_offline(false);
    m.set_zero_latency(true);
    m.reset();
    // A changed input makes the worker take pages back.
    a.fill(0.3);
    b.fill(-0.2);
    pass(&mut m, &mut a, &mut b, &mut seen);
    for _ in 0..50 {
        m.set_transport(false, 0);
        m.process(&mut a[..16], &mut b[..16]);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let in_audio_path = ALLOCATIONS.with(|count| count.replace(None));
    assert_eq!(in_audio_path, Some(0));
    assert_eq!(active, 1.0, "stems arrived and were in use during the watched playback");
    // The counter does see this thread allocate.
    ALLOCATIONS.with(|count| count.set(Some(0)));
    let probe = Box::new([0u8; 64]);
    assert!(ALLOCATIONS.with(|count| count.replace(None)) > Some(0) && probe.len() == 64);
}

/// Stems belong to a sample rate: the same rate again keeps them, a new rate drops them, and the
/// module works at the new rate from an empty timeline.
#[test]
fn sample_rate_changes() {
    let (mut m, l, r) = ready(12, 14);
    m.prepare(RATE, 128);
    m.set_offline(true);
    assert_eq!(view(&m)[VIEW_READY_S], (12 * PAGE) as f32 / RATE);
    level(&mut m, VOCALS, -6.0);
    m.reset();
    let (out, _) = play_blocks(&mut m, &l, &r, 0, &[128]);
    assert!(db(&out, &l) > -40.0, "the stems survived a prepare at the same rate");

    for rate in [96_000.0, 22_050.0] {
        m.prepare(rate, BLOCK);
        m.set_offline(true);
        assert_eq!(view(&m)[VIEW_READY_S], 0.0);
        let (out_l, out_r) = play(&mut m, &l, &r, 0);
        assert!(out_l == l && out_r == r, "{rate} Hz: nothing is covered yet, the input passes");
        wait_ready(&mut m, rate, 12);
        m.reset();
        let (out_l, _) = play(&mut m, &l, &r, 0);
        assert!(db(&out_l, &l) > -40.0, "{rate} Hz: stems in use");
        level(&mut m, VOCALS, 0.0);
        m.reset();
        let (out_l, out_r) = play(&mut m, &l, &r, 0);
        println!("{rate} Hz untouched: {:.1} dB", db(&out_l, &l).max(db(&out_r, &r)));
        assert!(db(&out_l, &l) < -120.0 && db(&out_r, &r) < -120.0);
        level(&mut m, VOCALS, -6.0);
    }
}

/// What the editor reads: off, empty, captured, analysing, ready, and the error cases.
#[test]
fn view_reports_state_and_errors() {
    let (l, r) = music(8 * PAGE, 15);
    let wait_for = |m: &mut StemMaster, state: u32| {
        let start = std::time::Instant::now();
        while view(m)[VIEW_STATE] != state as f32 {
            assert!(start.elapsed().as_secs() < 30, "waiting for state {state}: {:?}", view(m));
            m.set_transport(false, 0);
            m.process(&mut [0.0; 16], &mut [0.0; 16]);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    // Prepared, nothing played: empty. With no model: captured, then an error that names the cause.
    let mut m = StemMaster::default();
    assert_eq!(view(&m)[VIEW_STATE], 0.0);
    m.prepare(RATE, BLOCK);
    m.set_offline(true);
    wait_for(&mut m, STATE_EMPTY);
    play(&mut m, &l, &r, 0);
    wait_for(&mut m, STATE_ERROR);
    assert_eq!(view(&m)[VIEW_ERROR], ERROR_NO_MODEL as f32);
    assert_eq!(view(&m)[VIEW_CAPTURED_S], (8 * PAGE) as f32 / RATE);
    // A file that is no model, then a model without the four stems, then the right one.
    m.set_model(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"));
    wait_for(&mut m, STATE_ANALYSING);
    wait_for(&mut m, STATE_ERROR);
    assert_eq!(view(&m)[VIEW_ERROR], ERROR_ENGINE as f32);
    m.set_model(&model().with_file_name("toy3.onnx"));
    wait_for(&mut m, STATE_ANALYSING);
    wait_for(&mut m, STATE_ERROR);
    assert_eq!(view(&m)[VIEW_ERROR], ERROR_STEM_NAMES as f32);
    m.set_model(&model());
    wait_ready(&mut m, RATE, 8);
    assert_eq!((view(&m)[VIEW_ERROR], view(&m)[VIEW_PROGRESS]), (ERROR_NONE as f32, 1.0));
    // A stopped host: the stems stay, but they are not used.
    level(&mut m, VOCALS, -6.0);
    m.reset();
    let (mut x, mut y) = (l.clone(), r.clone());
    m.set_transport(false, 0);
    m.process(&mut x, &mut y);
    assert!(x == l && y == r);
    assert_eq!(view(&m)[VIEW_ACTIVE], 0.0);
}
