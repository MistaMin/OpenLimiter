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
    assert_eq!(p.len(), PARAM_COUNT);
    for (i, d) in p.iter().enumerate() {
        assert!(d.min < d.max && d.default >= d.min && d.default <= d.max, "{}", d.id);
        assert!(d.id.chars().next().unwrap().is_ascii_lowercase() && d.id.chars().all(|c| c.is_ascii_alphanumeric()), "{}", d.id);
        assert!(p.iter().skip(i + 1).all(|o| o.id != d.id), "duplicate id {}", d.id);
        assert_eq!(m.param(i), d.default);
    }
    assert!(p[P_ENABLE].kind == Kind::Toggle && p[P_ENABLE].default == 0.0);
}

#[test]
fn set_param_clamps_and_ignores_unknown() {
    let mut m = StemMaster::default();
    m.set_param(P_ENABLE, 99.0);
    assert_eq!(m.param(P_ENABLE), 1.0);
    m.set_param(P_ENABLE, f32::NAN);
    assert_eq!(m.param(P_ENABLE), 1.0);
    m.set_param(P_ENABLE, -3.0);
    assert_eq!(m.param(P_ENABLE), 0.0);
    m.set_param(PARAM_COUNT, 1.0);
    m.set_param(usize::MAX, 1.0);
    assert_eq!(m.param(P_ENABLE), 0.0);
    // Parameters survive prepare and reset.
    m.set_param(P_ENABLE, 1.0);
    m.prepare(96_000.0, 64);
    m.reset();
    assert_eq!(m.param(P_ENABLE), 1.0);
}

/// The latency is the longest tool chain, whether the module is on or off, playing or stopped,
/// and an impulse comes out exactly that much later.
#[test]
fn latency_is_the_longest_tool_chain() {
    let mut m = StemMaster::default();
    m.prepare(RATE, BLOCK);
    assert_eq!(m.latency(), 0);
    m.set_tool(3, 0, DelayTool::boxed(300));
    m.set_tool(3, 1, DelayTool::boxed(41));
    m.set_tool(0, 2, DelayTool::boxed(340));
    assert_eq!(m.latency(), 341);
    // Slots that do not exist are refused.
    assert!(m.set_tool(STEMS, 0, DelayTool::boxed(5)).is_none() && m.set_tool(0, SLOTS, DelayTool::boxed(5)).is_none());
    assert_eq!(m.latency(), 341);
    for (enable, playing) in [(0.0, false), (1.0, false), (1.0, true)] {
        m.set_param(P_ENABLE, enable);
        m.reset();
        let mut l = vec![0.0f32; 2048];
        l[100] = 0.5;
        let mut r = l.clone();
        m.set_transport(playing, 0);
        m.process(&mut l, &mut r);
        let at = (0..l.len()).max_by(|a, b| l[*a].abs().partial_cmp(&l[*b].abs()).unwrap()).unwrap();
        assert_eq!((at, l[at], r[at]), (100 + m.latency(), 0.5, 0.5));
    }
    // Taking a tool out gives it back and shortens the latency.
    assert_eq!(m.set_tool(0, 2, None).map(|tool| tool.latency()), Some(340));
    assert_eq!(m.latency(), 341);
    assert_eq!(m.set_tool(3, 0, None).map(|tool| tool.latency()), Some(300));
    assert_eq!(m.latency(), 41);
    assert!(m.tool_mut(3, 1).is_some() && m.tool_mut(3, 0).is_none());
}

#[test]
fn block_size_does_not_change_the_result() {
    let (mut m, l, r) = ready(24, 11);
    m.set_tool(0, 0, GainTool::boxed(0.5));
    m.set_tool(1, 0, DelayTool::boxed(77));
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
    m.set_param(P_ENABLE, 1.0);
    let out = play(&mut m, &l, &r, 0);
    assert!(out.0 == l && out.1 == r);
    assert_eq!(view(&m), [0.0; VIEW_LEN]);

    let (mut m, l, r) = ready(8, 12);
    m.set_tool(2, 1, DelayTool::boxed(50));
    m.set_tool(0, 0, GainTool::boxed(0.25));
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
    m.set_tool(0, 0, GainTool::boxed(0.5));
    m.set_tool(1, 2, DelayTool::boxed(64));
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
    m.set_param(P_ENABLE, 0.0);
    m.set_param(P_ENABLE, 1.0);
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
    m.set_tool(0, 0, GainTool::boxed(0.5));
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
        m.set_tool(0, 0, None);
        m.reset();
        let (out_l, out_r) = play(&mut m, &l, &r, 0);
        println!("{rate} Hz untouched: {:.1} dB", db(&out_l, &l).max(db(&out_r, &r)));
        assert!(db(&out_l, &l) < -120.0 && db(&out_r, &r) < -120.0);
        m.set_tool(0, 0, GainTool::boxed(0.5));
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
    // Off: nothing is captured.
    let mut m = StemMaster::default();
    m.prepare(RATE, BLOCK);
    m.set_offline(true);
    let out = play(&mut m, &l, &r, 0);
    assert!(out.0 == l && out.1 == r);
    wait_for(&mut m, STATE_OFF);
    assert_eq!(view(&m)[VIEW_CAPTURED_S], 0.0);
    // On, with no model: captured, then an error that names the cause.
    m.set_param(P_ENABLE, 1.0);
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
    // Off again: the stems stay, but they are not used.
    m.set_param(P_ENABLE, 0.0);
    m.set_tool(0, 0, GainTool::boxed(0.5));
    m.reset();
    let out = play(&mut m, &l, &r, 0);
    assert!(out.0 == l && out.1 == r);
    assert_eq!(view(&m)[VIEW_ACTIVE], 0.0);
}
