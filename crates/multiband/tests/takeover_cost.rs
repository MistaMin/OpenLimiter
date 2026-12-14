//! What a takeover costs (the early path starting from the path heard, on a Zero Latency write),
//! and the parts that keep it cheap, each against the plain form it replaces, bit for bit: delay
//! lines and moving averages whose `clear` forgets what they hold instead of filling the ring, the
//! ceiling limiter's gain ring, and a linear-phase crossover that keeps a kernel it already has.
use multiband::crossover::Slope;
use multiband::linear::LinearCrossover;
use multiband::{Delay, Multiband, MAX_BANDS, PARAMS, P_BAND_COUNT, P_ZERO_LATENCY};
use olm_api::Module;

/// Mixed block sizes, as a host gives them.
const BLOCKS: &[usize] = &[1, 7, 64, 3, 256, 33, 128];

struct Rng(u64);

impl Rng {
    fn bits(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.bits() % n.max(1) as u64) as usize
    }

    /// -1 to 1.
    fn unit(&mut self) -> f32 {
        (self.bits() >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
}

// ---------------------------------------------------------------------------------------------
// The module's delay line.

/// The module's delay line in its plain form: `clear` fills the ring with zeros.
#[derive(Default)]
struct PlainDelay {
    buf: Vec<f32>,
    pos: usize,
}

impl PlainDelay {
    fn alloc(&mut self, len: usize) {
        self.buf = vec![0.0; len.max(1)];
        self.pos = 0;
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }

    fn push(&mut self, x: f32, delay: usize) -> f32 {
        let n = self.buf.len();
        if n == 0 || delay == 0 {
            return x;
        }
        self.buf[self.pos] = x;
        let out = self.buf[(self.pos + n - delay.min(n - 1)) % n];
        self.pos = (self.pos + 1) % n;
        out
    }

    fn copy_from(&mut self, other: &PlainDelay) {
        if self.buf.len() == other.buf.len() {
            self.buf.copy_from_slice(&other.buf);
            self.pos = other.pos;
        }
    }

    fn keep(&mut self, x: f32) {
        if let Some(slot) = self.buf.get_mut(self.pos) {
            *slot = x;
            self.pos = (self.pos + 1) % self.buf.len();
        }
    }

    fn past(&self, back: usize) -> f32 {
        let n = self.buf.len();
        if n == 0 {
            return 0.0;
        }
        self.buf[(self.pos + n - back.min(n)) % n]
    }
}

/// `push`, `keep`, `past`, `clear` and `copy_from` in any order, on rings that wrap many times and
/// on rings cleared before they are full: every value read is the zero-filled ring's.
#[test]
fn the_module_delay_line_reads_as_a_zero_filled_ring() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for len in [0usize, 1, 2, 5, 64, 100] {
        // Two lines of this length and one of another (it takes over nothing), each beside its plain form.
        let mut lines: [(Delay, PlainDelay); 3] = Default::default();
        for (i, (line, plain)) in lines.iter_mut().enumerate() {
            let n = if i == 2 { len + 3 } else { len };
            line.alloc(n);
            plain.alloc(n);
        }
        for step in 0..30_000 {
            let i = rng.below(3);
            let x = rng.unit();
            let d = rng.below(len + 6);
            let (line, plain) = &mut lines[i];
            let what = rng.below(40);
            if rng.below(8 * (len + 4)) == 0 {
                line.clear();
                plain.clear();
            } else if what < 2 {
                let j = rng.below(3);
                if i != j {
                    let from = std::mem::take(&mut lines[j]);
                    lines[i].0.copy_from(&from.0);
                    lines[i].1.copy_from(&from.1);
                    lines[j] = from;
                }
            } else if what < 14 {
                line.keep(x);
                plain.keep(x);
            } else if what < 26 {
                assert_eq!(line.past(d).to_bits(), plain.past(d).to_bits(), "length {len}, step {step}: past({d})");
            } else {
                assert_eq!(line.push(x, d).to_bits(), plain.push(x, d).to_bits(), "length {len}, step {step}: push with delay {d}");
            }
        }
        for (line, plain) in &lines {
            for back in 0..len + 6 {
                assert_eq!(line.past(back).to_bits(), plain.past(back).to_bits(), "length {len}, at the end: past({back})");
            }
        }
    }
    // A line that was never given a length passes its input on and holds nothing.
    let (mut empty, other) = (Delay::default(), Delay::default());
    empty.keep(0.5);
    empty.clear();
    empty.copy_from(&other);
    assert_eq!((empty.push(0.25, 3), empty.past(1)), (0.25, 0.0));
}

// ---------------------------------------------------------------------------------------------
// The sections' delay line and moving average (the same parts in three crates).

trait Line: Default {
    fn alloc(&mut self, len: usize);
    fn clear(&mut self);
    fn push(&mut self, x: f32, d: usize) -> f32;
}

trait Average: Default {
    fn alloc(&mut self, len: usize);
    fn clear(&mut self);
    /// False where the part has no `fill`.
    fn fill(&mut self, v: f64) -> bool;
    fn push(&mut self, v: f64, len: usize) -> f64;
}

macro_rules! parts {
    ($($krate:ident: $fill:expr),*) => {$(
        impl Line for $krate::parts::Delay {
            fn alloc(&mut self, len: usize) {
                $krate::parts::Delay::alloc(self, len)
            }
            fn clear(&mut self) {
                $krate::parts::Delay::clear(self)
            }
            fn push(&mut self, x: f32, d: usize) -> f32 {
                $krate::parts::Delay::begin(self, d, 1);
                $krate::parts::Delay::push(self, x, d)
            }
        }

        impl Average for $krate::parts::BoxAvg {
            fn alloc(&mut self, len: usize) {
                $krate::parts::BoxAvg::alloc(self, len)
            }
            fn clear(&mut self) {
                $krate::parts::BoxAvg::clear(self)
            }
            fn fill(&mut self, v: f64) -> bool {
                let fill: Option<fn(&mut Self, f64)> = $fill;
                fill.map(|fill| fill(self, v)).is_some()
            }
            fn push(&mut self, v: f64, len: usize) -> f64 {
                $krate::parts::BoxAvg::begin(self, len, 1);
                $krate::parts::BoxAvg::push(self, v, len)
            }
        }
    )*};
}

parts!(dynamics: Some(dynamics::parts::BoxAvg::fill), dyn_deexpand: None, dyn_decompress: None);

/// A section's delay line in its plain form: `clear` fills the ring with zeros.
#[derive(Default)]
struct PlainLine {
    buf: Vec<f32>,
    mask: usize,
    pos: usize,
}

impl Line for PlainLine {
    fn alloc(&mut self, len: usize) {
        let len = len.max(2).next_power_of_two();
        self.buf = vec![0.0; len];
        self.mask = len - 1;
        self.pos = 0;
    }

    fn clear(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.pos = 0;
    }

    fn push(&mut self, x: f32, d: usize) -> f32 {
        if self.buf.is_empty() {
            return x;
        }
        let m = self.mask;
        self.buf[self.pos & m] = x;
        let r = self.buf[(self.pos + m + 1 - (d & m)) & m];
        self.pos = (self.pos + 1) & m;
        r
    }
}

/// A section's moving average in its plain form: `clear` and `fill` write the whole ring.
#[derive(Default)]
struct PlainAverage {
    buf: Vec<f64>,
    mask: usize,
    pos: usize,
    len: usize,
    sum: f64,
    turn: usize,
}

impl Average for PlainAverage {
    fn alloc(&mut self, len: usize) {
        let cap = len.max(4).next_power_of_two();
        self.buf = vec![0.0; cap];
        self.mask = cap - 1;
        self.clear();
    }

    fn clear(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.pos = 0;
        self.len = 0;
        self.sum = 0.0;
        self.turn = 0;
    }

    fn fill(&mut self, v: f64) -> bool {
        self.buf.iter_mut().for_each(|b| *b = v);
        self.len = 0;
        true
    }

    fn push(&mut self, v: f64, len: usize) -> f64 {
        if self.buf.is_empty() || len <= 1 {
            if !self.buf.is_empty() {
                self.buf[self.pos] = v;
                self.pos = (self.pos + 1) & self.mask;
                self.len = 0;
            }
            return v;
        }
        let m = self.mask;
        let len = len.min(m);
        self.buf[self.pos] = v;
        self.turn += 1;
        if len != self.len || self.turn > m {
            self.len = len;
            self.turn = 0;
            self.sum = (0..len).map(|k| self.buf[(self.pos + m + 1 - k) & m]).sum();
        } else {
            self.sum += v - self.buf[(self.pos + m + 1 - len) & m];
        }
        self.pos = (self.pos + 1) & m;
        self.sum / len as f64
    }
}

fn line_reads_as_zero_filled<L: Line>(name: &str) {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    assert_eq!(L::default().push(0.25, 3), 0.25, "{name}: a line with no ring passes its input on");
    for len in [0usize, 2, 5, 100] {
        let (mut line, mut plain) = (L::default(), PlainLine::default());
        line.alloc(len);
        plain.alloc(len);
        let cap = plain.buf.len();
        for step in 0..30_000 {
            if rng.below(4 * (cap + 4)) == 0 {
                line.clear();
                plain.clear();
            }
            let (x, d) = (rng.unit(), rng.below(2 * cap + 3));
            assert_eq!(line.push(x, d).to_bits(), plain.push(x, d).to_bits(), "{name}, length {len}, step {step}: push with delay {d}");
        }
    }
}

/// `clear`, `fill` and a window that changes length, on rings that wrap (the sum is made again
/// once per turn) and on rings set again before they are full.
fn average_reads_as_a_filled_ring<A: Average>(name: &str) {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    assert_eq!(A::default().push(0.25, 9), 0.25, "{name}: an average with no ring passes its input on");
    for size in [0usize, 4, 5, 60] {
        let (mut average, mut plain) = (A::default(), PlainAverage::default());
        average.alloc(size);
        plain.alloc(size);
        let cap = plain.buf.len();
        let windows = [0, 1, 2, 3, cap / 2, cap - 1, cap, cap + 7];
        let mut window = 3;
        for step in 0..40_000 {
            if rng.below(3 * cap) == 0 {
                window = windows[rng.below(windows.len())];
            }
            let v = f64::from(rng.unit()) * 60.0 - 0.1;
            match rng.below(5 * (cap + 4)) {
                0 => {
                    average.clear();
                    plain.clear();
                }
                1 if average.fill(v) => {
                    plain.fill(v);
                }
                _ => {}
            }
            assert_eq!(average.push(v, window).to_bits(), plain.push(v, window).to_bits(), "{name}, size {size}, step {step}: window {window}");
        }
    }
}

#[test]
fn the_sections_delay_lines_read_as_zero_filled_rings() {
    line_reads_as_zero_filled::<dynamics::parts::Delay>("dynamics");
    line_reads_as_zero_filled::<dyn_deexpand::parts::Delay>("de-expander");
    line_reads_as_zero_filled::<dyn_decompress::parts::Delay>("decompressor");
}

#[test]
fn the_sections_moving_averages_read_as_filled_rings() {
    let mut probe = dynamics::parts::BoxAvg::default();
    assert!(Average::fill(&mut probe, 0.0), "the gate's ramp is set with `fill`: it is checked here");
    average_reads_as_a_filled_ring::<dynamics::parts::BoxAvg>("dynamics");
    average_reads_as_a_filled_ring::<dyn_deexpand::parts::BoxAvg>("de-expander");
    average_reads_as_a_filled_ring::<dyn_decompress::parts::BoxAvg>("decompressor");
}

// ---------------------------------------------------------------------------------------------
// The decompressor's ceiling limiter.

/// The ceiling limiter in its plain form, sample peaks only: everything it has taken in since it
/// was cleared is kept, and what came before that is silence at a gain of 1.
struct PlainLimiter {
    w: usize,
    krel: f64,
    input: Vec<[f32; 2]>,
    wanted: Vec<f64>,
    gains: Vec<f64>,
    rel: f64,
    sum: f64,
    ones: u32,
}

impl PlainLimiter {
    fn new(w: usize, krel: f64) -> Self {
        Self { w, krel, input: Vec::new(), wanted: Vec::new(), gains: Vec::new(), rel: 1.0, sum: w as f64, ones: u32::MAX }
    }

    fn process(&mut self, l: f32, r: f32, ceiling: f32, on: bool) -> (f32, f32, f32) {
        let w = self.w;
        self.input.push([l, r]);
        let n = self.input.len();
        let back = |by: usize| if n > by { self.input[n - 1 - by] } else { [0.0; 2] };
        let read = back(dyn_decompress::TP_DELAY);
        let pk = read[0].abs().max(read[1].abs());
        self.wanted.push(if on && pk > ceiling { (ceiling / pk) as f64 } else { 1.0 });
        let least = self.wanted[self.wanted.len().saturating_sub(w + 1)..].iter().copied().fold(f64::INFINITY, f64::min);
        self.rel = least.min(self.rel + (1.0 - self.rel) * self.krel);
        let old = if self.gains.len() >= w { self.gains[self.gains.len() - w] } else { 1.0 };
        self.gains.push(self.rel);
        self.sum += self.rel - old;
        if self.rel == 1.0 {
            self.ones = self.ones.saturating_add(1);
            if self.ones as usize >= w {
                self.sum = w as f64;
            }
        } else {
            self.ones = 0;
        }
        let g = ((self.sum / w as f64) as f32).clamp(0.0, 1.0);
        let late = back(dyn_decompress::TP_DELAY + w - 1);
        let (mut yl, mut yr) = (late[0] * g, late[1] * g);
        if on {
            yl = yl.clamp(-ceiling, ceiling);
            yr = yr.clamp(-ceiling, ceiling);
        }
        (yl, yr, g)
    }
}

/// Noise with bursts far over the ceiling, so the gain ring holds reductions when it is cleared.
fn bursts(rng: &mut Rng, i: usize) -> (f32, f32) {
    let loud = if (i / 37).is_multiple_of(3) { 4.0 } else { 0.3 };
    (rng.unit() * loud, rng.unit() * loud)
}

/// `clear` while the limiter reduces: what follows is the plain limiter's from rest, whether the
/// ring was full, had wrapped or was cleared again before it was full. In true-peak mode, which the
/// plain form leaves out, a cleared limiter plays as one just allocated.
#[test]
fn the_ceiling_limiter_clears_to_a_ring_of_ones() {
    let mut rng = Rng(0x94D0_49BB_1331_11EB);
    let (ceiling, krel) = (0.5f32, 0.01);
    for w in [2usize, 5, 72, 576] {
        let mut limiter = dyn_decompress::parts::Limiter::default();
        limiter.alloc(w, krel);
        assert_eq!(limiter.delay(), dyn_decompress::TP_DELAY + w - 1);
        let ring = (w + 2).next_power_of_two();
        for (round, length) in [3 * ring + 17, w / 2 + 1, w, w + 1, ring, 2 * ring + 5, 1, 4 * ring].into_iter().enumerate() {
            limiter.clear();
            let mut plain = PlainLimiter::new(w, krel);
            for i in 0..length {
                let (l, r) = bursts(&mut rng, i);
                let on = round != 3;
                limiter.begin(1);
                let got = limiter.process(l, r, ceiling, false, on);
                let want = plain.process(l, r, ceiling, on);
                assert_eq!(
                    (got.0.to_bits(), got.1.to_bits(), got.2.to_bits()),
                    (want.0.to_bits(), want.1.to_bits(), want.2.to_bits()),
                    "window {w}, round {round}, sample {i}: {got:?} for {want:?}"
                );
            }
            if round != 3 && length > dyn_decompress::TP_DELAY + 40 {
                assert!(plain.rel < 1.0 || plain.sum < w as f64, "window {w}, round {round}: the ring holds no reduction to clear");
            }
        }
        let mut fresh = dyn_decompress::parts::Limiter::default();
        fresh.alloc(w, krel);
        limiter.clear();
        for i in 0..3 * ring {
            let (l, r) = bursts(&mut rng, i);
            limiter.begin(1);
            fresh.begin(1);
            let (got, want) = (limiter.process(l, r, ceiling, true, true), fresh.process(l, r, ceiling, true, true));
            assert_eq!((got.0.to_bits(), got.1.to_bits(), got.2.to_bits()), (want.0.to_bits(), want.1.to_bits(), want.2.to_bits()), "true peak, window {w}, sample {i}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The linear-phase crossover taking over another's audio.

/// Runs the crossovers side by side over the same noise; every band of both channels, in order.
fn split(crossovers: &mut [&mut LinearCrossover], n: usize, rng: &mut Rng) -> Vec<Vec<u32>> {
    let input: [Vec<f32>; 2] = std::array::from_fn(|_| (0..n).map(|_| rng.unit() * 0.5).collect());
    let mut bands: [[Vec<f32>; MAX_BANDS]; 2] = std::array::from_fn(|_| std::array::from_fn(|_| vec![0.0; 256]));
    let mut out = vec![Vec::new(); crossovers.len()];
    let (mut start, mut k) = (0, 0);
    while start < n {
        let end = (start + BLOCKS[k % BLOCKS.len()]).min(n);
        k += 1;
        for (crossover, out) in crossovers.iter_mut().zip(&mut out) {
            let [left, right] = &mut bands;
            crossover.split_block(&input[0][start..end], &input[1][start..end], left, right);
            for band in left.iter().chain(right.iter()) {
                out.extend(band[..end - start].iter().map(|v| v.to_bits()));
            }
        }
        start = end;
    }
    out
}

fn first_difference(a: &[u32], b: &[u32]) -> Option<usize> {
    (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i))
}

/// A crossover that takes over another's audio goes on exactly as that one does, whether it copies
/// every kernel (a new one: the plain form) or keeps those it already has for the same frequency
/// and slope (one that took over before): with the split frequencies as they were, with one moved,
/// with one moved but not yet made, after a change of slope at the same frequencies, and after a
/// change of the band count and back.
#[test]
fn a_linear_crossover_that_keeps_its_kernels_follows_bit_for_bit() {
    let rate = 48_000.0;
    let mut rng = Rng(0xBF58_476D_1CE4_E5B9);
    let new = || {
        let mut crossover = LinearCrossover::default();
        crossover.prepare(rate);
        crossover
    };
    let mut from = new();
    let mut kept = new();
    from.set_topology(4, Slope::Db24);
    for (split, hz) in [120.0, 900.0, 5_000.0, 9_000.0, 12_000.0].into_iter().enumerate() {
        from.set_freq(split, hz);
    }
    let check = |from: &mut LinearCrossover, kept: &mut LinearCrossover, bands: usize, slope: Slope, rng: &mut Rng, what: &str| {
        let mut plain = new();
        for follower in [&mut *kept, &mut plain] {
            follower.follow(from, bands, slope);
            follower.set_topology(bands, slope);
        }
        let out = split(&mut [from, kept, &mut plain], 3_000, rng);
        assert!(out[0].iter().any(|&bits| f32::from_bits(bits) != 0.0), "{what}: the bands are silent");
        assert_eq!(first_difference(&out[0], &out[2]), None, "{what}: a new crossover that follows differs from the one it follows");
        assert_eq!(first_difference(&out[1], &out[2]), None, "{what}: the crossover that kept its kernels differs");
    };
    let run = |from: &mut LinearCrossover, n: usize, rng: &mut Rng| {
        split(&mut [from], n, rng);
    };

    run(&mut from, 6_000, &mut rng);
    check(&mut from, &mut kept, 4, Slope::Db24, &mut rng, "first takeover");
    run(&mut from, 1_111, &mut rng);
    check(&mut from, &mut kept, 4, Slope::Db24, &mut rng, "frequencies as they were");

    from.set_freq(1, 1_400.0);
    run(&mut from, 2_000, &mut rng);
    check(&mut from, &mut kept, 4, Slope::Db24, &mut rng, "one frequency moved");

    // Moved, and taken over before the block that makes its kernel: the followers make it themselves.
    run(&mut from, 700, &mut rng);
    from.set_freq(0, 200.0);
    from.set_freq(2, 4_000.0);
    check(&mut from, &mut kept, 4, Slope::Db24, &mut rng, "two frequencies moved and not made yet");

    // The same frequencies at another slope are other kernels: none may be kept.
    from.set_topology(4, Slope::Db48);
    run(&mut from, 6_000, &mut rng);
    check(&mut from, &mut kept, 4, Slope::Db48, &mut rng, "another slope at the same frequencies");

    // A switch to another band count: both start again from silence, with every kernel made again.
    kept.follow(&from, 3, Slope::Db48);
    kept.set_topology(3, Slope::Db48);
    from.set_topology(3, Slope::Db48);
    let out = split(&mut [&mut from, &mut kept], 6_000, &mut rng);
    assert_eq!(first_difference(&out[0], &out[1]), None, "after a switch to three bands");
    from.set_topology(4, Slope::Db12);
    run(&mut from, 6_000, &mut rng);
    check(&mut from, &mut kept, 4, Slope::Db12, &mut rng, "four bands again, another slope");
    from.set_topology(6, Slope::Db12);
    run(&mut from, 6_000, &mut rng);
    check(&mut from, &mut kept, 6, Slope::Db12, &mut rng, "six bands, the lower splits as they were");
}

// ---------------------------------------------------------------------------------------------
// The level hold queue.

/// A queue that took over another's window gives what the other gives from then on, whatever its
/// own ring held before: with the source's queue empty, in one span of its ring, wrapped around
/// the ring's end, and as full as a window lets it get. A level that only falls keeps every value
/// in the queue, and each then shows as the maximum once those before it are too old, so a value
/// lost in the copy is heard.
#[test]
fn the_level_hold_queue_is_copied_whole() {
    use dynamics::parts::SlideMax;
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for len in [4usize, 60, 1000] {
        let ring = len.next_power_of_two();
        let window = ring - 2;
        for pushes in [0, 1, ring / 2, ring - 3, ring + 5, 2 * ring + ring / 3, 5 * ring - 1] {
            let (mut source, mut copy, mut other) = (SlideMax::default(), SlideMax::default(), SlideMax::default());
            source.alloc(len);
            copy.alloc(len);
            other.alloc(2 * ring + 1);
            // The copy's own past: rising values, so its ring is full of them.
            for i in 0..3 * ring {
                copy.push(1.0e3 + i as f64, window);
            }
            let mut level = 1.0f64;
            for _ in 0..pushes {
                level *= 0.999;
                source.push(level, window);
            }
            copy.copy_from(&source);
            for step in 0..3 * ring {
                // Falling on, with a rise now and then that empties part of the queue.
                level = if step % 97 == 96 { level * (1.0 + f64::from(rng.unit().abs())) } else { level * 0.998 };
                let window = if step % 211 == 210 { window / 2 } else { window };
                let (want, got) = (source.push(level, window), copy.push(level, window));
                assert_eq!(got.to_bits(), want.to_bits(), "ring {ring}, {pushes} pushes before the copy, step {step}");
            }
            // Another length: nothing is taken, the queue goes on as it was.
            for i in 0..5 {
                other.push(7.0 - f64::from(i), 3);
            }
            source.copy_from(&other);
            for step in 0..ring {
                level *= 0.997;
                assert_eq!(copy.push(level, window).to_bits(), source.push(level, window).to_bits(), "ring {ring}, {pushes} pushes: step {step} after a copy from another length");
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The takeover itself.

/// The worst case for a takeover: every section and the limiter on in six bands, every look-ahead
/// at its top, and RMS detectors with the longest window, whose level then falls without a break
/// while the input is silent, so every level hold is full when the early path takes it over.
fn worst_case() -> Vec<(usize, f32)> {
    let mut setup = Vec::new();
    for (index, p) in PARAMS.iter().enumerate() {
        if p.id.ends_with(".on") || p.id.ends_with(".lookahead") || p.id.ends_with("Hold") || p.id.ends_with(".rmsWindow") {
            setup.push((index, p.max));
        }
        if p.id.ends_with(".gate.detector") || p.id.ends_with(".comp.detector") {
            setup.push((index, 1.0));
        }
    }
    setup.extend([(P_BAND_COUNT, 5.0), (P_ZERO_LATENCY, 0.0)]);
    setup
}

fn module(linear: bool, setup: &[(usize, f32)], rate: f32, block: usize) -> Multiband {
    let mut module = Multiband::default();
    module.set_linear_phase(linear);
    for &(index, value) in setup {
        module.set_param(index, value);
    }
    module.prepare(rate, block);
    module
}

/// The takeover at 384 kHz in 32-sample blocks (83 us each), in the worst case: the time of the
/// Zero Latency write that starts the early path, of the block after it and of an ordinary block.
/// The times are printed (`--nocapture`), not judged: they follow the machine and its load. What
/// is checked is that every write is told in its own call and that the output stays in bounds.
#[test]
fn takeover_cost_at_384k() {
    let (rate, block) = (384_000.0f32, 32usize);
    let ms = |ms: f32| (ms * 1e-3 * rate) as usize / block;
    // An optimised build times several takeovers; one without only runs the first.
    let takeovers: usize = if cfg!(debug_assertions) { 1 } else { 12 };
    let setup = worst_case();
    let tones = |i: usize, phase: f64| {
        let t = i as f64 / f64::from(rate);
        [137.0, 521.0, 1789.0, 6173.0, 9_777.0].iter().map(|hz| 0.1 * (std::f64::consts::TAU * hz * t + phase).sin()).sum::<f64>() as f32
    };
    let source: [Vec<f32>; 2] = [(0..ms(60.0) * block).map(|i| tones(i, 1.7)).collect(), (0..ms(60.0) * block).map(|i| tones(i, 2.3)).collect()];
    let figures = |linear: bool| {
        let mut on = setup.clone();
        on.push((P_ZERO_LATENCY, 1.0));
        (module(linear, &setup, rate, block).latency(), module(linear, &on, rate, block).latency())
    };
    println!("takeover at 384 kHz, {block}-sample blocks of {:.1} us, {}", block as f64 / f64::from(rate) * 1e6, if cfg!(debug_assertions) { "NOT optimised: the times say nothing" } else { "optimised build" });
    for linear in [false, true] {
        let (off, on) = figures(linear);
        assert!(on < off, "linear {linear}: Zero Latency shortens the figure ({off} to {on})");
        let mut m = module(linear, &setup, rate, block);
        let mut left = vec![0.0f32; block];
        let mut right = vec![0.0f32; block];
        let mut at = 0;
        let mut peak = 0.0f32;
        // Programme for `loud` blocks, then silence for `quiet`: the levels fall into the write.
        let mut play = |m: &mut Multiband, loud: usize, quiet: usize, times: &mut Vec<f64>| {
            for k in 0..loud + quiet {
                if k < loud {
                    left.copy_from_slice(&source[0][at..at + block]);
                    right.copy_from_slice(&source[1][at..at + block]);
                    at = (at + block) % source[0].len();
                } else {
                    left.fill(0.0);
                    right.fill(0.0);
                }
                let clock = std::time::Instant::now();
                m.process(&mut left, &mut right);
                times.push(clock.elapsed().as_secs_f64() * 1e6);
                for v in left.iter().chain(right.iter()) {
                    assert!(v.is_finite(), "linear {linear}: the output is not finite");
                    peak = peak.max(v.abs());
                }
            }
        };
        let (mut ordinary, mut writes, mut after) = (Vec::new(), Vec::new(), Vec::new());
        for round in 0..takeovers {
            // Long enough for a switch to end and for the silence to pass the linear-phase split.
            play(&mut m, ms(30.0), ms(if linear { 120.0 } else { 60.0 }), &mut ordinary);
            let clock = std::time::Instant::now();
            m.set_param(P_ZERO_LATENCY, 1.0);
            writes.push(clock.elapsed().as_secs_f64() * 1e6);
            assert_eq!(m.latency(), on, "linear {linear}: the figure moves in the write's own call");
            play(&mut m, 1, 0, &mut after);
            if round + 1 == takeovers {
                break;
            }
            play(&mut m, ms(30.0), ms(110.0), &mut ordinary);
            m.set_param(P_ZERO_LATENCY, 0.0);
            assert_eq!(m.latency(), off, "linear {linear}: the figure moves back in the write's own call");
            play(&mut m, ms(140.0), 0, &mut ordinary);
        }
        assert!(peak > 0.01 && peak < 4.0, "linear {linear}: the output peaks at {peak}");
        let spread = |times: &mut Vec<f64>| {
            times.sort_by(f64::total_cmp);
            (times[0], times[times.len() / 2])
        };
        let (write, next, usual) = (spread(&mut writes), spread(&mut after), spread(&mut ordinary));
        println!(
            "  {} phase: the write that starts the early path {:.1} us at least, {:.1} us median of {}; the block after it {:.1} / {:.1} us; an ordinary block {:.1} / {:.1} us",
            if linear { "linear" } else { "minimum" },
            write.0,
            write.1,
            writes.len(),
            next.0,
            next.1,
            usual.0,
            usual.1
        );
    }
}
