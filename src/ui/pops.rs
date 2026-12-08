//! Pop-out windows: the history, the radar or a module's page in a window of its own. They belong to the
//! plug-in instance (its `Shared`), not to the editor, so they stay open when the plug-in
//! window closes; the instance closes them when it goes away ([`close_all`]). Where each
//! window was is kept in the preferences and used the next time it opens.

use std::sync::{Arc, Mutex, MutexGuard};

use openplugin::core::Editor;

use super::detached::{Detached, Kind};
use super::pagepop::PageWindow;
use super::theme::pref_file;
use crate::shared::Shared;
use crate::LAYOUT;

#[cfg(target_os = "macos")]
use super::popout::Window;
#[cfg(target_os = "windows")]
use super::popwin::Window;
#[cfg(target_os = "linux")]
use super::popx11::Window;

/// What a platform window gets to build its editor from (Linux builds it on its own thread).
pub type Make = Box<dyn FnOnce() -> Box<dyn Editor> + Send>;

pub const SUPPORTED: bool = cfg!(any(target_os = "macos", target_os = "windows", target_os = "linux"));

/// What a pop-out window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    View(Kind),
    /// A module's page: a slot index, or `dither_page()`.
    Page(usize),
}

impl From<Kind> for What {
    fn from(kind: Kind) -> Self {
        What::View(kind)
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
struct Pop {
    owner: usize,
    kind: What,
    win: Window,
}

// macOS and Windows windows are only touched on the main thread, where the editor and the
// instance live; Linux windows run on their own threads behind atomics.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
unsafe impl Send for Pop {}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
impl Drop for Pop {
    fn drop(&mut self) {
        if let Some(frame) = self.win.frame() {
            save(self.kind, frame);
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
static POPS: Mutex<Vec<Pop>> = Mutex::new(Vec::new());

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn pops() -> MutexGuard<'static, Vec<Pop>> {
    POPS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes out the windows matching `gone`; the caller drops them after the lock is released.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn take(gone: impl Fn(&Pop) -> bool) -> Vec<Pop> {
    let mut all = pops();
    let (out, keep) = std::mem::take(&mut *all).into_iter().partition(|p| gone(p));
    *all = keep;
    out
}

fn owner(shared: &Shared) -> usize {
    shared as *const Shared as usize
}

/// Whether `kind` is open for this instance. Forgets windows the user closed.
pub fn is_open(shared: &Shared, kind: impl Into<What>) -> bool {
    let kind = kind.into();
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        drop(take(|p| !p.win.is_open()));
        pops().iter().any(|p| p.owner == owner(shared) && p.kind == kind)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (shared, kind);
        false
    }
}

/// Opens `kind`, or closes it when it is open.
pub fn toggle(shared: &Arc<Shared>, kind: impl Into<What>) {
    let kind = kind.into();
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        if is_open(shared, kind) {
            drop(take(|p| p.owner == owner(shared) && p.kind == kind));
            return;
        }
        let made = shared.clone();
        let (make, title): (Make, String) = match kind {
            What::View(view) => (Box::new(move || Box::new(Detached::new(view, made)) as Box<dyn Editor>) as Make, Detached::title(view).into()),
            What::Page(selected) => (Box::new(move || Box::new(PageWindow::new(selected, made)) as Box<dyn Editor>) as Make, PageWindow::title(selected)),
        };
        if let Some(win) = Window::open(make, &title, load(kind)) {
            pops().push(Pop { owner: owner(shared), kind, win });
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let _ = (shared, kind);
}

/// Closes this instance's page windows of the slots `gone` names. The plug-in editor calls it
/// from its tick, never from inside a page window's own events.
pub fn close_pages(shared: &Shared, gone: impl Fn(usize) -> bool) {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    drop(take(|p| p.owner == owner(shared) && matches!(p.kind, What::Page(s) if s < LAYOUT.slots.len() && gone(s))));
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let _ = (shared, gone);
}

/// The instance is going away: close its windows before its code can be unloaded.
pub fn close_all(shared: &Shared) {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    drop(take(|p| p.owner == owner(shared)));
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let _ = shared;
}

fn key(kind: What) -> String {
    match kind {
        What::View(Kind::History) => "history".into(),
        What::View(Kind::Radar) => "radar".into(),
        // By module, so a module's page opens where it was wherever it sits in the chain.
        What::Page(s) => format!("page-{}", LAYOUT.slots.get(s).map_or("dither", |slot| slot.key)),
    }
}

/// `x y w h` of the window last time, in the platform's own screen units.
fn load(kind: What) -> Option<[i32; 4]> {
    let text = std::fs::read_to_string(pref_file("pops")?).ok()?;
    parse(&text, kind)
}

fn parse(text: &str, kind: What) -> Option<[i32; 4]> {
    let line = text.lines().find(|l| l.split_whitespace().next() == Some(key(kind).as_str()))?;
    let v: Vec<i32> = line.split_whitespace().skip(1).filter_map(|n| n.parse().ok()).collect();
    (v.len() == 4 && v[2] > 0 && v[3] > 0).then(|| [v[0], v[1], v[2], v[3]])
}

fn save(kind: What, f: [i32; 4]) {
    if cfg!(test) {
        return;
    }
    let Some(path) = pref_file("pops") else { return };
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut text: String = old.lines().filter(|l| l.split_whitespace().next() != Some(key(kind).as_str())).map(|l| format!("{l}\n")).collect();
    text.push_str(&format!("{} {} {} {} {}\n", key(kind), f[0], f[1], f[2], f[3]));
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_read_back_per_window() {
        let text = "radar 10 -20 500 560\nhistory 1 2 0 5\npage-dither 7 8 900 400\n";
        assert_eq!(parse(text, Kind::Radar.into()), Some([10, -20, 500, 560]));
        // A zero size is no frame.
        assert_eq!(parse(text, Kind::History.into()), None);
        assert_eq!(parse("", Kind::Radar.into()), None);
        // A module's page by its module, not its place in the chain.
        assert_eq!(parse(text, What::Page(super::super::dither_page())), Some([7, 8, 900, 400]));
        assert_eq!(key(What::Page(0)), format!("page-{}", LAYOUT.slots[0].key));
        assert_eq!(parse(text, What::Page(0)), None);
    }
}
