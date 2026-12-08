//! The stem model's installer for one plugin instance, in its shared state and not in the
//! editor's: a download goes on while the editor is closed, and a page opened again shows where it
//! is. The installer itself is made the first time an editor looks (its opening check reads the
//! installed model once, on its own thread); an instance whose editor is never opened makes none.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use model_install::{Installer, State, STEM_MODEL};

use crate::ui::pages::first_run::{Facts, Start};

/// What the first-run screen shows: the installer's state and the facts its texts need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub state: State,
    pub facts: Facts,
}

#[derive(Default)]
pub struct ModelScreen {
    installer: OnceLock<Arc<Mutex<Installer>>>,
    /// Which button started the install the state is about: 0 none, 1 Download, 2 from file.
    started: AtomicU8,
    /// The tick's write is under way on its own thread.
    accepting: Arc<AtomicBool>,
}

/// macOS and Windows download; elsewhere only Install from file.
const CAN_DOWNLOAD: bool = cfg!(any(target_os = "macos", windows));

impl ModelScreen {
    fn installer(&self) -> &Arc<Mutex<Installer>> {
        self.installer.get_or_init(|| Arc::new(Mutex::new(Installer::new(STEM_MODEL))))
    }

    /// What the screen shows now, or `None` while the installer is busy with a call (the page
    /// keeps what it showed). Never waits. A file used in place is handed to Stem Mastering here.
    pub fn shown(&self) -> Option<Shown> {
        let installer = self.installer().try_lock().ok()?;
        let state = installer.state();
        if state == State::InPlace {
            if let Some(path) = installer.model_path() {
                stem_master::use_model_in_place(path);
            }
        }
        let address = installer.address().to_string();
        let host = address.trim_start_matches("https://").split('/').next().unwrap_or("").to_string();
        let started = match self.started.load(Ordering::Acquire) {
            1 => Some(Start::Download),
            2 => Some(Start::File),
            _ => None,
        };
        let folder = installer.folder().map(|dir| dir.display().to_string()).unwrap_or_default();
        let facts = Facts { address, host, folder, can_download: CAN_DOWNLOAD, started, accepted: installer.terms_accepted() };
        Some(Shown { state, facts })
    }

    /// The tick: the user accepts the model's terms. Written on a thread of its own, never the
    /// editor's; the tick shows once it is written.
    pub fn accept_terms(&self) {
        if self.accepting.swap(true, Ordering::AcqRel) {
            return;
        }
        let (installer, accepting) = (Arc::clone(self.installer()), Arc::clone(&self.accepting));
        let spawned = std::thread::Builder::new().name("model terms".into()).spawn(move || {
            if let Ok(installer) = installer.lock() {
                let _ = installer.accept_terms();
            }
            accepting.store(false, Ordering::Release);
        });
        if spawned.is_err() {
            self.accepting.store(false, Ordering::Release);
        }
    }

    /// Download, Try again, Resume, Install again: on the user's click only.
    pub fn download(&self) {
        if let Ok(mut installer) = self.installer().try_lock() {
            if installer.download().is_ok() {
                self.started.store(1, Ordering::Release);
            }
        }
    }

    /// The file the user picked in Install from file.
    pub fn install_from_file(&self, path: &Path) {
        if let Ok(mut installer) = self.installer().try_lock() {
            if installer.install_from_file(path).is_ok() {
                self.started.store(2, Ordering::Release);
            }
        }
    }

    pub fn cancel(&self) {
        if let Ok(installer) = self.installer().try_lock() {
            installer.cancel();
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use model_install::Failure;
    use std::time::{Duration, Instant};

    fn until(screen: &ModelScreen, what: &str, done: impl Fn(&Shown) -> bool) -> Shown {
        let begun = Instant::now();
        loop {
            if let Some(shown) = screen.shown().filter(|shown| done(shown)) {
                return shown;
            }
            assert!(begun.elapsed() < Duration::from_secs(20), "{what}: {:?}", screen.shown());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// With no model installed the screen asks; the tick is written on a thread of its own and
    /// shows once written; a picked file that is not the model is refused and left where it is.
    /// The models folder is a scratch folder (`OPENLIMITER_MODEL_DIR`); nothing is downloaded.
    #[test]
    fn the_screen_takes_the_tick_on_its_own_thread_and_refuses_a_wrong_file() {
        let dir = std::env::temp_dir().join(format!("openlimiter-model-screen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var(model_install::DIR_ENV, &dir);
        let screen = ModelScreen::default();
        let shown = until(&screen, "the opening check ends", |shown| shown.state != State::Checking);
        assert_eq!(shown.state, State::NoModel);
        assert!(!shown.facts.accepted && shown.facts.started.is_none());
        screen.accept_terms();
        until(&screen, "the tick is written", |shown| shown.facts.accepted);
        let wrong = dir.join("picked.onnx");
        std::fs::write(&wrong, b"not the model").unwrap();
        screen.install_from_file(&wrong);
        let shown = until(&screen, "the picked file is checked", |shown| matches!(shown.state, State::Failed(_)));
        assert_eq!(shown.state, State::Failed(Failure::NotTheModel));
        assert_eq!(shown.facts.started, Some(Start::File));
        assert!(wrong.is_file(), "the picked file stays where it was");
        drop(screen);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
