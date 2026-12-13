//! 1x / 2x / 4x / 8x oversampling with minimum-phase (polyphase IIR) or linear-phase (FIR)
//! half-band stages, and a matched dry path.
//!
//! Replaces `DSP/Resampler.h`, whose filters come from the original's framework. The structure
//! and specification are the same: cascaded 2x stages, stage n designed with transition width
//! 0.05 / 0.06 (up / down) for the first stage and 0.10 / 0.12 after it (normalised to the
//! stage's high rate), stop-band -90 / -75 dB for the first stage and 10 dB less per later
//! stage. The minimum-phase stages are the classic two-path all-pass half-band (elliptic
//! design, closed form). The linear-phase stages are Kaiser-windowed half-band FIRs (the
//! original uses an equiripple design), so their coefficients differ from the original's.
//!
//! The dry signals (Mix's dry and Delta's untouched input) each run through their own copy of the
//! same up/down chain with nothing in between, so they match the wet path in magnitude and phase,
//! not only in nominal delay.

use crate::lanes4::{F32x4, Mask4};
use std::f64::consts::PI;

/// Oversampling factor choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OsMode {
    X1 = 0,
    X2 = 1,
    X4 = 2,
    X8 = 3,
}

impl OsMode {
    pub fn from_index(i: i32) -> Self {
        match i.clamp(0, 3) {
            0 => OsMode::X1,
            1 => OsMode::X2,
            2 => OsMode::X4,
            _ => OsMode::X8,
        }
    }
    pub fn factor(self) -> usize {
        1 << (self as usize)
    }
    pub fn stages(self) -> usize {
        self as usize
    }
}

/// Resampling filter choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OsFilter {
    MinPhase = 0,
    LinPhase = 1,
}

impl OsFilter {
    pub fn from_index(i: i32) -> Self {
        if i >= 1 {
            OsFilter::LinPhase
        } else {
            OsFilter::MinPhase
        }
    }
}

/// Stage `n` (0-based) design: (up transition, up stop-band dB, down transition, down stop-band dB).
pub fn stage_spec(n: usize) -> (f64, f64, f64, f64) {
    let first = if n == 0 { 0.5 } else { 1.0 };
    (0.10 * first, -90.0 + 10.0 * n as f64, 0.12 * first, -75.0 + 10.0 * n as f64)
}

// ---------------------------------------------------------------------------------------------
// Design
// ---------------------------------------------------------------------------------------------

/// Two-path all-pass half-band design. Returns the coefficients of the first-order sections
/// (in z^-2 at the high rate), alternately for the direct and the delayed path.
pub fn design_iir_halfband(transition: f64, stop_db: f64) -> Vec<f64> {
    let wt = 2.0 * PI * transition;
    let ds = 10.0f64.powf(stop_db / 20.0);
    let k = ((PI - wt) / 4.0).tan().powi(2);
    let kp = (1.0 - k * k).sqrt();
    let e = (1.0 - kp.sqrt()) / (1.0 + kp.sqrt()) * 0.5;
    let q = e + 2.0 * e.powi(5) + 15.0 * e.powi(9) + 150.0 * e.powi(13);
    let k1 = ds * ds / (1.0 - ds * ds);
    let mut n = ((k1 * k1 / 16.0).ln() / q.ln()).ceil() as i32;
    if n % 2 == 0 {
        n += 1;
    }
    if n == 1 {
        n = 3;
    }
    let nn = (n - 1) / 2;
    let mut out = Vec::with_capacity(nn as usize);
    for i in 1..=nn {
        let mut num = 0.0;
        let mut m = 0i32;
        loop {
            let d = (-1.0f64).powi(m)
                * q.powi(m * (m + 1))
                * ((2 * m + 1) as f64 * PI * i as f64 / n as f64).sin();
            num += d;
            m += 1;
            if d.abs() <= 1e-100 || m > 200 {
                break;
            }
        }
        num *= 2.0 * q.powf(0.25);
        let mut den = 0.0;
        let mut m = 1i32;
        loop {
            let d = (-1.0f64).powi(m) * q.powi(m * m) * (m as f64 * 2.0 * PI * i as f64 / n as f64).cos();
            den += d;
            m += 1;
            if d.abs() <= 1e-100 || m > 200 {
                break;
            }
        }
        den = 1.0 + 2.0 * den;
        let wi = num / den;
        let api = ((1.0 - wi * wi * k) * (1.0 - wi * wi / k)).sqrt() / (1.0 + wi * wi);
        out.push((1.0 - api) / (1.0 + api));
    }
    out
}

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let h = x * 0.5;
    for k in 1..200 {
        term *= (h / k as f64) * (h / k as f64);
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// Kaiser-windowed half-band FIR (cut-off at a quarter of the high rate). The length is the
/// smallest 4k+3 (end taps non-zero, centre on an odd index) the Kaiser estimate allows; these are
/// the lengths that give the original's linear-phase latencies at 2x (49 samples) and close to
/// them at 4x and 8x. At this length the Kaiser design falls short of `stop_db` at the band edge
/// by up to about 2 dB (an equiripple design of the same length would not). Every second tap from
/// the centre is exactly zero.
pub fn design_fir_halfband(transition: f64, stop_db: f64) -> Vec<f64> {
    let a = -stop_db;
    let dw = 2.0 * PI * transition;
    let est = ((a - 7.95) / (2.285 * dw)).ceil() as usize + 1;
    let mut n = 3;
    while n < est {
        n += 4;
    }
    kaiser_halfband(n, a)
}

/// Designs of stage `n`, built once: (IIR up, IIR down, FIR up, FIR down).
fn stage_designs(n: usize) -> &'static StageDesign {
    static D: std::sync::OnceLock<Vec<StageDesign>> = std::sync::OnceLock::new();
    &D.get_or_init(|| {
        (0..3)
            .map(|n| {
                let (tu, au, td, ad) = stage_spec(n);
                StageDesign {
                    iir_up: design_iir_halfband(tu, au),
                    iir_down: design_iir_halfband(td, ad),
                    fir_up: design_fir_halfband(tu, au),
                    fir_down: design_fir_halfband(td, ad),
                }
            })
            .collect()
    })[n.min(2)]
}

struct StageDesign {
    iir_up: Vec<f64>,
    iir_down: Vec<f64>,
    fir_up: Vec<f64>,
    fir_down: Vec<f64>,
}

fn kaiser_halfband(n: usize, a: f64) -> Vec<f64> {
    let beta = if a > 50.0 {
        0.1102 * (a - 8.7)
    } else if a >= 21.0 {
        0.5842 * (a - 21.0).powf(0.4) + 0.07886 * (a - 21.0)
    } else {
        0.0
    };
    let m = (n - 1) / 2;
    let i0b = bessel_i0(beta);
    let mut h = vec![0.0f64; n];
    let mut odd_sum = 0.0;
    for (j, tap) in h.iter_mut().enumerate() {
        let off = j as i64 - m as i64;
        if off == 0 {
            *tap = 0.5;
        } else if off % 2 == 0 {
            *tap = 0.0;
        } else {
            let r = 2.0 * j as f64 / (n - 1) as f64 - 1.0;
            let w = bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / i0b;
            *tap = (PI * off as f64 / 2.0).sin() / (PI * off as f64) * w;
            odd_sum += *tap;
        }
    }
    // The two polyphase branches each sum to exactly 1/2, so DC passes with no image at the
    // high rate's Nyquist.
    for (j, tap) in h.iter_mut().enumerate() {
        if (j as i64 - m as i64) % 2 != 0 {
            *tap *= 0.5 / odd_sum;
        }
    }
    h
}

/// Phase delay (in high-rate samples) at a very low frequency of the two-path half-band.
fn iir_phase_delay(coeffs: &[f64]) -> f64 {
    let f = 0.0001;
    let w = 2.0 * PI * f;
    // H(z) = (A0(z^2) + z^-1 A1(z^2)) / 2.
    let allpass = |a: f64, w2: f64| -> (f64, f64) {
        // (a + z^-1) / (1 + a z^-1) at z = e^{j w2}
        let (c, s) = (w2.cos(), -w2.sin());
        let (nr, ni) = (a + c, s);
        let (dr, di) = (1.0 + a * c, a * s);
        let den = dr * dr + di * di;
        ((nr * dr + ni * di) / den, (ni * dr - nr * di) / den)
    };
    let mul = |x: (f64, f64), y: (f64, f64)| (x.0 * y.0 - x.1 * y.1, x.0 * y.1 + x.1 * y.0);
    let mut p0 = (1.0, 0.0);
    let mut p1 = (w.cos(), -w.sin());
    for (i, &a) in coeffs.iter().enumerate() {
        if i % 2 == 0 {
            p0 = mul(p0, allpass(a, 2.0 * w));
        } else {
            p1 = mul(p1, allpass(a, 2.0 * w));
        }
    }
    let h = (0.5 * (p0.0 + p1.0), 0.5 * (p0.1 + p1.1));
    -h.1.atan2(h.0) / w
}

// ---------------------------------------------------------------------------------------------
// Stages
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct IirPath {
    direct: Vec<f32>,
    delayed: Vec<f32>,
}

impl IirPath {
    fn new(c: &[f64]) -> Self {
        Self {
            direct: c.iter().step_by(2).map(|&a| a as f32).collect(),
            delayed: c.iter().skip(1).step_by(2).map(|&a| a as f32).collect(),
        }
    }
}

/// The four all-pass chains of a stage as lanes: left direct, left delayed, right direct, right
/// delayed. A lane whose path has fewer sections passes the extra sections by unchanged (input
/// and state). Each lane does what the per-channel chain did: `y = a x + s; s = x - a y`.
#[derive(Clone, Debug)]
struct Chains4 {
    coef: Vec<[f32; 4]>,
    on: Vec<[bool; 4]>,
    state: Vec<[f32; 4]>,
}

/// Most sections of one path of any stage.
const MAX_SECTIONS: usize = 8;

impl Chains4 {
    fn new(p: &IirPath) -> Self {
        let n = p.direct.len().max(p.delayed.len());
        assert!(n <= MAX_SECTIONS, "{n} all-pass sections");
        let coef = (0..n)
            .map(|k| {
                let d = p.direct.get(k).copied().unwrap_or(0.0);
                let e = p.delayed.get(k).copied().unwrap_or(0.0);
                [d, e, d, e]
            })
            .collect();
        let on = (0..n)
            .map(|k| {
                let (d, e) = (k < p.direct.len(), k < p.delayed.len());
                [d, e, d, e]
            })
            .collect();
        Self { coef, on, state: vec![[0.0; 4]; n] }
    }

    fn reset(&mut self) {
        self.state.fill([0.0; 4]);
    }

    /// Runs `f` with the coefficients, flags and state as lanes and the number of sections all
    /// four lanes run, then keeps the state.
    #[inline(always)]
    fn with(&mut self, f: impl FnOnce(&[F32x4], &[Mask4], &mut [F32x4], usize)) {
        let n = self.coef.len();
        let full = self.on.iter().take_while(|o| o.iter().all(|&b| b)).count();
        let mut c = [F32x4::splat(0.0); MAX_SECTIONS];
        let mut m = [Mask4::new([false; 4]); MAX_SECTIONS];
        let mut s = [F32x4::splat(0.0); MAX_SECTIONS];
        for (((c, m), s), ((coef, on), state)) in c.iter_mut().zip(&mut m).zip(&mut s).zip(self.coef.iter().zip(&self.on).zip(&self.state)) {
            *c = F32x4::from_array(*coef);
            *m = Mask4::new(*on);
            *s = F32x4::from_array(*state);
        }
        f(&c[..n], &m[..n], &mut s[..n], full);
        for (st, s) in self.state.iter_mut().zip(&s) {
            *st = s.to_array();
        }
    }
}

/// One sample through the four chains: the first `full` sections run in every lane, the rest
/// only in the lanes their flags name.
#[inline(always)]
fn allpass4(coef: &[F32x4], on: &[Mask4], state: &mut [F32x4], full: usize, mut x: F32x4) -> F32x4 {
    let (cf, cp) = coef.split_at(full);
    let (sf, sp) = state.split_at_mut(full);
    for (a, s) in cf.iter().zip(sf.iter_mut()) {
        let y = a.mul(x).add_first(*s);
        *s = x.sub(a.mul(y));
        x = y;
    }
    for ((a, m), s) in cp.iter().zip(&on[full..]).zip(sp.iter_mut()) {
        let y = a.mul(x).add_first(*s);
        let ns = x.sub(a.mul(y));
        *s = ns.pick(*m, *s);
        x = y.pick(*m, x);
    }
    x
}

#[derive(Clone, Debug)]
struct IirStage {
    up: Chains4,
    down: Chains4,
    delay_down: [f32; 2],
    latency: f64,
}

impl IirStage {
    fn new(n: usize) -> Self {
        let d = stage_designs(n);
        let (cu, cd) = (&d.iir_up, &d.iir_down);
        let latency = iir_phase_delay(cu) + iir_phase_delay(cd);
        Self { up: Chains4::new(&IirPath::new(cu)), down: Chains4::new(&IirPath::new(cd)), delay_down: [0.0; 2], latency }
    }

    fn reset(&mut self) {
        self.up.reset();
        self.down.reset();
        self.delay_down = [0.0; 2];
    }

    fn up(&mut self, input: [&[f32]; 2], out: [&mut [f32]; 2]) {
        let [o0, o1] = out;
        let n = input[0].len().min(input[1].len());
        self.up.with(|c, m, s, full| {
            for i in 0..n {
                let (l, r) = (input[0][i], input[1][i]);
                let y = allpass4(c, m, s, full, F32x4::from_array([l, l, r, r])).to_array();
                o0[2 * i] = y[0];
                o0[2 * i + 1] = y[1];
                o1[2 * i] = y[2];
                o1[2 * i + 1] = y[3];
            }
        });
    }

    fn down(&mut self, input: [&[f32]; 2], out: [&mut [f32]; 2]) {
        let [o0, o1] = out;
        let n = o0.len().min(o1.len());
        let dd = &mut self.delay_down;
        self.down.with(|c, m, s, full| {
            for i in 0..n {
                let x = [input[0][2 * i], input[0][2 * i + 1], input[1][2 * i], input[1][2 * i + 1]];
                let y = allpass4(c, m, s, full, F32x4::from_array(x)).to_array();
                // The reference's optimised build added `direct + delayed` (its source said the reverse,
                // which its debug build kept on aarch64): where both are NaN, that picks which one is heard.
                #[cfg(any(not(debug_assertions), target_arch = "x86_64"))]
                let (v0, v1) = (crate::lanes4::add_first(y[0], dd[0]), crate::lanes4::add_first(y[2], dd[1]));
                #[cfg(all(debug_assertions, not(target_arch = "x86_64")))]
                let (v0, v1) = (dd[0] + y[0], dd[1] + y[2]);
                o0[i] = v0 * 0.5;
                dd[0] = y[1];
                o1[i] = v1 * 0.5;
                dd[1] = y[3];
            }
        });
    }
}

/// Inputs (up) or outputs (down) per pass of a FIR stage: the history buffers hold the samples
/// the taps reach back plus one chunk, so every window is one contiguous slice.
const FIR_CHUNK: usize = 256;

/// A tap as (input phase, samples back in that phase, coefficient). The up stage has one phase;
/// the down stage reads its even-indexed inputs as phase 0 and its odd-indexed ones as phase 1.
type Tap = (usize, usize, f32);

/// `out[k] = 0 + h0 x0 + h1 x1 + ...` over the taps in order, for the `4 V` outputs from `base`
/// on: output `k` reads `bufs[phase][base + k - back]`. Each output is one lane and keeps the
/// scalar sum's order (newest tap first, as the taps are listed).
#[inline(always)]
fn fir_lanes<const V: usize, const UP: bool>(taps: &[Tap], bufs: [&[f32]; 2], base: usize) -> [[f32; 4]; V] {
    let mut acc = [F32x4::splat(0.0); V];
    for &(p, back, h) in taps {
        let hv = F32x4::splat(h);
        let src = &bufs[p][base - back..base - back + 4 * V];
        for (v, a) in acc.iter_mut().enumerate() {
            let p = hv.mul(F32x4::load(&src[4 * v..]));
            // Where both are NaN the sum keeps the NaN the reference build kept: the running
            // sum's on aarch64; on x86_64 the product's in the up stage and the sum's in the down
            // stage (the order its two scalar loops were compiled in).
            #[cfg(target_arch = "x86_64")]
            let s = if UP || cfg!(debug_assertions) { p.add_first(*a) } else { a.add_first(p) };
            #[cfg(not(target_arch = "x86_64"))]
            let s = a.add(p);
            *a = s;
        }
    }
    // a plain loop: `array::map` here was left out of line in some builds, inside the FIR loop
    let mut out = [[0.0f32; 4]; V];
    for (o, a) in out.iter_mut().zip(acc) {
        *o = a.to_array();
    }
    out
}

/// [`fir_lanes`] over `n` outputs from `base`, written by `put(k, value)`.
#[inline(always)]
fn fir_run<const UP: bool>(taps: &[Tap], bufs: [&[f32]; 2], base: usize, n: usize, mut put: impl FnMut(usize, f32)) {
    let mut k = 0;
    while k + 32 <= n {
        for (v, a) in fir_lanes::<8, UP>(taps, bufs, base + k).iter().enumerate() {
            for (j, &y) in a.iter().enumerate() {
                put(k + 4 * v + j, y);
            }
        }
        k += 32;
    }
    while k + 16 <= n {
        for (v, a) in fir_lanes::<4, UP>(taps, bufs, base + k).iter().enumerate() {
            for (j, &y) in a.iter().enumerate() {
                put(k + 4 * v + j, y);
            }
        }
        k += 16;
    }
    while k + 4 <= n {
        for (j, &y) in fir_lanes::<1, UP>(taps, bufs, base + k)[0].iter().enumerate() {
            put(k + j, y);
        }
        k += 4;
    }
    while k < n {
        let mut acc = 0.0f32;
        for &(p, back, h) in taps {
            let p = h * bufs[p][base + k - back];
            // the order of the lanes above (see there)
            #[cfg(target_arch = "x86_64")]
            let s = if UP || cfg!(debug_assertions) { crate::lanes4::add_first(p, acc) } else { crate::lanes4::add_first(acc, p) };
            #[cfg(not(target_arch = "x86_64"))]
            let s = crate::lanes4::add_first(acc, p);
            acc = s;
        }
        put(k, acc);
        k += 1;
    }
}

#[derive(Clone, Debug)]
struct FirStage {
    /// Up: the non-zero even-index taps h[2k] times 2 (the zero-stuffing gain), newest first.
    up_taps: Vec<Tap>,
    /// Up: the centre tap's delay in low-rate samples.
    up_centre: usize,
    /// Down: every non-zero tap, newest first.
    down_taps: Vec<Tap>,
    /// Up: per channel, the last `up_taps.len() - 1` inputs, then room for a chunk.
    up_buf: [Vec<f32>; 2],
    up_hist: usize,
    /// Down: per channel and phase, the history the taps reach, then room for a chunk.
    dn_buf: [[Vec<f32>; 2]; 2],
    dn_hist: usize,
    latency: f64,
}

impl FirStage {
    fn new(n: usize) -> Self {
        let d = stage_designs(n);
        let (hu, hd) = (&d.fir_up, &d.fir_down);
        let mu = (hu.len() - 1) / 2;
        let md = (hd.len() - 1) / 2;
        let up_taps: Vec<Tap> = hu.iter().step_by(2).enumerate().map(|(t, &h)| (0, t, (2.0 * h) as f32)).collect();
        // Input 2i - j: even j reads even input i - j/2, odd j odd input i - (j + 1)/2.
        let down_taps: Vec<Tap> = hd
            .iter()
            .enumerate()
            .filter(|(_, &h)| h != 0.0)
            .map(|(j, &h)| if j % 2 == 0 { (0, j / 2, h as f32) } else { (1, j.div_ceil(2), h as f32) })
            .collect();
        let up_hist = up_taps.len() - 1;
        let dn_hist = down_taps.iter().map(|t| t.1).max().unwrap_or(0);
        let buf = |h: usize| vec![0.0f32; h + FIR_CHUNK];
        Self {
            up_centre: (mu - 1) / 2,
            up_buf: [buf(up_hist), buf(up_hist)],
            up_hist,
            dn_buf: [[buf(dn_hist), buf(dn_hist)], [buf(dn_hist), buf(dn_hist)]],
            dn_hist,
            up_taps,
            down_taps,
            latency: (mu + md) as f64,
        }
    }

    fn reset(&mut self) {
        for b in self.up_buf.iter_mut().chain(self.dn_buf.iter_mut().flatten()) {
            b.fill(0.0);
        }
    }

    fn up(&mut self, ch: usize, input: &[f32], out: &mut [f32]) {
        let hh = self.up_hist;
        let buf = &mut self.up_buf[ch];
        for (c, chunk) in input.chunks(FIR_CHUNK).enumerate() {
            let n = chunk.len();
            buf[hh..hh + n].copy_from_slice(chunk);
            let o = &mut out[2 * c * FIR_CHUNK..2 * (c * FIR_CHUNK + n)];
            fir_run::<true>(&self.up_taps, [buf.as_slice(), buf.as_slice()], hh, n, |k, y| o[2 * k] = y);
            for k in 0..n {
                o[2 * k + 1] = buf[hh + k - self.up_centre];
            }
            buf.copy_within(n..n + hh, 0);
        }
    }

    fn down(&mut self, ch: usize, input: &[f32], out: &mut [f32]) {
        let hd = self.dn_hist;
        let [e, o] = &mut self.dn_buf[ch];
        for (c, oc) in out.chunks_mut(FIR_CHUNK).enumerate() {
            let n = oc.len();
            let inp = &input[2 * c * FIR_CHUNK..2 * (c * FIR_CHUNK + n)];
            for k in 0..n {
                e[hd + k] = inp[2 * k];
                o[hd + k] = inp[2 * k + 1];
            }
            fir_run::<false>(&self.down_taps, [e.as_slice(), o.as_slice()], hd, n, |k, y| oc[k] = y);
            e.copy_within(n..n + hd, 0);
            o.copy_within(n..n + hd, 0);
        }
    }
}

#[derive(Clone, Debug)]
enum Stage {
    Iir(IirStage),
    Fir(FirStage),
}

impl Stage {
    fn reset(&mut self) {
        match self {
            Stage::Iir(s) => s.reset(),
            Stage::Fir(s) => s.reset(),
        }
    }
    fn up(&mut self, input: [&[f32]; 2], out: [&mut [f32]; 2]) {
        match self {
            Stage::Iir(s) => s.up(input, out),
            Stage::Fir(s) => {
                let [o0, o1] = out;
                s.up(0, input[0], o0);
                s.up(1, input[1], o1);
            }
        }
    }
    fn down(&mut self, input: [&[f32]; 2], out: [&mut [f32]; 2]) {
        match self {
            Stage::Iir(s) => s.down(input, out),
            Stage::Fir(s) => {
                let [o0, o1] = out;
                s.down(0, input[0], o0);
                s.down(1, input[1], o1);
            }
        }
    }
    /// Up plus down latency, in samples of this stage's high rate.
    fn latency(&self) -> f64 {
        match self {
            Stage::Iir(s) => s.latency,
            Stage::Fir(s) => s.latency,
        }
    }
}

/// One oversampler per factor and filter: `[factor 2/4/8][min, lin]`, each with its own stages.
#[derive(Clone, Debug)]
struct Chain {
    sets: Vec<Vec<Stage>>,
}

impl Chain {
    fn new() -> Self {
        let mut sets = Vec::with_capacity(6);
        for stages in 1..=3 {
            for f in 0..2 {
                let set: Vec<Stage> = (0..stages)
                    .map(|n| if f == 0 { Stage::Iir(IirStage::new(n)) } else { Stage::Fir(FirStage::new(n)) })
                    .collect();
                sets.push(set);
            }
        }
        Self { sets }
    }
    fn get(&mut self, mode: OsMode, filter: OsFilter) -> Option<&mut Vec<Stage>> {
        if mode == OsMode::X1 {
            return None;
        }
        self.sets.get_mut((mode.stages() - 1) * 2 + filter as usize)
    }
    fn reset(&mut self) {
        for set in &mut self.sets {
            for s in set {
                s.reset();
            }
        }
    }
}

/// Fractional latency in base-rate samples of a configuration.
pub fn latency_samples(mode: OsMode, filter: OsFilter) -> f64 {
    let mut total = 0.0;
    let mut order = 1.0;
    for n in 0..mode.stages() {
        order *= 2.0;
        let stage = match filter {
            OsFilter::MinPhase => Stage::Iir(IirStage::new(n)),
            OsFilter::LinPhase => Stage::Fir(FirStage::new(n)),
        };
        total += stage.latency() / order;
    }
    total
}

/// Ping-pong work buffers, stereo, sized for the highest factor.
struct Work {
    a: [Vec<f32>; 2],
    b: [Vec<f32>; 2],
}

impl Work {
    fn new(len: usize) -> Self {
        Self { a: [vec![0.0; len], vec![0.0; len]], b: [vec![0.0; len], vec![0.0; len]] }
    }
}

/// Wet, dry and reference chains with their work buffers.
pub struct Multirate {
    wet: Chain,
    dry: Chain,
    reference: Chain,
    mode: OsMode,
    filter: OsFilter,
    latency: [[f64; 2]; 4],
    max_block: usize,
    work: Work,
    aux: Work,
    /// Length of the oversampled block held in the wet work buffer.
    os_len: usize,
}

impl Multirate {
    pub fn new(max_block: usize) -> Self {
        let max_block = max_block.max(1);
        let mut latency = [[0.0; 2]; 4];
        for (m, row) in latency.iter_mut().enumerate() {
            for (f, l) in row.iter_mut().enumerate() {
                *l = latency_samples(OsMode::from_index(m as i32), OsFilter::from_index(f as i32));
            }
        }
        Self {
            wet: Chain::new(),
            dry: Chain::new(),
            reference: Chain::new(),
            mode: OsMode::X2,
            filter: OsFilter::MinPhase,
            latency,
            max_block,
            work: Work::new(max_block * 8),
            aux: Work::new(max_block * 8),
            os_len: 0,
        }
    }

    pub fn max_block(&self) -> usize {
        self.max_block
    }

    pub fn reset(&mut self) {
        self.wet.reset();
        self.dry.reset();
        self.reference.reset();
    }

    pub fn reset_reference(&mut self) {
        self.reference.reset();
    }

    pub fn reset_dry(&mut self) {
        self.dry.reset();
    }

    /// Returns true (and clears every chain) when the configuration changed.
    pub fn set_config(&mut self, mode: OsMode, filter: OsFilter) -> bool {
        if mode == self.mode && filter == self.filter {
            return false;
        }
        self.mode = mode;
        self.filter = filter;
        self.reset();
        true
    }

    pub fn mode(&self) -> OsMode {
        self.mode
    }

    pub fn factor(&self) -> usize {
        self.mode.factor()
    }

    pub fn latency_for(&self, mode: OsMode, filter: OsFilter) -> f64 {
        self.latency[mode as usize][filter as usize]
    }

    fn run_up(stages: &mut [Stage], work: &mut Work, n: usize) -> usize {
        let mut len = n;
        for stage in stages.iter_mut() {
            let ([a0, a1], [b0, b1]) = (&work.a, &mut work.b);
            stage.up([&a0[..len], &a1[..len]], [&mut b0[..2 * len], &mut b1[..2 * len]]);
            std::mem::swap(&mut work.a, &mut work.b);
            len *= 2;
        }
        len
    }

    fn run_down(stages: &mut [Stage], work: &mut Work, mut len: usize) {
        for stage in stages.iter_mut().rev() {
            let ([a0, a1], [b0, b1]) = (&work.a, &mut work.b);
            stage.down([&a0[..len], &a1[..len]], [&mut b0[..len / 2], &mut b1[..len / 2]]);
            std::mem::swap(&mut work.a, &mut work.b);
            len /= 2;
        }
    }

    /// Upsamples a block into the wet work buffer; returns the oversampled length.
    pub fn upsample(&mut self, l: &[f32], r: &[f32]) -> usize {
        let n = l.len().min(r.len()).min(self.max_block);
        self.work.a[0][..n].copy_from_slice(&l[..n]);
        self.work.a[1][..n].copy_from_slice(&r[..n]);
        let (mode, filter) = (self.mode, self.filter);
        self.os_len = match self.wet.get(mode, filter) {
            Some(stages) => Self::run_up(stages, &mut self.work, n),
            None => n,
        };
        self.os_len
    }

    /// The oversampled wet block, stereo.
    pub fn os_block(&mut self) -> (&mut [f32], &mut [f32]) {
        let len = self.os_len;
        let (a, b) = self.work.a.split_at_mut(1);
        (&mut a[0][..len], &mut b[0][..len])
    }

    /// Downsamples the wet work buffer into `l`/`r`.
    pub fn downsample(&mut self, l: &mut [f32], r: &mut [f32]) {
        let (mode, filter) = (self.mode, self.filter);
        let len = self.os_len;
        if let Some(stages) = self.wet.get(mode, filter) {
            Self::run_down(stages, &mut self.work, len);
        }
        let n = len / mode.factor();
        let n = n.min(l.len()).min(r.len());
        l[..n].copy_from_slice(&self.work.a[0][..n]);
        r[..n].copy_from_slice(&self.work.a[1][..n]);
    }

    fn align(chain: &mut Chain, aux: &mut Work, mode: OsMode, filter: OsFilter, l: &mut [f32], r: &mut [f32]) {
        let Some(stages) = chain.get(mode, filter) else {
            return;
        };
        let n = l.len().min(r.len());
        if n == 0 {
            return;
        }
        aux.a[0][..n].copy_from_slice(&l[..n]);
        aux.a[1][..n].copy_from_slice(&r[..n]);
        let len = Self::run_up(stages, aux, n);
        Self::run_down(stages, aux, len);
        l[..n].copy_from_slice(&aux.a[0][..n]);
        r[..n].copy_from_slice(&aux.a[1][..n]);
    }

    /// Runs the dry block and the reference block, each when asked, through their matched chains.
    pub fn align_dry(&mut self, dry: (&mut [f32], &mut [f32]), reference: (&mut [f32], &mut [f32]), with_dry: bool, with_reference: bool) {
        let (mode, filter) = (self.mode, self.filter);
        if with_dry {
            Self::align(&mut self.dry, &mut self.aux, mode, filter, dry.0, dry.1);
        }
        if with_reference {
            Self::align(&mut self.reference, &mut self.aux, mode, filter, reference.0, reference.1);
        }
    }
}

/// Round half to even, as the original's latency report does.
pub fn round_latency(l: f64) -> usize {
    (l as f32).round_ties_even().max(0.0) as usize
}
