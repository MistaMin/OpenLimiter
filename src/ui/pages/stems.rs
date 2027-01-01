//! Stem Mastering: four stems, the tools on each, what the module is doing, and the selected
//! tool's controls.
//!
//! Everything below is derived from the module's parameter ids and names: a tool is a parameter
//! block whose first id is `<prefix>On`; a tool can move when it has `<prefix>Stem`, and listens
//! to an external key through the parameters ending `KeySource`. Nothing here has a parameter
//! count or a host index in it, so a tool appended to the table at the end appears on the page.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use openplugin::core::editor::Tooltip;
use openplugin::core::editor::DamageRect;
use openplugin::core::Unit;
use openplugin::dri::goodlookindri::scene::{Point, Rect, Scene};

use stem_master::{
    ERROR_ENGINE, ERROR_MODEL_UNUSABLE, ERROR_NO_MODEL, ERROR_STEM_NAMES, KEPT_FAILED, VIEW_KEPT, VIEW_MISSED_S, STATE_ANALYSING, STATE_CAPTURED, STATE_EMPTY, STATE_ERROR, STATE_READY, STEM_NAMES, Answer as StoreAnswer, FolderState, StorageView, VIEW_ACTIVE, VIEW_CAPTURED_S, VIEW_ERROR, VIEW_PROGRESS, VIEW_READY_S, VIEW_STATE,
};

use crate::ui::kit::{self, Cell, Kind as CellKind, Size};
use crate::ui::page::{Ctx, Io, Live, Page, Pointer, Response};
use crate::ui::raster::R;
use crate::model_screen::Shown;
use super::first_run::{self, Action, Hit, State as ModelState};
use crate::INFO;

const PREFIX: &str = "stems.";
const STEM_LABELS: [&str; 4] = ["VOCALS", "DRUMS", "BASS", "OTHER"];
/// Four section tabs of the multiband and the band's own four controls.
const SECTION_LABELS: [&str; 5] = ["DECOMP", "GATE", "COMP", "DE-EXP", "BAND"];

#[derive(Clone)]
struct Param {
    /// The id without the slot prefix.
    id: &'static str,
    name: &'static str,
    local: usize,
}

#[derive(Clone)]
struct View {
    title: String,
    band: Option<usize>,
    section: Option<usize>,
    /// (local parameter, short label)
    params: Vec<(usize, String)>,
}

struct Tool {
    prefix: String,
    name: String,
    on: Option<usize>,
    stem: Option<usize>,
    ext: Option<usize>,
    fixed_stem: usize,
    own: Vec<usize>,
    views: Vec<View>,
    bands: usize,
    sections: bool,
    global: Option<usize>,
    state: usize,
}

impl Tool {
    fn header_len(&self) -> usize {
        1 + usize::from(self.stem.is_some()) + usize::from(self.ext.is_some())
    }

    fn view_for(&self, band: usize, section: usize) -> Option<usize> {
        self.views.iter().position(|v| v.band == Some(band) && v.section == Some(section))
    }

    fn global_view(&self) -> Option<usize> {
        self.global
    }

    fn band_view(&self, band: usize) -> Option<usize> {
        self.views.iter().position(|v| v.band == Some(band))
    }
}

struct Stem {
    level: usize,
    solo: usize,
    mute: usize,
}

struct Layout {
    count: usize,
    stems: [Stem; 4],
    tools: Vec<Tool>,
    key_sources: Vec<usize>,
    total_states: usize,
}

fn fixed_stem(prefix: &str) -> usize {
    if prefix.starts_with("vox") {
        0
    } else if prefix.starts_with("drum") {
        1
    } else if prefix.starts_with("bass") {
        2
    } else {
        3
    }
}

fn band_of_b(id: &str, prefix: &str) -> Option<usize> {
    let rest = id.strip_prefix(prefix)?.strip_prefix('B')?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<usize>().ok().filter(|b| (1..=8).contains(b)).map(|b| b - 1)
}

fn band_of_trailing(id: &str, prefix: &str) -> Option<usize> {
    let rest = id.strip_prefix(prefix)?;
    let last = rest.chars().last()?;
    last.to_digit(10).filter(|d| (1..=8).contains(d)).map(|d| d as usize - 1)
}

fn section_of(id: &str, prefix: &str) -> usize {
    let rest = id.strip_prefix(prefix).unwrap_or(id);
    let rest = rest.strip_prefix('B').map_or(rest, |r| r.trim_start_matches(|c: char| c.is_ascii_digit()));
    if rest.starts_with("Gate") {
        1
    } else if rest.starts_with("Comp") {
        2
    } else if rest.starts_with("Deexp") {
        3
    } else if rest.starts_with("Decomp") {
        0
    } else {
        4
    }
}

/// Words that do not fit a 56 pt knob label, shortened without changing the parameter.
fn shorten(name: &str) -> String {
    let mut s = name.trim().to_string();
    let reps: [(&str, &str); 27] = [
        ("Auto Release Time", "Auto Rel"),
        ("Auto Release", "Auto Rel"),
        ("Center Frequency", "Center"),
        ("Output Ceiling", "Ceiling"),
        ("All Bands Drive", "All Drive"),
        ("All Bands Gain", "All Gain"),
        ("All Bands Ceiling", "All Ceil"),
        ("Crossover Slope", "Xover Slope"),
        ("Crossover", "Xover"),
        ("Threshold", "Thresh"),
        ("Frequency", "Freq"),
        ("Release", "Rel"),
        ("Attack", "Atk"),
        ("Anti-Alias", "AA"),
        ("Oversampling", "OS"),
        ("Character", "Char"),
        ("Detector", "Det"),
        ("Bandwidth", "BW"),
        ("Average", "Avg"),
        ("Parallel Mix", "Par Mix"),
        ("Channel Mode", "Mode"),
        ("Limiter Type", "Type"),
        ("Filter Type", "Type"),
        ("Soft Knee", "Knee"),
        ("Window Parameter", "Window"),
        ("Pre-Delay", "Pre-Dly"),
        ("HF Damping", "HF Damp"),
    ];
    for (from, to) in reps {
        s = s.replace(from, to);
    }
    if s.chars().count() > 11 {
        if let Some(word) = s.split_whitespace().last() {
            s = word.to_string();
        }
    }
    s
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    s.get(..prefix.len()).filter(|head| head.eq_ignore_ascii_case(prefix)).map(|_| &s[prefix.len()..])
}

fn param_label(tool: &Tool, view_band: Option<usize>, view_section: Option<usize>, p: &Param) -> String {
    let mut s = p.name;
    if let Some(rest) = s.strip_prefix(&tool.name) {
        s = rest.trim_start();
    }
    if let Some(b) = view_band {
        let token = format!("B{}", b + 1);
        if let Some(rest) = s.strip_prefix(&token) {
            s = rest.trim_start();
        }
        if !tool.sections {
            let digit = (b + 1).to_string();
            if let Some(rest) = s.strip_suffix(&digit) {
                s = rest.trim_end();
            }
        }
    }
    if tool.sections {
        if let Some(sec) = view_section {
            let names = ["Decomp", "Gate", "Comp", "Deexp", "Band"];
            if let Some(rest) = strip_prefix_ci(s, names[sec]) {
                s = rest.trim_start();
            }
            // The section's own switch names the section, not another "ON" under the tool's.
            if s.eq_ignore_ascii_case("ON") {
                return SECTION_LABELS[sec].to_string();
            }
        }
    }
    shorten(s)
}

fn add_view(tool: &Tool, views: &mut Vec<View>, title: String, band: Option<usize>, section: Option<usize>, locals: &[usize], params: &[Param]) {
    if locals.is_empty() {
        return;
    }
    let list = locals.iter().map(|&i| (i, param_label(tool, band, section, &params[i]))).collect();
    views.push(View { title, band, section, params: list });
}

fn make_views(tool: &mut Tool, params: &[Param], header: usize) {
    let max_own = (2 * (20 - header)).max(1);
    let mut band: Vec<Option<usize>> = tool.own.iter().map(|&i| band_of_b(params[i].id, &tool.prefix)).collect();
    let mut bands = band.iter().flatten().copied().max().map_or(0, |b| b + 1);
    if bands == 0 {
        let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (k, &i) in tool.own.iter().enumerate() {
            if let Some(d) = band_of_trailing(params[i].id, &tool.prefix) {
                groups.entry(d).or_default().push(k);
            }
        }
        if groups.len() >= 2 && groups.values().all(|g| g.len() >= 2) {
            bands = groups.keys().max().copied().unwrap_or(0) + 1;
            for (d, keys) in groups {
                for k in keys {
                    band[k] = Some(d);
                }
            }
        }
    }
    tool.bands = bands;
    tool.sections = tool.sections && bands > 0;
    let mut views = Vec::new();
    if bands > 0 {
        let globals: Vec<usize> = std::iter::zip(&tool.own, &band).filter_map(|(&i, b)| b.is_none().then_some(i)).collect();
        if !globals.is_empty() {
            add_view(tool, &mut views, if tool.sections { "MASTER".to_string() } else { "GLOBAL".to_string() }, None, None, &globals, params);
        }
        for b in 0..bands {
            if tool.sections {
                for (sec, label) in SECTION_LABELS.iter().enumerate() {
                    let locals: Vec<usize> = std::iter::zip(&tool.own, &band)
                        .filter_map(|(&i, bb)| (*bb == Some(b) && section_of(params[i].id, &tool.prefix) == sec).then_some(i))
                        .collect();
                    add_view(tool, &mut views, format!("B{} {label}", b + 1), Some(b), Some(sec), &locals, params);
                }
            } else {
                let locals: Vec<usize> = std::iter::zip(&tool.own, &band).filter_map(|(&i, bb)| (*bb == Some(b)).then_some(i)).collect();
                add_view(tool, &mut views, format!("B{}", b + 1), Some(b), None, &locals, params);
            }
        }
    } else if tool.own.len() > max_own {
        for (n, chunk) in tool.own.chunks(max_own).enumerate() {
            add_view(tool, &mut views, format!("PAGE {}", n + 1), None, None, chunk, params);
        }
    } else {
        add_view(tool, &mut views, "PARAMS".to_string(), None, None, &tool.own, params);
    }
    if views.is_empty() {
        views.push(View { title: "PARAMS".to_string(), band: None, section: None, params: Vec::new() });
    }
    tool.global = views.iter().position(|v| v.band.is_none() && v.section.is_none());
    tool.views = views;
}

impl Layout {
    fn build() -> Self {
        let mut params = Vec::new();
        for p in INFO.params.iter() {
            if let Some(id) = p.id.strip_prefix(PREFIX) {
                // The chain slot's own On/Position are outside the module's parameter range.
                if id == "on" || id == "position" {
                    continue;
                }
                params.push(Param { id, name: p.name.strip_prefix("Stems ").unwrap_or(p.name), local: params.len() });
            }
        }
        let count = params.len();
        let find = |id: &str| params.iter().position(|p| p.id == id);
        let stems: [Stem; 4] = std::array::from_fn(|s| Stem {
            level: find(&format!("{}Level", STEM_NAMES[s])).unwrap_or(0),
            solo: find(&format!("{}Solo", STEM_NAMES[s])).unwrap_or(0),
            mute: find(&format!("{}Mute", STEM_NAMES[s])).unwrap_or(0),
        });
        let key_sources: Vec<usize> = params.iter().filter(|p| p.id.ends_with("KeySource")).map(|p| p.local).collect();

        // A tool is a block whose first id is <prefix>On. Nested Ons (a section, a limiter)
        // have a shorter tool prefix above them and are rejected below.
        let mut cands: Vec<(usize, &str)> = Vec::new();
        for (i, p) in params.iter().enumerate() {
            if let Some(pfx) = p.id.strip_suffix("On") {
                if pfx.is_empty() {
                    continue;
                }
                if params.iter().position(|q| q.id.starts_with(pfx)) == Some(i) {
                    cands.push((i, pfx));
                }
            }
        }
        let mut tool_prefixes: Vec<(usize, &str)> = cands
            .iter()
            .copied()
            .filter(|(_, p)| !cands.iter().any(|(_, q)| q != p && p.starts_with(q)))
            .collect();
        tool_prefixes.sort_by_key(|(on, _)| *on);

        let mut tools = Vec::new();
        let mut used = vec![false; count];
        for (s, stem) in stems.iter().enumerate() {
            let _ = s;
            used[stem.level] = true;
            used[stem.solo] = true;
            used[stem.mute] = true;
        }
        for (on, pfx) in tool_prefixes {
            let stem = find(&format!("{pfx}Stem"));
            let ext = find(&format!("{pfx}ExtKey"));
            let own: Vec<usize> = (0..count)
                .filter(|&i| {
                    let id = params[i].id;
                    id.starts_with(pfx) && id != format!("{pfx}On") && Some(i) != stem && Some(i) != ext
                })
                .collect();
            let name = params[on].name.strip_suffix(" On").unwrap_or(pfx).to_string();
            used[on] = true;
            if let Some(stem) = stem {
                used[stem] = true;
            }
            if let Some(ext) = ext {
                used[ext] = true;
            }
            for &i in &own {
                used[i] = true;
            }
            let mut tool = Tool {
                prefix: pfx.to_string(),
                name,
                on: Some(on),
                stem,
                ext,
                fixed_stem: fixed_stem(pfx),
                own,
                views: Vec::new(),
                bands: 0,
                sections: pfx == "mband",
                global: None,
                state: 0,
            };
            let header = tool.header_len();
            make_views(&mut tool, &params, header);
            tools.push(tool);
        }

        // A parameter outside every block (a new global, or a tool with no On yet) goes on a
        // plain one-tool page on Other rather than disappearing.
        let leftovers: Vec<usize> = (0..count).filter(|&i| !used[i]).collect();
        if !leftovers.is_empty() {
            let mut tool = Tool {
                prefix: String::new(),
                name: "MORE".to_string(),
                on: None,
                stem: None,
                ext: None,
                fixed_stem: 3,
                own: leftovers,
                views: Vec::new(),
                bands: 0,
                sections: false,
                global: None,
                state: 0,
            };
            make_views(&mut tool, &params, 0);
            tools.push(tool);
        }

        let mut total_states = 0;
        for tool in &mut tools {
            tool.state = total_states;
            total_states += tool.views.len().max(1);
        }
        Self { count, stems, tools, key_sources, total_states }
    }
}

static LAYOUT: LazyLock<Layout> = LazyLock::new(Layout::build);

fn stem_of_tool(tool: &Tool, cx: &Ctx) -> usize {
    let Some(local) = tool.stem else { return tool.fixed_stem };
    let Some(info) = INFO.params.get(cx.p(local)) else { return tool.fixed_stem };
    let index = cx.choice(local);
    if info.unit == Unit::Choice {
        if let Some(label) = info.choices.get(index) {
            if let Some(s) = STEM_NAMES.iter().position(|n| n.eq_ignore_ascii_case(label)) {
                return s;
            }
        }
    }
    tool.fixed_stem
}

fn tool_on(tool: &Tool, cx: &Ctx) -> bool {
    tool.on.is_some_and(|local| cx.on(local))
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Status {
    state: i32,
    progress: i32,
    captured: i32,
    ready: i32,
    error: i32,
    active: bool,
    /// Seconds played without stems that were on disk (found by their content since).
    missed: i32,
    /// One of the `KEPT_*` values.
    kept: i32,
}

impl Status {
    fn read(live: &Live) -> Self {
        let v = |i: usize| live.view.get(i).copied().unwrap_or(0.0);
        Self {
            state: v(VIEW_STATE).round() as i32,
            progress: (v(VIEW_PROGRESS) * 100.0).round() as i32,
            captured: v(VIEW_CAPTURED_S).round() as i32,
            ready: v(VIEW_READY_S).round() as i32,
            error: v(VIEW_ERROR).round() as i32,
            active: v(VIEW_ACTIVE) > 0.5,
            missed: v(VIEW_MISSED_S).round() as i32,
            kept: v(VIEW_KEPT).round() as i32,
        }
    }
}

#[derive(Clone, Copy)]
struct Geo {
    picture: R,
    control: R,
    slot: R,
    tall: bool,
}

impl Geo {
    fn new(cx: &Ctx) -> Self {
        Self { picture: cx.zones.picture, control: cx.zones.control, slot: cx.zones.slot, tall: cx.zones.tall }
    }

    fn strips(&self) -> [R; 4] {
        if self.tall {
            let x = self.picture.0 + 8.0;
            let y = self.picture.1 + 30.0;
            let w = (self.picture.2 - 24.0) / 2.0;
            let h = 140.0;
            [
                (x, y, w, h),
                (x + w + 8.0, y, w, h),
                (x, y + h + 8.0, w, h),
                (x + w + 8.0, y + h + 8.0, w, h),
            ]
        } else {
            let x = self.picture.0 + 8.0;
            let y = self.picture.1 + 30.0;
            let w = (self.picture.2 - 5.0 * 8.0) / 4.0;
            let h = 130.0;
            [0, 1, 2, 3].map(|i| (x + i as f32 * (w + 8.0), y, w, h))
        }
    }

    fn status(&self) -> R {
        (self.picture.0, self.picture.1 + 2.0, self.picture.2, 22.0)
    }

    /// The stem models' screen: the picture under the status bar, and where that is low the
    /// controls under it too.
    fn screen(&self) -> R {
        let (top, last) = (self.picture.1 + 28.0, if self.tall { self.picture } else { self.control });
        (self.picture.0, top, self.picture.2, last.1 + last.3 - top)
    }

    /// The model in use and the way to the choice: the header slot, which this page leaves free.
    fn header(&self) -> R {
        (self.slot.0, self.slot.1 - 1.0, self.slot.2, 26.0)
    }

    /// The storage's line: the right part of the status bar.
    fn storage(&self) -> R {
        (self.picture.0 + 400.0, self.picture.1 + 2.0, self.picture.2 - 400.0, 22.0)
    }

    fn selector(&self) -> R {
        (self.picture.0 + 8.0, self.picture.1 + self.picture.3 - 42.0, self.picture.2 - 16.0, 40.0)
    }

    fn level(&self, strip: R) -> (Size, f32, f32) {
        let _ = self.tall;
        (Size::Mini, strip.0 + 8.0, strip.1 + 22.0)
    }

    fn solo(&self, strip: R) -> R {
        if self.tall {
            (strip.0 + 100.0, strip.1 + 26.0, 50.0, 24.0)
        } else {
            (strip.0 + 70.0, strip.1 + 20.0, 46.0, 22.0)
        }
    }

    fn mute(&self, strip: R) -> R {
        if self.tall {
            (strip.0 + 100.0, strip.1 + 56.0, 50.0, 24.0)
        } else {
            (strip.0 + 70.0, strip.1 + 46.0, 46.0, 22.0)
        }
    }

    fn chips(&self, strip: R) -> Vec<R> {
        let cols = if self.tall { 6 } else { 5 };
        let h = if self.tall { 17.0 } else { 14.0 };
        let y0 = strip.1 + 84.0;
        let w = (strip.2 - 16.0) / cols as f32;
        (0..24)
            .map(|i| {
                let col = i % cols;
                let row = i / cols;
                (strip.0 + 8.0 + col as f32 * w, y0 + row as f32 * h, w - 3.0, h - 2.0)
            })
            .collect()
    }
}

struct Tab {
    rect: R,
    view: usize,
    label: String,
    selected: bool,
}

struct Stems {
    layout: &'static Layout,
    tool: usize,
    view: usize,
    status: Status,
    sig: u64,
    storage: Option<StorageView>,
    /// The stem models' screen as last looked at, and whether the controls are to be built again
    /// because the screen came or went.
    model: Option<Shown>,
    rebuild: bool,
    /// The installed model is to be checked again / was, for the module's present failure.
    check: bool,
    checked: bool,
}

impl Default for Stems {
    fn default() -> Self {
        Self { layout: &LAYOUT, tool: 0, view: 0, status: Status::default(), sig: 0, storage: None, model: None, rebuild: false, check: false, checked: false }
    }
}

pub fn page(count: usize) -> Box<dyn Page> {
    if count != LAYOUT.count || LAYOUT.tools.is_empty() {
        return Box::new(super::Generic::new(count, &[]));
    }
    Box::new(Stems::default())
}

/// `(listens to an external key, output can pass its ceiling)`: a stem keyed from the mix, and
/// tools that add level.
pub fn chip_flags(values: &[f32]) -> (bool, bool) {
    let external = LAYOUT.key_sources.iter().any(|&i| values.get(i).is_some_and(|v| *v >= 0.5));
    (external, true)
}

/// The ratio's top end is a limiter, as on the compressor's own page.
fn ratio_text(v: f32) -> String {
    if v >= 999.0 {
        "∞:1".into()
    } else if v >= 1.0 {
        format!("{v:.1}:1")
    } else {
        format!("1:{:.1}", 1.0 / v.max(1e-3))
    }
}

fn fmt_ceiling(v: f32) -> String {
    match v.round() as i32 {
        0 => "S-.05".into(),
        1 => "S-.01".into(),
        2 => "TP".into(),
        _ => "SMP".into(),
    }
}

fn fmt_peak(v: f32) -> String {
    if v >= 0.5 { "TP".into() } else { "SMP".into() }
}

fn fmt_channel(v: f32) -> String {
    match v.round() as i32 {
        0 => "GANG".into(),
        1 => "PER CH".into(),
        _ => "M/S".into(),
    }
}

fn fmt_filter(v: f32) -> String {
    match v.round() as i32 {
        0 => "LOW".into(),
        1 => "MID".into(),
        2 => "HIGH".into(),
        _ => "FULL".into(),
    }
}

fn fmt_aa_clip(v: f32) -> String {
    match v.round() as i32 {
        0 => "HANN".into(),
        1 => "ADAPT".into(),
        _ => "OFF".into(),
    }
}

fn fmt_aa_harm(v: f32) -> String {
    match v.round() as i32 {
        0 => "ADAA".into(),
        1 => "ADAA2".into(),
        2 => "OS 2x".into(),
        3 => "OS 4x".into(),
        _ => "OFF".into(),
    }
}

fn fmt_quality(v: f32) -> String {
    match v.round() as i32 {
        0 => "LOW".into(),
        1 => "MED".into(),
        2 => "HIGH".into(),
        _ => "MAX".into(),
    }
}

fn fmt_curve(v: f32) -> String {
    match v.round() as i32 {
        0 => "OFF".into(),
        1 => "DENSE L".into(),
        2 => "DENSE M".into(),
        3 => "DENSE H".into(),
        4 => "QUAD 6".into(),
        5 => "QUAD 9".into(),
        6 => "CONT".into(),
        _ => "QUAD 2".into(),
    }
}

fn fmt_family(v: f32) -> String {
    match v.round() as i32 {
        0 => "POLY".into(),
        1 => "SOFT".into(),
        _ => "TAPE".into(),
    }
}

fn choice_format(prefix: &str, id: &str) -> Option<fn(f32) -> String> {
    if id.ends_with("LimiterType") {
        Some(fmt_ceiling)
    } else if id.ends_with("CeilingType") {
        Some(fmt_peak)
    } else if id.ends_with("ChannelMode") {
        Some(fmt_channel)
    } else if id.contains("FilterType") {
        Some(fmt_filter)
    } else if id.ends_with("Aa") {
        Some(fmt_aa_clip)
    } else if id.ends_with("AntiAlias") {
        Some(fmt_aa_harm)
    } else if id.ends_with("Quality") {
        Some(fmt_quality)
    } else if id.ends_with("Curve") && prefix == "drumPunch" {
        Some(fmt_curve)
    } else if id.ends_with("Family") {
        Some(fmt_family)
    } else {
        None
    }
}

fn state_text(status: Status) -> (String, bool) {
    match status.state {
        s if s == STATE_ERROR as i32 => {
            let text = match status.error {
                e if e == ERROR_NO_MODEL as i32 => "No model installed — audio passes unchanged",
                e if e == ERROR_ENGINE as i32 => "Stem engine failed — audio passes unchanged",
                e if e == ERROR_MODEL_UNUSABLE as i32 => "The stem model file cannot be opened or is damaged — audio passes unchanged",
                e if e == ERROR_STEM_NAMES as i32 => "The model lacks one of the four stems — audio passes unchanged",
                _ => "Stem analysis failed — audio passes unchanged",
            };
            (text.to_string(), true)
        }
        s if s == STATE_READY as i32 => (format!("Stems ready — {} s of the timeline", status.ready), false),
        s if s == STATE_ANALYSING as i32 => (format!("Analysing — {}%", status.progress.clamp(0, 100)), false),
        s if s == STATE_CAPTURED as i32 => (format!("Listening — {} s recorded", status.captured), false),
        s if s == STATE_EMPTY as i32 => ("No audio yet — press play; the input passes unchanged".to_string(), false),
        _ => ("No stems yet — the input passes unchanged".to_string(), false),
    }
}

/// The status line: the state, then what went wrong with the stems on disk.
fn status_text(status: Status) -> (String, bool) {
    let (mut text, mut warn) = state_text(status);
    if status.kept == KEPT_FAILED as i32 {
        text += " — not kept on disk: no room, or no folder that can be written";
        warn = true;
    }
    if status.missed > 0 {
        text += &format!(" — {} s played without the stems that are on disk", status.missed);
        warn = true;
    }
    (text, warn)
}

/// What the user can answer on the storage's line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    ChooseFolder,
    KeepHere,
    UseLoaded,
    KeepOwn,
    Remove,
    CleanUp,
    Approve,
    Forget,
    Reapprove,
}

/// The storage's line: what it says, whether it warns, and its buttons (label, answer).
fn storage_line(view: &StorageView) -> (String, bool, Vec<(&'static str, Answer)>) {
    let name = |folder: &Option<std::path::PathBuf>| folder.as_ref().and_then(|f| f.file_name()).map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    if let Some(loaded) = &view.loaded {
        let place = |answer: StoreAnswer, folder: &Option<std::path::PathBuf>| match (answer, folder) {
            (StoreAnswer::Folder, Some(_)) => format!("in \"{}\"", name(folder)),
            _ => "on this computer".to_string(),
        };
        let text = format!("A loaded session or preset keeps its stems {}; these are {}", place(loaded.answer, &loaded.folder), place(view.answer, &view.folder));
        return (text, true, vec![("Use loaded", Answer::UseLoaded), ("Keep these", Answer::KeepOwn)]);
    }
    let (text, warn, buttons) = match (view.answer, view.folder_state) {
        (StoreAnswer::NotAsked, _) => ("Where should this session's stems be kept?".into(), true, vec![("Choose folder", Answer::ChooseFolder), ("This computer", Answer::KeepHere)]),
        (StoreAnswer::KeepHere, _) => ("On this computer, not permanent (cleared with caches); Remove stems takes this session's only".into(), false, vec![("Choose folder", Answer::ChooseFolder), ("Remove stems", Answer::Remove)]),
        (_, FolderState::Missing) => (format!("Folder \"{}\" not available: kept on this computer meanwhile", name(&view.folder)), true, vec![("Locate", Answer::ChooseFolder), ("This computer", Answer::KeepHere)]),
        (_, FolderState::ReadOnly) => (format!("Folder \"{}\" cannot be written: new stems kept on this computer", name(&view.folder)), true, vec![("Choose another", Answer::ChooseFolder), ("This computer", Answer::KeepHere)]),
        (_, FolderState::NotApproved) => (format!("Stems read from \"{}\": use this folder on this computer too?", name(&view.folder)), true, vec![("Use folder", Answer::Approve), ("This computer", Answer::KeepHere)]),
        _ => (format!("Stems in \"{}\"; Remove stems takes this session's only, Clean up what no session names", name(&view.folder)), false, vec![("Change", Answer::ChooseFolder), ("Clean up", Answer::CleanUp), ("Remove stems", Answer::Remove)]),
    };
    // An approved folder that cannot be reached: Remove and Clean up would remove nothing, so the
    // line says why and offers to forget it instead.
    let (text, warn, buttons) = match view.named_folder() {
        Some(gone) if buttons.iter().any(|b| matches!(b.1, Answer::Remove | Answer::CleanUp)) => {
            let mut kept: Vec<(&'static str, Answer)> = buttons.into_iter().filter(|b| !matches!(b.1, Answer::Remove | Answer::CleanUp)).collect();
            let there = view.changed.iter().any(|(path, _)| path == gone);
            if there {
                kept.push(("Approve again", Answer::Reapprove));
            }
            kept.push(("Forget folder", Answer::Forget));
            let gone = gone.file_name().map_or_else(|| gone.display().to_string(), |n| n.to_string_lossy().into_owned());
            let text = if there {
                // There, but not the folder approved: a drive attached again (macOS numbers a
                // volume in the order drives are attached), or another folder put at its path.
                format!("\"{gone}\" is there, but it is not the folder approved. It may be the same folder after the drive was attached again, or another one")
            } else {
                format!("Nothing can be removed while the approved folder \"{gone}\" cannot be reached; forget it if it is gone for good")
            };
            (text, true, kept)
        }
        _ => (text, warn, buttons),
    };
    // What the last operation did, or why an answer was refused, until the next answer.
    match &view.note {
        Some(note) => (note.clone(), true, buttons),
        None => (text, warn, buttons),
    }
}

/// The buttons of the storage's line, right-aligned in `r`.
fn storage_buttons(r: R, count: usize) -> Vec<R> {
    (0..count).map(|i| (r.0 + r.2 - (count - i) as f32 * 104.0, r.1 + 2.0, 100.0, r.3 - 4.0)).collect()
}

fn tool_signature(layout: &Layout, cx: &Ctx) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x100000001b3);
    };
    for tool in &layout.tools {
        mix(stem_of_tool(tool, cx) as u64);
        mix(usize::from(tool_on(tool, cx)) as u64);
    }
    h
}

impl Stems {
    fn tool(&self) -> &'static Tool {
        &self.layout.tools[self.tool.min(self.layout.tools.len() - 1)]
    }

    fn view(&self) -> &'static View {
        let tool = self.tool();
        &tool.views[self.view.min(tool.views.len() - 1)]
    }

    fn view_tabs(&self, tool: &Tool, cx: &Ctx) -> Vec<Tab> {
        let mut tabs = Vec::new();
        if tool.bands > 0 {
            if let Some(v) = tool.global_view() {
                let r = (self.geo(cx).selector().0, self.geo(cx).selector().1, 58.0, 18.0);
                tabs.push(Tab { rect: r, view: v, label: if tool.sections { "MASTER".into() } else { "GLOBAL".into() }, selected: self.view == v });
            }
            for b in 0..tool.bands {
                let Some(v) = tool.band_view(b) else { continue };
                let x = self.geo(cx).selector().0 + 60.0 + b as f32 * 52.0;
                let r = (x, self.geo(cx).selector().1, 50.0, 18.0);
                tabs.push(Tab { rect: r, view: v, label: format!("B{}", b + 1), selected: self.view().band == Some(b) });
            }
        } else if tool.views.len() > 1 {
            for (i, v) in tool.views.iter().enumerate() {
                let x = self.geo(cx).selector().0 + i as f32 * 42.0;
                let r = (x, self.geo(cx).selector().1 + 10.0, 38.0, 18.0);
                tabs.push(Tab { rect: r, view: i, label: v.title.clone(), selected: self.view == i });
            }
        }
        tabs
    }

    fn section_tabs(&self, tool: &Tool, cx: &Ctx) -> Vec<Tab> {
        if !tool.sections || tool.bands == 0 {
            return Vec::new();
        }
        let band = self.view().band.unwrap_or(0);
        let y = self.geo(cx).selector().1 + 20.0;
        let mut tabs = Vec::new();
        for (sec, label) in SECTION_LABELS.iter().enumerate() {
            let Some(v) = tool.view_for(band, sec) else { continue };
            let x = self.geo(cx).selector().0 + 60.0 + sec as f32 * 86.0;
            let r = (x, y, 82.0, 18.0);
            tabs.push(Tab { rect: r, view: v, label: label.to_string(), selected: self.view == v });
        }
        tabs
    }

    fn geo(&self, cx: &Ctx) -> Geo {
        Geo::new(cx)
    }

    /// The stem models' screen, while there is no model to use or the user has opened it.
    fn screen(&self) -> Option<&Shown> {
        self.model.as_ref().filter(|m| m.covers())
    }

    /// The header's button to that screen, while the page shows.
    fn header(&self) -> Option<&Shown> {
        self.model.as_ref().filter(|m| !m.covers())
    }

    fn control_cells(&self, cx: &Ctx) -> Vec<Cell> {
        let tool = self.tool();
        let view = self.view();
        let mut cells = Vec::new();
        let mut slot = 0usize;
        let mut header = Vec::new();
        let at = |slot: usize| 120.0 + slot as f32 * 96.0;
        if let Some(on) = tool.on {
            header.push(Cell::pill(cx.p(on), &tool.name, (at(slot), 650.0, 70.0, 22.0)).tip("The tool is in this stem's chain"));
            slot += 1;
        }
        if let Some(stem) = tool.stem {
            header.push(Cell::dropdown(cx.p(stem), "STEM", (at(slot), 650.0, 80.0, 24.0)).tip("The stem this tool works on"));
            slot += 1;
        }
        if let Some(ext) = tool.ext {
            header.push(Cell::dropdown(cx.p(ext), "KEY", (at(slot), 650.0, 80.0, 24.0)).tip("What the tool's detector listens to when its Key Source is External"));
            slot += 1;
        }
        let header_len = slot;
        let own = if cx.more {
            let cap = 20 - header_len;
            view.params.get(cap..).unwrap_or(&[])
        } else {
            let cap = 20 - header_len;
            view.params.get(..cap).unwrap_or(&view.params)
        };
        for cell in header {
            cells.push(cell);
        }
        slot = header_len;
        for &(local, ref label) in own {
            let host = cx.p(local);
            let info = &INFO.params[host];
            let col = slot % 10;
            let row = slot / 10;
            let x = 120.0 + col as f32 * 96.0;
            let y = if row == 0 { 650.0 } else { 710.0 };
            let cell = match info.unit {
                Unit::Toggle => Cell::pill(host, label, (x, y + 19.0, 70.0, 22.0)),
                Unit::Choice => Cell::dropdown(host, label, (x, y + 20.0, 70.0, 24.0)),
                _ => Cell::knob(Size::Mini, host, label, x, y),
            };
            let cell = if let Some(f) = choice_format(&tool.prefix, info.id) {
                cell.format(f)
            } else if info.id.starts_with("stems.voxCompRatio") {
                cell.format(ratio_text)
            } else {
                cell
            };
            cells.push(cell);
            slot += 1;
            if slot >= 20 {
                break;
            }
        }
        cells
    }
}

impl Page for Stems {
    fn tall(&self) -> bool {
        true
    }

    fn has_more(&self) -> bool {
        self.screen().is_none()
    }

    fn cells(&self, cx: &Ctx) -> Vec<Cell> {
        let mut cells = Vec::new();
        let geo = self.geo(cx);
        let strips = geo.strips();
        for (s, strip) in strips.iter().enumerate().filter(|_| self.screen().is_none()) {
            let stem = &self.layout.stems[s];
            let (size, x, y) = geo.level(*strip);
            cells.push(Cell::knob(size, cx.p(stem.level), "LEVEL", x, y).tip("Stem level after its tools"));
            cells.push(Cell::pill(cx.p(stem.solo), "S", geo.solo(*strip)).tip("Solo: only soloed stems are heard"));
            cells.push(Cell::pill(cx.p(stem.mute), "M", geo.mute(*strip)).tip("Mute: this stem leaves the sum; the residual stays"));
        }
        if self.screen().is_none() || geo.tall {
            cells.extend(self.control_cells(cx));
        }
        cells
    }

    fn paint_static(&self, s: &mut Scene, cx: &Ctx) {
        let t = cx.t;
        let geo = self.geo(cx);
        kit::inset(s, t, geo.status(), 4.0);
        if self.screen().is_some() {
            return;
        }
        for (i, strip) in geo.strips().iter().enumerate() {
            kit::inset(s, t, *strip, 5.0);
            s.text(Point::new(strip.0 + 10.0, strip.1 + 14.0), STEM_LABELS[i], t.text, 9.0, false);
        }
        kit::inset(s, t, geo.selector(), 4.0);
    }

    fn paint(&self, s: &mut Scene, cx: &Ctx, live: &Live) {
        let t = cx.t;
        let geo = self.geo(cx);
        let status = self.status;
        let (line, bad) = status_text(status);
        s.text(Point::new(geo.picture.0 + 8.0, geo.picture.1 + 16.0), line, if bad { t.over } else if status.state == STATE_READY as i32 { t.ok } else { t.dim }, 9.0, false);
        if let Some(view) = live.storage {
            let r = geo.storage();
            let (text, warn, buttons) = storage_line(view);
            s.text(Point::new(r.0, r.1 + 14.0), text, if warn { t.over } else { t.dim }, 9.0, false);
            for (b, (label, _)) in storage_buttons(r, buttons.len()).into_iter().zip(&buttons) {
                kit::button(s, t, b, label, false);
            }
        }
        if status.state == STATE_ANALYSING as i32 {
            let r = (geo.picture.0 + 250.0, geo.picture.1 + 8.0, 140.0, 9.0);
            s.fill_round(Rect::new(r.0, r.1, r.2, r.3), 3.0, t.inset, t.inset, true);
            let w = (r.2 * (status.progress.clamp(0, 100) as f32 / 100.0)).max(1.0);
            s.fill_round(Rect::new(r.0, r.1, w, r.3), 3.0, t.accent, t.accent, true);
        }

        if let Some(m) = self.screen() {
            first_run::paint(s, t, geo.screen(), m);
        }
        if let Some(m) = self.header() {
            first_run::paint_header(s, t, geo.header(), m);
        }

        // Tools under the stems they are on.
        for (stem, strip) in geo.strips().iter().enumerate().filter(|_| self.screen().is_none()) {
            let count = self.layout.tools.iter().filter(|t| stem_of_tool(t, cx) == stem).count();
            s.text(Point::new(strip.0 + 72.0, strip.1 + 14.0), format!("{count} TOOL{}", if count == 1 { "" } else { "S" }), t.dim, 8.5, false);
            let rects = geo.chips(*strip);
            let mut n = 0;
            for (i, tool) in self.layout.tools.iter().enumerate() {
                if stem_of_tool(tool, cx) != stem {
                    continue;
                }
                let Some(r) = rects.get(n) else { break };
                n += 1;
                let selected = i == self.tool;
                let on = tool_on(tool, cx) || tool.on.is_none();
                let fill = if selected { t.accent.with_alpha(0.22) } else { t.inset };
                s.fill_round(kit::rect(*r), 3.0, fill, fill, true);
                s.stroke_round(kit::rect(*r), 3.0, if selected { t.accent } else { t.border }, 1.0);
                s.fill_ellipse_solid(Scene::ellipse_at(Point::new(r.0 + 5.0, r.1 + r.3 * 0.5), 2.2), if on { t.ok } else { t.seg_off });
                s.text(Point::new(r.0 + 10.0, r.1 + r.3 * 0.5), &tool.name, if selected || on { t.text } else { t.dim }, 8.0, false);
            }
            let cols = if geo.tall { 6 } else { 5 };
            let rows = n.div_ceil(cols);
            let hint_y = strip.1 + strip.3 - 8.0;
            if n == 0 {
                if let Some(r) = rects.first() {
                    s.text(Point::new(r.0, r.1 + r.3 * 0.5), "NO TOOLS ON THIS STEM", t.dim, 8.0, false);
                    s.text(Point::new(r.0, r.1 + r.3 * 0.5 + 14.0), "MOVE ONE HERE WITH ITS STEM CHOICE", t.dim, 8.0, false);
                }
            } else if rows < 3 {
                s.text(Point::new(strip.0 + 8.0, hint_y), "CLICK A TOOL CHIP TO SELECT IT", t.dim, 8.0, false);
            }
            let (s_rect, m_rect) = (geo.solo(*strip), geo.mute(*strip));
            s.line(Point::new(s_rect.0 + 2.0, s_rect.1 + s_rect.3 + 2.0), Point::new(s_rect.0 + s_rect.2 - 2.0, s_rect.1 + s_rect.3 + 2.0), if cx.on(self.layout.stems[stem].solo) { t.warm } else { t.border }, 2.0);
            s.line(Point::new(m_rect.0 + 2.0, m_rect.1 + m_rect.3 + 2.0), Point::new(m_rect.0 + m_rect.2 - 2.0, m_rect.1 + m_rect.3 + 2.0), if cx.on(self.layout.stems[stem].mute) { t.hot } else { t.border }, 2.0);
            s.line(Point::new(s_rect.0 - 4.0, s_rect.1 + 2.0), Point::new(s_rect.0 - 4.0, s_rect.1 + s_rect.3 - 2.0), t.warm, 2.0);
            s.line(Point::new(m_rect.0 - 4.0, m_rect.1 + 2.0), Point::new(m_rect.0 - 4.0, m_rect.1 + m_rect.3 - 2.0), t.hot, 2.0);
            let light = Point::new(strip.0 + strip.2 - 14.0, strip.1 + 13.0);
            s.fill_ellipse_solid(Scene::ellipse_at(light, 4.0), if status.active { t.ok } else { t.seg_off });
        }

        // Selected tool's band / section / page tabs.
        let tool = self.tool();
        let tabs: Vec<Tab> = if self.screen().is_some() { Vec::new() } else { self.view_tabs(tool, cx).into_iter().chain(self.section_tabs(tool, cx)).collect() };
        for tab in &tabs {
            let selected = tab.selected;
            let fill = if selected { t.accent } else { t.inset };
            s.fill_round(kit::rect(tab.rect), 3.0, fill, fill, true);
            s.stroke_round(kit::rect(tab.rect), 3.0, if selected { t.accent } else { t.border }, 1.0);
            s.text(kit::rect(tab.rect).center(), &tab.label, if selected { t.on_accent } else { t.text }, 8.5, true);
        }
        if tabs.is_empty() && self.screen().is_none() {
            let sel = geo.selector();
            s.text(Point::new(sel.0 + 8.0, sel.1 + 20.0), "NO BAND OR PAGE CHOICE FOR THIS TOOL", t.dim, 8.5, false);
        }

        if self.screen().is_some() && !geo.tall {
            return;
        }
        // Control-zone labels the shell does not paint: the tool and view, and dropdown labels.
        s.text(Point::new(geo.control.0 + 8.0, geo.control.1 + 10.0), format!("{} · {}", tool.name, self.view().title), t.dim, 8.5, false);
        let cap = 20 - tool.header_len();
        if cx.more && self.view().params.len() <= cap {
            s.text(Point::new(geo.control.0 + 8.0, geo.control.1 + 84.0), "NO MORE CONTROLS FOR THIS TOOL", t.dim, 9.0, false);
        } else if cx.more && self.control_cells(cx).len() < 12 {
            s.text(Point::new(geo.control.0 + 8.0, geo.control.1 + 84.0), "THE REST OF THIS TOOL'S CONTROLS · MORE GOES BACK", t.dim, 9.0, false);
        }
        for cell in self.control_cells(cx) {
            if cell.rect.1 < geo.control.1 {
                continue;
            }
            if matches!(cell.kind, CellKind::Dropdown) {
                s.text(Point::new(cell.rect.0 + cell.rect.2 * 0.5, cell.rect.1 - 6.0), &cell.label, t.dim, 8.5, true);
            }
        }
    }

    fn paint_rects(&self, cx: &Ctx) -> Vec<R> {
        let geo = self.geo(cx);
        vec![cx.zones.picture, cx.zones.control, geo.header(), geo.screen()]
    }

    fn warning(&self, _cx: &Ctx) -> bool {
        self.status.state != STATE_READY as i32
    }

    fn tick(&mut self, cx: &Ctx, live: &Live) -> bool {
        let status = Status::read(live);
        // Once for each failure of the module to use the model the installer holds as installed.
        let unusable = status.state == STATE_ERROR as i32 && status.error == ERROR_MODEL_UNUSABLE as i32;
        if !unusable {
            self.checked = false;
        } else if !self.checked && live.model.is_some_and(|m| m.models.iter().any(|m| m.state == ModelState::Installed)) {
            (self.check, self.checked) = (true, true);
        }
        let sig = tool_signature(self.layout, cx);
        let storage = live.storage.cloned();
        let model = live.model.cloned();
        if status != self.status || sig != self.sig || storage != self.storage || model != self.model {
            let was = self.screen().is_some();
            self.status = status;
            self.sig = sig;
            self.storage = storage;
            self.model = model;
            self.rebuild |= was != self.screen().is_some();
            true
        } else {
            false
        }
    }

    fn wants_rebuild(&mut self) -> bool {
        std::mem::take(&mut self.rebuild)
    }

    fn wants_model_check(&mut self) -> bool {
        std::mem::take(&mut self.check)
    }

    fn states(&self) -> usize {
        self.layout.total_states.max(1)
    }

    fn set_state(&mut self, i: usize) {
        for (tool, t) in self.layout.tools.iter().enumerate() {
            if i < t.state + t.views.len().max(1) {
                self.tool = tool;
                self.view = i.saturating_sub(t.state).min(t.views.len().saturating_sub(1));
                return;
            }
        }
        self.tool = 0;
        self.view = 0;
    }

    fn pointer(&mut self, ev: Pointer, cx: &Ctx, io: &mut Io) -> Response {
        let Pointer::Down { x, y, .. } = ev else { return Response::NONE };
        let geo = self.geo(cx);
        if let (Some(storage), Some(shown)) = (io.storage, self.storage.as_ref()) {
            let buttons = storage_line(shown).2;
            if let Some((_, (_, answer))) = storage_buttons(geo.storage(), buttons.len()).into_iter().zip(buttons).find(|(r, _)| kit::inside(*r, x, y)) {
                match answer {
                    Answer::ChooseFolder => *io.want_folder = true,
                    Answer::KeepHere => storage.keep_here(),
                    Answer::UseLoaded => storage.use_loaded(shown),
                    Answer::KeepOwn => storage.keep_own(),
                    Answer::Remove => storage.remove(shown),
                    Answer::CleanUp => storage.remove_unused(shown),
                    Answer::Approve => storage.approve_folder(shown),
                    Answer::Forget => storage.forget_folder(shown),
                    Answer::Reapprove => storage.reapprove_folder(shown),
                }
                return Response::NONE;
            }
        }
        if self.header().is_some() && kit::inside(first_run::header_button(geo.header()), x, y) {
            if let Some(screen) = io.model {
                screen.open();
            }
            return Response::NONE;
        }
        if let Some(m) = self.screen() {
            let r = geo.screen();
            let hit = first_run::hit(r, m, x, y);
            *io.want_file |= hit == Some(Hit::Button(Action::InstallFromFile));
            if let (Some(hit), Some(screen)) = (hit, io.model) {
                screen.clicked(hit, m.model());
            }
            if kit::inside(r, x, y) {
                return Response::NONE;
            }
        }
        for (stem, strip) in geo.strips().iter().enumerate() {
            for (n, r) in geo.chips(*strip).into_iter().enumerate() {
                if !kit::inside(r, x, y) {
                    continue;
                }
                let tools: Vec<usize> = self.layout.tools.iter().enumerate().filter_map(|(i, t)| (stem_of_tool(t, cx) == stem).then_some(i)).collect();
                if let Some(&tool) = tools.get(n) {
                    self.tool = tool;
                    self.view = 0;
                    return Response::REBUILD;
                }
            }
        }
        let tool = self.tool();
        for tab in self.view_tabs(tool, cx).into_iter().chain(self.section_tabs(tool, cx)) {
            if kit::inside(tab.rect, x, y) {
                self.view = tab.view;
                return Response::REBUILD;
            }
        }
        Response::NONE
    }

    fn tips(&self, cx: &Ctx) -> Vec<Tooltip> {
        let tip = |r: R, text: &str| Tooltip { rect: DamageRect::new(r.0, r.1, r.2, r.3), text: text.into() };
        let geo = self.geo(cx);
        let mut tips = vec![tip(geo.status(), "What the module is doing. Until the stems are ready the audio passes unchanged")];
        if self.header().is_some() {
            tips.push(tip(first_run::header_button(geo.header()), "The model that splits the song. Click to take another one"));
        }
        if self.screen().is_none() {
            tips.push(tip(geo.selector(), "Pick a band, a section or a page of the selected tool"));
            tips.extend(geo.strips().iter().zip(["Vocals", "Drums", "Bass", "Other"]).map(|(strip, name)| tip(*strip, name)));
        }
        tips
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_says_what_the_module_is_doing() {
        let s = |state: u32, error: u32, captured: i32, ready: i32, progress: i32| {
            status_text(Status { state: state as i32, error: error as i32, captured, ready, progress, active: false, missed: 0, kept: 0 }).0
        };
        assert!(s(STATE_CAPTURED, 0, 12, 0, 0).contains("12 s"));
        assert!(s(STATE_ANALYSING, 0, 12, 0, 42).contains("42%"));
        assert!(s(STATE_READY, 0, 12, 9, 100).contains("9 s"));
        assert!(s(STATE_EMPTY, 0, 0, 0, 0).contains("No audio"));
        assert!(s(STATE_ERROR, ERROR_NO_MODEL, 0, 0, 0).contains("audio passes unchanged"));
        assert!(s(STATE_ERROR, ERROR_ENGINE, 0, 0, 0).contains("Stem engine failed"));
        assert!(s(STATE_ERROR, ERROR_MODEL_UNUSABLE, 0, 0, 0).contains("cannot be opened or is damaged"));
        assert!(s(STATE_ERROR, ERROR_STEM_NAMES, 0, 0, 0).contains("four stems"));
        for text in [s(STATE_READY, 0, 1, 1, 100), s(STATE_ERROR, ERROR_NO_MODEL, 0, 0, 0)] {
            assert!(!text.contains('…'), "{text}");
            assert!(!text.contains("..."), "{text}");
        }
    }

    /// The storage's line asks where the stems go, and a click is the user's answer: the folder
    /// chooser, or "this computer"; a load that brings another place offers both places.
    #[test]
    fn the_storage_line_asks_and_takes_the_users_answer() {
        let module = stem_master::StemMaster::default();
        let storage = module.storage();
        let (text, warn, buttons) = storage_line(&storage.view());
        assert!(warn && text.contains("Where should"), "{text}");
        let values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let cx = test_ctx(&values);
        let host = openplugin::core::EditorHost::detached();
        let mut page = Stems::default();
        let mut click = |label: &str| {
            let view = storage.view();
            let line = storage_line(&view).2;
            let at = line.iter().position(|(l, _)| *l == label).unwrap_or_else(|| panic!("no {label} in {line:?}"));
            let r = storage_buttons(page.geo(&cx).storage(), line.len())[at];
            page.storage = Some(view.clone());
            let (mut vals, mut touched, mut want_folder, mut want_file) = (values.clone(), Vec::new(), false, false);
            let mut io = Io { host: &host, mods: openplugin::core::editor::Modifiers::NONE, values: &mut vals, touched: &mut touched, storage: Some(&storage), want_folder: &mut want_folder, model: None, want_file: &mut want_file };
            page.pointer(Pointer::Down { x: r.0 + 5.0, y: r.1 + 5.0, clicks: 1 }, &cx, &mut io);
            want_folder
        };
        assert_eq!(buttons.iter().map(|b| b.0).collect::<Vec<_>>(), ["Choose folder", "This computer"]);
        assert!(click("Choose folder"), "the folder chooser is asked for");
        assert_eq!(storage.view().answer, StoreAnswer::NotAsked, "nothing is answered before a folder is chosen");
        assert!(!click("This computer"));
        assert_eq!(storage.view().answer, StoreAnswer::KeepHere);
        assert!(storage_line(&storage.view()).0.contains("not permanent"));
        let mut gone = storage.view();
        (gone.answer, gone.folder, gone.folder_state) = (StoreAnswer::Folder, Some("/Volumes/Gone/Song Stems".into()), FolderState::Missing);
        let (text, warn, buttons) = storage_line(&gone);
        assert!(warn && text.contains("Song Stems") && buttons[0].0 == "Locate", "{text}");
        gone.loaded = Some(stem_master::Record::default());
        assert_eq!(storage_line(&gone).2.iter().map(|b| b.0).collect::<Vec<_>>(), ["Use loaded", "Keep these"]);
    }

    /// Review findings 10 and 12: the lines name the places, Remove says what it takes, a read-only
    /// folder offers no Remove, and the status tells stems that were not used or not kept.
    #[test]
    fn the_storage_line_names_the_places_and_what_remove_takes() {
        let labels = |line: (String, bool, Vec<(&'static str, Answer)>)| line.2.iter().map(|b| b.0).collect::<Vec<_>>();
        let mut view = stem_master::StemMaster::default().storage().view();
        (view.answer, view.folder, view.folder_state) = (StoreAnswer::Folder, Some("/Volumes/Music/Song Stems".into()), FolderState::Available);
        let (text, _, _) = storage_line(&view);
        assert!(text.contains("Song Stems") && text.contains("this session's"), "{text}");
        assert_eq!(labels(storage_line(&view)), ["Change", "Clean up", "Remove stems"]);
        view.folder_state = FolderState::ReadOnly;
        assert_eq!(labels(storage_line(&view)), ["Choose another", "This computer"]);
        view.answer = StoreAnswer::KeepHere;
        let (text, _, _) = storage_line(&view);
        assert!(text.contains("not permanent") && text.contains("this session's"), "{text}");
        view.loaded = Some(stem_master::Record { answer: StoreAnswer::Folder, identifier: None, folder: Some("/Volumes/Other/Old Stems".into()) });
        let (text, _, _) = storage_line(&view);
        assert!(text.contains("Old Stems") && text.contains("this computer"), "{text}");
        // An approved folder that cannot be reached: the line names it, and Remove and Clean up
        // give way to Forget folder.
        view.loaded = None;
        view.unreachable = vec!["/Volumes/Old Drive/Gone Stems".into()];
        for (answer, state, left) in [(StoreAnswer::KeepHere, FolderState::None, vec!["Choose folder", "Forget folder"]), (StoreAnswer::Folder, FolderState::Available, vec!["Change", "Forget folder"])] {
            (view.answer, view.folder_state) = (answer, state);
            let (text, warn, _) = storage_line(&view);
            assert!(warn && text.contains("\"Gone Stems\"") && text.contains("cannot be reached"), "{text}");
            assert_eq!(labels(storage_line(&view)), left);
        }
        // Another folder at the approved path (the drive attached again, or another folder): the
        // line says it is there, and offers Approve again beside Forget folder.
        view.changed = view.unreachable.iter().map(|path| (path.clone(), "m:0".to_string())).collect();
        let (text, warn, _) = storage_line(&view);
        assert!(warn && text.contains("\"Gone Stems\" is there, but it is not the folder approved") && !text.contains("cannot be reached"), "{text}");
        assert_eq!(labels(storage_line(&view)), ["Change", "Approve again", "Forget folder"]);
        view.changed.clear();
        // A changed path behind a missing one: the changed one is named first (Approve again
        // settles it at no cost); the missing one is named once it is settled.
        view.unreachable = vec!["/Volumes/Old Drive/Gone Stems".into(), "/Volumes/Music/Moved Stems".into()];
        view.changed = vec![("/Volumes/Music/Moved Stems".into(), "m:0".into())];
        let (text, _, _) = storage_line(&view);
        assert!(text.contains("\"Moved Stems\" is there"), "{text}");
        assert_eq!(labels(storage_line(&view)), ["Change", "Approve again", "Forget folder"]);
        assert_eq!(view.named_folder(), Some(&"/Volumes/Music/Moved Stems".into()));
        view.unreachable = vec!["/Volumes/Old Drive/Gone Stems".into()];
        view.changed.clear();
        view.folder_state = FolderState::Missing;
        assert_eq!(labels(storage_line(&view)), ["Locate", "This computer"], "no Remove offered: nothing to replace");
        view.unreachable.clear();
        let status = |missed: i32, kept: u32| status_text(Status { state: STATE_READY as i32, error: 0, captured: 10, ready: 10, progress: 100, active: true, missed, kept: kept as i32 });
        assert!(status(12, stem_master::KEPT_ON_DISK).0.contains("12 s played without the stems that are on disk") && status(12, stem_master::KEPT_ON_DISK).1);
        assert!(status(0, KEPT_FAILED).0.contains("not kept on disk") && status(0, KEPT_FAILED).1);
        assert!(!status(0, stem_master::KEPT_ON_DISK).1);
    }

    /// What the page is shown of the models: all three in `state`, `used` in use.
    fn models(state: ModelState, used: Option<usize>) -> Shown {
        let facts = first_run::Facts { size: 1, address: "https://models.invalid/m.onnx".into(), host: "models.invalid".into(), folder: "/models".into(), can_download: true, started: None, accepted: true, picked: false };
        Shown { models: vec![crate::model_screen::Look { state, facts }; 3], used, open: false, page: None, session: false }
    }

    /// The models' screen: while there is no model it covers the stems and their controls go (the
    /// shell builds them again), on the low page the tool's too; its buttons are the user's,
    /// Install from file asks for the file chooser. An opening check and a model in use leave the
    /// page as it is, with the way back to the choice in its header.
    #[test]
    fn without_a_model_the_models_screen_covers_the_page() {
        use crate::model_screen::{tests as models_tests, ModelScreen};
        let _env = models_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = models_tests::folder("page");
        let installers = ModelScreen::default();
        models_tests::settled(&installers);
        let values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let hist = std::collections::VecDeque::new();
        let host = openplugin::core::EditorHost::detached();
        for tall in [false, true] {
            let cx = Ctx { zones: crate::ui::page::Zones::new(tall), ..test_ctx(&values) };
            let mut page = Stems::default();
            let tick = |page: &mut Stems, shown: &Shown| {
                let live = Live { view: &[], gr: 0.0, gr_hist: &hist, hist_rate: 30.0, audio: None, key: (false, -120.0), latency: 0, sample_rate: 48_000.0, dt: 1.0 / 30.0, storage: None, model: Some(shown) };
                page.tick(&cx, &live);
                page.wants_rebuild()
            };
            // Whether the click asked for the file chooser.
            let click = |page: &mut Stems, r: R| {
                let (mut vals, mut touched, mut want_folder, mut want_file) = (values.clone(), Vec::new(), false, false);
                let mut io = Io { host: &host, mods: openplugin::core::editor::Modifiers::NONE, values: &mut vals, touched: &mut touched, storage: None, want_folder: &mut want_folder, model: Some(&installers), want_file: &mut want_file };
                page.pointer(Pointer::Down { x: r.0 + 5.0, y: r.1 + 5.0, clicks: 1 }, &cx, &mut io);
                want_file
            };
            let asked = |open: bool| {
                models_tests::wait(&installers, Some(0), "the screen follows the click", |shown| shown.open == open);
            };
            let (plain, tool) = (page.cells(&cx).len(), page.control_cells(&cx).len());
            assert!(!tick(&mut page, &models(ModelState::Checking, None)), "the opening check shows nothing");
            assert_eq!(page.cells(&cx).len(), plain);
            assert!(tick(&mut page, &models(ModelState::NoModel, None)), "the screen comes: the controls are built again");
            assert_eq!(page.cells(&cx).len(), if tall { tool } else { 0 }, "the stems' level, solo and mute go under the screen");
            let screen = page.geo(&cx).screen();
            assert!(page.paint_rects(&cx).contains(&screen), "the screen is repainted");
            assert!(!click(&mut page, first_run::cards(screen, 3)[1].1));
            asked(true);
            let mut open = models(ModelState::NoModel, None);
            (open.open, open.page) = (true, Some(1));
            tick(&mut page, &open);
            let buttons = first_run::buttons(ModelState::NoModel, &open.models[1].facts);
            let at = buttons.iter().position(|b| b.1 == Action::InstallFromFile).unwrap();
            assert!(click(&mut page, first_run::layout(screen, buttons.len()).buttons[at]), "Install from file asks for the file chooser");
            assert!(tick(&mut page, &models(ModelState::Installed, Some(1))), "installed: the screen goes");
            assert_eq!(page.cells(&cx).len(), plain);
            assert!(!tick(&mut page, &models(ModelState::InPlace, Some(1))), "in place: the stems stay");
            installers.clicked(Hit::Close, None);
            asked(false);
            let header = page.geo(&cx).header();
            assert!(page.paint_rects(&cx).contains(&header), "the model in use is repainted");
            assert!(!click(&mut page, first_run::header_button(header)));
            asked(true);
            installers.clicked(Hit::Close, None);
        }
        drop(installers);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The installed model fails in the module (damaged or removed since): the installer is asked
    /// to check it once, so the screen can say so and offer to install it again.
    #[test]
    fn a_model_the_module_cannot_use_is_checked_again_once() {
        let values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let cx = test_ctx(&values);
        let hist = std::collections::VecDeque::new();
        let mut page = Stems::default();
        let mut view = vec![0.0; stem_master::VIEW_LEN];
        let mut tick = |page: &mut Stems, state: ModelState, error: u32| {
            view[VIEW_STATE] = (if error == 0 { STATE_READY } else { STATE_ERROR }) as f32;
            view[VIEW_ERROR] = error as f32;
            let shown = models(state, Some(0));
            let live = Live { view: &view, gr: 0.0, gr_hist: &hist, hist_rate: 30.0, audio: None, key: (false, -120.0), latency: 0, sample_rate: 48_000.0, dt: 1.0 / 30.0, storage: None, model: Some(&shown) };
            page.tick(&cx, &live);
            page.wants_model_check()
        };
        assert!(!tick(&mut page, ModelState::Installed, 0));
        assert!(!tick(&mut page, ModelState::Installed, ERROR_NO_MODEL), "not yet found is not a failure");
        assert!(tick(&mut page, ModelState::Installed, ERROR_MODEL_UNUSABLE), "the installed model fails: checked again");
        assert!(!tick(&mut page, ModelState::Installed, ERROR_MODEL_UNUSABLE), "once for the failure");
        assert!(!tick(&mut page, ModelState::InPlace, ERROR_MODEL_UNUSABLE), "not an installed model");
        assert!(!tick(&mut page, ModelState::Installed, 0));
        assert!(tick(&mut page, ModelState::Installed, ERROR_MODEL_UNUSABLE), "a new failure: checked again");
    }

    fn test_ctx(values: &[f32]) -> Ctx<'_> {
        use crate::ui::page::Zones;
        use crate::ui::theme::{theme, ThemeId};
        Ctx { t: theme(ThemeId::Light), values, slot: None, base: 0, count: LAYOUT.count, zones: Zones::new(false), more: false, sample_rate: 48_000.0, key_present: false }
    }

    #[test]
    fn section_and_tool_switches_read_differently() {
        let values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let cx = test_ctx(&values);
        let mb = LAYOUT.tools.iter().position(|t| t.prefix == "mband").expect("multiband");
        for (section, expected) in SECTION_LABELS.iter().enumerate().take(4) {
            let view = LAYOUT.tools[mb].views.iter().position(|v| v.section == Some(section)).expect("a section view");
            let page = Stems { tool: mb, view, ..Stems::default() };
            let cells = page.control_cells(&cx);
            assert_eq!(cells[0].label, "MB", "the whole tool's switch names the tool");
            assert!(cells.iter().any(|c| c.label == *expected), "the {expected} switch names its section");
            assert!(cells.iter().all(|c| c.label != "ON"), "two switches must not both read ON");
        }
    }

    #[test]
    fn no_two_switches_on_one_view_both_read_on() {
        let values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let cx = test_ctx(&values);
        for (index, tool) in LAYOUT.tools.iter().enumerate() {
            for view in 0..tool.views.len() {
                let page = Stems { tool: index, view, ..Stems::default() };
                let cells = page.control_cells(&cx);
                let labels: Vec<&str> = cells.iter().map(|c| c.label.as_str()).collect();
                assert!(!labels.iter().any(|l| l.eq_ignore_ascii_case("ON")), "tool={} view={view}: {labels:?}", tool.prefix);
            }
        }
    }

    #[test]
    fn the_vocal_send_is_a_tool_on_the_vocal_strip() {
        let values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let cx = test_ctx(&values);
        let verb = LAYOUT.tools.iter().position(|t| t.prefix == "voxVerb").expect("the vocal send");
        let tool = &LAYOUT.tools[verb];
        assert_eq!(tool.name, "VVerb");
        assert_eq!(tool.fixed_stem, 0, "vocals");
        assert_eq!(tool.own.len(), 6);
        let page = Stems { tool: verb, view: 0, ..Stems::default() };
        let cells = page.control_cells(&cx);
        assert_eq!(cells[0].label, "VVerb");
        let labels: Vec<&str> = cells.iter().map(|c| c.label.as_str()).collect();
        for label in ["Send", "Pre-Dly", "Type", "Time", "HF Damp", "Width"] {
            assert!(labels.contains(&label), "missing {label}: {labels:?}");
        }
    }

    #[test]
    fn the_layout_follows_the_parameter_table() {
        assert!(LAYOUT.count > 0);
        assert!(LAYOUT.tools.iter().any(|t| t.prefix == "mband" && t.sections && t.bands == 6));
        assert!(LAYOUT.tools.iter().any(|t| t.prefix == "deq" && t.bands == 8));
        assert!(LAYOUT.tools.iter().any(|t| t.prefix == "peq" && t.bands == 8));
        assert!(LAYOUT.key_sources.len() >= 2);
        assert!(LAYOUT.total_states >= LAYOUT.tools.len());
        // Every parameter of the module is either a stem control or belongs to one tool/view.
        let mut seen = vec![false; LAYOUT.count];
        for stem in &LAYOUT.stems {
            seen[stem.level] = true;
            seen[stem.solo] = true;
            seen[stem.mute] = true;
        }
        for tool in &LAYOUT.tools {
            for local in tool.on.into_iter().chain(tool.stem).chain(tool.ext).chain(tool.own.iter().copied()) {
                seen[local] = true;
            }
        }
        assert!(seen.iter().all(|v| *v), "parameters outside the page's views");
    }
}
