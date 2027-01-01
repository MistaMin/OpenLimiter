//! The installer's thread: opening (the first state, by a check), the lock, the download into
//! `.part`, install from file through a staging file of its own, the check, the sync and the
//! rename, and following another installer.
//!
//! What each step leaves when it fails or the process dies there (`API.md`, "What a failure
//! leaves"): nothing, or a `.part` that the next Download resumes safely (with its validator) or
//! checks again from its start, or a temporary that the next opening removes.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::dir::{Dir, Mode};
use crate::fetch::{self, Fetch, FetchError, Head, Sink, MAX_HEADER};
use crate::{hash_reader, Failure, Model, Shared, State};

/// The file in the models folder that says which model is in use: its whole SHA-256.
pub(crate) const IN_USE: &str = "in-use";
/// How often a watcher looks at another installer's files.
const WATCH_PERIOD: Duration = Duration::from_millis(100);
/// A temporary this old whose writer holds no lock on it was left by a crash.
const STALE_AFTER: Duration = Duration::from_secs(60);

pub(crate) struct Options {
    pub dir: Option<PathBuf>,
    pub address: String,
    pub backend: Option<Arc<dyn Fetch>>,
    /// Test builds: fail the download's writes with this OS error after this many bytes.
    #[cfg(test)]
    pub fault: Option<(u64, i32)>,
    /// Test builds: a pause after each hashed piece (a slow disk).
    #[cfg(test)]
    pub slow: Duration,
    /// Test builds: act as if this binary could not be pinned.
    #[cfg(test)]
    pub fail_pin: bool,
}

impl Options {
    pub fn from_env(model: &Model) -> Self {
        Self {
            dir: crate::models_dir(),
            address: crate::model_address(model),
            backend: fetch::system_backend(),
            #[cfg(test)]
            fault: None,
            #[cfg(test)]
            slow: Duration::ZERO,
            #[cfg(test)]
            fail_pin: false,
        }
    }

    fn pause(&self) -> Duration {
        #[cfg(test)]
        return self.slow;
        #[cfg(not(test))]
        Duration::ZERO
    }
}

pub(crate) enum Job {
    /// The first state: what the folder holds, checked by hash; the terms; another installer.
    Open,
    Download,
    FromFile(PathBuf),
}

/// The names of one model's files in the folder.
pub(crate) struct Names {
    pub model: String,
    pub part: String,
    pub validator: String,
    pub terms: String,
    /// The lock every installer of this model on the machine takes.
    pub lock: String,
    stem: String,
}

impl Names {
    pub fn of(model: &Model) -> Option<Self> {
        let (stem, file) = (model.stem()?, model.file_name()?);
        Some(Self {
            part: format!("{file}.part"),
            validator: format!("{file}.part.validator"),
            model: file,
            terms: format!("{stem}.terms"),
            lock: format!(".{stem}.lock"),
            stem,
        })
    }

    /// A new temporary's name: `<stem>.tmp-<kind>-<process>-<count>-<nanoseconds>`.
    fn temporary(&self, kind: &str) -> String {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let count = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        format!("{}.tmp-{kind}-{}-{count}-{nanos}", self.stem, std::process::id())
    }

    fn is_temporary(&self, name: &str) -> bool {
        name.strip_prefix(self.stem.as_str()).is_some_and(|rest| rest.starts_with(".tmp-"))
    }
}

pub(crate) fn run(model: &Model, options: &Options, shared: &Shared, job: Job) -> State {
    let (Some(path), Some(names)) = (options.dir.as_deref(), Names::of(model)) else {
        return State::Failed(Failure::Other { code: -1 });
    };
    let state = match job {
        Job::Open => return open(model, options, path, &names, shared),
        Job::Download => match Dir::open(path, true) {
            Ok(dir) => match take_lock(model, options, &dir, &names, shared, true) {
                Taken::Lock(lock) => {
                    let state = download(model, options, &dir, &names, shared);
                    drop(lock);
                    state
                }
                Taken::Done(state) => state,
            },
            Err(e) => State::Failed(failure_of(&e)),
        },
        Job::FromFile(source) => from_file(model, options, path, &names, &source, shared),
    };
    if state == State::Installed {
        // The user asked for this model: it is the one in use from now on. Where that cannot be
        // noted it is installed all the same, and the page offers to use it.
        let _ = note_in_use(model, path);
    }
    state
}

/// The page's first state, decided on this thread: the model checked by hash, else a partial
/// download, else nothing; the terms read; temporaries of a crash removed; another installer followed.
fn open(model: &Model, options: &Options, path: &Path, names: &Names, shared: &Shared) -> State {
    let dir = match Dir::open(path, false) {
        Ok(dir) => dir,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return State::NoModel,
        Err(e) => return State::Failed(failure_of(&e)),
    };
    // Only ever set: a tick while this check runs is not undone.
    if read_terms(model, &dir, names) {
        shared.terms.store(true, Ordering::Release);
    }
    clean_temporaries(&dir, names);
    if lock_is_held(&dir, names) {
        match take_lock(model, options, &dir, names, shared, false) {
            Taken::Lock(lock) => drop(lock),
            Taken::Done(state) => return state,
        }
    }
    checked(model, options, &dir, names, shared)
}

/// What the folder holds, the model checked by size and SHA-256 (not by its size alone).
fn checked(model: &Model, options: &Options, dir: &Dir, names: &Names, shared: &Shared) -> State {
    match dir.entry(&names.model) {
        Ok(Some(_)) => {
            shared.publish(State::Checking);
            match dir.file(&names.model, Mode::Read).and_then(|mut file| check_file(model, &mut file, Some(shared), options.pause())) {
                Ok(Check::Model) => State::Installed,
                Ok(Check::Cancelled) => shared.before(),
                _ => State::Failed(Failure::Damaged),
            }
        }
        Ok(None) => partial(model, dir, names),
        Err(e) => State::Failed(failure_of(&e)),
    }
}

/// A partial download is `Failed(Interrupted)`, so the page's first button is Resume.
fn partial(model: &Model, dir: &Dir, names: &Names) -> State {
    match dir.entry(&names.part) {
        Ok(Some(entry)) if entry.plain && entry.len > 0 => State::Failed(Failure::Interrupted { done: entry.len.min(model.size), total: model.size }),
        _ => State::NoModel,
    }
}

/// Whether another installer holds this model's lock now (opens the lock file only if it exists).
pub(crate) fn lock_is_held(dir: &Dir, names: &Names) -> bool {
    let Ok(file) = dir.file(&names.lock, Mode::Read) else { return false };
    matches!(file.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock))
}

enum Taken {
    Lock(File),
    Done(State),
}

/// Takes the model's install lock, or, while another installer holds it, follows that one:
/// its partial file's size, and its model when it appears (checked by hash). `create`: make the
/// lock file (an install); a watch only opens an existing one.
fn take_lock(model: &Model, options: &Options, dir: &Dir, names: &Names, shared: &Shared, create: bool) -> Taken {
    let mut checked: Option<(u64, SystemTime)> = None;
    loop {
        if shared.cancel.load(Ordering::Acquire) {
            return Taken::Done(shared.before());
        }
        let file = match dir.file(&names.lock, if create { Mode::Update } else { Mode::Read }) {
            Ok(file) => file,
            Err(e) if !create && e.kind() == io::ErrorKind::NotFound => return Taken::Done(partial(model, dir, names)),
            Err(e) => return Taken::Done(State::Failed(failure_of(&e))),
        };
        match file.try_lock() {
            Ok(()) => return Taken::Lock(file),
            Err(std::fs::TryLockError::WouldBlock) => {}
            Err(std::fs::TryLockError::Error(e)) => return Taken::Done(State::Failed(failure_of(&e))),
        }
        drop(file);
        // Someone else installs: take its model when it is there and whole.
        if let Ok(Some(entry)) = dir.entry(&names.model) {
            let stamp = (entry.len, entry.modified);
            if entry.plain && entry.len == model.size && checked != Some(stamp) {
                checked = Some(stamp);
                let check = dir.file(&names.model, Mode::Read).and_then(|mut file| check_file(model, &mut file, Some(shared), options.pause()));
                if matches!(check, Ok(Check::Model)) {
                    return Taken::Done(State::Installed);
                }
            }
        }
        let done = dir.entry(&names.part).ok().flatten().map_or(0, |entry| entry.len.min(model.size));
        shared.publish(State::OtherInstalling { done, total: model.size });
        std::thread::sleep(WATCH_PERIOD);
    }
}

/// The result of checking a file against the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Check {
    Model,
    NotModel,
    Cancelled,
}

/// Checks an open file from its start by size and SHA-256, and leaves it at its start. With
/// `shared`, its Cancel stops the check between pieces.
pub(crate) fn check_file(model: &Model, file: &mut File, shared: Option<&Shared>, pause: Duration) -> io::Result<Check> {
    if file.metadata()?.len() != model.size {
        return Ok(Check::NotModel);
    }
    file.seek(SeekFrom::Start(0))?;
    let cancel = shared.map(|s| &s.cancel);
    let hash = hash_reader(file, model.size, cancel, pause)?;
    file.seek(SeekFrom::Start(0))?;
    Ok(match hash {
        Some(hash) if hash == model.sha256 => Check::Model,
        None if cancel.is_some_and(|c| c.load(Ordering::Acquire)) => Check::Cancelled,
        _ => Check::NotModel,
    })
}

/// Download into `.part` (resuming what it holds, where the server can show it is the same file),
/// check, sync, rename. Holds the lock.
fn download(model: &Model, options: &Options, dir: &Dir, names: &Names, shared: &Shared) -> State {
    let Some(backend) = options.backend.as_ref() else { return State::Failed(Failure::Other { code: -1 }) };
    // Already there and whole (another installer finished, or a second click): nothing to fetch.
    if let Ok(Some(_)) = dir.entry(&names.model) {
        shared.publish(State::Checking);
        match dir.file(&names.model, Mode::Read).and_then(|mut file| check_file(model, &mut file, Some(shared), options.pause())) {
            Ok(Check::Model) => return State::Installed,
            Ok(Check::Cancelled) => return shared.before(),
            // A damaged model is replaced by the download.
            _ => {}
        }
    }
    let mut part = match dir.file(&names.part, Mode::Update) {
        Ok(file) => file,
        Err(e) => return State::Failed(failure_of(&e)),
    };
    let mut offset = match part.metadata() {
        Ok(meta) => meta.len(),
        Err(e) => return State::Failed(failure_of(&e)),
    };
    let validator = if offset > 0 { read_small(dir, &names.validator) } else { None };
    // Resume only what the server can show to be the same file (If-Range); else from the start.
    if offset > model.size || (offset > 0 && offset < model.size && validator.is_none()) {
        offset = 0;
    }
    if offset == 0 {
        let _ = dir.remove(&names.validator);
    }
    if let Err(e) = part.set_len(offset).and_then(|()| part.seek(SeekFrom::Start(offset)).map(|_| ())) {
        return State::Failed(failure_of(&e));
    }
    if offset < model.size {
        shared.publish(State::Downloading { done: offset, total: model.size });
        let mut writer = Writer {
            part: &mut part,
            dir,
            validator: &names.validator,
            offset,
            size: model.size,
            shared,
            failure: None,
            head_seen: false,
            shown: offset,
            fresh: None,
            #[cfg(test)]
            fault: options.fault,
        };
        let if_range = if offset > 0 { validator.as_deref() } else { None };
        let result = backend.get(&options.address, offset, if_range, &shared.cancel, &mut writer);
        let (head_seen, written, failure, fresh) = (writer.head_seen, writer.offset, writer.failure, writer.fresh.take());
        offset = written;
        // A file begun from its start keeps what identifies it on the server, for a later Resume;
        // without one, a Resume starts over.
        if let Some(fresh) = fresh {
            let _ = dir.remove(&names.validator);
            if let (Some(value), true) = (fresh, offset > 0) {
                let _ = write_small(dir, names, &names.validator, value.as_bytes());
            }
        }
        let interrupted = State::Failed(Failure::Interrupted { done: offset, total: model.size });
        match result {
            Ok(()) if offset == model.size => {}
            Ok(()) | Err(FetchError::Cancelled) => return interrupted,
            Err(FetchError::Network(_)) if head_seen => return interrupted,
            Err(FetchError::Network(_)) => return State::Failed(Failure::NoNetwork),
            Err(FetchError::Insecure) => return State::Failed(Failure::Insecure),
            Err(FetchError::Redirects) => return State::Failed(Failure::Redirects),
            Err(FetchError::Stopped) => {
                let failure = failure.unwrap_or(Failure::Other { code: -1 });
                // What was written for a refused file, or a write that failed, does not stay. A
                // refused response (an HTTP status, a range that does not fit) leaves `.part` as it was.
                if !matches!(failure, Failure::Server { .. }) {
                    drop(part);
                    let _ = dir.remove(&names.part);
                    let _ = dir.remove(&names.validator);
                }
                return State::Failed(failure);
            }
        }
    }
    match finish(model, options, part, dir, &names.part, names, shared) {
        Finished::Done(state) => {
            if state == State::Installed {
                let _ = dir.remove(&names.validator);
            }
            state
        }
        // A whole `.part` stays: the next Download checks it again without a request.
        Finished::Cancelled => State::Failed(Failure::Interrupted { done: offset.min(model.size), total: model.size }),
        Finished::NotTheModel => {
            let _ = dir.remove(&names.part);
            let _ = dir.remove(&names.validator);
            State::Failed(Failure::NotTheModel)
        }
    }
}

enum Finished {
    Done(State),
    Cancelled,
    NotTheModel,
}

/// Checks the whole file `from` (open as `file`) by size and hash, syncs it, renames it to the
/// model's name and checks that the file now under that name is the one that was checked.
fn finish(model: &Model, options: &Options, mut file: File, dir: &Dir, from: &str, names: &Names, shared: &Shared) -> Finished {
    shared.publish(State::Checking);
    match file.sync_all().and_then(|()| check_file(model, &mut file, Some(shared), options.pause())) {
        Ok(Check::Model) => {}
        Ok(Check::Cancelled) => return Finished::Cancelled,
        Ok(Check::NotModel) => return Finished::NotTheModel,
        Err(e) => return Finished::Done(State::Failed(failure_of(&e))),
    }
    // The rename moves the checked file itself, replaces a link at the model's name and never
    // writes through it.
    if let Err(e) = dir.rename(&file, from, &names.model) {
        return Finished::Done(State::Failed(failure_of(&e)));
    }
    match dir.same(&file, &names.model) {
        Ok(true) => {}
        Ok(false) => return Finished::Done(State::Failed(Failure::Damaged)),
        Err(e) => return Finished::Done(State::Failed(failure_of(&e))),
    }
    if let Err(e) = dir.sync() {
        return Finished::Done(State::Failed(failure_of(&e)));
    }
    Finished::Done(State::Installed)
}

/// The download's sink: writes `.part` from `offset`, refuses what cannot be the model before a
/// byte of it is written.
struct Writer<'a> {
    part: &'a mut File,
    dir: &'a Dir,
    /// The name of what identified `.part` on the server.
    validator: &'a str,
    offset: u64,
    size: u64,
    shared: &'a Shared,
    failure: Option<Failure>,
    head_seen: bool,
    /// The progress shown: never goes back within one download, even when a 200 restarts it.
    shown: u64,
    /// After a 200: what identifies the file on the server (or nothing), to keep with `.part`.
    fresh: Option<Option<String>>,
    #[cfg(test)]
    fault: Option<(u64, i32)>,
}

impl Writer<'_> {
    fn fail(&mut self, failure: Failure) -> bool {
        self.failure = Some(failure);
        false
    }
}

impl Sink for Writer<'_> {
    fn head(&mut self, head: &Head) -> bool {
        self.head_seen = true;
        match head.status {
            200 => {
                // The whole file: its length, when given, is the model's.
                if head.length.is_some_and(|length| length != self.size) {
                    return self.fail(Failure::NotTheModel);
                }
                // From the start, whatever `.part` held (no ranges, or the file changed: If-Range).
                // The old validator goes first, made durable, so that a crash cannot leave it
                // beside new bytes.
                if self.offset > 0 {
                    let restart = (self.dir.remove(self.validator))
                        .and_then(|()| self.dir.sync())
                        .and_then(|()| self.part.set_len(0))
                        .and_then(|()| self.part.seek(SeekFrom::Start(0)));
                    if let Err(e) = restart {
                        return self.fail(failure_of(&e));
                    }
                    self.offset = 0;
                }
                self.fresh = Some(head.validator.clone());
            }
            // The rest of this file, checked whole before a byte is appended: from `offset` to its
            // end, of the model's size, and a length that agrees.
            206 if self.offset > 0 => {
                let fits = head.range.is_some_and(|r| r.first == self.offset && r.last.checked_add(1) == Some(self.size) && r.total == Some(self.size));
                if !fits || head.length.is_some_and(|length| length != self.size - self.offset) {
                    return self.fail(Failure::Server { status: 206 });
                }
            }
            status => return self.fail(Failure::Server { status }),
        }
        true
    }

    fn body(&mut self, bytes: &[u8]) -> bool {
        let end = self.offset.saturating_add(bytes.len() as u64);
        if end > self.size {
            return self.fail(Failure::NotTheModel);
        }
        #[cfg(test)]
        if let Some((after, errno)) = self.fault {
            if end > after {
                return self.fail(failure_of(&io::Error::from_raw_os_error(errno)));
            }
        }
        if let Err(e) = self.part.write_all(bytes) {
            return self.fail(failure_of(&e));
        }
        self.offset = end;
        self.shown = self.shown.max(end);
        self.shared.publish(State::Downloading { done: self.shown, total: self.size });
        true
    }
}

/// Install from a picked file. The file is opened so that a pipe or a device cannot block, and
/// refused at once unless it is a plain file of the model's size. It is copied into a staging file
/// of its own (never the download's `.part`, never the picked file) without the install lock, so
/// a slow source holds up nobody; the lock is taken for the check and the rename only.
fn from_file(model: &Model, options: &Options, path: &Path, names: &Names, source: &Path, shared: &Shared) -> State {
    shared.publish(State::Checking);
    let mut input = match open_source(source) {
        Ok(file) => file,
        Err(e) => return State::Failed(failure_of(&e)),
    };
    match input.metadata() {
        Ok(meta) if meta.is_file() && meta.len() == model.size => {}
        Ok(_) => return State::Failed(Failure::NotTheModel),
        Err(e) => return State::Failed(failure_of(&e)),
    }
    if let Err(e) = clear_non_blocking(&input) {
        return State::Failed(failure_of(&e));
    }
    let dir = match Dir::open(path, true) {
        Ok(dir) => dir,
        Err(e) => return in_place(model, options, input, source, failure_of(&e), shared),
    };
    let staging_name = names.temporary("import");
    let mut staging = match dir.file(&staging_name, Mode::CreateNew) {
        Ok(file) => file,
        Err(e) => return in_place(model, options, input, source, failure_of(&e), shared),
    };
    // Locked while it is written: a cleaner leaves a locked temporary alone.
    let _ = staging.try_lock();
    let copied = copy_limited(&mut input, &mut staging, model.size, shared);
    let drop_staging = || {
        let _ = dir.remove(&staging_name);
    };
    match copied {
        Ok(true) => {}
        Ok(false) => {
            drop(staging);
            drop_staging();
            return if shared.cancel.load(Ordering::Acquire) { shared.before() } else { State::Failed(Failure::NotTheModel) };
        }
        Err(e) => {
            drop(staging);
            drop_staging();
            return in_place(model, options, input, source, failure_of(&e), shared);
        }
    }
    let lock = match take_lock(model, options, &dir, names, shared, true) {
        Taken::Lock(lock) => lock,
        Taken::Done(state) => {
            drop(staging);
            drop_staging();
            return match state {
                State::Failed(failure @ (Failure::NoPermission | Failure::Sandbox)) => in_place(model, options, input, source, failure, shared),
                other => other,
            };
        }
    };
    let finished = finish(model, options, staging, &dir, &staging_name, names, shared);
    // Gone after a rename; otherwise it goes now.
    drop_staging();
    let state = match finished {
        Finished::Done(State::Installed) => {
            // A partial download is of no use now, unless it is the very file picked: a picked
            // file is never deleted.
            if dir.same(&input, &names.part).is_ok_and(|same| !same) {
                let _ = dir.remove(&names.part);
            }
            let _ = dir.remove(&names.validator);
            State::Installed
        }
        // The picked file is checked where it is without the lock, which a slow source would hold.
        Finished::Done(State::Failed(failure @ (Failure::NoPermission | Failure::Sandbox))) => {
            drop(lock);
            return in_place(model, options, input, source, failure, shared);
        }
        Finished::Done(state) => state,
        Finished::Cancelled => shared.before(),
        Finished::NotTheModel => State::Failed(Failure::NotTheModel),
    };
    drop(lock);
    state
}

/// Copies at most `limit` bytes; `false` when the source is longer or the copy was cancelled.
/// Never reads more than one byte past `limit`.
fn copy_limited(input: &mut File, output: &mut File, limit: u64, shared: &Shared) -> io::Result<bool> {
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        if shared.cancel.load(Ordering::Acquire) {
            return Ok(false);
        }
        let want = (limit - total + 1).min(buf.len() as u64) as usize;
        let n = match input.read(&mut buf[..want]) {
            Ok(0) => return Ok(total == limit),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        total += n as u64;
        if total > limit {
            return Ok(false);
        }
        output.write_all(&buf[..n])?;
    }
}

/// The models folder cannot be written at some step (its permission, or the sandbox): check the
/// picked file through the handle already open and use it where it is, for this session.
fn in_place(model: &Model, options: &Options, mut input: File, source: &Path, failure: Failure, shared: &Shared) -> State {
    if !matches!(failure, Failure::NoPermission | Failure::Sandbox) {
        return State::Failed(failure);
    }
    shared.publish(State::Checking);
    match check_file(model, &mut input, Some(shared), options.pause()) {
        Ok(Check::Model) => {
            // The real path, so the loader opens it without following a link.
            let path = std::fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
            if let Ok(mut slot) = shared.in_place.lock() {
                *slot = Some(path);
            }
            State::InPlace
        }
        Ok(Check::Cancelled) => shared.before(),
        _ => State::Failed(Failure::NotTheModel),
    }
}

/// Opens a picked file for reading so that a pipe or a device cannot block the open (Unix:
/// `O_NONBLOCK`). The caller checks the kind on the opened handle before reading.
pub(crate) fn open_source(path: &Path) -> io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NONBLOCK | libc::O_CLOEXEC);
    options.open(path)
}

/// Opens a file for reading without following a link at its name, so that a pipe cannot block.
pub(crate) fn open_no_follow(path: &Path) -> io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    // FILE_FLAG_OPEN_REPARSE_POINT: a link itself, never its target.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x0020_0000);
    let file = options.open(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if file.metadata()?.file_attributes() & 0x400 != 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a link"));
        }
    }
    Ok(file)
}

/// Reads normally again after an open with `O_NONBLOCK` (a plain file, checked by the caller).
pub(crate) fn clear_non_blocking(file: &File) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let fd = file.as_raw_fd();
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags & !libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    #[cfg(not(unix))]
    let _ = file;
    Ok(())
}

/// Whether this user accepted this model's terms: the terms file holds the model's whole hash.
/// Reads at most 257 bytes.
pub(crate) fn read_terms(model: &Model, dir: &Dir, names: &Names) -> bool {
    let Ok(file) = dir.file(&names.terms, Mode::Read) else { return false };
    let mut text = String::new();
    if file.take(257).read_to_string(&mut text).is_err() || text.len() > 256 {
        return false;
    }
    text.trim() == model.sha256
}

/// Records the terms (the page's tick): an exclusively made temporary, synced and renamed over.
pub(crate) fn accept_terms(model: &Model, path: &Path) -> io::Result<()> {
    let names = Names::of(model).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "a malformed model"))?;
    let dir = Dir::open(path, true)?;
    write_small(&dir, &names, &names.terms, format!("{}\n", model.sha256).as_bytes())
}

/// Notes `model` as the one in use, in the same way.
pub(crate) fn note_in_use(model: &Model, path: &Path) -> io::Result<()> {
    let names = Names::of(model).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "a malformed model"))?;
    write_small(&Dir::open(path, false)?, &names, IN_USE, format!("{}\n", model.sha256).as_bytes())
}

/// Writes a small file atomically: a temporary made new (never one that exists), locked while it
/// is written, synced, renamed over `name`; removed again when any step fails.
fn write_small(dir: &Dir, names: &Names, name: &str, bytes: &[u8]) -> io::Result<()> {
    let temp = names.temporary("small");
    // An existing name (never this call's) is refused by the exclusive create and left alone.
    let mut file = dir.file(&temp, Mode::CreateNew)?;
    let written = (|| {
        // Locked against the cleaner; a volume without locks still has the cleaner's 60 s age.
        let _ = file.try_lock();
        file.write_all(bytes)?;
        file.sync_all()?;
        dir.rename(&file, &temp, name)?;
        dir.sync()
    })();
    // Removed only while it is still the file made here.
    if written.is_err() && dir.same(&file, &temp).unwrap_or(false) {
        let _ = dir.remove(&temp);
    }
    written
}

/// A small file of the folder (at most [`MAX_HEADER`] bytes), as text.
pub(crate) fn read_small(dir: &Dir, name: &str) -> Option<String> {
    let file = dir.file(name, Mode::Read).ok()?;
    let mut text = String::new();
    file.take(MAX_HEADER as u64 + 1).read_to_string(&mut text).ok()?;
    (text.len() <= MAX_HEADER && !text.is_empty()).then_some(text)
}

/// Removes this model's temporaries left by a process that died while writing them: older than
/// [`STALE_AFTER`] and not locked by a writer.
fn clean_temporaries(dir: &Dir, names: &Names) {
    let Ok(all) = dir.names() else { return };
    for name in all.into_iter().filter(|name| names.is_temporary(name)) {
        let Ok(Some(entry)) = dir.entry(&name) else { continue };
        let old = entry.modified.elapsed().is_ok_and(|age| age >= STALE_AFTER);
        if !entry.plain || !old {
            continue;
        }
        if let Ok(file) = dir.file(&name, Mode::Read) {
            if file.try_lock().is_ok() {
                let _ = dir.remove(&name);
            }
        }
    }
}

/// The page's failure for an I/O error.
pub(crate) fn failure_of(e: &io::Error) -> Failure {
    #[cfg(unix)]
    if e.raw_os_error() == Some(libc::EPERM) {
        return Failure::Sandbox;
    }
    match e.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Failure::DiskFull,
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => Failure::NoPermission,
        _ => Failure::Other { code: e.raw_os_error().unwrap_or(-1) },
    }
}
