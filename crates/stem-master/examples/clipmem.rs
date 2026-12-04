//! What the multiband clipper's memory is made of: what it holds after `prepare`, and every
//! allocation one `prepare` makes, grouped by size.
//! `cargo run --release --example clipmem [sample rate] [block]`
use olm_api::Module;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

const SLOTS: usize = 1 << 17;
struct Counting;
static ON: AtomicBool = AtomicBool::new(false);
static COUNT: AtomicUsize = AtomicUsize::new(0);
static SIZES: [AtomicUsize; SLOTS] = [const { AtomicUsize::new(0) }; SLOTS];
static LIVE: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size(), Relaxed);
        if ON.load(Relaxed) {
            let slot = COUNT.fetch_add(1, Relaxed);
            if slot < SLOTS {
                SIZES[slot].store(layout.size(), Relaxed);
            }
        }
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn main() {
    let rate: f32 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(48_000.0);
    let block: usize = std::env::args().nth(2).and_then(|a| a.parse().ok()).unwrap_or(512);
    let before = LIVE.load(Relaxed);
    let mut clipper = clip_bands::ClipBands::default();
    let after_default = LIVE.load(Relaxed) - before;
    clipper.prepare(rate, block);
    let held = LIVE.load(Relaxed) - before;
    // A second `prepare` makes everything again, so its allocations are what the module holds
    // (and what it needed for a moment while preparing).
    ON.store(true, Relaxed);
    clipper.prepare(rate, block);
    ON.store(false, Relaxed);
    let count = COUNT.load(Relaxed).min(SLOTS);
    println!("rate {rate}, block {block}: held after default {:.1} kB, after prepare {:.1} kB; one prepare makes {count} allocations", after_default as f64 / 1024.0, held as f64 / 1024.0);
    let mut sizes: Vec<usize> = SIZES[..count].iter().map(|s| s.load(Relaxed)).collect();
    sizes.sort_unstable();
    let mut groups: Vec<(usize, usize)> = Vec::new();
    for size in sizes {
        match groups.last_mut() {
            Some((s, n)) if *s == size => *n += 1,
            _ => groups.push((size, 1)),
        }
    }
    groups.sort_by_key(|(size, n)| std::cmp::Reverse(size * n));
    let total: usize = groups.iter().map(|(size, n)| size * n).sum();
    println!("  all of one prepare: {:.1} kB", total as f64 / 1024.0);
    for (size, n) in groups.iter().take(12) {
        println!("  {n:5} x {size:9} bytes = {:9.1} kB", (size * n) as f64 / 1024.0);
    }
    drop(clipper);
}
