//! Installs the stem separation models people choose from ([`MODELS`]): download (macOS, Windows),
//! or a file the user picked (everywhere), checked by size and SHA-256, put in place atomically, one
//! installer at a time for each model on the machine. Several can be installed; one is in use
//! ([`in_use`]). No user interface: the stems page shows [`State`] and calls [`Installer`] on the
//! user's clicks. `API.md` beside this crate is the page's guide.
//!
//! Nothing here runs on the audio thread, and nothing leaves the machine without an explicit call
//! ([`Installer::download`]).

#![deny(unsafe_op_in_unsafe_fn)]

mod dir;
mod fetch;
mod install;
#[cfg(target_os = "macos")]
mod macos;
mod pin;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

pub use fetch::address_host;

/// A model file: its name, size, SHA-256 and where it comes from. The file on disk is named
/// `<name>-<first 8 hex>.<ending>`, so a new model (a new hash) never takes an old one's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    /// Letters, digits and `-` only.
    pub name: &'static str,
    /// The file's ending, lowercase letters: `onnx`, or the ending of its maker's own file.
    pub ending: &'static str,
    /// Bytes; more than 0 and below 2^56 (the progress field).
    pub size: u64,
    /// 64 lowercase hex digits.
    pub sha256: &'static str,
    /// Its maker's own address, for a model OpenGrid does not hand on; the others are in
    /// [`MODELS_ADDRESS`].
    pub maker: Option<&'static str>,
}

/// Spleeter, 4 stems, full precision (`crates/stems/tools/make-model.sh`). Its file keeps the name
/// it had as the only model: people have it installed.
pub const SPLEETER: Model = Model {
    name: "stem-model",
    ending: "onnx",
    size: 157_198_893,
    sha256: "2c1630678a5214459a6567ae72f891a184ca667f7a19060d4828b4f1b115b7b9",
    maker: None,
};

/// SCNet (`crates/stems/tools/make-torch-model.sh`).
pub const SCNET: Model = Model {
    name: "scnet",
    ending: "onnx",
    size: 42_895_902,
    sha256: "222701ead8e948dd5f7c6f7bc7f2224f95bd52dca09e78fd49a27953480e08ff",
    maker: None,
};

/// Demucs (htdemucs): the weights exactly as their maker publishes them, and only from there.
pub const DEMUCS: Model = Model {
    name: "demucs",
    ending: "th",
    size: 84_141_911,
    sha256: "8726e21a993978c7ba086d3872e7608d7d5bfca646ca4aca459ffda844faa8b4",
    maker: Some("https://dl.fbaipublicfiles.com/demucs/hybrid_transformer/955717e8-8726e21a.th"),
};

/// The models people choose from, in the page's order. With none noted as in use ([`in_use`]) the
/// first installed one counts: Spleeter, which was there before there was a choice.
pub const MODELS: [Model; 3] = [SPLEETER, SCNET, DEMUCS];

/// The folder on OpenGrid's server with the models OpenGrid hands on, each under its own file name.
/// The one place of the address.
/// shortcut: a placeholder in the reserved `.invalid` domain (never resolves) until the owner names
/// the server; the release cannot be cut before this is the real address.
pub const MODELS_ADDRESS: &str = "https://models.invalid/openlimiter";

/// A folder that replaces [`MODELS_ADDRESS`] and every maker's address when set: a test and
/// developer setting, never for users. Must be `https` in a build.
pub const ADDRESS_ENV: &str = "OPENLIMITER_MODEL_URL";
/// Replaces the models folder when set to an absolute path: a test and developer setting, never for
/// users. The folder named is used as the models folder (made private when an install writes it).
pub const DIR_ENV: &str = "OPENLIMITER_MODEL_DIR";

/// How long dropping an [`Installer`] waits for its worker to end; a worker still running then is
/// left to end on its own (its binary is pinned: `pin.rs`).
pub const DROP_WAIT: Duration = Duration::from_millis(100);

/// Largest model size (the progress payload is 56 bits).
const PAYLOAD: u64 = (1 << 56) - 1;

impl Model {
    /// The installed file's name, `stem-model-2c163067.onnx`; `None` for a malformed model.
    pub fn file_name(&self) -> Option<String> {
        let ending_ok = !self.ending.is_empty() && self.ending.bytes().all(|b| b.is_ascii_lowercase());
        self.stem().filter(|_| ending_ok).map(|stem| format!("{stem}.{}", self.ending))
    }

    /// `<name>-<first 8 hex>`, the base of every file this model has in the folder.
    pub(crate) fn stem(&self) -> Option<String> {
        let name_ok = !self.name.is_empty() && self.name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        let hash_ok = self.sha256.len() == 64 && self.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        let size_ok = self.size > 0 && self.size <= PAYLOAD;
        (name_ok && hash_ok && size_ok).then(|| format!("{}-{}", self.name, &self.sha256[..8]))
    }
}

/// What the installer is doing, polled by the page without waiting (atomics only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No model and no partial download: the first-run screen.
    NoModel,
    /// This installer is downloading: `done` of `total` bytes. `done` never goes back within one
    /// download.
    Downloading { done: u64, total: u64 },
    /// Another OpenLimiter (any host, any format) is installing: `done` is the size of its partial
    /// file. This installer takes the model when it appears.
    OtherInstalling { done: u64, total: u64 },
    /// Checking size and SHA-256: when the page opens (an installed model, about 0.3 s), after a
    /// download and during Install from file.
    Checking,
    /// The model is in the models folder and passed its check ([`load_installed`]).
    Installed,
    /// Install from file into a folder this host may not write: the picked file is checked and
    /// used where it is, for this session ([`Installer::model_path`], [`load_file`]).
    InPlace,
    Failed(Failure),
}

/// Why an install ended without the model. Each has its own message and button on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The server could not be reached (no network, no name, refused, timed out, TLS).
    NoNetwork,
    /// The server answered with this HTTP status instead of the file, or a partial answer that does
    /// not fit (206).
    Server { status: u16 },
    /// A redirect to an address that is not `https`: not followed.
    Insecure,
    /// More than five redirects: not followed.
    Redirects,
    /// The file is not the expected model (size or SHA-256): a download's partial file is removed
    /// where the folder allows it (one that stays is checked again, never trusted); a picked file
    /// is left where it was; nothing is installed.
    NotTheModel,
    /// Not enough room in the models folder.
    DiskFull,
    /// The models folder may not be written (permissions, read-only volume).
    NoPermission,
    /// The host's sandbox refused the write (an `EPERM`): install from another host or from file.
    Sandbox,
    /// The download stopped (connection lost, or Cancel) at `done` of `total`: Resume continues.
    Interrupted { done: u64, total: u64 },
    /// The installed file fails its check: install again.
    Damaged,
    /// Anything else, with the system's error number (or -1).
    Other { code: i32 },
    /// The plug-in's binary could not be kept loaded (`pin.rs`), so no install was started: a
    /// worker must never outlive the code it runs in. Install from another host.
    NotPinned,
}

/// Why a call was not started. Nothing happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The user has not accepted this model's terms ([`Installer::accept_terms`]).
    TermsNotAccepted,
    /// This system has no download backend (Linux): Install from file only.
    NoBackend,
    /// An install, the opening check or a watch is already running in this installer.
    Busy,
    /// No models folder (no home folder in the environment).
    NoFolder,
    /// The address is not a valid `https` address.
    BadAddress,
    /// The model's name, size or hash is malformed.
    BadModel,
}

/// Why a model cannot be loaded ([`load_installed`], [`load_file`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadError {
    NotInstalled,
    /// Wrong size or hash, or not a plain private file: never used.
    Damaged,
}

/// The models folder for this user: `OPENLIMITER_MODEL_DIR` when set to an absolute path (tests and
/// developers), else macOS `~/Library/Application Support/OpenGrid/OpenLimiter/models`, Windows
/// `%LOCALAPPDATA%\OpenGrid\OpenLimiter\models`, elsewhere
/// `$XDG_DATA_HOME/OpenGrid/OpenLimiter/models` (`~/.local/share` without it).
pub fn models_dir() -> Option<PathBuf> {
    let env = |key: &str| std::env::var_os(key).filter(|value| !value.is_empty()).map(PathBuf::from);
    dir_from(env(DIR_ENV), env("HOME"), env("LOCALAPPDATA"), env("XDG_DATA_HOME"))
}

fn dir_from(over: Option<PathBuf>, home: Option<PathBuf>, local: Option<PathBuf>, xdg: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(dir) = over.filter(|dir| dir.is_absolute()) {
        return Some(dir);
    }
    let tail = Path::new("OpenGrid").join("OpenLimiter").join("models");
    let base = if cfg!(target_os = "macos") {
        home.filter(|h| h.is_absolute()).map(|h| h.join("Library").join("Application Support"))
    } else if cfg!(windows) {
        local.filter(|l| l.is_absolute())
    } else {
        xdg.filter(|x| x.is_absolute()).or_else(|| home.filter(|h| h.is_absolute()).map(|h| h.join(".local").join("share")))
    };
    base.map(|base| base.join(tail))
}

/// The address `model` is downloaded from: its maker's, else its file in [`MODELS_ADDRESS`]; with
/// [`ADDRESS_ENV`] set, its file in that folder.
pub fn model_address(model: &Model) -> String {
    let over = std::env::var(ADDRESS_ENV).ok().filter(|a| !a.is_empty());
    match (over, model.maker) {
        (None, Some(maker)) => maker.to_string(),
        (over, _) => format!("{}/{}", over.as_deref().unwrap_or(MODELS_ADDRESS), model.file_name().unwrap_or_default()),
    }
}

/// The model in use, for every host and session of this user: the one installed or switched to last
/// ([`Installer::use_model`]), while its file is there; else the first of `models` that is
/// installed. Reads names and one small file; the model itself is checked by the load
/// ([`load_installed`]). Never on the audio thread.
pub fn in_use(models: &[Model]) -> Option<Model> {
    in_use_in(models, &models_dir()?)
}

fn in_use_in(models: &[Model], path: &Path) -> Option<Model> {
    let dir = dir::Dir::open(path, false).ok()?;
    let there = |model: &&Model| model.file_name().is_some_and(|name| matches!(dir.entry(&name), Ok(Some(_))));
    let noted = install::read_small(&dir, install::IN_USE).unwrap_or_default();
    models.iter().filter(|model| model.sha256 == noted.trim()).find(there).or_else(|| models.iter().find(there)).copied()
}

/// The installed model's bytes, read once and checked by size and SHA-256 (about 0.3 s for the
/// largest): the bytes returned are the bytes checked, so nothing can change between the check
/// and the load. Call it on a worker before every load, never on the audio thread. The file is
/// opened in the models folder without following a link; a damaged file is reported, not used.
pub fn load_installed(model: &Model) -> Result<Vec<u8>, LoadError> {
    load_in(model, &models_dir().ok_or(LoadError::NotInstalled)?)
}

fn load_in(model: &Model, path: &Path) -> Result<Vec<u8>, LoadError> {
    let name = model.file_name().ok_or(LoadError::NotInstalled)?;
    let not_found = |e: io::Error| if e.kind() == io::ErrorKind::NotFound { LoadError::NotInstalled } else { LoadError::Damaged };
    let folder = dir::Dir::open(path, false).map_err(not_found)?;
    let file = folder.file(&name, dir::Mode::Read).map_err(not_found)?;
    read_checked(model, file)
}

/// The same for a given file ([`State::InPlace`]'s): opened without following a link at its name,
/// a plain file, read once and checked.
pub fn load_file(model: &Model, path: &Path) -> Result<Vec<u8>, LoadError> {
    let file = install::open_no_follow(path).map_err(|e| if e.kind() == io::ErrorKind::NotFound { LoadError::NotInstalled } else { LoadError::Damaged })?;
    if !file.metadata().is_ok_and(|meta| meta.is_file()) || install::clear_non_blocking(&file).is_err() {
        return Err(LoadError::Damaged);
    }
    read_checked(model, file)
}

fn read_checked(model: &Model, file: std::fs::File) -> Result<Vec<u8>, LoadError> {
    if model.stem().is_none() || !file.metadata().is_ok_and(|meta| meta.len() == model.size) {
        return Err(LoadError::Damaged);
    }
    let mut bytes = Vec::new();
    // A model too big for this process's memory is a refusal, not an abort.
    bytes.try_reserve_exact(model.size as usize).map_err(|_| LoadError::Damaged)?;
    file.take(model.size + 1).read_to_end(&mut bytes).map_err(|_| LoadError::Damaged)?;
    if bytes.len() as u64 != model.size || hex(&Sha256::digest(&bytes)) != model.sha256 {
        return Err(LoadError::Damaged);
    }
    Ok(bytes)
}

/// SHA-256 of a reader, as lowercase hex, reading at most `limit + 1` bytes (more than `limit`:
/// `None`). Stops with `None` when `cancel` is raised. `pause` after each piece (tests: a slow disk).
fn hash_reader(reader: &mut dyn Read, limit: u64, cancel: Option<&AtomicBool>, pause: Duration) -> io::Result<Option<String>> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Ok(None);
        }
        let want = (limit - total).saturating_add(1).min(buf.len() as u64) as usize;
        let n = match reader.read(&mut buf[..want]) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        total += n as u64;
        if total > limit {
            return Ok(None);
        }
        hasher.update(&buf[..n]);
        let until = Instant::now() + pause;
        while Instant::now() < until && !cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    Ok(Some(hex(&hasher.finalize())))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Installs one model. Make one per page (or per plugin instance): it requests nothing and writes
/// nothing until the page calls [`Installer::download`] or [`Installer::install_from_file`] on a
/// click. Its first state is found on its own thread (`Checking` until then): the model checked by
/// hash, a partial download, the terms, another OpenLimiter installing ([`State::OtherInstalling`]).
pub struct Installer {
    model: Model,
    options: Arc<install::Options>,
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// The state the installer's thread publishes and the page polls: the whole [`State`] in one
/// atomic word (phase, failure kind, and a 56-bit payload: bytes done, the HTTP status or the error
/// number), so a read is never torn and never waits.
#[derive(Default)]
pub(crate) struct Shared {
    word: AtomicU64,
    /// The state before the running job, which a cancelled check returns to.
    before: AtomicU64,
    pub(crate) cancel: AtomicBool,
    running: Mutex<bool>,
    ended: Condvar,
    /// Whether this user accepted this model's terms (read by the opening check; set by the tick).
    pub(crate) terms: AtomicBool,
    pub(crate) in_place: Mutex<Option<PathBuf>>,
}

impl Installer {
    /// An installer for `model` in [`models_dir`], downloading from [`model_address`] with this
    /// system's backend (none on Linux).
    pub fn new(model: Model) -> Self {
        Self::with_options(model, install::Options::from_env(&model))
    }

    fn with_options(model: Model, options: install::Options) -> Self {
        let mut installer = Self { model, options: Arc::new(options), shared: Arc::new(Shared::default()), thread: None };
        if installer.check_start().is_ok() {
            installer.shared.publish(State::Checking);
            installer.spawn(install::Job::Open, State::NoModel);
        } else {
            installer.shared.publish(State::NoModel);
        }
        installer
    }

    /// The current state. Never waits.
    pub fn state(&self) -> State {
        self.shared.state(self.model.size)
    }

    /// Where the model is: the installed file in [`State::Installed`], the picked file in
    /// [`State::InPlace`], else `None`. For messages and for [`load_file`]; the loader loads the
    /// installed model with [`load_installed`].
    pub fn model_path(&self) -> Option<PathBuf> {
        match self.state() {
            State::Installed => self.options.dir.as_ref().zip(self.model.file_name()).map(|(dir, name)| dir.join(name)),
            State::InPlace => self.shared.in_place.lock().ok().and_then(|p| p.clone()),
            _ => None,
        }
    }

    /// The models folder this installer uses, for the page's messages.
    pub fn folder(&self) -> Option<&Path> {
        self.options.dir.as_deref()
    }

    /// The address it downloads from, shown in full and copyable on the page.
    pub fn address(&self) -> &str {
        &self.options.address
    }

    /// Whether this user accepted this model's terms (a small file beside the model, one per model:
    /// a model with a new hash asks again). Read by the opening check; never touches a file.
    pub fn terms_accepted(&self) -> bool {
        self.shared.terms.load(Ordering::Acquire)
    }

    /// Records that this user accepted this model's terms (the page's tick): one small private file
    /// in the models folder, written through a temporary of its own; requests nothing.
    pub fn accept_terms(&self) -> Result<(), Failure> {
        let dir = self.options.dir.as_ref().ok_or(Failure::Other { code: -1 })?;
        install::accept_terms(&self.model, dir).map_err(|e| install::failure_of(&e))?;
        self.shared.terms.store(true, Ordering::Release);
        Ok(())
    }

    /// Takes this installed model into use, in every host and session ([`in_use`]); an install that
    /// ends well has done it. One small private file in the models folder, written like the terms.
    pub fn use_model(&self) -> Result<(), Failure> {
        let dir = self.options.dir.as_ref().ok_or(Failure::Other { code: -1 })?;
        install::note_in_use(&self.model, dir).map_err(|e| install::failure_of(&e))
    }

    /// Download (or Resume, by an HTTP range where the server shows it is the same file) on the
    /// user's click, on a thread of its own. The only call that sends a request.
    pub fn download(&mut self) -> Result<(), Refused> {
        self.check_start()?;
        if !self.terms_accepted() {
            return Err(Refused::TermsNotAccepted);
        }
        // The address first: its rule holds on every system, with a backend or without.
        if fetch::check_address(&self.options.address).is_none() {
            return Err(Refused::BadAddress);
        }
        if self.options.backend.is_none() {
            return Err(Refused::NoBackend);
        }
        self.spawn(install::Job::Download, self.state());
        Ok(())
    }

    /// Install from a file the user picked: copied into a staging file of its own, checked by size
    /// and SHA-256, synced and renamed into place. A file that is not the model is refused; the
    /// picked file is never changed.
    pub fn install_from_file(&mut self, path: &Path) -> Result<(), Refused> {
        self.check_start()?;
        self.spawn(install::Job::FromFile(path.to_path_buf()), self.state());
        Ok(())
    }

    /// Stops a download (its partial file stays for Resume), an install from file, a check or a
    /// watch. Returns at once; the state follows when the thread has stopped: at once while bytes
    /// come or a file is checked, else when the system call it is in returns (API.md, "Closing").
    pub fn cancel(&self) {
        self.shared.cancel.store(true, Ordering::Release);
    }

    fn check_start(&self) -> Result<(), Refused> {
        if self.model.file_name().is_none() {
            return Err(Refused::BadModel);
        }
        if self.options.dir.is_none() {
            return Err(Refused::NoFolder);
        }
        if self.shared.running.lock().map_or(true, |running| *running) {
            return Err(Refused::Busy);
        }
        Ok(())
    }

    /// Starts `job` on the installer's thread; `before` is what a cancelled check returns to. Only
    /// once this binary is pinned: a worker may outlive the drop (see `pin.rs`). If it cannot be
    /// pinned, nothing starts and the state says so.
    fn spawn(&mut self, job: install::Job, before: State) {
        #[cfg(test)]
        let pinned = !self.options.fail_pin && pin::pin();
        #[cfg(not(test))]
        let pinned = pin::pin();
        if !pinned {
            self.shared.publish(State::Failed(Failure::NotPinned));
            return;
        }
        // The last job's thread has ended (it was not running): collect it.
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        self.shared.before.store(encode(before), Ordering::Release);
        self.shared.cancel.store(false, Ordering::Release);
        self.shared.set_running(true);
        let (model, options, shared) = (self.model, self.options.clone(), self.shared.clone());
        let spawned = std::thread::Builder::new().name("model-install".into()).spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| install::run(&model, &options, &shared, job)));
            shared.publish(outcome.unwrap_or(State::Failed(Failure::Other { code: -1 })));
            shared.set_running(false);
        });
        match spawned {
            Ok(handle) => self.thread = Some(handle),
            Err(e) => {
                self.shared.publish(State::Failed(install::failure_of(&e)));
                self.shared.set_running(false);
            }
        }
    }

    /// Waits for the thread to end, at most `bound`; whether it ended (and was joined).
    fn finish(&mut self, bound: Duration) -> bool {
        let ended = self.shared.wait_ended(bound);
        if ended {
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
        ended
    }

    #[cfg(test)]
    fn wait(&mut self) {
        self.finish(Duration::from_secs(600));
    }
}

impl Drop for Installer {
    /// Cancels what runs (a download keeps its partial file) and waits for the thread to end, at
    /// most [`DROP_WAIT`] (100 ms), so that closing the editor never holds the host's UI thread
    /// longer. A thread still running then (a request waiting for its timeout, a slow disk) is left
    /// to end on its own: it exists only once this binary is pinned (`spawn`), so its code stays
    /// mapped, and it touches nothing but the files of its job and its own shared state.
    fn drop(&mut self) {
        self.cancel();
        self.finish(DROP_WAIT);
    }
}

fn encode(state: State) -> u64 {
    let (phase, kind, payload): (u8, u8, u64) = match state {
        State::NoModel => (NO_MODEL, 0, 0),
        State::Downloading { done, .. } => (DOWNLOADING, 0, done),
        State::OtherInstalling { done, .. } => (OTHER, 0, done),
        State::Checking => (CHECKING, 0, 0),
        State::Installed => (INSTALLED, 0, 0),
        State::InPlace => (IN_PLACE, 0, 0),
        State::Failed(failure) => match failure {
            Failure::NoNetwork => (FAILED, 0, 0),
            Failure::Server { status } => (FAILED, 1, u64::from(status)),
            Failure::Insecure => (FAILED, 2, 0),
            Failure::NotTheModel => (FAILED, 3, 0),
            Failure::DiskFull => (FAILED, 4, 0),
            Failure::NoPermission => (FAILED, 5, 0),
            Failure::Sandbox => (FAILED, 6, 0),
            Failure::Interrupted { done, .. } => (FAILED, 7, done),
            Failure::Damaged => (FAILED, 8, 0),
            Failure::Other { code } => (FAILED, 9, u64::from(code as u32)),
            Failure::Redirects => (FAILED, 10, 0),
            Failure::NotPinned => (FAILED, 11, 0),
        },
    };
    (u64::from(phase) << 60) | (u64::from(kind) << 56) | (payload & PAYLOAD)
}

fn decode(word: u64, total: u64) -> State {
    let (phase, kind, payload) = ((word >> 60) as u8, (word >> 56) as u8 & 0xf, word & PAYLOAD);
    match phase {
        NO_MODEL => State::NoModel,
        DOWNLOADING => State::Downloading { done: payload, total },
        OTHER => State::OtherInstalling { done: payload, total },
        CHECKING => State::Checking,
        INSTALLED => State::Installed,
        IN_PLACE => State::InPlace,
        _ => State::Failed(match kind {
            0 => Failure::NoNetwork,
            1 => Failure::Server { status: payload as u16 },
            2 => Failure::Insecure,
            3 => Failure::NotTheModel,
            4 => Failure::DiskFull,
            5 => Failure::NoPermission,
            6 => Failure::Sandbox,
            7 => Failure::Interrupted { done: payload, total },
            8 => Failure::Damaged,
            10 => Failure::Redirects,
            11 => Failure::NotPinned,
            _ => Failure::Other { code: payload as u32 as i32 },
        }),
    }
}

const NO_MODEL: u8 = 0;
const DOWNLOADING: u8 = 1;
const OTHER: u8 = 2;
const CHECKING: u8 = 3;
const INSTALLED: u8 = 4;
const IN_PLACE: u8 = 5;
const FAILED: u8 = 6;

impl Shared {
    pub(crate) fn publish(&self, state: State) {
        self.word.store(encode(state), Ordering::Release);
    }

    fn state(&self, total: u64) -> State {
        decode(self.word.load(Ordering::Acquire), total)
    }

    /// The state before the running job.
    pub(crate) fn before(&self) -> State {
        // The total is filled in by `state()`'s reader; here it only rides along.
        decode(self.before.load(Ordering::Acquire), PAYLOAD)
    }

    fn set_running(&self, value: bool) {
        if let Ok(mut running) = self.running.lock() {
            *running = value;
            self.ended.notify_all();
        }
    }

    /// Waits until no job runs, at most `bound`; whether none runs.
    fn wait_ended(&self, bound: Duration) -> bool {
        let deadline = Instant::now() + bound;
        let Ok(mut running) = self.running.lock() else { return false };
        while *running {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            running = match self.ended.wait_timeout(running, left) {
                Ok((running, _)) => running,
                Err(_) => return false,
            };
        }
        true
    }
}
