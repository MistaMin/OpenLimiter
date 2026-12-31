//! Building blocks: delay line, sliding maximum, level follower and key filter. Everything
//! is allocated once (`alloc`) and then runs without allocation; ring sizes are powers of two
//! and every index is masked.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;

#[inline]
pub fn one_pole(time_s: f64, sr: f64) -> f64 {
    let n = time_s * sr;
    if n <= 1.0e-3 {
        1.0
    } else {
        1.0 - (-1.0 / n).exp()
    }
}

// ---------------------------------------------------------------------------------------------

#[derive(Default)]
pub struct Delay {
    buf: Vec<f32>,
    mask: usize,
    pos: usize,
    /// Samples stored since the ring was last zeroed, up to its length: the slots before them
    /// read as 0 (`begin`). `clear` zeroes the whole ring, as 5334247 does, so that the first
    /// block after a reset has nothing to zero.
    valid: usize,
}

impl Delay {
    pub fn alloc(&mut self, len: usize) {
        let len = len.max(2).next_power_of_two();
        self.buf = vec![0.0; len];
        self.mask = len - 1;
        self.clear();
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
        self.valid = self.buf.len();
    }

    /// Stores `x` and returns the sample from `d` samples ago (`d = 0` returns `x`).
    #[inline]
    pub fn push(&mut self, x: f32, d: usize) -> f32 {
        if self.buf.is_empty() {
            return x;
        }
        let m = self.mask;
        self.buf[self.pos & m] = x;
        let r = self.buf[(self.pos + m + 1 - (d & m)) & m];
        self.pos = (self.pos + 1) & m;
        r
    }

    /// Before `n` calls of `push` with the delay `d`: zeroes the slots they read that were not
    /// stored since `clear` (at most `n`), and counts the `n` as stored. A ring that is full
    /// costs one comparison.
    #[inline]
    pub fn begin(&mut self, d: usize, n: usize) {
        let len = self.buf.len();
        if self.valid >= len {
            return;
        }
        let m = self.mask;
        let d = d & m;
        // Push `i` reads the slot `d - i` behind `pos`: stored since `clear` when that is at
        // most `valid`, or in this block when it is not behind `pos` at all.
        for i in 0..d.saturating_sub(self.valid).min(n) {
            self.buf[(self.pos + len - d + i) & m] = 0.0;
        }
        self.valid = (self.valid + n).min(len);
    }
}

// ---------------------------------------------------------------------------------------------

/// Samples a section works on at a time, stage by stage.
pub const CHUNK: usize = 64;

/// `SlideMax::push_block` takes parts shorter than this a value at a time (`push`) while the
/// queue is not in its two-stack form, bit for bit the same. Measured (6 bands, 192 kHz, blocks
/// of 8): 1.6 % fewer instructions than the parts; level at 16.
const PUSH_BELOW: usize = 16;

/// Values in a segment of the sliding maximum's two-stack form, and in each of its pages.
const SEG: usize = 64;

/// Pages of suffix maxima for the two-stack form of `SlideMax`, one complete segment each. A page
/// is written once, when its segment is complete, and only read after that: queues linked to one
/// pool (`SlideMax::link`, the same queue in each path) share pages instead of copying them. One
/// thread runs every queue of a pool; the relaxed atomics are plain loads and stores, there so
/// that sharing needs no unsafe code.
pub struct Pages {
    suf: Box<[AtomicU64]>,
    refs: Box<[AtomicU32]>,
    hint: AtomicUsize,
}

impl Pages {
    fn with(count: usize) -> Arc<Self> {
        Arc::new(Self {
            suf: (0..count * SEG).map(|_| AtomicU64::new(0)).collect(),
            refs: (0..count).map(|_| AtomicU32::new(0)).collect(),
            hint: AtomicUsize::new(0),
        })
    }

    /// A page no queue holds, now held once.
    fn take(&self) -> Option<u32> {
        let count = self.refs.len();
        let mut p = self.hint.load(Relaxed);
        for _ in 0..count {
            p = if p >= count { 0 } else { p };
            if self.refs[p].load(Relaxed) == 0 {
                self.refs[p].store(1, Relaxed);
                self.hint.store(p + 1, Relaxed);
                return Some(p as u32);
            }
            p += 1;
        }
        None
    }

    fn hold(&self, p: u32) {
        self.refs[p as usize].fetch_add(1, Relaxed);
    }

    fn release(&self, p: u32) {
        self.refs[p as usize].fetch_sub(1, Relaxed);
    }

    /// The values of page `p`.
    #[inline(always)]
    fn page(&self, p: u32) -> &[AtomicU64] {
        &self.suf[p as usize * SEG..][..SEG]
    }

    #[inline(always)]
    fn get(&self, p: u32, at: usize) -> f64 {
        f64::from_bits(self.suf[p as usize * SEG + at].load(Relaxed))
    }

    fn write(&self, p: u32, suf: &[f64; SEG]) {
        for (cell, v) in self.suf[p as usize * SEG..][..SEG].iter().zip(suf) {
            cell.store(v.to_bits(), Relaxed);
        }
    }

    fn read(&self, p: u32) -> [f64; SEG] {
        std::array::from_fn(|at| self.get(p, at))
    }
}

/// The queue form: a monotonic queue in a ring, falling strictly from its head.
#[derive(Default)]
struct Queue {
    /// A NaN may be in the queue: `push_part` then takes `push`.
    nan: bool,
    val: Vec<f64>,
    /// When each value came, as a count of pushes that wraps: only ages are read, and an age is
    /// less than the window, which is less than the ring.
    idx: Vec<u32>,
    mask: usize,
    head: usize,
    tail: usize,
}

impl Queue {
    /// Appends `v` as `push` does, without expiry: every value given is in range.
    fn replay(&mut self, v: f64, at: u32) {
        let m = self.mask;
        while self.tail != self.head {
            let b = (self.tail + m) & m;
            if self.val[b] <= v {
                self.tail = b;
            } else {
                break;
            }
        }
        self.val[self.tail] = v;
        self.idx[self.tail] = at;
        self.tail = (self.tail + 1) & m;
    }

    /// The queue `push` would hold after the values the two-stack form `st` holds: within a page a
    /// value `push` would keep is one its later neighbour's suffix maximum differs from in bits
    /// (or the page's last); those, then the current segment's values, replayed in order.
    fn rebuild_from(&mut self, st: &Stack, t: u64) {
        (self.head, self.tail, self.nan) = (0, 0, false);
        let l = t - st.reach;
        if let Some(pages) = &st.pages {
            for seg in (l >> 6).max(st.first)..st.cur_seg {
                let suf = pages.read(st.table[seg as usize & st.seg_mask]);
                let from = if seg == l >> 6 { (l & 63) as usize } else { 0 };
                for at in from..SEG {
                    if at + 1 == SEG || suf[at].to_bits() != suf[at + 1].to_bits() {
                        self.replay(suf[at], (seg * SEG as u64 + at as u64) as u32);
                    }
                }
            }
        }
        let c = st.cur_seg * SEG as u64;
        for s in l.max(c)..t {
            self.replay(st.cur[(s - c) as usize], s as u32);
        }
    }
}

/// The two-stack form: the values in range in segments of `SEG` pushes. Each complete segment
/// is a page of its suffix maxima; the current one is kept as it comes with its running maximum;
/// the maxima of the complete segments after the oldest in range are a small monotonic queue.
/// Every maximum is the latest of the largest values (`push`'s `<=` makes the newer win a tie).
#[derive(Default)]
struct Stack {
    on: bool,
    pages: Option<Arc<Pages>>,
    /// Pages one queue may hold at once (with one being taken), for `SlideMax::link`.
    need: usize,
    /// The page of each complete segment held, by segment number masked.
    table: Vec<u32>,
    seg_mask: usize,
    /// Pages are held for the segments `first..cur_seg`.
    first: u64,
    /// The segment `cur` holds the values of so far.
    cur_seg: u64,
    /// Values in range: the newest `reach` pushed.
    reach: u64,
    cur: Vec<f64>,
    pre: f64,
    /// Maxima of complete segments as a monotonic queue: value, segment.
    sq_val: Vec<f64>,
    sq_seg: Vec<u64>,
    sq_head: usize,
    sq_tail: usize,
    sq_mask: usize,
}

impl Stack {
    fn release_all(&mut self) {
        if let Some(pages) = &self.pages {
            for seg in self.first..self.cur_seg {
                pages.release(self.table[seg as usize & self.seg_mask]);
            }
        }
        self.first = self.cur_seg;
    }

    fn push_segment_max(&mut self, v: f64, seg: u64) {
        let m = self.sq_mask;
        while self.sq_tail != self.sq_head && self.sq_val[(self.sq_tail + m) & m] <= v {
            self.sq_tail = (self.sq_tail + m) & m;
        }
        self.sq_val[self.sq_tail] = v;
        self.sq_seg[self.sq_tail] = seg;
        self.sq_tail = (self.sq_tail + 1) & m;
    }
}

/// The newer of two maxima in time order, `newer` winning a tie (`push`'s `<=`). Associative on
/// values that are not NaN, so the scans below may group it as they like.
#[inline(always)]
fn later(older: f64, newer: f64) -> f64 {
    if older <= newer {
        newer
    } else {
        older
    }
}

/// Running maxima of the first `len` values of `x` after `carry`: blocks of eight side by side,
/// then carried from block to block. Values after `len` in the last block change only maxima
/// after `len`, which are not read.
#[inline(always)]
fn prefix(x: &[f64], len: usize, carry: f64) -> [f64; SEG] {
    let blocks = len.div_ceil(8);
    let x = &x[..blocks * 8];
    let mut out = [0.0; SEG];
    let mut run = [f64::NEG_INFINITY; 8];
    for k in 0..8 {
        for b in 0..blocks {
            run[b] = later(run[b], x[b * 8 + k]);
            out[b * 8 + k] = run[b];
        }
    }
    let mut c = carry;
    for b in 0..blocks {
        let block = out[b * 8 + 7];
        for k in 0..8 {
            out[b * 8 + k] = later(c, out[b * 8 + k]);
        }
        c = later(c, block);
    }
    out
}

/// Suffix maxima of a segment, the later winning ties, in the same way from the end.
#[inline(always)]
fn suffix(x: &[f64; SEG]) -> [f64; SEG] {
    let mut out = [0.0; SEG];
    let mut run = [f64::NEG_INFINITY; 8];
    for k in (0..8).rev() {
        for b in 0..8 {
            run[b] = later(x[b * 8 + k], run[b]);
            out[b * 8 + k] = run[b];
        }
    }
    let mut c = f64::NEG_INFINITY;
    for b in (0..8).rev() {
        let block = out[b * 8];
        for k in 0..8 {
            out[b * 8 + k] = later(out[b * 8 + k], c);
        }
        c = later(block, c);
    }
    out
}

/// Maximum over the last `window` values, the newest of equal ones. Two forms with the same
/// values: a monotonic queue (windows under `SEG`, a NaN in range, `push` alone) and the
/// two-stack form (`push_block` with longer windows), each made from the other where it changes.
#[derive(Default)]
pub struct SlideMax {
    q: Queue,
    st: Stack,
    /// Values pushed since `clear`.
    t: u64,
}

impl SlideMax {
    pub fn alloc(&mut self, len: usize) {
        self.st.release_all();
        let len = len.max(4).next_power_of_two();
        self.q.val = vec![0.0; len];
        self.q.idx = vec![0; len];
        self.q.mask = len - 1;
        // Windows of `SEG` or more only: at most `len - 2` values in range.
        self.st = Stack::default();
        if len >= 2 * SEG {
            let segs = len / SEG + 2;
            let ring = (segs + 1).next_power_of_two();
            self.st.need = segs;
            self.st.pages = Some(Pages::with(segs));
            self.st.table = vec![0; ring];
            self.st.seg_mask = ring - 1;
            // Eight more: the running maxima read whole blocks of eight past the last value.
            self.st.cur = vec![f64::NEG_INFINITY; SEG + 8];
            self.st.sq_val = vec![0.0; ring];
            self.st.sq_seg = vec![0; ring];
            self.st.sq_mask = ring - 1;
        }
        self.clear();
    }

    /// One pool of pages for every queue of `group` (the same queue in each path), so that
    /// `copy_from` between them shares pages. Allocates: main thread only. Clears them.
    pub fn link(group: &mut [&mut SlideMax]) {
        let len = group.first().map_or(0, |s| s.q.val.len());
        if group.iter().any(|s| s.q.val.len() != len || s.st.pages.is_none()) {
            return;
        }
        let pages = Pages::with(group.iter().map(|s| s.st.need).sum());
        for s in group.iter_mut() {
            s.clear();
            s.st.pages = Some(pages.clone());
        }
    }

    /// For tests: whether the two-stack form holds the window, and how many pages of its pool
    /// any queue holds.
    #[doc(hidden)]
    pub fn probe(&self) -> (bool, usize) {
        let held = self.st.pages.as_ref().map_or(0, |p| p.refs.iter().filter(|r| r.load(Relaxed) > 0).count());
        (self.st.on, held)
    }

    pub fn clear(&mut self) {
        (self.q.head, self.q.tail, self.q.nan) = (0, 0, false);
        self.st.release_all();
        let st = &mut self.st;
        (st.on, st.first, st.cur_seg, st.reach, st.pre, st.sq_head, st.sq_tail) = (false, 0, 0, 0, f64::NEG_INFINITY, 0, 0);
        self.t = 0;
    }

    /// Takes over `other`'s window when both hold the same length. In the queue form only the
    /// entries the queue holds; in the two-stack form the pages, shared when both are linked
    /// (`link`), copied when not. Never allocates.
    pub fn copy_from(&mut self, other: &Self) {
        if self.q.val.len() != other.q.val.len() {
            return;
        }
        self.st.release_all();
        self.st.on = false;
        self.t = other.t;
        if !other.st.on {
            let (head, tail) = (other.q.head, other.q.tail);
            let spans = if head <= tail { [head..tail, 0..0] } else { [head..self.q.val.len(), 0..tail] };
            for span in spans {
                self.q.val[span.clone()].copy_from_slice(&other.q.val[span.clone()]);
                self.q.idx[span.clone()].copy_from_slice(&other.q.idx[span]);
            }
            (self.q.head, self.q.tail, self.q.nan) = (head, tail, other.q.nan);
            return;
        }
        let (st, os) = (&mut self.st, &other.st);
        let (Some(mine), Some(theirs)) = (&st.pages, &os.pages) else {
            return self.q.rebuild_from(os, other.t);
        };
        let shared = Arc::ptr_eq(mine, theirs);
        (st.first, st.cur_seg) = (os.first, os.first);
        for seg in os.first..os.cur_seg {
            let p = os.table[seg as usize & os.seg_mask];
            let at = seg as usize & st.seg_mask;
            if shared {
                mine.hold(p);
                st.table[at] = p;
            } else if let Some(page) = mine.take() {
                mine.write(page, &theirs.read(p));
                st.table[at] = page;
            } else {
                // No page free (never with `alloc`'s count): the queue form holds the same values.
                st.cur_seg = seg;
                st.release_all();
                return self.q.rebuild_from(os, other.t);
            }
            st.cur_seg = seg + 1;
        }
        (st.first, st.cur_seg, st.reach, st.pre) = (os.first, os.cur_seg, os.reach, os.pre);
        st.cur.copy_from_slice(&os.cur);
        (st.sq_head, st.sq_tail) = (os.sq_head, os.sq_tail);
        let mut at = os.sq_head;
        while at != os.sq_tail {
            st.sq_val[at] = os.sq_val[at];
            st.sq_seg[at] = os.sq_seg[at];
            at = (at + 1) & os.sq_mask;
        }
        st.on = true;
    }

    #[inline(always)]
    pub fn push(&mut self, v: f64, window: usize) -> f64 {
        if self.q.val.is_empty() || window <= 1 {
            return v;
        }
        let m = self.q.mask;
        let w = window.clamp(1, m.saturating_sub(1).max(1));
        if self.st.on {
            if !v.is_nan() && w >= SEG {
                let mut one = [v];
                self.stack_part(&mut one, w as u64);
                return one[0];
            }
            self.make_queue();
        }
        let q = &mut self.q;
        let n = self.t as u32;
        q.nan |= v.is_nan();
        while q.tail != q.head {
            let b = (q.tail + m) & m;
            if q.val[b] <= v {
                q.tail = b;
            } else {
                break;
            }
        }
        q.val[q.tail] = v;
        q.idx[q.tail] = n;
        q.tail = (q.tail + 1) & m;
        while q.head != q.tail && n.wrapping_sub(q.idx[q.head]) >= w as u32 {
            q.head = (q.head + 1) & m;
        }
        self.t += 1;
        if q.head == q.tail {
            q.head = (q.tail + m) & m;
        }
        q.val[q.head]
    }

    /// `push` for each value of `v` in turn, each replaced by what `push` returns, bit for bit.
    pub fn push_block(&mut self, v: &mut [f64], window: usize) {
        if self.q.val.is_empty() || window <= 1 {
            return;
        }
        if v.len() < PUSH_BELOW && !self.st.on {
            for x in v.iter_mut() {
                *x = self.push(*x, window);
            }
            return;
        }
        let w = window.clamp(1, self.q.mask.saturating_sub(1).max(1));
        // Measured: in parts under `SEG` the two-stack form is no faster than the queue with many
        // queues side by side, and in the module at 384 kHz / 32 it was slower, linked or not.
        let stack_ok = v.len() >= SEG;
        let mut rest = v;
        while !rest.is_empty() {
            if self.st.on && w < SEG {
                self.make_queue();
            }
            // The two-stack form works a segment at a time; the queue form's parts are no longer
            // than the window, so that their own samples are all in each window.
            let len = if self.st.on { SEG - (self.t as usize & (SEG - 1)) } else { CHUNK.min(w) };
            let len = len.min(rest.len());
            let (part, next) = std::mem::take(&mut rest).split_at_mut(len);
            if self.st.on {
                if !part.iter().fold(false, |any, x| any | x.is_nan()) {
                    self.stack_part(part, w as u64);
                    rest = next;
                    continue;
                }
                self.make_queue();
            }
            self.queue_part(part, w);
            if stack_ok && self.st.pages.is_some() && w >= SEG && !self.q.nan {
                self.make_stack();
            }
            rest = next;
        }
    }

    /// The two-stack form for the values of `v`, all in the current segment, none NaN, with a
    /// window of `SEG` or more: the oldest segment's suffix maximum at the first value in range,
    /// the largest of the segments between, the current segment's running maximum, in time
    /// order with the newer winning ties.
    fn stack_part(&mut self, v: &mut [f64], w: u64) {
        let s0 = self.t;
        let len = v.len();
        let Stack { pages, table, seg_mask, first, cur_seg, reach, cur, pre, sq_val, sq_seg, sq_head, sq_tail, sq_mask, .. } = &mut self.st;
        let Some(pages) = pages.as_deref() else {
            return;
        };
        let cs = s0 >> 6;
        let c0 = (s0 & 63) as usize;
        cur[c0..c0 + len].copy_from_slice(v);
        let run = prefix(&cur[c0..], len, *pre);
        *pre = run[len - 1];
        // A window that shrank: the oldest in range moves on to it at once.
        *reach = (*reach).min(w);
        let mut i = 0;
        while i < len {
            // A run of values whose oldest in range is in one segment (the oldest only moves on).
            let l = s0 + i as u64 + 1 - (*reach + 1).min(w);
            let h = l >> 6;
            // Pages of segments before the oldest in range are not read again.
            while *first < h.min(cs) {
                pages.release(table[*first as usize & *seg_mask]);
                *first += 1;
            }
            if h >= cs {
                // All in the current segment: its running maximum.
                *reach = (*reach + (len - i) as u64).min(w);
                v[i..].copy_from_slice(&run[i..len]);
                break;
            }
            while *sq_head != *sq_tail && sq_seg[*sq_head] <= h {
                *sq_head = (*sq_head + 1) & *sq_mask;
            }
            let mid = if *sq_head != *sq_tail { sq_val[*sq_head] } else { f64::NEG_INFINITY };
            let page = pages.page(table[h as usize & *seg_mask]);
            if *reach == w {
                // The window is full: the oldest in range moves on one a sample, through the page.
                let at = (l & 63) as usize;
                let m = (SEG - at).min(len - i);
                for ((out, cell), run) in v[i..i + m].iter_mut().zip(&page[at..at + m]).zip(&run[i..i + m]) {
                    *out = later(later(f64::from_bits(cell.load(Relaxed)), mid), *run);
                }
                i += m;
            } else {
                // The window fills: the oldest in range stays until it is full.
                let a = later(f64::from_bits(page[(l & 63) as usize].load(Relaxed)), mid);
                let m = ((w - *reach) as usize).min(len - i);
                *reach += m as u64;
                for (out, run) in v[i..i + m].iter_mut().zip(&run[i..i + m]) {
                    *out = later(a, *run);
                }
                i += m;
            }
        }
        self.t = s0 + len as u64;
        if c0 + len == SEG {
            let mut x = [0.0; SEG];
            x.copy_from_slice(&cur[..SEG]);
            let suf = suffix(&x);
            let Some(page) = pages.take() else {
                // No page free (never with `alloc`'s count): the queue form holds the same values.
                return self.make_queue();
            };
            pages.write(page, &suf);
            table[cs as usize & *seg_mask] = page;
            *cur_seg = cs + 1;
            *pre = f64::NEG_INFINITY;
            self.st.push_segment_max(suf[0], cs);
        }
    }

    /// From the two-stack form to the queue form, with the same values.
    fn make_queue(&mut self) {
        self.q.rebuild_from(&self.st, self.t);
        self.st.release_all();
        self.st.on = false;
    }

    /// From the queue form (no NaN in it) to the two-stack form. A value the queue no longer
    /// holds was taken out by a later one at least as large, in range wherever it is: it never
    /// decides a maximum again, so its place holds minus infinity, and the range starts at the
    /// queue's head.
    fn make_stack(&mut self) {
        let (t, q, st) = (self.t, &self.q, &mut self.st);
        let Some(pages) = st.pages.clone() else {
            return;
        };
        let n = t as u32;
        let l = if q.head != q.tail { t - n.wrapping_sub(q.idx[q.head]) as u64 } else { t };
        (st.reach, st.first, st.cur_seg, st.sq_head, st.sq_tail) = (t - l, l >> 6, l >> 6, 0, 0);
        let mut at = q.head;
        for seg in (l >> 6)..=(t >> 6) {
            let mut x = [f64::NEG_INFINITY; SEG];
            while at != q.tail {
                let s = t - n.wrapping_sub(q.idx[at]) as u64;
                if s >> 6 != seg {
                    break;
                }
                x[(s & 63) as usize] = q.val[at];
                at = (at + 1) & q.mask;
            }
            if seg < t >> 6 {
                let Some(page) = pages.take() else {
                    st.release_all();
                    return;
                };
                let suf = suffix(&x);
                pages.write(page, &suf);
                st.table[seg as usize & st.seg_mask] = page;
                st.cur_seg = seg + 1;
                st.push_segment_max(suf[0], seg);
            } else {
                st.cur[..SEG].copy_from_slice(&x);
                st.pre = x[..(t & 63) as usize].iter().fold(f64::NEG_INFINITY, |p, &v| if p <= v { v } else { p });
            }
        }
        st.on = true;
    }

    /// The queue form for one part, no longer than the window: without data-dependent branches
    /// a sample. The queue's own entries give the older part of each window (one may leave a
    /// sample), a running maximum the block's part, the newer winning a tie as `push`'s `<=`
    /// makes it; then the queue keeps its entries over the block's largest and the block's own
    /// strict suffix maxima. A NaN in the queue or the block takes `push` itself.
    #[inline]
    fn queue_part(&mut self, v: &mut [f64], w: usize) {
        let m = self.q.mask;
        if self.q.nan {
            let (mut at, mut clean) = (self.q.head, true);
            while clean && at != self.q.tail {
                clean = !self.q.val[at].is_nan();
                at = (at + 1) & m;
            }
            self.q.nan = !clean;
        }
        if self.q.nan || v.iter().fold(false, |any, x| any | x.is_nan()) {
            for x in v.iter_mut() {
                *x = self.push(*x, w);
            }
            return;
        }
        let w = w as u32;
        let len = v.len();
        let mut x = [0.0f64; CHUNK];
        x[..len].copy_from_slice(v);
        let q = &mut self.q;
        let (val, idx) = (&mut q.val[..], &mut q.idx[..]);
        let n0 = self.t as u32;
        let end = q.tail;
        let mut head = q.head;
        while head != end && n0.wrapping_sub(idx[head]) >= w {
            head = (head + 1) & m;
        }
        // Entry `k` from the head now leaves at sample `w - (n0 - idx)` of the part (at least 1),
        // later entries later: one a sample at most, as `push` takes them. Marked first, so that
        // no sample's head waits on the load of the one before.
        let mut leaves = [0u8; CHUNK];
        let mut at = head;
        while at != end {
            let leave = (w - n0.wrapping_sub(idx[at])) as usize;
            if leave >= len {
                break;
            }
            leaves[leave] = 1;
            at = (at + 1) & m;
        }
        let mut top = f64::NEG_INFINITY;
        for (i, out) in v.iter_mut().enumerate() {
            head = (head + leaves[i] as usize) & m;
            let old = if head != end { val[head] } else { f64::NEG_INFINITY };
            top = if top <= x[i] { x[i] } else { top };
            *out = if old <= top { top } else { old };
        }
        // The queue falls strictly from its head: the entries over the part's largest are a
        // prefix, so the rest is taken from the tail, each entry once (as push pops).
        let mut tail = end;
        while tail != head && val[tail.wrapping_sub(1) & m] <= top {
            tail = tail.wrapping_sub(1) & m;
        }
        let mut later = [f64::NEG_INFINITY; CHUNK];
        let mut s = f64::NEG_INFINITY;
        for j in (0..len).rev() {
            later[j] = s;
            // Read only through `>`, where the sign of a zero makes no difference (no NaN here).
            s = s.max(x[j]);
        }
        for j in 0..len {
            val[tail] = x[j];
            idx[tail] = n0.wrapping_add(j as u32);
            // The newest stays whatever it is (even -inf, which nothing later has taken out).
            tail = (tail + (x[j] > later[j] || j + 1 == len) as usize) & m;
        }
        q.tail = tail;
        q.head = head;
        self.t += len as u64;
    }
}

// ---------------------------------------------------------------------------------------------


// ---------------------------------------------------------------------------------------------

/// Second-order Butterworth high- or low-pass (transposed direct form II, f64), or a wire.
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    s: [f64; 2],
    on: bool,
}

impl Biquad {
    /// `high`: high-pass, else low-pass. `on = false` passes the signal unchanged.
    pub fn design(&mut self, high: bool, f: f64, sr: f64, on: bool) {
        self.on = on;
        if !on {
            return;
        }
        let f = f.clamp(1.0, 0.45 * sr);
        let w = std::f64::consts::TAU * f / sr;
        let (sn, cs) = w.sin_cos();
        let alpha = sn / std::f64::consts::SQRT_2; // Q = 1/sqrt(2)
        let a0 = 1.0 + alpha;
        let (b0, b1) = if high { ((1.0 + cs) / 2.0, -(1.0 + cs)) } else { ((1.0 - cs) / 2.0, 1.0 - cs) };
        self.b = [b0 / a0, b1 / a0, b0 / a0];
        self.a = [-2.0 * cs / a0, (1.0 - alpha) / a0];
    }

    pub fn clear(&mut self) {
        self.s = [0.0; 2];
    }

    #[inline]
    pub fn run(&mut self, x: f64) -> f64 {
        if !self.on {
            return x;
        }
        let y = self.b[0] * x + self.s[0];
        self.s[0] = self.b[1] * x - self.a[0] * y + self.s[1];
        self.s[1] = self.b[2] * x - self.a[1] * y;
        if self.s[0].abs() < 1.0e-30 {
            self.s[0] = 0.0;
        }
        if self.s[1].abs() < 1.0e-30 {
            self.s[1] = 0.0;
        }
        y
    }
}

// ---------------------------------------------------------------------------------------------

/// Moving average over the last `len` values (look-ahead ramp). After a hold of the same
/// length it makes a step into a straight ramp that reaches the held value exactly `len - 1`
/// samples later: with an audio delay of `len - 1`, the ramp ends on the onset sample.
/// The running sum is recomputed once per ring turn, so it never drifts.
#[derive(Default)]
pub struct BoxAvg {
    buf: Vec<f64>,
    mask: usize,
    pos: usize,
    len: usize,
    sum: f64,
    turn: usize,
    /// Values stored since the history was last set, up to the ring's length: the slots before
    /// them read as `base` (`begin`). `clear` and `fill` write the whole ring, as 5334247 does,
    /// so that the first block after a reset has nothing to write.
    filled: usize,
    base: f64,
}

impl BoxAvg {
    pub fn alloc(&mut self, len: usize) {
        let cap = len.max(4).next_power_of_two();
        self.buf = vec![0.0; cap];
        self.mask = cap - 1;
        self.clear();
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
        self.filled = self.buf.len();
        self.base = 0.0;
        self.pos = 0;
        self.len = 0;
        self.sum = 0.0;
        self.turn = 0;
    }

    /// Before `n` calls of `push` with the window `len`: writes `base` into the slots they read
    /// that were not stored since the history was set, and counts the `n` as stored. A ring
    /// that is full costs one comparison.
    #[inline]
    pub fn begin(&mut self, len: usize, n: usize) {
        let cap = self.buf.len();
        if self.filled >= cap {
            return;
        }
        let m = self.mask;
        let len = len.min(m);
        if len > 1 {
            // Push `i` reads the slot `len - i` behind `pos`; the first push of a new window
            // adds up all `len - 1` slots behind `pos` (a sum by ring turn comes only after a
            // full turn of pushes, when nothing is unstored).
            let newest = if len != self.len { self.filled + 1 } else { (len - n.min(len)).max(self.filled) + 1 };
            for k in newest..=len {
                self.buf[(self.pos + cap - k) & m] = self.base;
            }
        }
        self.filled = (self.filled + n).min(cap);
    }

    /// Fills the history with `v` (a reset to a known state).
    pub fn fill(&mut self, v: f64) {
        self.buf.fill(v);
        self.filled = self.buf.len();
        self.base = v;
        self.len = 0;
    }

    #[inline]
    pub fn push(&mut self, v: f64, len: usize) -> f64 {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Hold then average: the ramp reaches the held step exactly on the delayed onset.
    #[test]
    fn hold_and_ramp_land_on_the_onset() {
        let w = 49;
        let (mut h, mut b, mut d) = (SlideMax::default(), BoxAvg::default(), Delay::default());
        h.alloc(64);
        b.alloc(64);
        d.alloc(64);
        let mut out = Vec::new();
        for i in 0..300 {
            let x = if i >= 100 { 1.0 } else { 0.0 };
            let level = b.push(h.push(x, w), w);
            let audio = d.push(x as f32, w - 1);
            out.push((level, audio));
        }
        // Every delayed sample sees a level at least as high as itself: never late.
        assert!(out.iter().all(|(l, a)| *l >= *a as f64 - 1e-12));
        // The ramp starts exactly w-1 samples before the onset and is straight.
        let onset = 100 + w - 1;
        assert!((out[onset].0 - 1.0).abs() < 1e-12 && out[100 - 1].0 == 0.0);
        assert!((out[100 + (w - 1) / 2].0 - 0.5 - 0.5 / w as f64).abs() < 1e-9);
    }
}
