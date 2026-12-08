//! The stem model's installer for one plugin instance, in its shared state and not in the
//! editor's: a download goes on while the editor is closed, and a page opened again shows where it
//! is. The installer itself is made the first time an editor looks (its opening check reads the
//! installed model once, on its own thread); an instance whose editor is never opened makes none.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use model_install::{Failure, Installer, Model, Refused, State, STEM_MODEL};

use crate::ui::pages::first_run::{Facts, Start};

/// What the first-run screen shows: the installer's state and the facts its texts need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub state: State,
    pub facts: Facts,
}

/// A click the installer refused, or a tick it could not write: the failure shown, while the
/// installer stays in the state it was refused in, and until the next click.
type Told = Arc<Mutex<Option<(Failure, State)>>>;

pub struct ModelScreen {
    model: Model,
    installer: OnceLock<Arc<Mutex<Installer>>>,
    /// Which button started the install the state is about: 0 none, 1 Download, 2 from file.
    started: AtomicU8,
    /// The tick's write is under way on its own thread.
    accepting: Arc<AtomicBool>,
    told: Told,
}

impl Default for ModelScreen {
    fn default() -> Self {
        Self::of(STEM_MODEL)
    }
}

/// macOS and Windows download; elsewhere only Install from file.
const CAN_DOWNLOAD: bool = cfg!(any(target_os = "macos", windows));

/// What a refused click shows (API.md, `Refused`). A busy installer shows what it is busy with,
/// and Download is dimmed until the terms are ticked.
fn told(refused: Refused) -> Option<Failure> {
    match refused {
        Refused::Busy | Refused::TermsNotAccepted => None,
        Refused::NoBackend | Refused::NoFolder | Refused::BadAddress | Refused::BadModel => Some(Failure::Other { code: -1 }),
    }
}

impl ModelScreen {
    fn of(model: Model) -> Self {
        Self { model, installer: OnceLock::new(), started: AtomicU8::new(0), accepting: Arc::default(), told: Arc::default() }
    }

    fn installer(&self) -> &Arc<Mutex<Installer>> {
        self.installer.get_or_init(|| Arc::new(Mutex::new(Installer::new(self.model))))
    }

    fn tell(told: &Told, failure: Option<Failure>, state: State) {
        if let Ok(mut told) = told.lock() {
            *told = failure.map(|failure| (failure, state));
        }
    }

    /// What the screen shows now, or `None` while the installer is busy with a call (the page
    /// keeps what it showed). Never waits. A file used in place is handed to Stem Mastering here.
    pub fn shown(&self) -> Option<Shown> {
        let installer = self.installer().try_lock().ok()?;
        let mut state = installer.state();
        if state == State::InPlace {
            if let Some(path) = installer.model_path() {
                stem_master::use_model_in_place(path);
            }
        }
        if let Ok(mut told) = self.told.lock() {
            match *told {
                Some((failure, at)) if at == state => state = State::Failed(failure),
                Some(_) => *told = None,
                None => {}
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
    /// editor's; the tick shows once it is written, a failed write as its failure.
    pub fn accept_terms(&self) {
        if self.accepting.swap(true, Ordering::AcqRel) {
            return;
        }
        Self::tell(&self.told, None, State::NoModel);
        let (installer, accepting, told) = (Arc::clone(self.installer()), Arc::clone(&self.accepting), Arc::clone(&self.told));
        let spawned = std::thread::Builder::new().name("model terms".into()).spawn(move || {
            if let Ok(installer) = installer.lock() {
                if let Err(failure) = installer.accept_terms() {
                    Self::tell(&told, Some(failure), installer.state());
                }
            }
            accepting.store(false, Ordering::Release);
        });
        if spawned.is_err() {
            self.accepting.store(false, Ordering::Release);
            if let Some(shown) = self.shown() {
                Self::tell(&self.told, Some(Failure::Other { code: -1 }), shown.state);
            }
        }
    }

    /// Download, Try again, Resume, Install again: on the user's click only.
    pub fn download(&self) {
        if let Ok(mut installer) = self.installer().try_lock() {
            let result = installer.download();
            Self::tell(&self.told, result.err().and_then(told), installer.state());
            if result.is_ok() {
                self.started.store(1, Ordering::Release);
            }
        }
    }

    /// The file the user picked in Install from file.
    pub fn install_from_file(&self, path: &Path) {
        if let Ok(mut installer) = self.installer().try_lock() {
            let result = installer.install_from_file(path);
            Self::tell(&self.told, result.err().and_then(told), installer.state());
            if result.is_ok() {
                self.started.store(2, Ordering::Release);
            }
        }
    }

    pub fn cancel(&self) {
        Self::tell(&self.told, None, State::NoModel);
        if let Ok(installer) = self.installer().try_lock() {
            installer.cancel();
        }
    }

    /// The module could not use the model this installer holds as installed: a fresh installer
    /// checks the file again (its opening check, on its own thread), so the screen shows it
    /// damaged (Install again) or gone (the first-run screen). Only from `Installed`.
    pub fn check_again(&self) {
        if let Ok(mut installer) = self.installer().try_lock() {
            if installer.state() == State::Installed {
                *installer = Installer::new(self.model);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ui::pages::first_run::buttons;
    use std::time::{Duration, Instant};

    /// The models folder is the process's `OPENLIMITER_MODEL_DIR`: one test at a time sets it.
    pub(crate) static ENV: Mutex<()> = Mutex::new(());

    pub(crate) fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("openlimiter-model-screen-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var(model_install::DIR_ENV, &dir);
        dir
    }

    pub(crate) fn until(screen: &ModelScreen, what: &str, done: impl Fn(&Shown) -> bool) -> Shown {
        let begun = Instant::now();
        loop {
            if let Some(shown) = screen.shown().filter(|shown| done(shown)) {
                return shown;
            }
            assert!(begun.elapsed() < Duration::from_secs(20), "{what}: {:?}", screen.shown());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(crate) fn settled(screen: &ModelScreen) -> Shown {
        until(screen, "the check ends", |shown| shown.state != State::Checking)
    }

    /// With no model installed the screen asks; the tick is written on a thread of its own and
    /// shows once written; a picked file that is not the model is refused and left where it is.
    /// The models folder is a scratch folder (`OPENLIMITER_MODEL_DIR`); nothing is downloaded.
    #[test]
    fn the_screen_takes_the_tick_on_its_own_thread_and_refuses_a_wrong_file() {
        let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder("tick");
        let screen = ModelScreen::default();
        let shown = settled(&screen);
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

    /// No click does nothing without words: a download the installer refuses (here a bad
    /// address) shows the generic failure, and a tick that cannot be written shows its failure.
    #[test]
    fn a_refused_click_and_a_failed_tick_are_told() {
        let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder("refused");
        std::env::set_var(model_install::ADDRESS_ENV, "ftp://models.invalid/stem-model.onnx");
        let screen = ModelScreen::default();
        assert_eq!(settled(&screen).state, State::NoModel);
        std::env::remove_var(model_install::ADDRESS_ENV);
        screen.accept_terms();
        until(&screen, "the tick is written", |shown| shown.facts.accepted);
        screen.download();
        let shown = screen.shown().unwrap();
        assert_eq!(shown.state, State::Failed(Failure::Other { code: -1 }), "the refused download is told");
        // Where nothing downloads (Linux), Install from file is offered instead.
        let offered = if CAN_DOWNLOAD { "Try again" } else { "Install from file…" };
        assert!(buttons(shown.state, &shown.facts).iter().any(|b| b.0 == offered), "{shown:?}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
            screen.accept_terms();
            let shown = until(&screen, "the failed tick is told", |shown| matches!(shown.state, State::Failed(f) if f != Failure::Other { code: -1 }));
            assert!(matches!(shown.state, State::Failed(Failure::NoPermission | Failure::Sandbox | Failure::Other { .. })), "{shown:?}");
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        screen.cancel();
        assert_eq!(screen.shown().unwrap().state, State::NoModel, "the next click clears what was told");
        drop(screen);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An installed model that goes bad afterwards is checked again when the module cannot use it:
    /// damaged, the screen offers Install again; removed, it asks as at the first run.
    #[test]
    fn an_installed_model_that_goes_bad_is_checked_again() {
        let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder("again");
        let bytes: Vec<u8> = (0..=255u8).cycle().take(16_384).collect();
        let model = Model { name: "toy-model", size: 16_384, sha256: "a1f259d4365ed4320c377ce26f5c8c56dcdc9a89e7b641bfd8eabfbbeac86654" };
        let file = dir.join(model.file_name().unwrap());
        std::fs::write(&file, &bytes).unwrap();
        let screen = ModelScreen::of(model);
        assert_eq!(settled(&screen).state, State::Installed);
        let mut damaged = bytes.clone();
        damaged[100] ^= 1;
        std::fs::write(&file, &damaged).unwrap();
        screen.check_again();
        let shown = settled(&screen);
        assert_eq!(shown.state, State::Failed(Failure::Damaged));
        // Where nothing downloads (Linux), Install from file is offered instead.
        let offered = if CAN_DOWNLOAD { "Install again" } else { "Install from file…" };
        assert!(buttons(shown.state, &shown.facts).iter().any(|b| b.0 == offered), "{shown:?}");
        screen.check_again();
        assert_eq!(settled(&screen).state, State::Failed(Failure::Damaged), "only an installed model is checked again");
        std::fs::write(&file, &bytes).unwrap();
        let screen = ModelScreen::of(model);
        assert_eq!(settled(&screen).state, State::Installed);
        std::fs::remove_file(&file).unwrap();
        screen.check_again();
        assert_eq!(settled(&screen).state, State::NoModel, "removed: asked again");
        drop(screen);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
