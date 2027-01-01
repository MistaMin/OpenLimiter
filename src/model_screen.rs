//! The stem models' installers for one plugin instance, in its shared state and not in the
//! editor's: a download goes on while the editor is closed, and a page opened again shows where it
//! is. The installers are made the first time the Stem Mastering page looks (each one's opening
//! check reads its installed model once, on its own thread); an instance that never shows that page
//! makes none.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use model_install::{Failure, Installer, Model, Refused, State, MODELS};

use crate::ui::pages::first_run::{Action, Facts, Hit, Start};

/// One model as the screen shows it: its installer's state and the facts its texts need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub state: State,
    pub facts: Facts,
}

/// What the screen shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// In the order of `MODELS`.
    pub models: Vec<Look>,
    /// The one in use.
    pub used: Option<usize>,
    /// The user opened the screen, and the model whose page is open on it.
    pub open: bool,
    pub page: Option<usize>,
    /// The switch to the model in use could not be written: it holds for this session.
    pub session: bool,
}

impl Shown {
    /// There is no model to use: none is installed, or the one in use is damaged. Not during the
    /// opening checks, which take a moment.
    pub fn missing(&self) -> bool {
        match self.used {
            Some(used) => self.models[used].state == State::Failed(Failure::Damaged),
            None => self.models.iter().all(|m| match m.state {
                State::Installed | State::InPlace => false,
                State::Checking => m.facts.started.is_some(),
                _ => true,
            }),
        }
    }

    /// The screen covers the page.
    pub fn covers(&self) -> bool {
        self.open || self.missing()
    }

    /// The model whose page the screen shows, at first the damaged one in use; `None`: the choice.
    pub fn model(&self) -> Option<usize> {
        self.page.or(self.used.filter(|_| !self.open))
    }
}

/// A click the installer refused, or a tick it could not write: the failure shown, while the
/// installer stays in the state it was refused in, and until the next click.
type Told = Arc<Mutex<Option<(Failure, State)>>>;

/// One model's installer, and what the user did on its page.
struct ModelPage {
    model: Model,
    installer: Arc<Mutex<Installer>>,
    /// Which button started the install the state is about: 0 none, 1 Download, 2 from file.
    started: AtomicU8,
    /// The tick's write is under way on its own thread.
    accepting: Arc<AtomicBool>,
    told: Told,
}

/// What of the screen is open, and the model the user switched to.
#[derive(Default)]
struct Open {
    open: bool,
    page: Option<usize>,
    /// The picked file is the open page's model, whose terms are not accepted yet.
    picked: bool,
    session: bool,
    /// The model Stem Mastering last said is in use, and the one switched to since: shown at once,
    /// until Stem Mastering (within a second, if the host has started it) says so itself.
    module: Option<usize>,
    switched: Option<usize>,
}

pub struct ModelScreen {
    models: &'static [Model],
    pages: OnceLock<Vec<ModelPage>>,
    open: Arc<Mutex<Open>>,
}

impl Default for ModelScreen {
    fn default() -> Self {
        Self::of(&MODELS)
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

impl ModelPage {
    fn new(model: Model) -> Self {
        Self { model, installer: Arc::new(Mutex::new(Installer::new(model))), started: AtomicU8::new(0), accepting: Arc::default(), told: Arc::default() }
    }

    fn tell(told: &Told, failure: Option<Failure>, state: State) {
        if let Ok(mut told) = told.lock() {
            *told = failure.map(|failure| (failure, state));
        }
    }

    /// What the screen shows of it now, or `None` while the installer is busy with a call (the page
    /// keeps what it showed). Never waits.
    fn look(&self) -> Option<Look> {
        let installer = self.installer.try_lock().ok()?;
        let mut state = installer.state();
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
        let facts = Facts { size: self.model.size, address, host, folder, can_download: CAN_DOWNLOAD, started, accepted: installer.terms_accepted(), picked: false };
        Some(Look { state, facts })
    }

    /// The tick: the user accepts the model's terms. Written on a thread of its own, never the
    /// editor's; the tick shows once it is written, a failed write as its failure.
    fn accept_terms(&self) {
        if self.accepting.swap(true, Ordering::AcqRel) {
            return;
        }
        Self::tell(&self.told, None, State::NoModel);
        let (installer, accepting, told) = (Arc::clone(&self.installer), Arc::clone(&self.accepting), Arc::clone(&self.told));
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
            if let Some(look) = self.look() {
                Self::tell(&self.told, Some(Failure::Other { code: -1 }), look.state);
            }
        }
    }

    /// Download, Try again, Resume, Install again (1), or the file the user picked in Install from
    /// file (2): on the user's click only.
    fn start(&self, by: u8, install: impl FnOnce(&mut Installer) -> Result<(), Refused>) {
        if let Ok(mut installer) = self.installer.try_lock() {
            let result = install(&mut installer);
            Self::tell(&self.told, result.err().and_then(told), installer.state());
            if result.is_ok() {
                self.started.store(by, Ordering::Release);
            }
        }
    }

    fn cancel(&self) {
        Self::tell(&self.told, None, State::NoModel);
        if let Ok(installer) = self.installer.try_lock() {
            installer.cancel();
        }
    }
}

impl ModelScreen {
    fn of(models: &'static [Model]) -> Self {
        Self { models, pages: OnceLock::new(), open: Arc::default() }
    }

    fn pages(&self) -> &[ModelPage] {
        self.pages.get_or_init(|| self.models.iter().copied().map(ModelPage::new).collect())
    }

    /// The page has looked once: an install may be under way, whatever page is open now.
    pub fn looked_at(&self) -> bool {
        self.pages.get().is_some()
    }

    /// What the screen shows now, or `None` while an installer is busy with a call (the page keeps
    /// what it showed). `used`: which model Stem Mastering says is in use. Never waits. An install
    /// that has ended well closes its page; a file used in place is handed to Stem Mastering here.
    pub fn shown(&self, used: Option<usize>) -> Option<Shown> {
        let mut models = self.pages().iter().map(ModelPage::look).collect::<Option<Vec<_>>>()?;
        let mut open = self.open.lock().ok()?;
        for (i, (page, look)) in self.pages().iter().zip(&models).enumerate() {
            if !matches!(look.state, State::Installed | State::InPlace) {
                continue;
            }
            let here = open.page == Some(i);
            if page.started.swap(0, Ordering::AcqRel) != 0 {
                let path = page.installer.try_lock().ok().and_then(|installer| installer.model_path());
                stem_master::use_model_in_place(path.filter(|_| look.state == State::InPlace).map(|path| (page.model, path)));
                open.open &= !here;
            }
            if here {
                open.page = None;
            }
        }
        if open.module != used {
            (open.module, open.switched) = (used, None);
        }
        if let Some(page) = open.page.filter(|_| open.picked) {
            models[page].facts.picked = true;
        }
        Some(Shown { models, used: open.switched.or(used), open: open.open, page: open.page, session: open.session })
    }

    fn go(&self, to: bool, page: Option<usize>, picked: bool) {
        if let Ok(mut open) = self.open.lock() {
            (open.open, open.page, open.picked) = (to, page, picked);
        }
    }

    /// The user asks for the choice: what is on disk is looked at again, another OpenLimiter may
    /// have installed or removed a model since.
    pub fn open(&self) {
        self.check_again();
        self.go(true, None, false);
    }

    /// A click on the screen, which showed `page`.
    pub fn clicked(&self, hit: Hit, page: Option<usize>) {
        let on = page.and_then(|page| self.pages().get(page));
        match (hit, on) {
            (Hit::Choose(i), _) => self.go(true, Some(i), false),
            (Hit::Use(i), _) => self.switch(i),
            (Hit::Back, _) => self.go(true, None, false),
            (Hit::Close, _) => self.go(false, None, false),
            (Hit::Tick, Some(on)) => on.accept_terms(),
            (Hit::Button(Action::Download), Some(on)) => on.start(1, Installer::download),
            (Hit::Button(Action::Cancel), Some(on)) => on.cancel(),
            // The file chooser comes next: what it gives is this page's, if it is no other model.
            (Hit::Button(Action::InstallFromFile), Some(_)) => self.go(true, page, false),
            _ => {}
        }
    }

    /// The file the user picked in Install from file. Its size tells which model it is, and that
    /// one's installer checks its SHA-256; its terms come first.
    pub fn install_from_file(&self, path: &Path) {
        let size = std::fs::metadata(path).map_or(0, |file| file.len());
        let fits = self.models.iter().position(|model| model.size == size);
        let accepted = |i: usize| self.pages()[i].installer.try_lock().is_ok_and(|installer| installer.terms_accepted());
        if let Some(i) = fits.filter(|i| !accepted(*i)) {
            return self.go(true, Some(i), true);
        }
        let i = fits.or(self.open.lock().ok().and_then(|open| open.page)).unwrap_or(0);
        self.go(true, Some(i), false);
        self.pages()[i].start(2, |installer| installer.install_from_file(path));
    }

    /// Takes an installed model into use, in every host and session, or for this session where that
    /// cannot be written. On a thread of its own, never the editor's.
    fn switch(&self, i: usize) {
        let (model, installer, open) = (self.models[i], Arc::clone(&self.pages()[i].installer), Arc::clone(&self.open));
        // Not started (no memory for a thread): the button stays, to be clicked again.
        let _ = std::thread::Builder::new().name("model in use".into()).spawn(move || {
            let Ok(installer) = installer.lock() else { return };
            let Some(path) = installer.model_path() else { return };
            let in_place = installer.state() == State::InPlace;
            let here = in_place || installer.use_model().is_err();
            stem_master::use_model_in_place(here.then_some((model, path)));
            if let Ok(mut open) = open.lock() {
                (open.switched, open.session) = (Some(i), here && !in_place);
            }
        });
    }

    /// Fresh installers look at what is on disk (each one's opening check, on its own thread), for
    /// every model at rest: when the user opens the choice, and when Stem Mastering could not use
    /// the installed model, so that the screen shows it damaged (Install again) or gone.
    pub fn check_again(&self) {
        for page in self.pages() {
            if let Ok(mut installer) = page.installer.try_lock() {
                if matches!(installer.state(), State::NoModel | State::Installed | State::Failed(_)) {
                    page.started.store(0, Ordering::Release);
                    *installer = Installer::new(page.model);
                }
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

    pub(crate) fn wait(screen: &ModelScreen, used: Option<usize>, what: &str, done: impl Fn(&Shown) -> bool) -> Shown {
        let begun = Instant::now();
        loop {
            if let Some(shown) = screen.shown(used).filter(|shown| done(shown)) {
                return shown;
            }
            assert!(begun.elapsed() < Duration::from_secs(20), "{what}: {:?}", screen.shown(used));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The same for the list's first model.
    pub(crate) fn until(screen: &ModelScreen, what: &str, done: impl Fn(&Look) -> bool) -> Look {
        wait(screen, None, what, |shown| done(&shown.models[0])).models.remove(0)
    }

    pub(crate) fn settled(screen: &ModelScreen) -> Look {
        until(screen, "the check ends", |look| look.state != State::Checking)
    }

    /// 16,384 bytes that start with `first` and count up, as a model of that name.
    fn toy(name: &'static str, first: u8, sha256: &'static str) -> (Model, Vec<u8>) {
        let bytes: Vec<u8> = (0..16_384 + usize::from(first)).map(|i| (i as u8).wrapping_add(first)).collect();
        (Model { name, ending: "onnx", size: bytes.len() as u64, sha256, maker: None }, bytes)
    }

    const TOY: &str = "a1f259d4365ed4320c377ce26f5c8c56dcdc9a89e7b641bfd8eabfbbeac86654";
    const TOY_B: &str = "e5131aadda34c72fc1f4b0effae66b6495973b16729453fbbba4c94db4d68a73";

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
        screen.clicked(Hit::Tick, Some(0));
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
        std::env::set_var(model_install::ADDRESS_ENV, "ftp://models.invalid");
        let screen = ModelScreen::default();
        assert_eq!(settled(&screen).state, State::NoModel);
        std::env::remove_var(model_install::ADDRESS_ENV);
        screen.clicked(Hit::Tick, Some(0));
        until(&screen, "the tick is written", |shown| shown.facts.accepted);
        screen.clicked(Hit::Button(Action::Download), Some(0));
        let shown = settled(&screen);
        assert_eq!(shown.state, State::Failed(Failure::Other { code: -1 }), "the refused download is told");
        // Where nothing downloads (Linux), Install from file is offered instead.
        let offered = if CAN_DOWNLOAD { "Try again" } else { "Install from file…" };
        assert!(buttons(shown.state, &shown.facts).iter().any(|b| b.0 == offered), "{shown:?}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
            screen.clicked(Hit::Tick, Some(0));
            let shown = until(&screen, "the failed tick is told", |shown| matches!(shown.state, State::Failed(f) if f != Failure::Other { code: -1 }));
            assert!(matches!(shown.state, State::Failed(Failure::NoPermission | Failure::Sandbox | Failure::Other { .. })), "{shown:?}");
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        screen.clicked(Hit::Button(Action::Cancel), Some(0));
        assert_eq!(settled(&screen).state, State::NoModel, "the next click clears what was told");
        drop(screen);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An installed model that goes bad afterwards is checked again when the module cannot use it:
    /// damaged, the screen offers Install again; removed, it asks as at the first run.
    #[test]
    fn an_installed_model_that_goes_bad_is_checked_again() {
        let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder("again");
        let (model, bytes) = toy("toy-model", 0, TOY);
        let models: &'static [Model] = vec![model].leak();
        let file = dir.join(model.file_name().unwrap());
        std::fs::write(&file, &bytes).unwrap();
        let screen = ModelScreen::of(models);
        assert_eq!(settled(&screen).state, State::Installed);
        let mut damaged = bytes.clone();
        damaged[100] ^= 1;
        std::fs::write(&file, &damaged).unwrap();
        screen.check_again();
        let look = settled(&screen);
        assert_eq!(look.state, State::Failed(Failure::Damaged));
        // In use, it covers the page with its own page; Back leads to the choice, which has no Close.
        let shown = screen.shown(Some(0)).unwrap();
        assert_eq!((shown.covers(), shown.missing(), shown.model()), (true, true, Some(0)));
        screen.clicked(Hit::Back, Some(0));
        assert_eq!(screen.shown(Some(0)).unwrap().model(), None);
        screen.clicked(Hit::Close, None);
        // Where nothing downloads (Linux), Install from file is offered instead.
        let offered = if CAN_DOWNLOAD { "Install again" } else { "Install from file…" };
        assert!(buttons(look.state, &look.facts).iter().any(|b| b.0 == offered), "{look:?}");
        screen.check_again();
        assert_eq!(settled(&screen).state, State::Failed(Failure::Damaged), "looked at again, and damaged as before");
        std::fs::write(&file, &bytes).unwrap();
        let screen = ModelScreen::of(models);
        assert_eq!(settled(&screen).state, State::Installed);
        std::fs::remove_file(&file).unwrap();
        screen.check_again();
        assert_eq!(settled(&screen).state, State::NoModel, "removed: asked again");
        drop(screen);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The user's way through the choice: a picked file is the model its content says, whatever page
    /// it was picked on, and waits for that model's terms; an install closes its page and is in use;
    /// the user comes back, takes the other one and switches between them, for this session only
    /// where the choice cannot be written.
    #[test]
    fn the_user_installs_two_models_and_switches_between_them() {
        let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder("choice");
        let (a, a_bytes) = toy("toy-a", 0, TOY);
        let (b, b_bytes) = toy("toy-b", 1, TOY_B);
        let (file_a, file_b) = (dir.join("a.bin"), dir.join("b.bin"));
        std::fs::write(&file_a, &a_bytes).unwrap();
        std::fs::write(&file_b, &b_bytes).unwrap();
        let models: &'static [Model] = vec![a, b].leak();
        let screen = ModelScreen::of(models);
        let done = |shown: &Shown| shown.models.iter().all(|m| m.state != State::Checking);
        let shown = wait(&screen, None, "the opening checks end", done);
        assert_eq!((shown.covers(), shown.missing(), shown.model()), (true, true, None), "first the choice");

        // The second model's file, picked on the first one's page: its own terms come first.
        screen.clicked(Hit::Choose(0), None);
        screen.clicked(Hit::Tick, Some(0));
        wait(&screen, None, "the first one's terms", |shown| shown.models[0].facts.accepted);
        screen.clicked(Hit::Button(Action::InstallFromFile), Some(0));
        screen.install_from_file(&file_b);
        let shown = wait(&screen, None, "nothing runs", done);
        assert_eq!((shown.model(), shown.models[1].state), (Some(1), State::NoModel), "its page, and nothing installed");
        assert!(shown.models[1].facts.picked && !shown.models[1].facts.accepted);
        screen.clicked(Hit::Tick, Some(1));
        wait(&screen, None, "the second one's terms", |shown| shown.models[1].facts.accepted);
        screen.install_from_file(&file_b);
        let shown = wait(&screen, None, "the second one is installed", |shown| shown.models[1].state == State::Installed);
        assert!(!shown.covers(), "the page is usable: {shown:?}");
        assert_eq!(model_install::in_use(models), Some(b));

        // Back to the choice, which can be closed, and the first one too.
        screen.open();
        let shown = wait(&screen, Some(1), "looked at again", done);
        assert_eq!((shown.covers(), shown.missing(), shown.model(), shown.used), (true, false, None, Some(1)));
        screen.clicked(Hit::Choose(0), None);
        screen.install_from_file(&file_a);
        let shown = wait(&screen, Some(1), "the first one is installed", |shown| shown.models[0].state == State::Installed);
        assert!(!shown.covers());
        assert_eq!(model_install::in_use(models), Some(a));

        // Switched: shown at once, before Stem Mastering has said so, whose word counts from then on.
        // Its present word is heard before each click: a change of it ends what the switch shows.
        assert_eq!(wait(&screen, Some(0), "said so", |_| true).used, Some(0));
        screen.clicked(Hit::Use(1), None);
        wait(&screen, Some(0), "the second one in use", |shown| shown.used == Some(1) && !shown.session);
        assert_eq!(model_install::in_use(models), Some(b));
        assert_eq!(wait(&screen, Some(1), "said so", |_| true).used, Some(1));
        assert_eq!(wait(&screen, Some(0), "switched elsewhere", |_| true).used, Some(0));
        assert_eq!(wait(&screen, Some(1), "and back", |_| true).used, Some(1));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
            screen.clicked(Hit::Use(0), None);
            wait(&screen, Some(1), "for this session", |shown| shown.used == Some(0) && shown.session);
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
            assert_eq!(model_install::in_use(models), Some(b), "not written");
            stem_master::use_model_in_place(None);
        }
        drop(screen);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
