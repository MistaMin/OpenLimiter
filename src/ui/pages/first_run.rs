//! The stem models' screen: first the choice between them, then the chosen one's page: what it says
//! and offers in each state of its installer, the terms with their tick, and where each part goes.
//! Shown over the Stem Mastering page while there is no model, and when the user asks for it
//! (`model_screen` holds the installers).

use goodlookindri_shell::text::width;
use openplugin::dri::goodlookindri::color::Color;
use openplugin::dri::goodlookindri::scene::{Point, Rect, Scene};

use crate::model_screen::{Look, Shown};
use crate::ui::kit;
use crate::ui::raster::R;
use crate::ui::theme::Theme;

/// What the choice says of a model.
pub struct About {
    pub quality: &'static str,
    pub name: &'static str,
    /// The average of the four stems on the MUSDB18-HQ test songs, as its paper gives it.
    pub separation: &'static str,
    /// For a four-minute song on the Mac of `MEASURED`, and the memory the separation takes at most.
    pub time: &'static str,
    pub memory: &'static str,
    /// What it may be used for.
    pub purpose: &'static str,
    /// What its page says first, in the warning colour.
    pub warning: &'static str,
    pub terms: &'static str,
}

/// In the order of `model_install::MODELS`.
pub const ABOUT: [About; 3] = [
    About {
        quality: "Good Quality",
        name: "Spleeter",
        separation: "5.9 dB",
        time: "24 s",
        memory: "0.6 GB",
        purpose: "Any work, paid work too (MIT licence).",
        warning: "",
        terms: TERMS,
    },
    About {
        quality: "Best Quality",
        name: "SCNet",
        separation: "9.0 dB",
        time: "44 s",
        memory: "0.7 GB",
        purpose: "MIT licence, but it learned from songs that are mostly for non-commercial use: see its terms.",
        warning: "",
        terms: SCNET_TERMS,
    },
    About {
        quality: "Best Quality",
        name: "Demucs",
        separation: "8.8 dB",
        time: "86 s",
        memory: "1.8 GB",
        purpose: "Scientific purposes only:\nnot for releases, not for paid work.",
        warning: "Warning: this model is for scientific purposes only. Do not use it for releases or for paid work.",
        terms: DEMUCS_TERMS,
    },
];

const MINIMUM: &str = "Minimum: a processor with 4 cores and 8 GB of memory. No graphics card is needed.";
const MEASURED: &str = "Time and memory: a four-minute song on a Mac with an M1 Max (10 cores, 32 GB). Other computers may take longer. Separation: as the papers of SCNet and Demucs give it; more is better.";
const AFTER_A_SWITCH: &str = "After a switch the stems you have stay as they are; the model in use makes the new ones.";
const THIS_SESSION: &str = "The models folder cannot be written: the model in use is used for this session only.";

/// What the user accepts before a download: the model's licence, word for word with its
/// copyright line, and the paper it comes from.
pub const TERMS: &str = "The stem model is the 4-stem separation model of Spleeter 1.4.0, in ONNX form, under the licence below.
Attribution: \"Spleeter: a fast and efficient music source separation tool with pre-trained models\",
Journal of Open Source Software 5(50), 2154, 2020. https://doi.org/10.21105/joss.02154

MIT License

Copyright (c) 2019-present, Deezer SA.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.";

/// SCNet's: what its author says of the trained model, the songs it learned from, then its licence
/// word for word.
pub const SCNET_TERMS: &str = "The stem model is SCNet by Weinan Tong and others, in ONNX form, under the licence below. Its author
confirmed that the licence covers the trained model, and that it may be passed on, also as ONNX
(github.com/starrytong/SCNet, issue 35).

It learned from the MUSDB18 songs: most of them are licensed for non-commercial use only, and the
makers of that collection give no clearance for commercial use of a model.

Attribution: \"SCNet: Sparse Compression Network for Music Source Separation\", 2024.
https://arxiv.org/abs/2401.13276

MIT License

Copyright (c) 2024 starrytong

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.";

/// Demucs': nobody licenses its weights, so it has its author's words instead of a licence.
pub const DEMUCS_TERMS: &str = "The stem model is Demucs (htdemucs) by Simon Rouard, Francisco Massa and Alexandre Défossez. It comes from its maker's server, not from OpenGrid. We facilitate, but do not provide or license the files.

Its author: \"The model weights are not covered by the MIT license, and are provided only for scientific purposes.\" (github.com/facebookresearch/demucs, issue 327)

It learned from the MUSDB18 songs: most of them are licensed for non-commercial use only, and the makers of that collection give no clearance for commercial use of a model.

Attribution: \"Hybrid Transformers for Music Source Separation\", 2023. https://arxiv.org/abs/2211.08553";

/// The installer's state and why an install failed: the install crate's own.
pub use model_install::{Failure, State};

/// What a button asks of the installer. Try again, Resume and Install again are a download.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Download,
    InstallFromFile,
    Cancel,
}

/// What a click on the screen hit. Choose and Use name a model of the choice, Tick and Button are
/// the open page's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Choose(usize),
    Use(usize),
    Back,
    Close,
    Tick,
    Button(Action),
}

/// Which of the two buttons started the install the state is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Download,
    File,
}

/// What the texts need besides the state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The model's size in bytes.
    pub size: u64,
    /// The download address in full.
    pub address: String,
    /// Its host, for "Could not reach".
    pub host: String,
    /// The models folder, as shown.
    pub folder: String,
    /// The system can download (macOS, Windows); else only Install from file (Linux).
    pub can_download: bool,
    /// The button that started the install in progress or last failed, `None` at the opening check.
    pub started: Option<Start>,
    /// The user ticked "I accept these terms" (once per user and model).
    pub accepted: bool,
    /// The file picked on another model's page is this one, whose terms come first.
    pub picked: bool,
}

/// Whole megabytes, as the texts count them.
pub fn mb(bytes: u64) -> u64 {
    (bytes + 500_000) / 1_000_000
}

/// What the screen says.
pub fn words(state: State, f: &Facts) -> String {
    let of = |done: u64, total: u64| format!("{} of {} MB", mb(done), mb(total));
    match state {
        State::Checking => "Checking the file…".into(),
        State::NoModel if f.picked => "The picked file is this model. Accept its terms below, then pick the file again.".into(),
        State::NoModel if f.can_download => format!("Downloaded once for every host and session, from {}. Accept the terms below, then download it or install it from a file.", f.address),
        State::NoModel => format!("Download it in a browser from {}. Accept the terms below, then use Install from file.", f.address),
        State::Downloading { done, total } => format!("Downloading the stem model: {}", of(done, total)),
        State::OtherInstalling { .. } => "Another OpenLimiter is downloading the model".into(),
        State::Installed => "Stem model installed".into(),
        State::InPlace => "The models folder cannot be written; the picked file is used where it is, for this session".into(),
        State::Failed(failure) => match failure {
            Failure::NoNetwork => format!("Could not reach {}. Check the connection, or download the file in a browser and use Install from file.", f.host),
            Failure::Server { status } => format!("The server did not give the model (error {status})."),
            Failure::Insecure => "The server sent the download elsewhere, to an address that is not secure; it was not followed.".into(),
            Failure::Redirects => "The server sent the download elsewhere too many times; it was not followed.".into(),
            Failure::NotTheModel if f.started == Some(Start::File) => "The picked file is not the expected model. Nothing was installed; the file was left where it was.".into(),
            Failure::NotTheModel => "The downloaded file is not the expected model (damaged or replaced); it was removed.".into(),
            Failure::DiskFull => format!("Not enough room: the model needs {} MB in {}.", mb(f.size), f.folder),
            Failure::NoPermission => format!("OpenLimiter may not write to {}.", f.folder),
            Failure::Sandbox => "This host does not let plug-ins download or write files. Install the model once from another host (all hosts share it), or use Install from file.".into(),
            Failure::Interrupted { done, total } => format!("The download stopped at {}.", of(done, total)),
            Failure::Damaged => "The stem model file is damaged.".into(),
            Failure::Other { code } => format!("The model could not be installed (error {code})."),
            Failure::NotPinned => "The model cannot be installed from this host. Install it from another host, or restart this one.".into(),
        },
    }
}

const FILE: (&str, Action) = ("Install from file…", Action::InstallFromFile);

/// The buttons, with whether each can be pressed now: what installs stays dimmed until the terms
/// are ticked.
pub fn buttons(state: State, f: &Facts) -> Vec<(&'static str, Action, bool)> {
    let again = ("Try again", Action::Download);
    let mut list: Vec<(&str, Action)> = match state {
        State::NoModel => vec![("Download", Action::Download), FILE],
        State::Downloading { .. } => vec![("Cancel", Action::Cancel)],
        State::Checking if f.started == Some(Start::File) => vec![("Cancel", Action::Cancel)],
        State::Checking | State::OtherInstalling { .. } | State::Installed | State::InPlace => vec![],
        State::Failed(failure) => match failure {
            Failure::NoNetwork => vec![again, FILE],
            Failure::NotTheModel if f.started == Some(Start::File) => vec![FILE],
            Failure::Server { .. } | Failure::Insecure | Failure::Redirects | Failure::NotTheModel | Failure::DiskFull | Failure::Other { .. } => vec![again],
            Failure::NoPermission | Failure::Sandbox | Failure::NotPinned => vec![FILE],
            Failure::Interrupted { .. } => vec![("Resume", Action::Download)],
            Failure::Damaged => vec![("Install again", Action::Download)],
        },
    };
    if !f.can_download {
        list.retain(|b| b.1 != Action::Download);
        if list.is_empty() && matches!(state, State::Failed(_)) {
            list.push(FILE);
        }
    }
    list.into_iter().map(|(label, action)| (label, action, action == Action::Cancel || f.accepted)).collect()
}

/// The terms and their tick are shown while an install can be started from this page.
pub fn shows_terms(state: State, f: &Facts) -> bool {
    buttons(state, f).iter().any(|b| b.1 != Action::Cancel)
}

const PAD: f32 = 14.0;
const GAP: f32 = 12.0;
const LINE: f32 = 12.0;
const BUTTON: (f32, f32) = (130.0, 26.0);

/// Breaks a text into lines no wider than `room`, at spaces; keeps its own line breaks.
pub fn wrap(text: &str, size: f32, room: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && width(&longer, size) > room {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = longer;
            }
        }
        lines.push(line);
    }
    lines
}

/// Lines from (x, y) down, `step` apart.
fn write(s: &mut Scene, (x, y): (f32, f32), lines: &[String], colour: Color, size: f32, step: f32) {
    for (i, line) in lines.iter().enumerate() {
        s.text(Point::new(x, y + i as f32 * step), line.as_str(), colour, size, false);
    }
}

fn inner(r: R) -> R {
    (r.0 + PAD, r.1 + PAD, r.2 - 2.0 * PAD, r.3 - 2.0 * PAD)
}

/// Back and Close: the top right corner.
fn corner(r: R) -> R {
    let r = inner(r);
    (r.0 + r.2 - 80.0, r.1 - 4.0, 80.0, 24.0)
}

const FOOT: f32 = 3.0 * LINE + 2.0;

/// The cards of the choice, side by side, and each one's button.
pub fn cards(r: R, n: usize) -> Vec<(R, R)> {
    let r = inner(r);
    let (top, w) = (r.1 + 46.0, (r.2 - (n - 1) as f32 * GAP) / n as f32);
    (0..n)
        .map(|i| {
            let card = (r.0 + i as f32 * (w + GAP), top, w, r.1 + r.3 - FOOT - 8.0 - top);
            (card, (card.0 + card.2 - GAP - 80.0, card.1 + card.3 - GAP - 24.0, 80.0, 24.0))
        })
        .collect()
}

/// What a card says of its model's state, whether that is bad, and what its button does.
fn on_card(i: usize, look: &Look, used: bool) -> (String, bool, Option<(&'static str, Hit)>) {
    let choose = Some(("Choose", Hit::Choose(i)));
    match look.state {
        State::Failed(Failure::Damaged) => ("The file is damaged".into(), true, choose),
        State::InPlace if used => ("In use, this session".into(), false, None),
        _ if used => ("In use".into(), false, None),
        State::Installed | State::InPlace => ("Installed".into(), false, Some(("Use", Hit::Use(i)))),
        State::Checking => ("Checking the file…".into(), false, look.facts.started.and(choose)),
        State::Downloading { done, total } => (format!("{} of {} MB", mb(done), mb(total)), false, choose),
        State::OtherInstalling { .. } => ("Another OpenLimiter downloads it".into(), false, choose),
        State::Failed(Failure::Interrupted { done, total }) => (format!("Stopped at {} of {} MB", mb(done), mb(total)), false, choose),
        State::NoModel | State::Failed(_) => ("Not installed".into(), false, choose),
    }
}

/// The screen, in `r`.
pub fn paint(s: &mut Scene, t: &Theme, r: R, shown: &Shown) {
    kit::panel(s, t, r);
    match shown.model() {
        Some(i) => paint_model(s, t, r, &ABOUT[i], &shown.models[i]),
        None => paint_choice(s, t, r, shown),
    }
}

fn paint_choice(s: &mut Scene, t: &Theme, r: R, shown: &Shown) {
    let area = inner(r);
    s.text(Point::new(area.0, area.1 + 6.0), "Choose the stem model", t.text, 13.0, false);
    if !shown.missing() {
        kit::button(s, t, corner(r), "Close", false);
    }
    let intro = "Stem Mastering splits the song into vocals, drums, bass and other with one of these models. Each is downloaded once for every host and session; you can install several and switch.";
    write(s, (area.0, area.1 + 25.0), &wrap(intro, 10.0, area.2), t.text, 10.0, LINE);
    for (i, ((card, button), look)) in cards(r, shown.models.len()).into_iter().zip(&shown.models).enumerate() {
        let (about, used) = (&ABOUT[i], shown.used == Some(i));
        kit::inset(s, t, card, 6.0);
        if used {
            s.stroke_round(kit::rect(card), 6.0, t.accent, 1.5);
        }
        let (x, right) = (card.0 + GAP, card.0 + card.2 - GAP);
        s.text(Point::new(x, card.1 + 17.0), about.quality, t.text, 13.0, false);
        kit::text_right(s, right, card.1 + 17.0, about.name, t.dim, 12.0);
        let size = format!("{} MB", mb(look.facts.size));
        for (row, (what, value)) in [("Separation", about.separation), ("Download", &size), ("Four-minute song", about.time), ("Memory", about.memory)].into_iter().enumerate() {
            let y = card.1 + 41.0 + row as f32 * 16.0;
            s.text(Point::new(x, y), what, t.dim, 11.0, false);
            kit::text_right(s, right, y, value, t.text, 11.0);
        }
        let colour = if about.warning.is_empty() { t.text } else { t.over };
        write(s, (x, card.1 + 112.0), &wrap(about.purpose, 11.0, card.2 - 2.0 * GAP), colour, 11.0, 14.0);
        let (state, bad, press) = on_card(i, look, used);
        s.text(Point::new(x, button.1 + 12.0), state, if bad { t.over } else if used { t.ok } else { t.dim }, 10.0, false);
        if let Some((label, _)) = press {
            kit::button(s, t, button, label, false);
        }
    }
    let y = area.1 + area.3 - FOOT + 6.0;
    s.text(Point::new(area.0, y), MINIMUM, t.text, 10.0, false);
    s.text(Point::new(area.0, y + LINE), MEASURED, t.dim, 9.0, false);
    let (last, colour) = if shown.session { (THIS_SESSION, t.over) } else { (AFTER_A_SWITCH, t.dim) };
    s.text(Point::new(area.0, y + 2.0 * LINE), last, colour, 9.0, false);
}

/// Where each part of a model's page goes in `r`.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub words: R,
    pub bar: R,
    pub terms: R,
    pub tick: R,
    pub buttons: Vec<R>,
}

pub fn layout(r: R, buttons: usize) -> Layout {
    let inner = inner(r);
    let words = (inner.0, inner.1 + 19.0, inner.2, 2.0 * LINE);
    let bar = (inner.0, words.1 + words.3 + 2.0, inner.2.min(360.0), 9.0);
    let foot = inner.1 + inner.3 - BUTTON.1;
    let tick = (inner.0, foot + (BUTTON.1 - 14.0) / 2.0, 14.0, 14.0);
    let terms_top = bar.1 + bar.3 + 5.0;
    let terms = (inner.0, terms_top, inner.2, foot - 8.0 - terms_top);
    let buttons = (0..buttons)
        .map(|i| {
            let x = inner.0 + inner.2 - (buttons - i) as f32 * (BUTTON.0 + 8.0) + 8.0;
            (x, foot, BUTTON.0, BUTTON.1)
        })
        .collect();
    Layout { words, bar, terms, tick, buttons }
}

/// The terms' size, line step and lines, in `room`: one column where they fit, else two as large as
/// fit, parted at the empty line that leaves the longer one shortest.
fn columns(terms: &str, room: (f32, f32)) -> (f32, f32, Vec<Vec<String>>) {
    let one = wrap(terms, 10.0, room.0);
    if one.len() as f32 * 13.0 <= room.1 {
        return (10.0, 13.0, vec![one]);
    }
    let two = |size: f32, step: f32| {
        let mut left = wrap(terms, size, (room.0 - GAP) / 2.0);
        let n = left.len();
        let at = (0..n).filter(|i| left[*i].is_empty()).min_by_key(|i| (*i).max(n - i)).unwrap_or(n);
        let right = left.split_off(at).into_iter().skip(1).collect();
        (size, step, vec![left, right])
    };
    let fits = |c: &(f32, f32, Vec<Vec<String>>)| c.2.iter().all(|lines| lines.len() as f32 * c.1 <= room.1);
    [(10.0, 12.0), (9.0, 11.0)].into_iter().map(|(size, step)| two(size, step)).find(fits).unwrap_or_else(|| two(8.0, 10.0))
}

fn paint_model(s: &mut Scene, t: &Theme, r: R, about: &About, look: &Look) {
    let (state, f) = (look.state, &look.facts);
    let list = buttons(state, f);
    let l = layout(r, list.len());
    s.text(Point::new(l.words.0, inner(r).1 + 6.0), format!("{} · {} · {} MB", about.quality, about.name, mb(f.size)), t.text, 13.0, false);
    kit::button(s, t, corner(r), "Back", false);
    let colour = if matches!(state, State::Failed(_)) || f.picked { t.over } else { t.text };
    write(s, (l.words.0, l.words.1 + 6.0), &wrap(&words(state, f), 10.0, l.words.2), colour, 10.0, LINE);
    let progress = match state {
        State::Downloading { done, total } | State::OtherInstalling { done, total } => Some((done, total)),
        _ => None,
    };
    if let Some((done, total)) = progress {
        s.fill_round(kit::rect(l.bar), 3.0, t.inset, t.inset, true);
        let w = (l.bar.2 * (done as f32 / total.max(1) as f32).clamp(0.0, 1.0)).max(1.0);
        s.fill_round(Rect::new(l.bar.0, l.bar.1, w, l.bar.3), 3.0, t.accent, t.accent, true);
    }
    if shows_terms(state, f) {
        kit::inset(s, t, l.terms, 4.0);
        let (x, mut y) = (l.terms.0 + 8.0, l.terms.1 + 12.0);
        if !about.warning.is_empty() {
            s.text(Point::new(x, y), about.warning, t.over, 12.0, false);
            y += 20.0;
        }
        let (size, step, parts) = columns(about.terms, terms_room(l.terms, about));
        for (i, lines) in parts.iter().enumerate() {
            write(s, (x + i as f32 * (l.terms.2 - 16.0 + GAP) / 2.0, y), lines, t.text, size, step);
        }
        kit::inset(s, t, l.tick, 3.0);
        if f.accepted {
            s.fill_round(Rect::new(l.tick.0 + 3.0, l.tick.1 + 3.0, l.tick.2 - 6.0, l.tick.3 - 6.0), 2.0, t.accent, t.accent, true);
        }
        s.text(Point::new(l.tick.0 + l.tick.2 + 8.0, l.tick.1 + 7.0), "I accept these terms", t.text, 10.0, false);
    }
    for ((label, _, enabled), b) in list.iter().zip(&l.buttons) {
        if *enabled {
            kit::button(s, t, *b, label, false);
        } else {
            kit::inset(s, t, *b, 6.0);
            s.text(kit::rect(*b).center(), *label, t.dim, 10.0, true);
        }
    }
}

/// The room for the terms in their box, under the model's warning.
fn terms_room(terms: R, about: &About) -> (f32, f32) {
    (terms.2 - 16.0, terms.3 - 12.0 - if about.warning.is_empty() { 0.0 } else { 20.0 })
}

/// The way back to the choice while the page is usable: the header slot `r` names the model in
/// use. A model used where it is, for this session, says so beside it.
pub fn paint_header(s: &mut Scene, t: &Theme, r: R, shown: &Shown) {
    let label = shown.used.map_or_else(|| "Stem model".into(), |i| format!("Stem model: {}", ABOUT[i].name));
    kit::button(s, t, header_button(r), &label, false);
    if let Some(look) = shown.used.map(|i| &shown.models[i]).filter(|look| look.state == State::InPlace) {
        write(s, (header_button(r).0 - 180.0, r.1 + 8.0), &wrap(&words(look.state, &look.facts), 8.0, 172.0), t.over, 8.0, 10.0);
    }
}

pub fn header_button(r: R) -> R {
    (r.0 + r.2 - 150.0, r.1 + 1.0, 150.0, 24.0)
}

/// What a click at (x, y) asks for; a dimmed button asks nothing.
pub fn hit(r: R, shown: &Shown, x: f32, y: f32) -> Option<Hit> {
    let on = |r: R| kit::inside(r, x, y);
    let Some(i) = shown.model() else {
        if on(corner(r)) && !shown.missing() {
            return Some(Hit::Close);
        }
        let i = cards(r, shown.models.len()).iter().position(|(_, button)| on(*button))?;
        return on_card(i, &shown.models[i], shown.used == Some(i)).2.map(|(_, hit)| hit);
    };
    if on(corner(r)) {
        return Some(Hit::Back);
    }
    let (state, f) = (shown.models[i].state, &shown.models[i].facts);
    let list = buttons(state, f);
    let l = layout(r, list.len());
    if shows_terms(state, f) && on((l.tick.0, l.tick.1 - 4.0, 160.0, l.tick.3 + 8.0)) {
        return Some(Hit::Tick);
    }
    list.iter().zip(&l.buttons).find(|(b, r)| b.2 && on(**r)).map(|(b, _)| Hit::Button(b.1))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ui::theme::{theme, ThemeId};
    use model_install::MODELS;
    use openplugin::dri::goodlookindri::scene::Cmd;

    fn facts(can_download: bool, started: Option<Start>, accepted: bool) -> Facts {
        Facts {
            size: 157_198_893,
            address: "https://models.example.org/stem-model-2c163067.onnx".into(),
            host: "models.example.org".into(),
            folder: "/Users/u/Library/Application Support/OpenGrid/OpenLimiter/models".into(),
            can_download,
            started,
            accepted,
            picked: false,
        }
    }

    const ALL: [State; 18] = [
        State::Checking,
        State::NoModel,
        State::Downloading { done: 34_000_000, total: 157_198_893 },
        State::OtherInstalling { done: 1, total: 157_198_893 },
        State::Installed,
        State::InPlace,
        State::Failed(Failure::NoNetwork),
        State::Failed(Failure::Server { status: 404 }),
        State::Failed(Failure::Insecure),
        State::Failed(Failure::Redirects),
        State::Failed(Failure::NotTheModel),
        State::Failed(Failure::DiskFull),
        State::Failed(Failure::NoPermission),
        State::Failed(Failure::Sandbox),
        State::Failed(Failure::Interrupted { done: 34_000_000, total: 157_198_893 }),
        State::Failed(Failure::Damaged),
        State::Failed(Failure::Other { code: 7 }),
        State::Failed(Failure::NotPinned),
    ];

    /// Every picture the screen can show, with a name: the choice with its second model in each
    /// state, in use and not, and each model's page in each state.
    pub(crate) fn screens() -> Vec<(String, Shown)> {
        let looks = |state: State, f: &Facts| {
            MODELS.map(|model| {
                let address = model.maker.map_or_else(|| format!("https://models.example.org/openlimiter/{}", model.file_name().unwrap()), str::to_string);
                let host = address.split('/').nth(2).unwrap().to_string();
                let state = match state {
                    State::Downloading { done, .. } => State::Downloading { done, total: model.size },
                    State::OtherInstalling { done, .. } => State::OtherInstalling { done, total: model.size },
                    State::Failed(Failure::Interrupted { done, .. }) => State::Failed(Failure::Interrupted { done, total: model.size }),
                    state => state,
                };
                Look { state, facts: Facts { size: model.size, address, host, ..f.clone() } }
            })
        };
        let mut all = Vec::new();
        for (i, state) in ALL.into_iter().enumerate() {
            for (used, session) in [(None, false), (Some(1), false), (Some(0), true)] {
                let mut models = looks(State::NoModel, &facts(true, None, false)).to_vec();
                models[0].state = if used.is_some() { State::Installed } else { State::NoModel };
                models[1] = looks(state, &facts(true, Some(Start::File), true))[1].clone();
                all.push((format!("choice-{i}-{used:?}"), Shown { models, used, open: true, page: None, session }));
            }
            for (ticked, picked, can_download) in [(false, false, true), (true, false, true), (false, true, true), (false, false, false)] {
                let started = (i % 2 == 0).then_some(Start::Download).or(Some(Start::File));
                let models = looks(state, &Facts { picked, ..facts(can_download, started, ticked) });
                for (page, about) in ABOUT.iter().enumerate() {
                    all.push((format!("{}-{i}-{ticked}-{picked}-{can_download}", about.name), Shown { models: models.to_vec(), used: None, open: true, page: Some(page), session: false }));
                }
            }
        }
        all
    }

    /// The states worth a look, by name (`ui::tests::dump_models`).
    pub(crate) fn pictures() -> Vec<(&'static str, Shown)> {
        let shown = |used: Option<usize>, page: Option<usize>, states: [State; 3], f: Facts| {
            let (_, all) = screens().into_iter().find(|s| s.1.page.is_some()).unwrap();
            let models = all.models.iter().zip(states).map(|(look, state)| Look { state, facts: Facts { size: look.facts.size, address: look.facts.address.clone(), host: look.facts.host.clone(), ..f.clone() } }).collect();
            Shown { models, used, open: true, page, session: false }
        };
        let (none, here) = (State::NoModel, State::Installed);
        let (f, ticked) = (facts(true, None, false), facts(true, Some(Start::Download), true));
        let loading = |total: u64| State::Downloading { done: 34_000_000, total };
        vec![
            ("1-first-run", Shown { open: false, ..shown(None, None, [none; 3], f.clone()) }),
            ("2-one-in-use", shown(Some(0), None, [here, none, none], f.clone())),
            ("3-two-installed-one-loading", shown(Some(1), None, [here, here, loading(84_141_911)], ticked.clone())),
            ("4-session-and-damaged", Shown { session: true, ..shown(Some(0), None, [here, State::Failed(Failure::Damaged), none], ticked.clone()) }),
            ("5-spleeter", shown(None, Some(0), [none; 3], f.clone())),
            ("6-scnet", shown(None, Some(1), [none; 3], ticked.clone())),
            ("7-demucs", shown(None, Some(2), [none; 3], f.clone())),
            ("8-demucs-ticked", shown(Some(0), Some(2), [here, none, none], ticked.clone())),
            ("9-loading", shown(None, Some(1), [none, loading(42_895_902), none], ticked.clone())),
            ("10-no-network", shown(None, Some(2), [none, none, State::Failed(Failure::NoNetwork)], ticked.clone())),
            ("11-disk-full", shown(None, Some(1), [none, State::Failed(Failure::DiskFull), none], ticked.clone())),
            ("12-picked", shown(None, Some(1), [none; 3], Facts { picked: true, ..f.clone() })),
            ("13-damaged", Shown { open: false, ..shown(Some(1), None, [none, State::Failed(Failure::Damaged), none], ticked.clone()) }),
            ("14-page", Shown { open: false, ..shown(Some(1), None, [here; 3], ticked.clone()) }),
            ("15-page-in-place", Shown { open: false, ..shown(Some(2), None, [none, none, State::InPlace], ticked) }),
        ]
    }

    /// The screen's places: in the page's picture where that is tall, else over the controls too.
    const PLACES: [R; 2] = [(120.0, 272.0, 960.0, 344.0), (120.0, 444.0, 960.0, 328.0)];

    fn at(b: R) -> (f32, f32) {
        (b.0 + b.2 / 2.0, b.1 + b.3 / 2.0)
    }

    fn labels(state: State, f: &Facts) -> Vec<&'static str> {
        buttons(state, f).into_iter().map(|b| b.0).collect()
    }

    #[test]
    fn each_state_has_its_words_and_buttons() {
        let f = facts(true, Some(Start::Download), true);
        let file = facts(true, Some(Start::File), true);
        let check = |state: State, f: &Facts, text: &str, want: &[&str]| {
            assert!(words(state, f).contains(text), "{state:?}: {}", words(state, f));
            assert_eq!(labels(state, f), want, "{state:?}");
        };
        check(State::NoModel, &f, "from https://models.example.org/stem-model-2c163067.onnx.", &["Download", "Install from file…"]);
        check(State::NoModel, &Facts { picked: true, ..f.clone() }, "The picked file is this model.", &["Download", "Install from file…"]);
        check(State::Downloading { done: 34_000_000, total: 157_198_893 }, &f, "34 of 157 MB", &["Cancel"]);
        check(State::OtherInstalling { done: 1, total: 2 }, &f, "Another OpenLimiter", &[]);
        check(State::Checking, &facts(true, None, true), "Checking the file", &[]);
        check(State::Checking, &file, "Checking the file", &["Cancel"]);
        check(State::Installed, &f, "installed", &[]);
        check(State::InPlace, &f, "used where it is", &[]);
        check(State::Failed(Failure::NoNetwork), &f, "Could not reach models.example.org.", &["Try again", "Install from file…"]);
        check(State::Failed(Failure::Server { status: 404 }), &f, "error 404", &["Try again"]);
        check(State::Failed(Failure::Insecure), &f, "not secure", &["Try again"]);
        check(State::Failed(Failure::Redirects), &f, "too many times", &["Try again"]);
        check(State::Failed(Failure::NotTheModel), &f, "it was removed", &["Try again"]);
        check(State::Failed(Failure::NotTheModel), &file, "the file was left where it was", &["Install from file…"]);
        check(State::Failed(Failure::DiskFull), &f, "needs 157 MB in /Users/u/", &["Try again"]);
        check(State::Failed(Failure::NoPermission), &f, "may not write to /Users/u/", &["Install from file…"]);
        check(State::Failed(Failure::Sandbox), &f, "all hosts share it", &["Install from file…"]);
        check(State::Failed(Failure::Interrupted { done: 34_000_000, total: 157_198_893 }), &f, "stopped at 34 of 157 MB", &["Resume"]);
        check(State::Failed(Failure::Damaged), &f, "damaged", &["Install again"]);
        check(State::Failed(Failure::Other { code: 7 }), &f, "error 7", &["Try again"]);
        check(State::Failed(Failure::NotPinned), &f, "another host", &["Install from file…"]);
        // A picked file that is not the model was never deleted: no text says it was.
        assert!(!words(State::Failed(Failure::NotTheModel), &file).contains("removed"));
    }

    /// Nothing of any model is installed before its terms are ticked: neither a download (Resume,
    /// Try again and Install again are downloads too) nor a file.
    #[test]
    fn every_install_waits_for_the_tick() {
        for state in ALL {
            assert!(buttons(state, &facts(true, None, false)).iter().all(|b| !b.2 || b.1 == Action::Cancel), "{state:?}");
            assert!(buttons(state, &facts(true, None, true)).iter().all(|b| b.2), "{state:?}");
        }
        for r in PLACES {
            for page in 0..MODELS.len() {
                let page_of = |accepted: bool| {
                    let looks = MODELS.map(|_| Look { state: State::NoModel, facts: facts(true, None, accepted) });
                    Shown { models: looks.to_vec(), used: None, open: true, page: Some(page), session: false }
                };
                let l = layout(r, 2);
                let click = |shown: &Shown, b: R| hit(r, shown, at(b).0, at(b).1);
                assert_eq!((click(&page_of(false), l.buttons[0]), click(&page_of(false), l.buttons[1])), (None, None));
                assert_eq!(click(&page_of(false), l.tick), Some(Hit::Tick));
                assert_eq!(click(&page_of(true), l.buttons[0]), Some(Hit::Button(Action::Download)));
                assert_eq!(click(&page_of(true), l.buttons[1]), Some(Hit::Button(Action::InstallFromFile)));
                assert_eq!(click(&page_of(true), corner(r)), Some(Hit::Back));
            }
        }
    }

    #[test]
    fn without_a_download_only_install_from_file_is_offered() {
        let f = facts(false, Some(Start::Download), true);
        for state in ALL {
            for (label, action, _) in buttons(state, &f) {
                assert_ne!(action, Action::Download, "{state:?}: {label}");
            }
        }
        assert_eq!(labels(State::NoModel, &f), ["Install from file…"]);
        assert_eq!(labels(State::Failed(Failure::Damaged), &f), ["Install from file…"]);
        assert!(words(State::NoModel, &f).contains("in a browser"));
    }

    /// The choice: Choose opens a model's page, Use switches to an installed one, the one in use has
    /// no button, and it closes only while there is a model to use.
    #[test]
    fn the_choice_offers_what_each_model_can_do() {
        let r = PLACES[0];
        let mut shown = Shown { models: MODELS.map(|_| Look { state: State::NoModel, facts: facts(true, None, false) }).to_vec(), used: None, open: true, page: None, session: false };
        let click = |shown: &Shown, b: R| hit(r, shown, at(b).0, at(b).1);
        let buttons: Vec<R> = cards(r, 3).into_iter().map(|c| c.1).collect();
        assert_eq!(buttons.iter().map(|b| click(&shown, *b)).collect::<Vec<_>>(), [0, 1, 2].map(|i| Some(Hit::Choose(i))));
        assert_eq!(click(&shown, corner(r)), None, "nothing to go back to");
        (shown.models[0].state, shown.models[1].state, shown.used) = (State::Installed, State::Installed, Some(1));
        assert_eq!(buttons.iter().map(|b| click(&shown, *b)).collect::<Vec<_>>(), [Some(Hit::Use(0)), None, Some(Hit::Choose(2))]);
        assert_eq!(click(&shown, corner(r)), Some(Hit::Close));
        shown.models[1].state = State::Failed(Failure::Damaged);
        assert_eq!(click(&shown, buttons[1]), Some(Hit::Choose(1)), "damaged: its page installs it again");
        assert_eq!(click(&shown, corner(r)), None);
    }

    #[test]
    fn the_terms_are_the_licences_word_for_word_and_the_papers() {
        assert!(TERMS.contains("\nMIT License\n\nCopyright (c) 2019-present, Deezer SA.\n\nPermission is hereby granted, free of charge,"));
        assert!(TERMS.ends_with("OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE\nSOFTWARE."));
        assert!(TERMS.contains("Journal of Open Source Software 5(50), 2154, 2020"));
        assert!(SCNET_TERMS.contains("\nMIT License\n\nCopyright (c) 2024 starrytong\n\nPermission is hereby granted, free of charge,"));
        let licence = |terms: &'static str| terms.split_once("\nPermission is hereby granted").unwrap().1;
        assert_eq!(licence(SCNET_TERMS), licence(TERMS), "the same licence, word for word");
        assert!(SCNET_TERMS.contains("arxiv.org/abs/2401.13276") && DEMUCS_TERMS.contains("arxiv.org/abs/2211.08553"));
        // Who gives the weights, what their author says, and the songs both newer ones learned from.
        assert!(DEMUCS_TERMS.contains("We facilitate, but do not provide or license the files."));
        assert!(DEMUCS_TERMS.contains("\"The model weights are not covered by the MIT license, and are provided only for scientific purposes.\""));
        let songs = "It learned from the MUSDB18 songs: most of them are licensed for non-commercial use only, and the makers of that collection give no clearance for commercial use of a model.";
        for terms in [SCNET_TERMS, DEMUCS_TERMS] {
            assert!(terms.replace('\n', " ").contains(songs));
        }
        // Each text stands beside its own model, and only the one without a licence has the warning.
        assert_eq!(ABOUT.each_ref().map(|a| a.name), ["Spleeter", "SCNet", "Demucs"]);
        for (model, about) in MODELS.iter().zip(&ABOUT) {
            assert!(about.terms.contains(about.name));
            assert_eq!(model.maker.is_some(), about.warning.contains("scientific purposes only"), "{}", about.name);
            assert_eq!(model.maker.is_some(), about.purpose.contains("Scientific purposes only"), "{}", about.name);
        }
        assert_eq!(MODELS.map(|m| m.file_name().unwrap().split('-').next().unwrap().to_string()), ["stem", "scnet", "demucs"]);
    }

    /// In every state, on both sizes of the page: every text is whole, inside the screen and inside
    /// its card, the terms are shown to their last word, and no number has more than three digits
    /// (a year, a paper's or a file's own number aside).
    #[test]
    fn everything_fits_on_the_screen() {
        let t = theme(ThemeId::Light);
        for (r, (name, shown)) in PLACES.iter().flat_map(|r| screens().into_iter().map(move |s| (*r, s))) {
            let mut s = Scene::new();
            paint(&mut s, t, r, &shown);
            let cards = if shown.model().is_none() { cards(r, MODELS.len()) } else { Vec::new() };
            let mut said = String::new();
            for cmd in &s.cmds {
                let Cmd::Text { at, text, size, center, .. } = cmd else { continue };
                let w = width(text, *size);
                let left = if *center { at.x - w / 2.0 } else { at.x };
                let room = cards.iter().map(|c| c.0).find(|c| kit::inside(*c, left, at.y)).unwrap_or(r);
                assert!(left >= room.0 + 4.0 && left + w <= room.0 + room.2 - 4.0 && at.y - size * 0.4 >= room.1 && at.y + size * 0.4 <= room.1 + room.3, "{name} in {r:?}: {text:?} leaves {room:?}");
                said += text;
                said += " ";
                if shown.model().is_none() && !text.contains("arXiv") {
                    assert_eq!(kit::three_digits(text), *text, "{name}");
                }
            }
            if let Some(i) = shown.model().filter(|i| shows_terms(shown.models[*i].state, &shown.models[*i].facts)) {
                let words = |text: &str| text.split_whitespace().map(str::to_string).collect::<Vec<_>>();
                let (said, terms) = (words(&said), words(ABOUT[i].terms));
                assert!(said.windows(terms.len()).any(|part| part == terms), "{name}: the terms are not whole");
                assert!(said.join(" ").contains(ABOUT[i].warning), "{name}");
                let l = layout(r, 2);
                let (_, step, parts) = columns(ABOUT[i].terms, terms_room(l.terms, &ABOUT[i]));
                assert!(parts.iter().all(|p| p.len() as f32 * step <= terms_room(l.terms, &ABOUT[i]).1), "{name}: the terms leave their box");
            }
        }
    }
}
