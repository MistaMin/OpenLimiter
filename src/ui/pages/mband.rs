//! OpenMultiband: 1 to 6 bands, four dynamics sections in signal order, one page.
//!
//! Graph-first (TALL): the crossover spectrum with draggable split lines, per-band gain
//! reduction, a band bar, a section bar in signal order, the selected section's six main
//! controls and, on MORE, the rest of that section. A MASTER tab holds the input/output,
//! crossover frequency, and limiter controls. See `design/IMPLEMENTING_PAGES.md` and the
//! stand-alone editor `OpenMultiband/src/ui/mod.rs`.

use goodlookindri_shell::text;
use openplugin::core::editor::{DamageRect, Tooltip};
use openplugin::core::Unit;
use openplugin::dri::goodlookindri::scene::{Point, Rect, Scene};

use multiband::{
    view as vw, BAND_CHAIN, BAND_SECTIONS, LAYOUT, MAX_BANDS, MAX_SPLITS, P_BAND_COUNT, P_INPUT,
    P_LIMITER_ON, P_OUTPUT, P_XOVER_BASE, P_XOVER_SLOPE, P_ZERO_LATENCY, PARAM_COUNT,
};

use crate::ui::analyser::Spectrum;
use crate::ui::kit::{self, Cell, Kind, Size};
use crate::ui::page::{Ctx, Io, Live, Merge, Page, Pointer, Response};
use crate::ui::raster::R;
use crate::INFO;

/// The page for this module: `count` parameters from host index `base`.
pub fn page(count: usize) -> Box<dyn Page> {
    if count != PARAM_COUNT {
        return Box::new(super::Generic::new(count, &[]));
    }
    Box::new(Mband::default())
}

/// `(listens to the sidechain key, output can pass its ceiling)` for the rack chip.
pub fn chip_flags(values: &[f32]) -> (bool, bool) {
    let external = (0..MAX_BANDS).any(|b| {
        (0..BAND_SECTIONS).any(|s| {
            let info = &LAYOUT.bands[b].sections[s];
            values.get(info.base + KEY_SOURCE[s]).is_some_and(|v| *v >= 0.5)
        })
    });
    (external, false)
}

/// Local offsets of Key Source inside each section's parameter range, in the layout's section
/// order (gate, compressor, de-expander, decompressor).
const KEY_SOURCE: [usize; BAND_SECTIONS] = [13, 9, 12, 11];

/// Section tabs in signal order, and the master tab.
const SECTIONS: [&str; BAND_SECTIONS] = ["DECOMP", "GATE", "COMP", "DE-EXP"];
const MASTER: &str = "MASTER";
const TAB_W: f32 = 96.0;
const TAB_X: f32 = 120.0;
const TAB_Y: f32 = 624.0;
const ON: R = (608.0, TAB_Y, 52.0, 22.0);
const KNOB_Y: f32 = 656.0;
const GRID_Y: [f32; 2] = [650.0, 710.0];
const GRID_PITCH: f32 = 96.0;
type Limit = (usize, &'static str);

const BANDS_X: f32 = 130.0;
const BAND_TAB_W: f32 = 64.0;

/// The short labels of every section, in the module's parameter order.
const GATE: [&str; 21] = ["MODE", "THRESH", "RATIO", "RANGE", "KNEE", "HYST", "ATTACK", "HOLD", "RELEASE", "DETECT", "RMS WIN", "LOOK", "LINK", "KEY", "KEY HP", "KEY LP", "AUTO ATK", "AUTO REL", "BOOST F", "BOOST", "BOOST Q"];
const COMP: [&str; 19] = ["THRESH", "RATIO", "KNEE", "ATTACK", "RELEASE", "DETECT", "RMS WIN", "LOOK", "LINK", "KEY", "KEY HP", "KEY LP", "MAKE-UP", "MIX", "AUTO ATK", "AUTO REL", "BOOST F", "BOOST", "BOOST Q"];
const DEEXP: [&str; 21] = ["THRESH", "RATIO", "RANGE", "KNEE", "FLOOR", "ATTACK", "HOLD", "RELEASE", "DETECT", "RMS WIN", "LOOK", "LINK", "KEY", "KEY HP", "KEY LP", "MIX", "AUTO ATK", "AUTO REL", "BOOST F", "BOOST", "BOOST Q"];
const DECOMP: [&str; 26] = ["THRESH", "RATIO", "RANGE", "KNEE", "ATTACK", "RELEASE", "DETECT", "RMS WIN", "TRANSIENT", "LOOK", "LINK", "KEY", "KEY HP", "KEY LP", "MIX", "CEILING", "CEIL LVL", "CEIL TYPE", "TRIM", "MATCH", "MATCH CR", "AUTO ATK", "AUTO REL", "BOOST F", "BOOST", "BOOST Q"];

fn labels(key: &str) -> &'static [&'static str] {
    match key {
        "gate" => &GATE,
        "comp" => &COMP,
        "deexp" => &DEEXP,
        "decomp" => &DECOMP,
        _ => &[],
    }
}

/// The six controls the stand-alone editor puts on the main face of a section.
fn primary(key: &str) -> &'static [usize] {
    match key {
        "gate" => &[1, 2, 3, 6, 7, 8],
        "comp" => &[0, 1, 3, 4, 12, 13],
        "deexp" => &[0, 1, 2, 5, 7, 4],
        "decomp" => &[0, 1, 2, 4, 5, 14],
        _ => &[],
    }
}

/// Where the page draws for the current height.
#[derive(Clone, Copy)]
struct Geo {
    plot: R,
    gr: R,
    bar: R,
}

impl Geo {
    fn new(tall: bool) -> Self {
        if tall {
            Self { plot: (130.0, 250.0, 850.0, 232.0), gr: (130.0, 500.0, 850.0, 44.0), bar: (130.0, 584.0, 950.0, 22.0) }
        } else {
            Self { plot: (130.0, 422.0, 850.0, 128.0), gr: (130.0, 566.0, 850.0, 22.0), bar: (130.0, 594.0, 950.0, 22.0) }
        }
    }

    fn rail(&self) -> R {
        (1000.0, self.plot.1 - 6.0, 70.0, 130.0)
    }

    fn in_cell(&self) -> R {
        (1006.0, self.plot.1, 56.0, 60.0)
    }

    fn out_cell(&self) -> R {
        (1006.0, self.plot.1 + 70.0, 56.0, 60.0)
    }
}

#[derive(Clone, Debug)]
enum Drag {
    Split { param: usize },
}

pub struct Mband {
    band: usize,
    /// Index into the module's signal order (`BAND_CHAIN`), not the parameter order.
    section: usize,
    master: bool,
    drag: Option<Drag>,
    pre: Spectrum,
    post: Spectrum,
}

impl Default for Mband {
    fn default() -> Self {
        Self {
            band: 0,
            section: 2,
            master: false,
            drag: None,
            pre: Spectrum::new(4096, 160, 20.0, 20_000.0),
            post: Spectrum::new(4096, 160, 20.0, 20_000.0),
        }
    }
}

/// One item on the MORE grid.
struct More {
    host: usize,
    label: &'static str,
    rect: R,
    choice: bool,
    toggle: bool,
}

impl Mband {
    fn sec(&self) -> &'static multiband::SectionInfo {
        &LAYOUT.bands[self.band].sections[BAND_CHAIN[self.section]]
    }

    fn bands(&self, cx: &Ctx) -> usize {
        cx.choice(P_BAND_COUNT) + 1
    }

    fn any_solo(&self, cx: &Ctx) -> bool {
        (0..self.bands(cx)).any(|b| cx.on(LAYOUT.bands[b].solo))
    }

    /// Active split frequencies, sorted; `(frequency, local parameter index)`.
    fn splits(&self, cx: &Ctx) -> Vec<(f32, usize)> {
        let n = self.bands(cx).saturating_sub(1);
        let mut v: Vec<(f32, usize)> = (0..n).map(|k| (cx.v(P_XOVER_BASE + k), P_XOVER_BASE + k)).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }

    fn edges(&self, cx: &Ctx) -> Vec<f32> {
        let mut v = vec![20.0];
        v.extend(self.splits(cx).into_iter().map(|(f, _)| f));
        v.push(20_000.0);
        v
    }

    fn band_at(&self, cx: &Ctx, x: f32) -> usize {
        let e = self.edges(cx);
        let r = Geo::new(cx.zones.tall).plot;
        let f = kit::x_freq(x, r.0, r.0 + r.2, 20.0, 20_000.0);
        (0..self.bands(cx)).rev().find(|&b| f >= e[b] && f <= e[b + 1]).unwrap_or(0)
    }

    fn more(&self, cx: &Ctx) -> Vec<More> {
        let sec = self.sec();
        let main = primary(sec.key);
        let names = labels(sec.key);
        let mut out = Vec::new();
        let mut slot = 0usize;
        for (off, &name) in names.iter().enumerate().take(sec.count) {
            if main.contains(&off) {
                continue;
            }
            if slot >= 2 * 10 {
                break;
            }
            let host = cx.p(sec.base + off);
            let info = &INFO.params[host];
            let col = slot % 10;
            let row = slot / 10;
            slot += 1;
            let x = 120.0 + col as f32 * GRID_PITCH;
            let y = GRID_Y[row];
            let choice = !info.choices.is_empty();
            let toggle = matches!(info.unit, Unit::Toggle);
            let rect = if choice {
                (x, y + 20.0, 70.0, 24.0)
            } else if toggle {
                (x, y + 19.0, 70.0, 22.0)
            } else {
                (x, y, 56.0, 60.0)
            };
            out.push(More { host, label: name, rect, choice, toggle });
        }
        out
    }

    fn limits(&self, cx: &Ctx) -> (Vec<Limit>, Vec<Limit>) {
        let base = LAYOUT.limiter.base;
        let names = ["THRESH", "CEIL", "ATTACK", "RELEASE", "LINK", "CLEAN", "BASS HOLD", "AUTO ATK", "AUTO REL"];
        let mut knobs = Vec::new();
        let mut toggles = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let host = cx.p(base + i);
            if matches!(INFO.params[host].unit, Unit::Toggle) {
                toggles.push((host, *name));
            } else {
                knobs.push((host, *name));
            }
        }
        (knobs, toggles)
    }

    fn view(&self, live: &Live, i: usize) -> f32 {
        live.view.get(i).copied().unwrap_or(0.0)
    }

    fn section_red(&self, live: &Live, chain: usize) -> f32 {
        let i = vw::section(self.band, BAND_CHAIN[chain]) + vw::GAIN;
        (-self.view(live, i)).max(0.0)
    }

    fn band_red(&self, live: &Live, band: usize) -> f32 {
        (-self.view(live, vw::band(band) + vw::BAND_GAIN)).max(0.0)
    }

    fn limiter_red(&self, live: &Live) -> f32 {
        (-self.view(live, vw::LIMITER + vw::GAIN)).max(0.0)
    }

    fn split_target(&self, cx: &Ctx, param: usize, f: f32) -> f32 {
        let n = self.bands(cx).saturating_sub(1);
        let k = param - P_XOVER_BASE;
        let mut lo = 20.0f32;
        let mut hi = 20_000.0f32;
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
}

/// A short text for a choice parameter's closed box; the popover still lists the full names.
fn choice_format(id: &str) -> Option<fn(f32) -> String> {
    match id.rsplit('.').next().unwrap_or("") {
        "mode" => Some(fmt_mode),
        "detector" => Some(fmt_det),
        "keySource" => Some(fmt_key),
        "ceilingType" => Some(fmt_ceil),
        _ => None,
    }
}

fn fmt_mode(v: f32) -> String {
    if v >= 0.5 {
        "EXP".into()
    } else {
        "GATE".into()
    }
}

fn fmt_det(v: f32) -> String {
    match v.round() as i32 {
        1 => "RMS".into(),
        2 => "TR".into(),
        _ => "PK".into(),
    }
}

fn fmt_key(v: f32) -> String {
    if v >= 0.5 {
        "EXT".into()
    } else {
        "INT".into()
    }
}

fn fmt_ceil(v: f32) -> String {
    if v >= 0.5 {
        "TP".into()
    } else {
        "SMP".into()
    }
}

/// A spectrum's points across the log plot, dB `0..-72`.
fn spectrum_points(spec: &Spectrum, plot: R) -> Vec<Point> {
    let mut pts = Vec::with_capacity(spec.db.len());
    for i in 0..spec.db.len() {
        let x = kit::freq_x(spec.freq(i), plot.0, plot.0 + plot.2, 20.0, 20_000.0);
        let db = spec.db[i].clamp(-72.0, 0.0);
        pts.push(Point::new(x, plot.1 + (-db / 72.0) * plot.3));
    }
    pts
}

const fn merge_table() -> [Merge; vw::LEN] {
    let mut m = [Merge::Last; vw::LEN];
    m[vw::PEAK_IN] = Merge::Max;
    m[vw::PEAK_IN + 1] = Merge::Max;
    m[vw::PEAK_OUT] = Merge::Max;
    m[vw::PEAK_OUT + 1] = Merge::Max;
    m[vw::LIMITER + vw::GAIN] = Merge::Min;
    m[vw::LIMITER + vw::GAIN + 1] = Merge::Min;
    m[vw::LIMITER + vw::LEVEL] = Merge::Max;
    m[vw::LIMITER + vw::LEVEL + 1] = Merge::Max;
    let mut b = 0;
    while b < MAX_BANDS {
        m[vw::band(b) + vw::BAND_GAIN] = Merge::Min;
        m[vw::band(b) + vw::BAND_LEVEL] = Merge::Max;
        let mut s = 0;
        while s < BAND_SECTIONS {
            let at = vw::section(b, s);
            m[at + vw::GAIN] = Merge::Min;
            m[at + vw::LEVEL] = Merge::Max;
            s += 1;
        }
        b += 1;
    }
    m
}

static MERGES: [Merge; vw::LEN] = merge_table();

impl Page for Mband {
    fn tall(&self) -> bool {
        true
    }

    fn has_more(&self) -> bool {
        true
    }

    fn cells(&self, cx: &Ctx) -> Vec<Cell> {
        let z = cx.zones;
        let slot = z.slot.1;
        let g = Geo::new(z.tall);
        let mut v = vec![
            Cell::segmented(cx.p(P_BAND_COUNT), "BANDS", (552.0, slot, 120.0, 24.0)).tip("Active crossover bands"),
            Cell::dropdown(cx.p(P_XOVER_SLOPE), "SLOPE", (680.0, slot, 100.0, 24.0)).tip("Linkwitz-Riley slope"),
            Cell::pill(cx.p(P_ZERO_LATENCY), "ZERO LAT", (788.0, slot + 1.0, 90.0, 22.0)).tip("Drop every look-ahead"),
            Cell::knob(Size::Mini, cx.p(P_INPUT), "IN", g.in_cell().0, g.in_cell().1),
            Cell::knob(Size::Mini, cx.p(P_OUTPUT), "OUT", g.out_cell().0, g.out_cell().1),
        ];

        let bl = &LAYOUT.bands[self.band];
        v.push(Cell::pill(cx.p(bl.solo), "SOLO", (648.0, g.bar.1, 46.0, 22.0)));
        v.push(Cell::pill(cx.p(bl.mute), "MUTE", (700.0, g.bar.1, 46.0, 22.0)));
        v.push(Cell::pill(cx.p(bl.bypass), "BYP", (752.0, g.bar.1, 46.0, 22.0)));
        v.push(Cell::new(Kind::FaderH, cx.p(bl.gain), "GAIN", (520.0, g.bar.1, 122.0, 22.0)).tip("Band gain"));

        if self.master {
            if cx.more {
                for k in 0..MAX_SPLITS {
                    let host = cx.p(P_XOVER_BASE + k);
                    let active = k < self.bands(cx).saturating_sub(1);
                    v.push(Cell::knob(Size::Mini, host, format!("XOVER {}", k + 1), 120.0 + k as f32 * 120.0, GRID_Y[0]).dim(!active));
                }
            } else {
                v.push(Cell::pill(cx.p(P_LIMITER_ON), "LIMITER", (120.0, KNOB_Y, 80.0, 22.0)));
                let on = cx.on(P_LIMITER_ON);
                let (knobs, toggles) = self.limits(cx);
                for (k, (host, name)) in knobs.into_iter().enumerate() {
                    v.push(Cell::knob(Size::Mini, host, name, 210.0 + k as f32 * 96.0, GRID_Y[0]).dim(!on));
                }
                for (k, (host, name)) in toggles.into_iter().enumerate() {
                    v.push(Cell::pill(host, name, (120.0 + k as f32 * 100.0, GRID_Y[1], 90.0, 22.0)).dim(!on));
                }
            }
            return v;
        }

        let sec = self.sec();
        let on = cx.on(sec.on);
        if cx.more {
            for m in self.more(cx) {
                let cell = if !INFO.params[m.host].choices.is_empty() {
                    let mut c = Cell::dropdown(m.host, m.label, m.rect);
                    if let Some(f) = choice_format(INFO.params[m.host].id) {
                        c = c.format(f);
                    }
                    c
                } else if m.toggle {
                    Cell::pill(m.host, m.label, m.rect)
                } else {
                    Cell::knob(Size::Mini, m.host, m.label, m.rect.0, m.rect.1)
                };
                v.push(cell.dim(!on));
            }
        } else {
            for (k, &off) in primary(sec.key).iter().enumerate() {
                v.push(Cell::knob(Size::Small, cx.p(sec.base + off), labels(sec.key)[off], 120.0 + k as f32 * 148.0, KNOB_Y).dim(!on));
            }
        }
        v.push(Cell::pill(cx.p(sec.on), "ON", ON));
        v
    }

    fn paint_static(&self, s: &mut Scene, cx: &Ctx) {
        let t = cx.t;
        let g = Geo::new(cx.zones.tall);
        let slot = cx.zones.slot.1;
        kit::plot(s, t, g.plot);
        kit::freq_grid(s, t, g.plot, 20.0, 20_000.0, 0.0, 72.0, 12.0);
        s.text(Point::new(g.plot.0 + 8.0, g.plot.1 + 12.0), "CROSSOVER · SPECTRUM", t.dim, 9.0, false);
        kit::inset(s, t, g.gr, 4.0);
        s.text(Point::new(g.gr.0 + 6.0, g.gr.1 + 11.0), "BAND GR", t.dim, 8.5, false);
        kit::inset(s, t, g.bar, 4.0);
        kit::inset(s, t, (116.0, TAB_Y - 2.0, 968.0, 28.0), 5.0);
        kit::inset(s, t, g.rail(), 5.0);
        s.text(Point::new(552.0, slot + 36.0), "BANDS", t.dim, 8.5, false);
        s.text(Point::new(680.0, slot + 36.0), "SLOPE", t.dim, 8.5, false);

        // Band tabs: the selected one changes only on rebuild.
        for b in 0..MAX_BANDS {
            let r = (BANDS_X + b as f32 * BAND_TAB_W, g.bar.1, BAND_TAB_W - 4.0, 22.0);
            let selected = b == self.band;
            let active = b < self.bands(cx);
            let fill = if selected { t.accent } else { t.panel };
            s.fill_round(kit::rect(r), 4.0, fill, fill, true);
            s.stroke_round(kit::rect(r), 4.0, if selected { t.accent } else { t.border }, 1.0);
            let ink = if selected { t.on_accent } else if active { t.text } else { t.dim.with_alpha(0.6) };
            s.text(kit::rect(r).center(), format!("B{}", b + 1), ink, 9.0, true);
        }

        // Section tabs in signal order; the reduction number over them is live.
        for (i, name) in SECTIONS.iter().enumerate() {
            let r = (TAB_X + i as f32 * TAB_W, TAB_Y, TAB_W, 24.0);
            let selected = !self.master && i == self.section;
            let fill = if selected { t.accent } else { t.panel };
            s.fill_round(kit::rect(r), 5.0, fill, fill, true);
            s.stroke_round(kit::rect(r), 5.0, if selected { t.accent } else { t.border }, 1.0);
            s.text(Point::new(r.0 + 7.0, r.1 + 12.0), *name, if selected { t.on_accent } else { t.text }, 8.5, false);
        }
        {
            let r = (TAB_X + 4.0 * TAB_W, TAB_Y, TAB_W, 24.0);
            let fill = if self.master { t.accent } else { t.panel };
            s.fill_round(kit::rect(r), 5.0, fill, fill, true);
            s.stroke_round(kit::rect(r), 5.0, if self.master { t.accent } else { t.border }, 1.0);
            s.text(Point::new(r.0 + 7.0, r.1 + 12.0), MASTER, if self.master { t.on_accent } else { t.text }, 8.5, false);
        }

        if self.master && cx.more {
            kit::inset(s, t, (690.0, 652.0, 370.0, 114.0), 5.0);
            s.text(Point::new(706.0, 674.0), "CROSSOVERS", t.dim, 9.0, false);
            s.text(Point::new(706.0, 696.0), "Drag a split handle in the spectrum above.", t.dim, 8.5, false);
            s.text(Point::new(706.0, 714.0), "Double-click a handle to reset it.", t.dim, 8.5, false);
            s.text(Point::new(706.0, 732.0), "BANDS and SLOPE sit in the header.", t.dim, 8.5, false);
        }

        // Dropdown labels: the shell does not paint them.
        if !self.master && cx.more {
            let on = cx.on(self.sec().on);
            for m in self.more(cx) {
                if m.choice {
                    s.text(Point::new(m.rect.0 + m.rect.2 * 0.5, m.rect.1 - 6.0), m.label, t.dim.with_alpha(if on { 1.0 } else { 0.4 }), 8.5, true);
                }
            }
        }
    }

    fn paint(&self, s: &mut Scene, cx: &Ctx, live: &Live) {
        let t = cx.t;
        let g = Geo::new(cx.zones.tall);
        let bands = self.bands(cx);
        let e = self.edges(cx);
        let px = |f: f32| kit::freq_x(f, g.plot.0, g.plot.0 + g.plot.2, 20.0, 20_000.0);
        let any_solo = self.any_solo(cx);

        // Band tints under the spectrum.
        for b in 0..bands {
            let (a, z) = (px(e[b]), px(e[b + 1]));
            let mut alpha = if b == self.band { 0.18 } else { 0.10 };
            if any_solo && !cx.on(LAYOUT.bands[b].solo) {
                alpha *= 0.4;
            }
            let c = t.bands[b % t.bands.len()];
            s.fill_rect(Rect::new(a, g.plot.1, (z - a).max(0.0), g.plot.3), c.with_alpha(alpha), c.with_alpha(alpha), true);
        }

        // Spectrum, pre pale under post.
        if live.audio.is_some() {
            let pre = spectrum_points(&self.pre, g.plot);
            kit::area(s, &pre, g.plot.1 + g.plot.3, t.dim.with_alpha(0.12));
            kit::curve(s, pre, t.dim.with_alpha(0.55), 1.0);
            let post = spectrum_points(&self.post, g.plot);
            kit::area(s, &post, g.plot.1 + g.plot.3, t.accent.with_alpha(0.20));
            kit::curve(s, post, t.accent, 1.5);
        }

        // Split lines and grips.
        for (f, _) in self.splits(cx) {
            let x = px(f);
            s.line(Point::new(x, g.plot.1), Point::new(x, g.plot.1 + g.plot.3), t.text.with_alpha(0.55), 1.0);
            let grip = (x - 4.0, g.plot.1, 8.0, 12.0);
            s.fill_round(kit::rect(grip), 3.0, t.panel, t.panel, true);
            s.stroke_round(kit::rect(grip), 3.0, t.text.with_alpha(0.7), 1.0);
        }

        // Band labels along the top of the plot.
        for b in 0..bands {
            let (a, z) = (px(e[b]), px(e[b + 1]));
            if z - a < 30.0 {
                continue;
            }
            s.text(Point::new((a + z) * 0.5, g.plot.1 + 26.0), format!("B{}", b + 1), t.bands[b % t.bands.len()], 8.5, true);
        }

        // Per-band reduction.
        for b in 0..bands {
            let (a, z) = (px(e[b]), px(e[b + 1]));
            if z - a < 8.0 {
                continue;
            }
            let red = self.band_red(live, b).clamp(0.0, 24.0);
            let w = (z - a - 6.0).clamp(4.0, 90.0);
            let x = (a + z) * 0.5 - w * 0.5;
            let bar_h = (g.gr.3 - 16.0).max(4.0);
            let y = g.gr.1 + 14.0;
            s.fill_round(Rect::new(x, y, w, bar_h), 2.0, t.grid_strong.with_alpha(0.55), t.grid_strong.with_alpha(0.55), true);
            let depth = red / 24.0 * bar_h;
            if depth > 0.5 {
                s.fill_round(Rect::new(x, y, w, depth), 2.0, t.accent, t.accent, true);
            }
            let label = format!("B{} {:.0}", b + 1, red.round());
            if text::width(&label, 8.5) <= (z - a) - 2.0 {
                s.text(Point::new((a + z) * 0.5, g.gr.1 + 8.0), label, if b == self.band { t.text } else { t.dim }, 8.5, true);
            }
        }

        // Live reduction numbers over the static section tabs.
        for (i, _) in SECTIONS.iter().enumerate() {
            let red = self.section_red(live, i);
            if red < 0.5 {
                continue;
            }
            let r = (TAB_X + i as f32 * TAB_W, TAB_Y, TAB_W, 24.0);
            let ink = if !self.master && i == self.section { t.on_accent } else { t.text };
            kit::text_right(s, r.0 + r.2 - 6.0, r.1 + 12.0, &format!("-{:.0}", red.round()), ink, 8.5);
        }
        let red = self.limiter_red(live);
        if red >= 0.5 {
            let r = (TAB_X + 4.0 * TAB_W, TAB_Y, TAB_W, 24.0);
            kit::text_right(s, r.0 + r.2 - 6.0, r.1 + 12.0, &format!("-{:.0}", red.round()), if self.master { t.on_accent } else { t.text }, 8.5);
        }
        let shown = if self.master { red } else { self.section_red(live, self.section) };
        let text = if shown >= 0.5 { format!("GR -{:.0} dB", shown.round()) } else { "GR 0 dB".to_string() };
        s.text(Point::new(680.0, TAB_Y + 12.0), text, t.text, 10.0, false);
    }

    fn paint_rects(&self, cx: &Ctx) -> Vec<R> {
        let g = Geo::new(cx.zones.tall);
        vec![g.plot, g.gr, (TAB_X, TAB_Y, 5.0 * TAB_W, 24.0)]
    }

    fn wants_audio(&self) -> bool {
        true
    }

    fn view_merge(&self) -> &'static [Merge] {
        &MERGES
    }

    fn tick(&mut self, _cx: &Ctx, live: &Live) -> bool {
        if let Some(audio) = live.audio {
            let sr = live.sample_rate.max(1.0);
            if let (Some(left), Some(right)) = (audio.pre.first(), audio.pre.get(1)) {
                self.pre.update(left, Some(right.as_slice()), sr, live.dt);
            }
            if let (Some(left), Some(right)) = (audio.post.first(), audio.post.get(1)) {
                self.post.update(left, Some(right.as_slice()), sr, live.dt);
            }
        }
        true
    }

    fn states(&self) -> usize {
        MAX_BANDS * BAND_SECTIONS + 1
    }

    fn set_state(&mut self, i: usize) {
        self.drag = None;
        if i < MAX_BANDS * BAND_SECTIONS {
            self.band = i / BAND_SECTIONS;
            self.section = i % BAND_SECTIONS;
            self.master = false;
        } else {
            self.master = true;
        }
    }

    fn pointer(&mut self, ev: Pointer, cx: &Ctx, io: &mut Io) -> Response {
        let g = Geo::new(cx.zones.tall);
        if let Some(drag) = self.drag.clone() {
            let (x, up) = match ev {
                Pointer::Move { x, .. } => (x, false),
                Pointer::Up { x, .. } => (x, true),
                _ => return Response::TAKEN,
            };
            match drag {
                Drag::Split { param } => {
                    let f = kit::x_freq(x, g.plot.0, g.plot.0 + g.plot.2, 20.0, 20_000.0);
                    let v = self.split_target(cx, param, f);
                    io.perform(cx.p(param), v);
                    if up {
                        io.end(cx.p(param));
                        self.drag = None;
                    }
                }
            }
            return Response::TAKEN;
        }
        match ev {
            Pointer::Down { x, y, clicks } => {
                // Section tabs.
                if (TAB_Y..=TAB_Y + 24.0).contains(&y) {
                    for i in 0..5 {
                        let r = (TAB_X + i as f32 * TAB_W, TAB_Y, TAB_W, 24.0);
                        if kit::inside(r, x, y) {
                            if i == 4 {
                                self.master = true;
                            } else {
                                self.master = false;
                                self.section = i;
                            }
                            return Response::REBUILD;
                        }
                    }
                }
                // Band tabs.
                if (g.bar.1..=g.bar.1 + 22.0).contains(&y) {
                    for b in 0..MAX_BANDS {
                        let r = (BANDS_X + b as f32 * BAND_TAB_W, g.bar.1, BAND_TAB_W - 4.0, 22.0);
                        if kit::inside(r, x, y) {
                            if b != self.band {
                                self.band = b;
                                self.master = false;
                                return Response::REBUILD;
                            }
                            return Response::TAKEN;
                        }
                    }
                }
                // Split lines, then band selection in the plot.
                if kit::inside(g.plot, x, y) {
                    let near = self.splits(cx).into_iter().min_by(|a, b| {
                        let ax = kit::freq_x(a.0, g.plot.0, g.plot.0 + g.plot.2, 20.0, 20_000.0);
                        let bx = kit::freq_x(b.0, g.plot.0, g.plot.0 + g.plot.2, 20.0, 20_000.0);
                        (ax - x).abs().total_cmp(&(bx - x).abs())
                    });
                    if let Some((f, param)) = near {
                        let fx = kit::freq_x(f, g.plot.0, g.plot.0 + g.plot.2, 20.0, 20_000.0);
                        if (fx - x).abs() <= 6.0 {
                            if clicks >= 2 {
                                io.set(cx.p(param), INFO.params[cx.p(param)].default);
                            } else {
                                io.begin(cx.p(param));
                                self.drag = Some(Drag::Split { param });
                            }
                            return Response::TAKEN;
                        }
                    }
                    let b = self.band_at(cx, x);
                    if b != self.band {
                        self.band = b;
                        self.master = false;
                        return Response::REBUILD;
                    }
                    return Response::TAKEN;
                }
                Response::NONE
            }
            _ => Response::NONE,
        }
    }

    fn tips(&self, cx: &Ctx) -> Vec<Tooltip> {
        let g = Geo::new(cx.zones.tall);
        let tip = |r: R, text: &str| Tooltip { rect: DamageRect::new(r.0, r.1, r.2, r.3), text: text.into() };
        vec![
            tip(g.plot, "Click a band to select it; drag a split line to move it; double-click a split to reset"),
            tip(g.gr, "Gain reduction per band, from the module's view"),
            tip((BANDS_X, g.bar.1, 6.0 * BAND_TAB_W, 22.0), "Select the band; GAIN, SOLO, MUTE and BYP sit beside the tabs"),
        ]
    }

    fn rebuild_on(&self, local: usize, _cx: &Ctx) -> bool {
        local == P_BAND_COUNT
    }
}
