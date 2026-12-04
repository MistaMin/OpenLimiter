//! `ClipBands::set_top_oversampling`: an instance that offers less oversampling holds less, and
//! up to the choice it offers it is the same clipper, bit for bit. Not called, the module is the
//! released one: the other test files and the recorded fixtures check that.

use clip_bands::*;
use olm_api::Module;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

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
static GLOBAL: Counting = Counting;

const SR: f32 = 48_000.0;
const BLOCK: usize = 512;
/// 8x: the third of 1x, 4x, 8x, 16x, 32x, 64x.
const TOP: usize = 2;

fn noise_stereo(n: usize, seed0: u32, amp: f32) -> (Vec<f32>, Vec<f32>) {
    let mut seed = seed0;
    let mut next = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * amp
    };
    ((0..n).map(|_| next()).collect(), (0..n).map(|_| next()).collect())
}

/// A driven module at one oversampling choice and algorithm: its output and its latency.
fn render(top: Option<usize>, oversampling: usize, algorithm: usize, rate: f32) -> (Vec<f32>, Vec<f32>, usize) {
    let mut m = ClipBands::default();
    if let Some(top) = top {
        m.set_top_oversampling(top);
    }
    m.set_param(P_ALL_DRIVE, 18.0);
    m.set_param(P_ALGORITHM, algorithm as f32);
    m.set_param(P_OVERSAMPLING, oversampling as f32);
    m.prepare(rate, BLOCK);
    let (mut l, mut r) = noise_stereo(24 * BLOCK, 7, 0.3);
    for (x, y) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)) {
        m.process(x, y);
    }
    let latency = m.latency();
    (l, r, latency)
}

/// What it is for: an instance that offers up to 8x holds a fraction of one that offers 64x.
/// Then: up to the choice it offers, the capped instance is the same clipper, for every
/// algorithm, bit for bit, with the same latency; and a higher choice counts as the highest it
/// offers. One test, because the first part counts what the whole process holds.
#[test]
fn a_lower_top_holds_less_and_is_the_same_clipper_up_to_it() {
    let held = |top: Option<usize>, linear: bool, rate: f32| {
        let before = LIVE.load(Relaxed);
        let mut m = ClipBands::default();
        if let Some(top) = top {
            m.set_top_oversampling(top);
        }
        m.set_linear_phase(linear);
        m.prepare(rate, BLOCK);
        let bytes = LIVE.load(Relaxed).saturating_sub(before);
        drop(m);
        bytes as f64 / (1024.0 * 1024.0)
    };
    for rate in [48_000.0, 96_000.0, 192_000.0] {
        let (full, eight, four, one) = (held(None, false, rate), held(Some(2), false, rate), held(Some(1), false, rate), held(Some(0), false, rate));
        println!("{rate} Hz: offers 64x {full:.1} MB, 8x {eight:.1} MB, 4x {four:.1} MB, 1x {one:.1} MB; 8x with the linear-phase crossover {:.1} MB", held(Some(2), true, rate));
        assert!(eight < full / 4.0 && four < eight && one < four, "{rate}: {full} {eight} {four} {one}");
    }

    for (algorithm, name) in ENGINE_LABELS.iter().enumerate() {
        for (oversampling, factor) in OS_LABELS.iter().enumerate().take(TOP + 1) {
            let (full, capped) = (render(None, oversampling, algorithm, SR), render(Some(TOP), oversampling, algorithm, SR));
            assert!(full.0.iter().all(|v| v.is_finite()) && full.0.iter().any(|v| *v != 0.0));
            assert!(full == capped, "{name} at {factor}: the capped instance differs");
        }
        let at_top = render(None, TOP, algorithm, SR);
        for (oversampling, factor) in OS_LABELS.iter().enumerate().skip(TOP + 1) {
            assert!(render(Some(TOP), oversampling, algorithm, SR) == at_top, "{name} asked for {factor}: not what {} gives", OS_LABELS[TOP]);
        }
    }
    // Every rate works.
    for rate in [22_050.0, 44_100.0, 96_000.0, 192_000.0, 384_000.0] {
        let (full, capped) = (render(None, 1, 2, rate), render(Some(TOP), 1, 2, rate));
        assert!(full == capped, "{rate} Hz");
    }
}
