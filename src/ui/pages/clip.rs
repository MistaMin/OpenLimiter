//! OpenClip: 1 to 6 bands clipped by one algorithm, a single-band clipper blended in, a dry/wet
//! mix and an output ceiling. One page, after the stand-alone editor `OpenClipMultiband/src/ui`.
//!
//! Graph-first (TALL): the history of original against clipped level per band, the curve box
//! (the algorithm's curve, or a drawn one with the pencil on) with a sine through it, the mix
//! and output sliders, and the crossover strip with the spectrum and draggable split lines. The
//! control zone holds the All Bands set and each band's offsets side by side; MORE holds the
//! input and output, the single-band clipper, the split frequencies, anti-aliasing,
//! oversampling and the sixteen drawn points.

use std::collections::VecDeque;

use goodlookindri_shell::text;
use openplugin::core::editor::{DamageRect, Tooltip};
use openplugin::dri::goodlookindri::color::Color as C;
use openplugin::dri::goodlookindri::scene::{Point, Rect, Scene};

use clip_bands::{
    view as vw, ClipBands, Drawn, ALGOS, BANDS, CURVE_POINTS, MAX_BANDS, MAX_SPLITS, PARAM_COUNT, P_AA, P_ALGORITHM, P_ALL_CEILING,
    P_ALL_DRIVE, P_ALL_GAIN, P_BAND_COUNT, P_BLEND, P_CHARACTER, P_CURVE_BASE, P_CURVE_ON, P_INPUT, P_MIX, P_OUTPUT, P_OUT_CEILING,
    P_OUT_CEILING_ON, P_OVERSAMPLING, P_SHAPE, P_SINGLE_CEILING, P_SINGLE_DRIVE, P_XOVER_BASE, P_XOVER_SLOPE, P_ZERO_LATENCY,
};

use crate::ui::analyser::Spectrum;
use crate::ui::kit::{self, Cell, Kind, Size};
use crate::ui::page::{Ctx, Io, Live, Merge, Page, Pointer, Response};
use crate::ui::raster::R;
use crate::ui::theme::Theme;
use crate::INFO;

/// The page for this module: `count` parameters from host index `base`.
pub fn page(count: usize) -> Box<dyn Page> {
    if count != PARAM_COUNT {
        return Box::new(super::Generic::new(count, &[]));
    }
    Box::new(Clip::default())
}

/// `(listens to the sidechain key, output can pass its ceiling)` for the rack chip.
pub fn chip_flags(values: &[f32]) -> (bool, bool) {
    (false, values.get(P_OUT_CEILING_ON).is_some_and(|v| *v < 0.5))
}

const FREQ_MIN: f32 = 20.0;
const FREQ_MAX: f32 = 20_000.0;
/// The curve box shows `0..U_RANGE` ceilings in and `0..CURVE_TOP` out.
const U_RANGE: f32 = 2.0;
const CURVE_TOP: f32 = 1.1;
/// The sine in the wave box peaks at twice the ceiling (+6 dB over); the box shows +-WAVE_RANGE.
const WAVE_RANGE: f32 = 1.15;
/// Samples of the active curve across `-U_RANGE..=U_RANGE`.
const TAB: usize = 401;
/// The spectrum strip spans `0..-SPEC_DB` dB.
const SPEC_DB: f32 = 72.0;
/// History columns kept: one per editor tick, as many as the widest history has pixels.
const HIST_MAX: usize = 600;

/// Control zone: one column for All Bands and one per band.
const COL_TOP: f32 = 626.0;
const COL_H: f32 = 144.0;
const COL_GAP: f32 = 6.0;
const HEAD_Y: f32 = 636.0;
const ROW_Y: [f32; 2] = [644.0, 708.0];
const PILL: (f32, f32) = (26.0, 18.0);
/// MORE: two rows of minis at this pitch.
const MORE_Y: [f32; 2] = [628.0, 704.0];
const MORE_PITCH: f32 = 60.0;
const AA_RECT: R = (680.0, 650.0, 170.0, 24.0);
const OS_RECT: R = (866.0, 650.0, 90.0, 24.0);

/// Where the page draws for the current height.
#[derive(Clone, Copy)]
struct Geo {
    hist: R,
    xover: R,
    curve: R,
    wave: R,
    /// "ALGORITHM" caption: `(x, centre y)`.
    algo_label: (f32, f32),
    algo: R,
    draw: R,
    /// Slider stack: `(x, first y, width, pitch)`.
    sliders: (f32, f32, f32, f32),
}

impl Geo {
    fn new(tall: bool) -> Self {
        if tall {
            Self {
                hist: (130.0, 252.0, 572.0, 262.0),
                xover: (130.0, 524.0, 940.0, 76.0),
                curve: (714.0, 284.0, 176.0, 98.0),
                wave: (896.0, 284.0, 176.0, 98.0),
                algo_label: (714.0, 264.0),
                algo: (800.0, 252.0, 170.0, 24.0),
                draw: (1000.0, 253.0, 72.0, 22.0),
                sliders: (714.0, 390.0, 358.0, 24.0),
            }
        } else {
            Self {
                hist: (130.0, 420.0, 340.0, 110.0),
                xover: (130.0, 540.0, 340.0, 60.0),
                curve: (482.0, 420.0, 176.0, 92.0),
                wave: (482.0, 518.0, 176.0, 92.0),
                algo_label: (670.0, 432.0),
                algo: (756.0, 420.0, 170.0, 24.0),
                draw: (1000.0, 421.0, 72.0, 22.0),
                sliders: (670.0, 452.0, 402.0, 25.0),
            }
        }
    }

    fn curve_x(&self, u: f32) -> f32 {
        self.curve.0 + self.curve.2 * (u / U_RANGE).clamp(0.0, 1.0)
    }

    fn curve_y(&self, v: f32) -> f32 {
        self.curve.1 + self.curve.3 * (1.0 - (v / CURVE_TOP).clamp(0.0, 1.0))
    }

    fn wave_y(&self, v: f32) -> f32 {
        self.wave.1 + self.wave.3 * 0.5 * (1.0 - (v / WAVE_RANGE).clamp(-1.0, 1.0))
    }

    /// A point in the curve box in ceiling units `(in, out)`.
    fn curve_point(&self, x: f32, y: f32) -> (f32, f32) {
        let u = ((x - self.curve.0) / self.curve.2 * U_RANGE).clamp(1e-3, U_RANGE);
        let v = (1.0 - (y - self.curve.1) / self.curve.3) * CURVE_TOP;
        (u, v)
    }

    fn freq_x(&self, f: f32) -> f32 {
        kit::freq_x(f, self.xover.0, self.xover.0 + self.xover.2, FREQ_MIN, FREQ_MAX)
    }
}

/// Column `i` of `count` (All Bands first): `(x, width)`.
fn column(i: usize, count: usize) -> (f32, f32) {
    let w = (960.0 - COL_GAP * count.saturating_sub(1) as f32) / count.max(1) as f32;
    (120.0 + i as f32 * (w + COL_GAP), w)
}

/// History lanes inside `r`: `(lane, y, height)`. Lane 0 is the whole signal, lane `1 + b` band `b`.
fn lanes_in(r: R, bands: usize) -> Vec<(usize, f32, f32)> {
    let (top, h) = (r.1 + 4.0, r.3 - 8.0);
    let gap = 4.0;
    let all = (h * 0.38).round();
    let each = (h - all - gap * bands as f32) / bands as f32;
    let mut v = vec![(0, top, all)];
    for b in 0..bands {
        v.push((1 + b, top + all + gap + b as f32 * (each + gap), each));
    }
    v
}

fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn short_freq(hz: f32) -> String {
    if hz >= 1000.0 {
        let k = hz / 1000.0;
        if k >= 10.0 {
            format!("{k:.0}k")
        } else {
            format!("{k:.1}k")
        }
    } else {
        format!("{hz:.0}")
    }
}

/// An 8 pt label on a plate in the plot colour, its top left at `(x, y)`: readable over a trace.
fn plate(s: &mut Scene, t: &Theme, x: f32, y: f32, label: &str, col: C) {
    let w = text::width(label, 8.0);
    s.fill_round(Rect::new(x, y, w + 8.0, 12.0), 3.0, t.plot_bg.with_alpha(0.9), t.plot_bg.with_alpha(0.9), true);
    s.text(Point::new(x + 4.0, y + 6.0), label, col, 8.0, false);
}

/// One history column: `[in_min, in_max, out_min, out_max]` per lane.
type Col = [[f32; 4]; vw::HIST_LANES];

#[derive(Clone, Debug)]
enum Drag {
    Split { param: usize },
    /// Drawing in the curve box: the last point (ceiling units) and the points begun.
    Draw { last: (f32, f32), touched: Vec<usize> },
}

pub struct Clip {
    drag: Option<Drag>,
    pre: Spectrum,
    post: Spectrum,
    history: VecDeque<Col>,
    /// How far each history lane reaches (settled: up at once, down at 6 dB a second).
    scales: [f32; vw::HIST_LANES],
    /// The active curve, sampled over `TAB` points, and the settings it was sampled at.
    curve: Vec<f32>,
    curve_key: Vec<u32>,
}

impl Default for Clip {
    fn default() -> Self {
        Self {
            drag: None,
            pre: Spectrum::new(4096, 160, FREQ_MIN, FREQ_MAX),
            post: Spectrum::new(4096, 160, FREQ_MIN, FREQ_MAX),
            history: VecDeque::with_capacity(HIST_MAX),
            scales: [0.0; vw::HIST_LANES],
            curve: vec![0.0; TAB],
            curve_key: Vec::new(),
        }
    }
}

/// The module's own values, by local index.
fn own<'a>(cx: &'a Ctx) -> &'a [f32] {
    cx.values.get(cx.base..cx.base + cx.count).unwrap_or(&[])
}

fn bands(cx: &Ctx) -> usize {
    (cx.choice(P_BAND_COUNT) + 1).clamp(1, MAX_BANDS)
}

fn drawn_on(cx: &Ctx) -> bool {
    cx.on(P_CURVE_ON)
}

fn points(cx: &Ctx) -> [f32; CURVE_POINTS] {
    std::array::from_fn(|k| cx.v(P_CURVE_BASE + k) / 100.0)
}

/// The selected algorithm's own curve (ceiling 1) at `u`.
fn algorithm_curve(cx: &Ctx) -> impl Fn(f64) -> f64 {
    let algo = cx.choice(P_ALGORITHM).min(ALGOS.len() - 1);
    let mut s = (ALGOS[algo].1)();
    s.set_rate(48_000.0);
    s.set(1.0, f64::from(cx.v(P_SHAPE)) / 100.0, f64::from(cx.v(P_CHARACTER)) / 100.0);
    move |u| s.curve(u).f
}

/// Active split frequencies, sorted: `(frequency, local parameter index)`.
fn splits(cx: &Ctx) -> Vec<(f32, usize)> {
    let mut v: Vec<(f32, usize)> = (0..bands(cx) - 1).map(|k| (cx.v(P_XOVER_BASE + k), P_XOVER_BASE + k)).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

/// Band edges from 20 Hz to 20 kHz.
fn edges(cx: &Ctx) -> Vec<f32> {
    let mut v = vec![FREQ_MIN];
    v.extend(splits(cx).into_iter().map(|(f, _)| f));
    v.push(FREQ_MAX);
    v
}

/// The ceiling a history lane shows: the output ceiling for the whole signal, the band's own
/// (All Bands plus its offset) for a band.
fn lane_ceiling(cx: &Ctx, lane: usize) -> f32 {
    if lane == 0 {
        if cx.on(P_OUT_CEILING_ON) {
            db_to_gain(cx.v(P_OUT_CEILING))
        } else {
            1.0
        }
    } else {
        let v = own(cx);
        if v.len() < PARAM_COUNT {
            return 1.0;
        }
        db_to_gain(ClipBands::band_settings(v, lane - 1)[1])
    }
}

fn split_target(cx: &Ctx, param: usize, f: f32) -> f32 {
    let n = bands(cx) - 1;
    let k = param - P_XOVER_BASE;
    let (mut lo, mut hi) = (FREQ_MIN, FREQ_MAX);
    for j in 0..n {
        if j == k {
            continue;
        }
        let v = cx.v(P_XOVER_BASE + j);
        if j < k {
            lo = lo.max(v * 1.05);
        } else {
            hi = hi.min(v / 1.05);
        }
    }
    f.clamp(lo, hi.max(lo))
}

const fn merge_table() -> [Merge; vw::LEN] {
    let mut m = [Merge::Last; vw::LEN];
    let mut b = 0;
    while b < MAX_BANDS {
        m[vw::BAND_INPUT_DB + b] = Merge::Max;
        m[vw::BAND_CLIPPED_DB + b] = Merge::Max;
        m[vw::BAND_OUTPUT_DB + b] = Merge::Max;
        m[vw::BAND_GR_DB + b] = Merge::Max;
        b += 1;
    }
    let mut c = 0;
    while c < 2 {
        m[vw::PEAK_IN + c] = Merge::Max;
        m[vw::PEAK_OUT + c] = Merge::Max;
        c += 1;
    }
    let mut lane = 0;
    while lane < vw::HIST_LANES {
        let at = vw::hist_lane(lane);
        m[at + vw::HIST_IN_MIN] = Merge::Min;
        m[at + vw::HIST_IN_MAX] = Merge::Max;
        m[at + vw::HIST_OUT_MIN] = Merge::Min;
        m[at + vw::HIST_OUT_MAX] = Merge::Max;
        m[vw::HIST_IN_PEAK + lane] = Merge::Max;
        m[vw::HIST_OUT_PEAK + lane] = Merge::Max;
        lane += 1;
    }
    m
}

static MERGES: [Merge; vw::LEN] = merge_table();

impl Clip {
    /// The active curve at `u` (ceiling units), from the table.
    fn curve_at(&self, u: f32) -> f32 {
        let p = ((u / U_RANGE + 1.0) * 0.5 * (TAB - 1) as f32).clamp(0.0, (TAB - 1) as f32);
        let i = (p as usize).min(TAB - 2);
        let t = p - i as f32;
        self.curve[i] + (self.curve[i + 1] - self.curve[i]) * t
    }

    /// Samples the active curve (drawn or the algorithm's) again when its settings changed.
    fn refresh_curve(&mut self, cx: &Ctx) -> bool {
        let mut key: Vec<u32> = [P_ALGORITHM, P_SHAPE, P_CHARACTER, P_CURVE_ON].iter().map(|&p| cx.v(p).to_bits()).collect();
        key.extend(points(cx).iter().map(|v| v.to_bits()));
        if self.curve_key == key {
            return false;
        }
        self.curve_key = key;
        let at = |i: usize| (i as f64 / (TAB - 1) as f64 * 2.0 - 1.0) * f64::from(U_RANGE);
        if drawn_on(cx) {
            let d = Drawn::new(&points(cx));
            self.curve = (0..TAB).map(|i| d.at(at(i)).f as f32).collect();
        } else {
            let f = algorithm_curve(cx);
            self.curve = (0..TAB).map(|i| f(at(i)) as f32).collect();
        }
        true
    }

    /// Sets the drawn points between the last drawn position and `(u, v)`, ceiling units.
    fn draw_to(cx: &Ctx, io: &mut Io, last: (f32, f32), u: f32, v: f32, touched: &mut Vec<usize>) {
        let (u0, v0) = last;
        let node = |u: f32| ((u.abs() * CURVE_POINTS as f32 / U_RANGE).round() as usize).clamp(1, CURVE_POINTS);
        let (k0, k1) = (node(u0), node(u));
        for k in k0.min(k1)..=k0.max(k1) {
            let t = if k1 == k0 { 1.0 } else { (k as f32 - k0 as f32) / (k1 as f32 - k0 as f32) };
            let val = (v0 + (v - v0) * t).clamp(0.0, 1.0);
            let host = cx.p(P_CURVE_BASE + k - 1);
            let pct = INFO.params[host].clamp(100.0 * val);
            if !touched.contains(&host) {
                io.begin(host);
                touched.push(host);
            }
            if io.value(host) != pct {
                io.perform(host, pct);
            }
        }
    }

    fn paint_history(&self, s: &mut Scene, cx: &Ctx, r: R) {
        let t = cx.t;
        let n = bands(cx);
        let e = edges(cx);
        let right = r.0 + r.2 - 2.0;
        let m = self.history.len().min((r.2 - 4.0).max(0.0) as usize);
        let skip = self.history.len() - m;
        for (lane, y, h) in lanes_in(r, n) {
            // The level on each side folded up from the lane's floor: twice as tall as a
            // two-sided wave, so transients keep their shape.
            let base = y + h - 1.0;
            s.line(Point::new(r.0 + 2.0, base), Point::new(right, base), t.grid, 1.0);
            if lane > 0 {
                s.line(Point::new(r.0 + 2.0, y - 2.0), Point::new(right, y - 2.0), t.grid_strong, 1.0);
            }
            let col = if lane == 0 { t.text } else { t.bands[(lane - 1) % t.bands.len()] };
            let scale = self.scales[lane].max(1e-6);
            let map = |v: f32| base - (v / scale).min(1.0) * (h - 4.0).max(1.0);
            if m >= 2 {
                let x = |j: usize| right - (m - 1 - j) as f32;
                let pts = |k: usize| -> Vec<Point> {
                    self.history.iter().skip(skip).enumerate().map(|(j, c)| Point::new(x(j), map(c[lane][k].abs().max(c[lane][k + 1].abs())))).collect()
                };
                kit::area(s, &pts(0), base, t.over.with_alpha(0.45));
                kit::area(s, &pts(2), base, col.with_alpha(0.85));
            }
            kit::dashed_h(s, r.0 + 2.0, right, map(lane_ceiling(cx, lane)), 4.0, 4.0, col.with_alpha(0.6), 1.0);
            if h >= 14.0 {
                let label = if lane == 0 { "ALL".to_string() } else { format!("B{}  {}-{}", lane, short_freq(e[lane - 1]), short_freq(e[lane])) };
                plate(s, t, r.0 + 5.0, y + 2.0, &label, col);
            }
        }
    }

    fn paint_curve(&self, s: &mut Scene, cx: &Ctx, g: &Geo) {
        let t = cx.t;
        let c = g.curve;
        kit::dashed_h(s, c.0 + 2.0, c.0 + c.2 - 2.0, g.curve_y(1.0), 3.0, 3.0, t.over.with_alpha(0.7), 1.0);
        kit::dashed(s, &[Point::new(g.curve_x(0.0), g.curve_y(0.0)), Point::new(g.curve_x(CURVE_TOP), g.curve_y(CURVE_TOP))], 3.0, 3.0, t.dim, 1.0);
        let pts: Vec<Point> = (TAB / 2..TAB)
            .map(|i| {
                let u = (i as f32 / (TAB - 1) as f32 * 2.0 - 1.0) * U_RANGE;
                Point::new(g.curve_x(u), g.curve_y(self.curve[i]))
            })
            .collect();
        kit::curve(s, pts, t.accent, 2.0);
        if drawn_on(cx) {
            for (k, v) in points(cx).iter().enumerate() {
                let u = U_RANGE * (k + 1) as f32 / CURVE_POINTS as f32;
                s.fill_ellipse_solid(Scene::ellipse_at(Point::new(g.curve_x(u), g.curve_y(*v)), 2.5), t.text);
            }
        }

        let w = g.wave;
        for v in [-1.0f32, 1.0] {
            kit::dashed_h(s, w.0 + 2.0, w.0 + w.2 - 2.0, g.wave_y(v), 3.0, 3.0, t.over.with_alpha(0.7), 1.0);
        }
        s.line(Point::new(w.0, g.wave_y(0.0)), Point::new(w.0 + w.2, g.wave_y(0.0)), t.grid_strong, 1.0);
        let steps = 112;
        let wave = |f: &dyn Fn(f32) -> f32| -> Vec<Point> {
            (0..=steps)
                .map(|i| {
                    let ph = i as f32 / steps as f32 * std::f32::consts::TAU;
                    Point::new(w.0 + w.2 * i as f32 / steps as f32, g.wave_y(f(2.0 * ph.sin())))
                })
                .collect()
        };
        kit::curve(s, wave(&|u| u), t.dim, 1.0);
        kit::curve(s, wave(&|u| self.curve_at(u)), t.accent, 2.0);
    }

    fn paint_xover(&self, s: &mut Scene, cx: &Ctx, live: &Live, g: &Geo) {
        let t = cx.t;
        let r = g.xover;
        let n = bands(cx);
        let e = edges(cx);
        let bottom = r.1 + r.3;
        let any_solo = (0..n).any(|b| cx.on(BANDS[b].solo));
        for (b, bl) in BANDS.iter().enumerate().take(n) {
            let (a, z) = (g.freq_x(e[b]), g.freq_x(e[b + 1]));
            let audible = if any_solo { cx.on(bl.solo) } else { !cx.on(bl.mute) };
            let alpha = if audible { 0.12 } else { 0.03 };
            let c = t.bands[b % t.bands.len()];
            s.fill_rect(Rect::new(a, r.1, (z - a).max(0.0), r.3), c.with_alpha(alpha), c.with_alpha(alpha), true);
        }
        if live.audio.is_some() {
            let pts = |spec: &Spectrum| -> Vec<Point> {
                (0..spec.db.len()).map(|i| Point::new(g.freq_x(spec.freq(i)), r.1 + (-spec.db[i].clamp(-SPEC_DB, 0.0) / SPEC_DB) * r.3)).collect()
            };
            let pre = pts(&self.pre);
            kit::curve(s, pre, t.dim.with_alpha(0.55), 1.0);
            let post = pts(&self.post);
            kit::area(s, &post, bottom, t.accent.with_alpha(0.20));
            kit::curve(s, post, t.accent, 1.3);
        }
        // Split lines with their frequency on a badge, a second row where two would touch.
        let mut prev_right = r.0;
        for (f, _) in splits(cx) {
            let x = g.freq_x(f);
            s.line(Point::new(x, r.1), Point::new(x, bottom), t.text.with_alpha(0.7), 1.4);
            let tag = short_freq(f);
            let bw = (text::width(&tag, 8.0) + 8.0).max(26.0);
            let bx = (x - bw * 0.5).clamp(r.0 + 2.0, r.0 + r.2 - bw - 2.0);
            let by = if bx < prev_right + 2.0 { r.1 + 20.0 } else { r.1 + 4.0 };
            prev_right = bx + bw;
            s.fill_round(Rect::new(bx, by, bw, 14.0), 4.0, t.panel, t.panel, true);
            s.stroke_round(Rect::new(bx, by, bw, 14.0), 4.0, t.accent, 1.0);
            s.text(Point::new(bx + bw * 0.5, by + 7.0), tag, t.text, 8.0, true);
        }
        // Each band's name and clipping, whole dB, at the bottom of its span.
        for b in 0..n {
            let (a, z) = (g.freq_x(e[b]), g.freq_x(e[b + 1]));
            let gr = live.view.get(vw::BAND_GR_DB + b).copied().unwrap_or(0.0).clamp(0.0, 99.0).round();
            let label = if gr >= 1.0 { format!("B{} -{gr:.0}", b + 1) } else { format!("B{}", b + 1) };
            if text::width(&label, 8.5) + 4.0 <= z - a {
                s.text(Point::new((a + z) * 0.5, bottom - 9.0), label, t.bands[b % t.bands.len()], 8.5, true);
            }
        }
    }

    fn more_cells(&self, cx: &Ctx, v: &mut Vec<Cell>) {
        let n = bands(cx);
        let mini = |i: usize, row: usize| (120.0 + i as f32 * MORE_PITCH, MORE_Y[row]);
        let first = [
            (P_INPUT, "INPUT", "Input gain, before the crossover"),
            (P_OUTPUT, "OUTPUT", "Output gain, after the output ceiling"),
            (P_SINGLE_DRIVE, "S DRIVE", "Single-band clipper drive (Blend under 100 %)"),
            (P_SINGLE_CEILING, "S CEIL", "Single-band clipper ceiling (Blend under 100 %)"),
        ];
        for (i, (p, label, tip)) in first.into_iter().enumerate() {
            let (x, y) = mini(i, 0);
            v.push(Cell::knob(Size::Mini, cx.p(p), label, x, y).tip(tip));
        }
        for k in 0..MAX_SPLITS {
            let (x, y) = mini(4 + k, 0);
            v.push(Cell::knob(Size::Mini, cx.p(P_XOVER_BASE + k), format!("XOVER {}", k + 1), x, y).dim(k + 1 >= n).tip("Split frequency; drag its line in the crossover strip"));
        }
        v.push(Cell::dropdown(cx.p(P_AA), "ANTI-ALIAS", AA_RECT).tip("Anti-aliasing applied to every clipper's curve"));
        v.push(Cell::dropdown(cx.p(P_OVERSAMPLING), "OVERSAMPLE", OS_RECT).tip("Oversampling of every clipper"));
        let off = !drawn_on(cx);
        for k in 0..CURVE_POINTS {
            let (x, y) = mini(k, 1);
            v.push(Cell::knob(Size::Mini, cx.p(P_CURVE_BASE + k), format!("PT {}", k + 1), x, y).dim(off).tip("A point of the drawn curve; turn DRAW on to use it"));
        }
    }

    fn band_cells(&self, cx: &Ctx, v: &mut Vec<Cell>) {
        let n = bands(cx);
        let mini = Size::Mini.cell().0;
        let pair = |x: f32, w: f32| x + (w - (2.0 * mini + 3.0)) * 0.5;
        let (x, w) = column(0, MAX_BANDS + 1);
        let x0 = pair(x, w);
        v.push(Cell::knob(Size::Mini, cx.p(P_ALL_DRIVE), "DRIVE", x0, ROW_Y[0]).tip("Drive of every band"));
        v.push(Cell::knob(Size::Mini, cx.p(P_ALL_CEILING), "CEILING", x0 + mini + 3.0, ROW_Y[0]).tip("Ceiling of every band"));
        v.push(Cell::knob(Size::Mini, cx.p(P_ALL_GAIN), "GAIN", x + (w - mini) * 0.5, ROW_Y[1]).tip("Gain of every band, after its clipper"));
        for (b, bl) in BANDS.iter().enumerate() {
            let (x, w) = column(b + 1, MAX_BANDS + 1);
            let off = b >= n;
            let x0 = pair(x, w);
            let tip = |what: &str| format!("Band {} {what}, on top of All Bands", b + 1);
            v.push(Cell::knob(Size::Mini, cx.p(bl.drive), "DRIVE", x0, ROW_Y[0]).tip(tip("drive")).dim(off));
            v.push(Cell::knob(Size::Mini, cx.p(bl.ceiling), "CEILING", x0 + mini + 3.0, ROW_Y[0]).tip(tip("ceiling")).dim(off));
            let gx = x + (w - (mini + 6.0 + PILL.0)) * 0.5;
            v.push(Cell::knob(Size::Mini, cx.p(bl.gain), "GAIN", gx, ROW_Y[1]).tip(tip("gain")).dim(off));
            for (k, (p, label, what)) in [(bl.solo, "S", "Solo"), (bl.mute, "M", "Mute"), (bl.bypass, "B", "Bypass")].into_iter().enumerate() {
                v.push(Cell::pill(cx.p(p), label, (gx + mini + 6.0, ROW_Y[1] + k as f32 * (PILL.1 + 3.0), PILL.0, PILL.1)).tip(format!("{what} band {}", b + 1)).dim(off));
            }
        }
    }
}

impl Page for Clip {
    fn tall(&self) -> bool {
        true
    }

    fn has_more(&self) -> bool {
        true
    }

    fn cells(&self, cx: &Ctx) -> Vec<Cell> {
        let slot = cx.zones.slot.1;
        let g = Geo::new(cx.zones.tall);
        let mut v = vec![
            Cell::segmented(cx.p(P_BAND_COUNT), "BANDS", (552.0, slot, 120.0, 24.0)).tip("Active crossover bands"),
            Cell::dropdown(cx.p(P_XOVER_SLOPE), "SLOPE", (680.0, slot, 100.0, 24.0)).tip("Linkwitz-Riley slope"),
            Cell::pill(cx.p(P_ZERO_LATENCY), "ZERO LAT", (788.0, slot + 1.0, 90.0, 22.0)).tip("No look-ahead: every clipper falls back to a zero-latency curve"),
            Cell::dropdown(cx.p(P_ALGORITHM), "ALGORITHM", g.algo).tip("Clipping algorithm, used by every clipper"),
            Cell::pill(cx.p(P_CURVE_ON), "DRAW", g.draw).tip("Draw your own curve in the box below (replaces the algorithm's curve)"),
        ];
        let (sx, sy, sw, pitch) = g.sliders;
        let off = drawn_on(cx);
        let rows = [
            (P_SHAPE, "SHAPE", off, "The algorithm's knee; not used while DRAW is on"),
            (P_CHARACTER, "CHARACTER", off, "The algorithm's character; not used while DRAW is on"),
            (P_BLEND, "SINGLE-MULTI", false, "0 %: one clipper on the whole signal; 100 %: the bands"),
            (P_MIX, "DRY-WET", false, "Dry against clipped signal"),
        ];
        for (k, (p, label, dim, tip)) in rows.into_iter().enumerate() {
            v.push(Cell::new(Kind::FaderH, cx.p(p), label, (sx, sy + k as f32 * pitch, sw, 22.0)).dim(dim).tip(tip));
        }
        let y = sy + 4.0 * pitch;
        v.push(Cell::new(Kind::FaderH, cx.p(P_OUT_CEILING), "OUT CEIL", (sx, y, sw - 58.0, 22.0)).dim(!cx.on(P_OUT_CEILING_ON)).tip("Output ceiling: a last clipper on the sum"));
        v.push(Cell::pill(cx.p(P_OUT_CEILING_ON), "ON", (sx + sw - 50.0, y, 50.0, 22.0)).tip("Output ceiling on or off"));
        if cx.more {
            self.more_cells(cx, &mut v);
        } else {
            self.band_cells(cx, &mut v);
        }
        v
    }

    fn paint_static(&self, s: &mut Scene, cx: &Ctx) {
        let t = cx.t;
        let g = Geo::new(cx.zones.tall);
        let slot = cx.zones.slot.1;
        s.text(Point::new(552.0, slot + 36.0), "BANDS", t.dim, 8.5, false);
        s.text(Point::new(680.0, slot + 36.0), "SLOPE", t.dim, 8.5, false);
        s.text(Point::new(g.algo_label.0, g.algo_label.1), "ALGORITHM", t.dim, 8.5, false);

        kit::plot(s, t, g.hist);
        kit::plot(s, t, g.xover);
        kit::freq_grid(s, t, g.xover, FREQ_MIN, FREQ_MAX, 0.0, SPEC_DB, 24.0);
        kit::plot(s, t, g.curve);
        kit::plot(s, t, g.wave);
        let on = drawn_on(cx);
        let label = if on { "DRAW HERE" } else { "IN -> OUT" };
        let lw = text::width(label, 8.0) + 8.0;
        plate(s, t, g.curve.0 + g.curve.2 - lw - 3.0, g.curve.1 + g.curve.3 - 15.0, label, if on { t.accent } else { t.dim });
        plate(s, t, g.wave.0 + 3.0, g.wave_y(0.0) + 5.0, "+6 dB OVER", t.dim);

        if cx.more {
            for r in [AA_RECT, OS_RECT] {
                let label = if r == AA_RECT { "ANTI-ALIAS" } else { "OVERSAMPLE" };
                s.text(Point::new(r.0 + r.2 * 0.5, r.1 - 10.0), label, t.dim, 8.5, true);
            }
            return;
        }
        let n = bands(cx);
        // Every band has its column; one past the band count is faded.
        for i in 0..=MAX_BANDS {
            let (x, w) = column(i, MAX_BANDS + 1);
            kit::inset(s, t, (x, COL_TOP, w, COL_H), 6.0);
            if i == 0 {
                s.text(Point::new(x + w * 0.5, HEAD_Y), "ALL BANDS", t.text, 9.0, true);
            } else {
                let fade = if i > n { 0.4 } else { 1.0 };
                s.fill_ellipse_solid(Scene::ellipse_at(Point::new(x + 10.0, HEAD_Y), 3.5), t.bands[(i - 1) % t.bands.len()].with_alpha(fade));
                s.text(Point::new(x + 18.0, HEAD_Y), format!("B{i}"), t.text.with_alpha(fade), 9.0, false);
                kit::text_right(s, x + w - 6.0, HEAD_Y, if i > n { "OFF" } else { "+/- ALL" }, t.dim.with_alpha(fade), 8.0);
            }
        }
    }

    fn paint(&self, s: &mut Scene, cx: &Ctx, live: &Live) {
        let g = Geo::new(cx.zones.tall);
        self.paint_history(s, cx, g.hist);
        self.paint_curve(s, cx, &g);
        self.paint_xover(s, cx, live, &g);
    }

    fn paint_rects(&self, cx: &Ctx) -> Vec<R> {
        let g = Geo::new(cx.zones.tall);
        vec![g.hist, g.xover, g.curve, g.wave]
    }

    fn wants_audio(&self) -> bool {
        true
    }

    fn view_merge(&self) -> &'static [Merge] {
        &MERGES
    }

    fn tick(&mut self, cx: &Ctx, live: &Live) -> bool {
        if let Some(audio) = live.audio {
            let sr = live.sample_rate.max(1.0);
            let [left, right] = &audio.pre;
            self.pre.update(left, Some(right.as_slice()), sr, live.dt);
            let [left, right] = &audio.post;
            self.post.update(left, Some(right.as_slice()), sr, live.dt);
        }
        if live.view.len() >= vw::LEN {
            let col: Col = std::array::from_fn(|lane| {
                let at = vw::hist_lane(lane);
                std::array::from_fn(|k| live.view[at + k].clamp(-16.0, 16.0))
            });
            if self.history.len() >= HIST_MAX {
                self.history.pop_front();
            }
            self.history.push_back(col);
        }
        // Each lane reaches its loudest level shown, never closer than 1.25 times its ceiling;
        // it follows a rise at once and a fall at 6 dB a second.
        let fall = 10f32.powf(-6.0 * live.dt.max(0.0) / 20.0);
        for lane in 0..vw::HIST_LANES {
            let peak = self.history.iter().fold(0.0f32, |m, c| c[lane].iter().fold(m, |m, v| m.max(v.abs())));
            let target = (1.25 * lane_ceiling(cx, lane)).max(1.05 * peak);
            self.scales[lane] = target.max(self.scales[lane] * fall);
        }
        self.refresh_curve(cx);
        true
    }

    fn pointer(&mut self, ev: Pointer, cx: &Ctx, io: &mut Io) -> Response {
        let g = Geo::new(cx.zones.tall);
        if let Some(drag) = self.drag.take() {
            let (x, y, up) = match ev {
                Pointer::Move { x, y } => (x, y, false),
                Pointer::Up { x, y } => (x, y, true),
                _ => {
                    self.drag = Some(drag);
                    return Response::TAKEN;
                }
            };
            match drag {
                Drag::Split { param } => {
                    let f = kit::x_freq(x, g.xover.0, g.xover.0 + g.xover.2, FREQ_MIN, FREQ_MAX);
                    io.perform(cx.p(param), split_target(cx, param, f));
                    if up {
                        io.end(cx.p(param));
                    } else {
                        self.drag = Some(Drag::Split { param });
                    }
                }
                Drag::Draw { last, mut touched } => {
                    let (u, v) = g.curve_point(x, y);
                    Self::draw_to(cx, io, last, u, v, &mut touched);
                    if up {
                        for host in touched {
                            io.end(host);
                        }
                    } else {
                        self.drag = Some(Drag::Draw { last: (u, v), touched });
                    }
                }
            }
            return Response::TAKEN;
        }
        let Pointer::Down { x, y, clicks } = ev else { return Response::NONE };
        if kit::inside(g.curve, x, y) {
            if !drawn_on(cx) {
                return Response::NONE;
            }
            let (u, v) = g.curve_point(x, y);
            let mut touched = Vec::new();
            Self::draw_to(cx, io, (u, v), u, v, &mut touched);
            self.drag = Some(Drag::Draw { last: (u, v), touched });
            return Response::TAKEN;
        }
        if kit::inside(g.xover, x, y) {
            let near = splits(cx).into_iter().min_by(|a, b| (g.freq_x(a.0) - x).abs().total_cmp(&(g.freq_x(b.0) - x).abs()));
            if let Some((f, param)) = near {
                if (g.freq_x(f) - x).abs() <= 6.0 {
                    if clicks >= 2 {
                        io.set(cx.p(param), INFO.params[cx.p(param)].default);
                    } else {
                        io.begin(cx.p(param));
                        self.drag = Some(Drag::Split { param });
                    }
                    return Response::TAKEN;
                }
            }
        }
        Response::NONE
    }

    fn warning(&self, cx: &Ctx) -> bool {
        !cx.on(P_OUT_CEILING_ON)
    }

    fn tips(&self, cx: &Ctx) -> Vec<Tooltip> {
        let g = Geo::new(cx.zones.tall);
        let tip = |r: R, text: &str| Tooltip { rect: DamageRect::new(r.0, r.1, r.2, r.3), text: text.into() };
        vec![
            tip(g.hist, "Each band's original level (red where it was clipped off) under the clipped result; dashed: its ceiling"),
            tip(g.xover, "Drag a split line to move it; double-click it to reset"),
            tip(g.curve, "The clipping curve, input to output in ceilings; with DRAW on, draw it here"),
            tip(g.wave, "A sine 6 dB over the ceiling through the curve"),
        ]
    }

    fn menu(&self, _cx: &Ctx) -> Vec<String> {
        vec!["Draw from the algorithm's curve".into()]
    }

    fn menu_action(&mut self, item: usize, cx: &Ctx, io: &mut Io) -> Response {
        if item != 0 {
            return Response::NONE;
        }
        // Start the drawn curve where the selected algorithm is, then switch the pencil on.
        let f = algorithm_curve(cx);
        for k in 0..CURVE_POINTS {
            let host = cx.p(P_CURVE_BASE + k);
            let u = f64::from(U_RANGE) * (k + 1) as f64 / CURVE_POINTS as f64;
            io.set(host, INFO.params[host].clamp(100.0 * f(u) as f32));
        }
        io.set(cx.p(P_CURVE_ON), 1.0);
        Response::REBUILD
    }

    fn rebuild_on(&self, local: usize, _cx: &Ctx) -> bool {
        matches!(local, P_BAND_COUNT | P_CURVE_ON | P_OUT_CEILING_ON)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::page::Zones;
    use crate::ui::tests::{editor, feed};
    use crate::ui::theme::{theme, ThemeId};
    use crate::LAYOUT;
    use olm_api::Module;
    use openplugin::core::Editor;

    fn slot() -> usize {
        LAYOUT.slots.iter().position(|s| s.key == "clip").expect("the clip slot")
    }

    fn defaults() -> Vec<f32> {
        INFO.params.iter().map(|p| p.default).collect()
    }

    #[test]
    fn merge_rules_fold_the_history_columns() {
        let at = vw::hist_lane(3);
        assert_eq!(MERGES[at..at + 4], [Merge::Min, Merge::Max, Merge::Min, Merge::Max]);
        assert_eq!(MERGES[vw::BAND_GR_DB + 5], Merge::Max);
        assert_eq!(MERGES[vw::BAND_CLIP_GAIN_LR], Merge::Last);
    }

    #[test]
    fn chip_warns_when_the_output_ceiling_is_off() {
        let mut v: Vec<f32> = clip_bands::PARAMS.iter().map(|p| p.default).collect();
        assert_eq!(chip_flags(&v), (false, false));
        v[P_OUT_CEILING_ON] = 0.0;
        assert_eq!(chip_flags(&v), (false, true));
    }

    /// The history keeps one column per tick up to its width, and each lane's reach follows a
    /// rise at once and falls slowly.
    #[test]
    fn history_and_lane_reach() {
        let values = defaults();
        let info = &LAYOUT.slots[slot()];
        let cx = Ctx { t: theme(ThemeId::Dark), values: &values, slot: Some(slot()), base: info.base, count: info.count, zones: Zones::new(true), more: false, sample_rate: 48_000.0, key_present: false };
        let hist = VecDeque::new();
        let mut view = [0.0f32; vw::LEN];
        let mut page = Clip::default();
        let tick = |page: &mut Clip, view: &[f32]| {
            let live = Live { view, gr: 0.0, gr_hist: &hist, hist_rate: 30.0, audio: None, key: (false, -120.0), latency: 0, sample_rate: 48_000.0, dt: 1.0 / 30.0, storage: None, model: None };
            page.tick(&cx, &live)
        };
        let at = vw::hist_lane(2);
        view[at..at + 4].copy_from_slice(&[-3.0, 3.0, -1.0, 1.0]);
        assert!(tick(&mut page, &view));
        assert!((page.scales[2] - 3.15).abs() < 1e-4, "{}", page.scales[2]);
        // The band's ceiling is 0 dB by default: an empty lane reaches 1.25.
        view[at..at + 4].fill(0.0);
        for _ in 0..HIST_MAX + 300 {
            tick(&mut page, &view);
        }
        assert_eq!(page.history.len(), HIST_MAX);
        assert!((page.scales[2] - 1.25).abs() < 1e-4, "{}", page.scales[2]);
        // The curve table is the algorithm's at default settings: odd, through 0, bent under 1 past the ceiling.
        assert!(page.curve_at(0.0).abs() < 1e-6);
        assert!((page.curve_at(1.5) + page.curve_at(-1.5)).abs() < 1e-5);
        assert!(page.curve_at(2.0) <= 1.0 + 1e-4 && page.curve_at(2.0) > 0.8);
    }

    /// Drawing in the curve box sets the points under the stroke in one gesture each; with the
    /// pencil off the box takes nothing. Dragging a split moves it and keeps it inside its neighbours.
    #[test]
    fn drawing_and_split_dragging() {
        use crate::ui::page::Io;
        use openplugin::core::editor::Modifiers;
        use openplugin::core::EditorHost;
        let info = &LAYOUT.slots[slot()];
        let host = EditorHost::detached();
        let mut values = defaults();
        let g = Geo::new(true);
        let mut page = Clip::default();
        let send = |page: &mut Clip, values: &mut Vec<f32>, ev: Pointer| {
            let snapshot = values.clone();
            let cx = Ctx { t: theme(ThemeId::Dark), values: &snapshot, slot: Some(slot()), base: info.base, count: info.count, zones: Zones::new(true), more: false, sample_rate: 48_000.0, key_present: false };
            let mut touched = Vec::new();
            let (mut want_folder, mut want_file) = (false, false);
            let mut io = Io { host: &host, mods: Modifiers::NONE, values, touched: &mut touched, storage: None, want_folder: &mut want_folder, model: None, want_file: &mut want_file };
            page.pointer(ev, &cx, &mut io)
        };
        let at = |u: f32, v: f32| (g.curve_x(u), g.curve_y(v));
        let (x, y) = at(1.0, 0.5);
        assert!(!send(&mut page, &mut values, Pointer::Down { x, y, clicks: 1 }).taken, "pencil off");
        values[info.base + P_CURVE_ON] = 1.0;
        assert!(send(&mut page, &mut values, Pointer::Down { x, y, clicks: 1 }).taken);
        let (x2, y2) = at(2.0, 0.25);
        send(&mut page, &mut values, Pointer::Move { x: x2, y: y2 });
        send(&mut page, &mut values, Pointer::Up { x: x2, y: y2 });
        assert!(page.drag.is_none());
        let pt = |k: usize| values[info.base + P_CURVE_BASE + k - 1];
        assert!((pt(8) - 50.0).abs() <= 1.0 && (pt(16) - 25.0).abs() <= 1.0 && pt(12) < pt(8) && pt(12) > pt(16), "{} {} {}", pt(8), pt(12), pt(16));
        assert_eq!(pt(1), INFO.params[info.base + P_CURVE_BASE].default, "left of the stroke untouched");

        // Split 2 (750 Hz) dragged far down stops above split 1 (120 Hz).
        let x = g.freq_x(750.0);
        let y = g.xover.1 + 30.0;
        assert!(send(&mut page, &mut values, Pointer::Down { x, y, clicks: 1 }).taken);
        send(&mut page, &mut values, Pointer::Up { x: g.xover.0 + 1.0, y });
        let f = values[info.base + P_XOVER_BASE + 1];
        assert!((f - 126.0).abs() < 1.0, "{f}");
    }

    /// The module's read-out over a loud signal with drums, bass and hats, for `bands`.
    fn module_view(values: &[f32]) -> ([f32; vw::LEN], Vec<f32>, Vec<f32>) {
        let mut m = ClipBands::default();
        for (i, v) in values.iter().enumerate() {
            m.set_param(i, *v);
        }
        m.prepare(48_000.0, 512);
        let mut view = [0.0; vw::LEN];
        let (mut left, mut right) = (Vec::new(), Vec::new());
        let mut noise = 0x1234_5678u32;
        for block in 0..100 {
            left = (0..512)
                .map(|i| {
                    noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let t = (block * 512 + i) as f32 / 48_000.0;
                    let kick = (-((t * 2.0).fract()) * 18.0).exp() * (std::f32::consts::TAU * 55.0 * t).sin();
                    1.4 * (0.6 * kick + 0.3 * (std::f32::consts::TAU * 220.0 * t).sin() + 0.2 * (noise as f32 / u32::MAX as f32 - 0.5))
                })
                .collect();
            right = left.iter().map(|v| v * 0.9).collect();
            m.process(&mut left, &mut right);
            m.view(&mut view);
        }
        (view, left, right)
    }

    /// Feeds the editor `ticks` frames of the module's read-out over a moving signal.
    fn run(e: &mut crate::ui::OpenLimiterEditor, shared: &crate::shared::Shared, local: &[f32], ticks: usize) {
        let mut m = ClipBands::default();
        for (i, v) in local.iter().enumerate() {
            m.set_param(i, *v);
        }
        m.prepare(48_000.0, 1600);
        let mut view = [0.0; vw::LEN];
        let mut noise = 0x1234_5678u32;
        for tick in 0..ticks {
            let pre: Vec<f32> = (0..1600)
                .map(|i| {
                    noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let t = (tick * 1600 + i) as f32 / 48_000.0;
                    let kick = (-((t * 2.0).fract()) * 14.0).exp() * (std::f32::consts::TAU * 55.0 * t).sin();
                    let swell = 0.7 + 0.5 * (t * 1.3).sin();
                    swell * (0.8 * kick + 0.3 * (std::f32::consts::TAU * 220.0 * t).sin() + 0.15 * (std::f32::consts::TAU * 3_100.0 * t).sin() + 0.25 * (noise as f32 / u32::MAX as f32 - 0.5))
                })
                .collect();
            let (mut l, mut r) = (pre.clone(), pre.iter().map(|v| v * 0.9).collect::<Vec<_>>());
            let pre_r = r.clone();
            m.process(&mut l, &mut r);
            m.view(&mut view);
            shared.set_view(slot(), &view);
            shared.push_taps([&pre, &pre_r], [&l, &r], None);
            feed(shared, 7);
            e.tick(1.0 / 30.0);
        }
    }

    fn local_values(bands: usize, draw: bool) -> Vec<f32> {
        let mut v: Vec<f32> = clip_bands::PARAMS.iter().map(|p| p.default).collect();
        v[P_BAND_COUNT] = (bands - 1) as f32;
        v[P_ALL_DRIVE] = 9.0;
        v[P_ALL_CEILING] = -3.0;
        v[BANDS[0].drive] = 4.0;
        v[BANDS[0].ceiling] = -2.0;
        if draw {
            v[P_CURVE_ON] = 1.0;
            for (k, p) in [0.14, 0.28, 0.42, 0.55, 0.66, 0.74, 0.8, 0.84, 0.87, 0.9, 0.92, 0.94, 0.95, 0.96, 0.97, 0.98].iter().enumerate() {
                v[P_CURVE_BASE + k] = 100.0 * p;
            }
        }
        v
    }

    fn open(id: ThemeId, local: &[f32], tall: bool, more: bool) -> (crate::ui::OpenLimiterEditor, impl std::ops::Deref<Target = crate::shared::Shared>) {
        let info = &LAYOUT.slots[slot()];
        let (mut e, shared) = editor(id);
        feed(&shared, crate::ui::WINDOW);
        e.param_changed(info.on, 1.0);
        for (i, v) in local.iter().enumerate() {
            e.param_changed(info.base + i, *v);
        }
        e.open_page(slot());
        e.set_tall(tall);
        if more {
            e.ui.more = true;
            e.rebuild();
        }
        run(&mut e, &shared, local, 300);
        (e, shared)
    }

    /// Writes `build/clip/<theme>-<case>.ppm` at 2x, with the module's read-out over a moving
    /// signal: 1 and 6 bands, pencil off and on, MORE, and STANDARD height.
    /// `cargo test --release --lib dump_clip -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn dump_clip() {
        let dir = format!("{}/build/clip", env!("CARGO_MANIFEST_DIR"));
        std::fs::create_dir_all(&dir).expect("dir");
        let (view, _, _) = module_view(&local_values(4, false));
        println!("band GR dB {:?}", &view[vw::BAND_GR_DB..vw::BAND_GR_DB + 4]);
        for id in ThemeId::ALL {
            for (name, bands, draw, tall, more) in [
                ("b1", 1, false, true, false),
                ("b6", 6, false, true, false),
                ("b4-draw", 4, true, true, false),
                ("b6-draw", 6, true, true, false),
                ("more", 4, false, true, true),
                ("more-draw", 4, true, true, true),
                ("standard", 6, false, false, false),
                ("standard-draw", 3, true, false, false),
            ] {
                let (mut e, _shared) = open(id, &local_values(bands, draw), tall, more);
                let f = e.render(2.0);
                let mut out = format!("P6\n{} {}\n255\n", f.width, f.height).into_bytes();
                for px in f.pixels {
                    out.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, *px as u8]);
                }
                std::fs::write(format!("{dir}/{}-{name}.ppm", id.name()), out).expect("write");
            }
        }
    }

    /// The frame at 2x with the read-out and spectra fed, 6 bands:
    /// `cargo test --release --lib clip_frame_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn clip_frame_cost() {
        for (label, draw) in [("6 bands", false), ("6 bands, drawn curve", true)] {
            let local = local_values(6, draw);
            let (mut e, shared) = open(ThemeId::Dark, &local, true, false);
            let _ = e.render(2.0);
            let (mut time, mut worst, frames) = (std::time::Duration::ZERO, std::time::Duration::ZERO, 60);
            for _ in 0..frames {
                run(&mut e, &shared, &local, 1);
                let start = std::time::Instant::now();
                let _ = e.render(2.0);
                let took = start.elapsed();
                time += took;
                worst = worst.max(took);
            }
            println!("clip page, {label}: render {:.2} ms per frame at 2x, worst {:.2} ms", time.as_secs_f64() * 1000.0 / frames as f64, worst.as_secs_f64() * 1000.0);
        }
    }
}
