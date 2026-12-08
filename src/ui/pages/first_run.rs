//! The stem model's first-run screen: what it says and offers in each state of the installer,
//! the terms with their tick, and where each part goes. Shown over the Stem Mastering page while
//! there is no model (`model_screen` holds the installer).

use openplugin::dri::goodlookindri::scene::{Point, Rect, Scene};

use crate::ui::kit;
use crate::ui::raster::R;
use crate::ui::theme::Theme;

/// The model's size as every text says it (157,198,893 bytes).
pub const MODEL_MB: u64 = 157;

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

/// The installer's state and why an install failed: the install crate's own.
pub use model_install::{Failure, State};

/// What a button asks of the installer. Try again, Resume and Install again are a download.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Download,
    InstallFromFile,
    Cancel,
}

/// What a click on the screen hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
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
    /// The download address in full; it names no upstream model.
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
}

/// Whole megabytes, as the texts count them.
pub fn mb(bytes: u64) -> u64 {
    bytes / 1_000_000
}

/// What the screen says.
pub fn words(state: State, f: &Facts) -> String {
    let of = |done: u64, total: u64| format!("{} of {} MB", mb(done), mb(total));
    match state {
        State::Checking => "Checking the file…".into(),
        State::NoModel if f.can_download => format!(
            "Stem Mastering needs its stem model ({MODEL_MB} MB), downloaded once for every host and session from {}. Accept its terms below to download it, or install it from a file.",
            f.address
        ),
        State::NoModel => format!(
            "Stem Mastering needs its stem model ({MODEL_MB} MB). Download it in a browser from {}, then use Install from file. Its terms are below.",
            f.address
        ),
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
            Failure::DiskFull => format!("Not enough room: the model needs {MODEL_MB} MB in {}.", f.folder),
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

/// The buttons, with whether each can be pressed now: Download stays dimmed until the terms are
/// ticked; Install from file needs no tick.
pub fn buttons(state: State, f: &Facts) -> Vec<(&'static str, Action, bool)> {
    let again = ("Try again", Action::Download);
    let mut list: Vec<(&str, Action)> = match state {
        State::NoModel => vec![("Download", Action::Download), FILE],
        State::Downloading { .. } => vec![("Cancel", Action::Cancel)],
        State::Checking if f.started == Some(Start::File) => vec![("Cancel", Action::Cancel)],
        State::Checking | State::OtherInstalling { .. } | State::Installed => vec![],
        State::InPlace => vec![FILE],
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
        if list.is_empty() && !matches!(state, State::Checking | State::OtherInstalling { .. } | State::Installed | State::Downloading { .. }) {
            list.push(FILE);
        }
    }
    list.into_iter().map(|(label, action)| (label, action, action != Action::Download || f.accepted)).collect()
}

/// The tick is shown while a download can be started from this screen.
pub fn shows_terms(state: State, f: &Facts) -> bool {
    f.can_download && buttons(state, f).iter().any(|b| b.1 == Action::Download) || state == State::NoModel
}

const PAD: f32 = 16.0;
const LINE: f32 = 12.0;
const TERMS_LINE: f32 = 10.0;
const WRAP: usize = 150;
const BUTTON: (f32, f32) = (130.0, 26.0);

/// Where each part goes in `r` (the page's picture zone).
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub words: R,
    pub bar: R,
    pub terms: R,
    pub tick: R,
    pub buttons: Vec<R>,
}

pub fn layout(r: R, buttons: usize) -> Layout {
    let inner = (r.0 + PAD, r.1 + PAD, r.2 - 2.0 * PAD, r.3 - 2.0 * PAD);
    let words = (inner.0, inner.1, inner.2, 2.0 * LINE);
    let bar = (inner.0, inner.1 + 2.0 * LINE + 6.0, inner.2.min(360.0), 9.0);
    let foot = inner.1 + inner.3 - BUTTON.1;
    let tick = (inner.0, foot + (BUTTON.1 - 14.0) / 2.0, 14.0, 14.0);
    let terms_top = bar.1 + bar.3 + 8.0;
    let terms = (inner.0, terms_top, inner.2, foot - 8.0 - terms_top);
    let buttons = (0..buttons)
        .map(|i| {
            let x = inner.0 + inner.2 - (buttons - i) as f32 * (BUTTON.0 + 8.0) + 8.0;
            (x, foot, BUTTON.0, BUTTON.1)
        })
        .collect();
    Layout { words, bar, terms, tick, buttons }
}

/// Breaks a text into lines of at most `max` characters, at spaces; keeps its own line breaks.
pub fn wrap(text: &str, max: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > max {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    lines
}

/// The screen, in `r`.
pub fn paint(s: &mut Scene, t: &Theme, r: R, state: State, f: &Facts) {
    let list = buttons(state, f);
    let l = layout(r, list.len());
    kit::panel(s, t, r);
    let colour = if matches!(state, State::Failed(_)) { t.over } else { t.text };
    for (i, line) in wrap(&words(state, f), WRAP).iter().take(2).enumerate() {
        s.text(Point::new(l.words.0, l.words.1 + 10.0 + i as f32 * LINE), line.as_str(), colour, 10.0, false);
    }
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
        let fits = ((l.terms.3 - 8.0) / TERMS_LINE).floor().max(0.0) as usize;
        for (i, line) in TERMS.lines().take(fits).enumerate() {
            s.text(Point::new(l.terms.0 + 8.0, l.terms.1 + 12.0 + i as f32 * TERMS_LINE), line, t.dim, 8.0, false);
        }
        if f.can_download {
            kit::inset(s, t, l.tick, 3.0);
            if f.accepted {
                s.fill_round(Rect::new(l.tick.0 + 3.0, l.tick.1 + 3.0, l.tick.2 - 6.0, l.tick.3 - 6.0), 2.0, t.accent, t.accent, true);
            }
            s.text(Point::new(l.tick.0 + l.tick.2 + 8.0, l.tick.1 + 11.0), "I accept these terms", t.text, 10.0, false);
        }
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

const NOTE_WRAP: usize = 72;

/// A state the page stays usable in (InPlace: the model works, for this session) is told in a
/// note in `r`, the header slot, instead of the screen: its words beside its buttons.
pub fn note_buttons(r: R, n: usize) -> Vec<R> {
    (0..n).map(|i| (r.0 + r.2 - (n - i) as f32 * (BUTTON.0 + 8.0) + 8.0, r.1 + (r.3 - BUTTON.1) / 2.0, BUTTON.0, BUTTON.1)).collect()
}

pub fn paint_note(s: &mut Scene, t: &Theme, r: R, state: State, f: &Facts) {
    let list = buttons(state, f);
    for (i, line) in wrap(&words(state, f), NOTE_WRAP).iter().take(2).enumerate() {
        s.text(Point::new(r.0, r.1 + 10.0 + i as f32 * 10.0), line.as_str(), t.over, 8.0, false);
    }
    for ((label, _, _), b) in list.iter().zip(note_buttons(r, list.len())) {
        kit::button(s, t, b, label, false);
    }
}

pub fn hit_note(r: R, state: State, f: &Facts, x: f32, y: f32) -> Option<Hit> {
    let list = buttons(state, f);
    list.iter().zip(note_buttons(r, list.len())).find(|(b, r)| b.2 && kit::inside(*r, x, y)).map(|(b, _)| Hit::Button(b.1))
}

/// What a click at (x, y) asks for; a dimmed button asks nothing.
pub fn hit(r: R, state: State, f: &Facts, x: f32, y: f32) -> Option<Hit> {
    let list = buttons(state, f);
    let l = layout(r, list.len());
    if f.can_download && shows_terms(state, f) {
        let label = (l.tick.0, l.tick.1 - 4.0, 160.0, l.tick.3 + 8.0);
        if kit::inside(label, x, y) {
            return Some(Hit::Tick);
        }
    }
    list.iter().zip(&l.buttons).find(|(b, r)| b.2 && kit::inside(**r, x, y)).map(|(b, _)| Hit::Button(b.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(can_download: bool, started: Option<Start>, accepted: bool) -> Facts {
        Facts {
            address: "https://models.example.org/stem-model-2c163067.onnx".into(),
            host: "models.example.org".into(),
            folder: "/Users/u/Library/Application Support/OpenGrid/OpenLimiter/models".into(),
            can_download,
            started,
            accepted,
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
        check(State::NoModel, &f, "157 MB", &["Download", "Install from file…"]);
        check(State::Downloading { done: 34_000_000, total: 157_198_893 }, &f, "34 of 157 MB", &["Cancel"]);
        check(State::OtherInstalling { done: 1, total: 2 }, &f, "Another OpenLimiter", &[]);
        check(State::Checking, &facts(true, None, true), "Checking the file", &[]);
        check(State::Checking, &file, "Checking the file", &["Cancel"]);
        check(State::Installed, &f, "installed", &[]);
        check(State::InPlace, &f, "used where it is", &["Install from file…"]);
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

    #[test]
    fn download_waits_for_the_tick_and_install_from_file_does_not() {
        let r = (120.0, 100.0, 960.0, 372.0);
        let no = facts(true, None, false);
        assert_eq!(buttons(State::NoModel, &no), vec![("Download", Action::Download, false), ("Install from file…", Action::InstallFromFile, true)]);
        let l = layout(r, 2);
        let at = |b: R| (b.0 + b.2 / 2.0, b.1 + b.3 / 2.0);
        let (x, y) = at(l.buttons[0]);
        assert_eq!(hit(r, State::NoModel, &no, x, y), None, "a dimmed Download does nothing");
        let (fx, fy) = at(l.buttons[1]);
        assert_eq!(hit(r, State::NoModel, &no, fx, fy), Some(Hit::Button(Action::InstallFromFile)));
        let (tx, ty) = at(l.tick);
        assert_eq!(hit(r, State::NoModel, &no, tx, ty), Some(Hit::Tick));
        let yes = facts(true, None, true);
        assert_eq!(hit(r, State::NoModel, &yes, x, y), Some(Hit::Button(Action::Download)));
        // Resume, Try again and Install again are downloads too: they wait for the tick as well.
        assert!(!buttons(State::Failed(Failure::Interrupted { done: 1, total: 2 }), &no)[0].2);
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
        assert_eq!(hit((0.0, 0.0, 960.0, 372.0), State::NoModel, &f, 30.0, 340.0), None, "no tick to click");
    }

    #[test]
    fn the_terms_are_the_licence_word_for_word_and_the_paper() {
        assert!(TERMS.contains("\nMIT License\n\nCopyright (c) 2019-present, Deezer SA.\n\nPermission is hereby granted, free of charge,"));
        assert!(TERMS.ends_with("OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE\nSOFTWARE."));
        assert!(TERMS.contains("Journal of Open Source Software 5(50), 2154, 2020"));
        // The address and the screen's words carry no upstream model name: it is in the terms only.
        for state in ALL {
            let w = words(state, &facts(true, None, true)).to_lowercase();
            assert!(!w.contains("spleeter") && !w.contains("4stems") && !w.contains("deezer"), "{state:?}");
        }
    }

    #[test]
    fn the_parts_fit_in_the_picture_and_the_terms_are_shown_whole() {
        let r = (120.0, 100.0, 960.0, 372.0);
        let l = layout(r, 2);
        let inside = |p: R| p.0 >= r.0 && p.1 >= r.1 && p.0 + p.2 <= r.0 + r.2 && p.1 + p.3 <= r.1 + r.3;
        for p in [l.words, l.bar, l.terms, l.tick].iter().chain(&l.buttons) {
            assert!(inside(*p), "{p:?}");
        }
        assert!(l.buttons[0].0 + l.buttons[0].2 < l.buttons[1].0);
        assert!(l.tick.1 >= l.terms.1 + l.terms.3);
        let lines = TERMS.lines().count() as f32;
        assert!(lines * TERMS_LINE + 8.0 <= l.terms.3, "{} lines in {}", lines, l.terms.3);
        assert!(TERMS.lines().all(|line| line.chars().count() <= WRAP), "no line of the terms is cut");
        for state in ALL {
            assert!(wrap(&words(state, &facts(true, Some(Start::File), true)), WRAP).len() <= 2, "{state:?}");
        }
    }
}
