//! `SlideMax::push_block` against `push`, bit for bit: values and the queue after them, on
//! programme and on hostile values (NaN, zeros of both signs, infinities, negatives), with
//! windows shorter and longer than a part, windows that change, clears and copies.
use multiband_dynamics::parts::SlideMax;

struct Lcg(u32);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }

    fn unit(&mut self) -> f64 {
        self.next() as f64 / (1u32 << 24) as f64
    }
}

fn signal(n: usize, seed: u32, hostile: bool) -> Vec<f64> {
    let mut rng = Lcg(seed);
    let mut low = 0.0;
    (0..n)
        .map(|i| {
            let white = rng.unit() - 0.5;
            low += (white - low) * 0.05;
            let level = [1.0, 0.6, 0.0, 0.25][(i / 1500) % 4];
            let mut v = ((5.0 * low + white) * level).abs();
            if hostile {
                match rng.next() % 97 {
                    0 => v = f64::NAN,
                    1 => v = -0.0,
                    2 => v = 0.0,
                    3 => v = f64::INFINITY,
                    4 => v = f64::NEG_INFINITY,
                    5 => v = -v,
                    _ => {}
                }
            }
            v
        })
        .collect()
}

#[test]
fn by_blocks_is_sample_by_sample() {
    let mut cases = 0;
    for hostile in [false, true] {
        for w in [1usize, 2, 3, 5, 17, 63, 64, 65, 97, 200, 509, 960, 1020, 5000] {
            for block in [1usize, 7, 32, 64, 100, 512] {
                let x = signal(20_000, (w * 31 + block) as u32, hostile);
                let (mut one, mut by_block) = (SlideMax::default(), SlideMax::default());
                one.alloc(1024);
                by_block.alloc(1024);
                let mut at = 0;
                let mut turn = 0usize;
                while at < x.len() {
                    // Windows that change now and then, as a look-ahead does.
                    let window = if turn % 37 == 36 { (w / 2).max(1) } else { w };
                    let end = (at + block).min(x.len());
                    let mut got = x[at..end].to_vec();
                    by_block.push_block(&mut got, window);
                    for (k, got) in got.iter().enumerate() {
                        let want = one.push(x[at + k], window);
                        assert_eq!(want.to_bits(), got.to_bits(), "w {w} block {block} hostile {hostile} at {}", at + k);
                    }
                    match turn % 501 {
                        250 => {
                            // A copy goes on as the original does.
                            let mut copy = SlideMax::default();
                            copy.alloc(1024);
                            copy.copy_from(&by_block);
                            by_block = copy;
                        }
                        500 => {
                            one.clear();
                            by_block.clear();
                        }
                        _ => {}
                    }
                    at = end;
                    turn += 1;
                }
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 168);
}

/// Nanoseconds a value of `push_block` at the windows the sections use (48 kHz: 960 + look-ahead;
/// 384 kHz: 7,680), in parts of 64, on programme and on a falling signal (a long queue).
#[test]
#[ignore = "a measurement"]
fn cost() {
    for (name, falling) in [("programme", false), ("falling", true)] {
        for w in [961usize, 7681] {
            let n = 1 << 20;
            let x: Vec<f64> = if falling { (0..n).map(|i| 1.0 - (i % 20_000) as f64 * 1e-5).collect() } else { signal(n, 5, false) };
            let mut best = f64::MAX;
            for _ in 0..7 {
                let mut s = SlideMax::default();
                s.alloc(8192 + 64);
                let mut y = x.clone();
                let start = std::time::Instant::now();
                for part in y.chunks_mut(64) {
                    s.push_block(std::hint::black_box(part), w);
                }
                best = best.min(start.elapsed().as_secs_f64() * 1e9 / n as f64);
            }
            println!("SLIDEMAX {name} window {w}: {best:.2} ns a value");
        }
    }
}

/// Linked queues (one pool of pages) taking each other's window over and over, as the paths of
/// the module do at a takeover, against one queue run sample by sample: the copies share pages
/// and diverge, values and NaN fallbacks stay bit for bit, and every page comes back to the pool.
#[test]
fn linked_copies_share_pages_and_stay_exact() {
    for hostile in [false, true] {
        for w in [64usize, 65, 200, 961, 3000] {
            let x = signal(60_000, w as u32 * 7 + 1, hostile);
            let y = signal(60_000, w as u32 * 7 + 2, hostile);
            let mut q: Vec<SlideMax> = (0..4).map(|_| SlideMax::default()).collect();
            for s in &mut q {
                s.alloc(4096);
            }
            {
                let mut group: Vec<&mut SlideMax> = q.iter_mut().collect();
                SlideMax::link(&mut group);
            }
            // Reference: one queue per source signal, sample by sample, copied where q[k] is.
            let mut refs: Vec<SlideMax> = (0..4).map(|_| SlideMax::default()).collect();
            for s in &mut refs {
                s.alloc(4096);
            }
            let mut at = 0;
            let mut stacked = false;
            let mut turn = 0usize;
            while at < x.len() {
                let window = match turn % 23 {
                    22 => (w / 3).max(2),
                    11 => w + 40,
                    _ => w,
                };
                let end = (at + [32, 1, 64, 100, 7][turn % 5]).min(x.len());
                for k in 0..4 {
                    let src = if k % 2 == 0 { &x } else { &y };
                    let mut got = src[at..end].to_vec();
                    if turn % 3 == k % 3 {
                        for v in got.iter_mut() {
                            *v = q[k].push(*v, window);
                        }
                    } else {
                        q[k].push_block(&mut got, window);
                        stacked |= q[k].probe().0;
                    }
                    for (i, got) in got.iter().enumerate() {
                        let want = refs[k].push(src[at + i], window);
                        assert_eq!(want.to_bits(), got.to_bits(), "w {w} hostile {hostile} queue {k} at {}: {want} {got}", at + i);
                    }
                }
                if turn % 41 == 40 {
                    // A takeover: queue 1 (and its reference) goes on from queue 0's window.
                    let (a, b) = q.split_at_mut(1);
                    b[0].copy_from(&a[0]);
                    let (a, b) = refs.split_at_mut(1);
                    b[0].copy_from(&a[0]);
                }
                if turn % 97 == 96 {
                    let (a, b) = q.split_at_mut(3);
                    b[0].copy_from(&a[2]);
                    let (a, b) = refs.split_at_mut(3);
                    b[0].copy_from(&a[2]);
                }
                if turn % 499 == 498 {
                    q[2].clear();
                    refs[2].clear();
                }
                at = end;
                turn += 1;
            }
            assert!(stacked, "w {w}: the two-stack form never ran");
            for s in &mut q {
                s.clear();
            }
            assert_eq!(q[0].probe().1, 0, "w {w}: pages still held after every queue was cleared");
        }
    }
}
