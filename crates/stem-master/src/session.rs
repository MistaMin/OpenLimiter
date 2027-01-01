//! Where the instance's stems are, as the module, the session, the worker and the page share it.
//!
//! The host's session data is a reference the module keeps its own copy of. A load (a session
//! or a preset: `on_load` cannot tell them apart) is taken as it comes while this object has
//! nothing of its own yet: no record came with the session, nothing was analysed, the user has
//! not answered. After that a load that brings another record waits for the user's word on the
//! page, and a load without one (a preset from before session data, which empties the data)
//! changes nothing: the instance's record is written back. While another record waits, the session
//! holds the instance's own, so that a save keeps what the user accepted. A session's folder is
//! read, but written to and removed from only once the user of this computer approved it (the
//! store's approved folders). Nothing is moved, removed or replaced without the user's word.

use crate::record::{Answer, Record};
use crate::store::{self, Place, Removal};
use olm_api::SessionData;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::{Acquire, Release}};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

/// What the page tells the worker to do with the files, with the place the page showed when it
/// was clicked: the worker does it only there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    /// Remove this instance's stems from its folders.
    Remove { folder: Option<PathBuf>, identifier: Option<[u8; 12]> },
    /// Remove the stems in the session's folder that no list names.
    RemoveUnused { folder: Option<PathBuf> },
    /// "Choose folder": approve it (the user's pick) and take it as the answer.
    Choose { folder: PathBuf },
    /// Approve the place's folder, if the place is still this one.
    Approve { folder: Option<PathBuf>, identifier: Option<[u8; 12]> },
    /// Forget the approval of a folder that cannot be reached.
    Forget { folder: PathBuf },
    /// Approve the folder now at an approved path that holds another folder than the one approved,
    /// if it is still the one the look saw there (`seen`, its identity).
    Reapprove { folder: PathBuf, seen: String },
}

/// What the worker last saw of the folders on disk, for the page: `Storage::view` only copies it.
#[derive(Clone, Debug)]
pub(crate) struct Look {
    folder: Option<PathBuf>,
    state: FolderState,
    unreachable: Vec<PathBuf>,
    /// Of `unreachable`, the paths that are there: another folder than the one approved is at them;
    /// with what it saw there (its identity).
    changed: Vec<(PathBuf, String)>,
}

/// Looks at the place's folder and the approved folders on disk. The worker's thread only: on a
/// share that hangs it waits as long as the share does.
pub(crate) fn look(home: Option<&Path>, folder: Option<PathBuf>) -> Look {
    let state = match &folder {
        None => FolderState::None,
        Some(path) => match std::fs::metadata(path) {
            Ok(data) if data.is_dir() && home.is_some_and(|home| !store::is_approved(home, path)) => FolderState::NotApproved,
            Ok(data) if data.is_dir() && data.permissions().readonly() => FolderState::ReadOnly,
            Ok(data) if data.is_dir() => FolderState::Available,
            _ => FolderState::Missing,
        },
    };
    store::counted();
    let unreachable: Vec<PathBuf> = home.map(store::unreachable_approved).unwrap_or_default();
    let changed = unreachable.iter().filter(|folder| store::reachable(folder)).filter_map(|folder| Some((folder.clone(), store::identity(folder)?))).collect();
    Look { folder, state, unreachable, changed }
}

impl Look {
    /// The approved folders it found unreachable, and whether it reached every folder (none
    /// unreachable, and the place's folder not missing).
    pub(crate) fn reach(&self) -> (Vec<PathBuf>, bool) {
        (self.unreachable.clone(), self.unreachable.is_empty() && !matches!(self.state, FolderState::Missing))
    }
}

/// "Choose folder", on the worker: approved for writing by the user's pick, then the answer. A
/// folder the session cannot hold (its name is not text, or not `record::plain`) or that cannot be
/// used is refused: the note says why.
pub(crate) fn choose(shelf: &Shelf, folder: PathBuf) -> Option<String> {
    let home = shelf.lock().place.home.clone();
    let approved = match &home {
        Some(home) => store::approve(home, &folder),
        None => Ok(folder.clone()),
    };
    let refused = match approved {
        // The session names it as picked (resolved, it would be a verbatim path on Windows);
        // what it leads to is approved, and checked at each write (`store::is_approved`).
        Ok(_) if Record { answer: Answer::Folder, identifier: None, folder: Some(folder.clone()) }.encode().is_some() => {
            shelf.answer(Answer::Folder, Some(folder));
            return None;
        }
        Ok(_) => "its name cannot be kept in the session".to_string(),
        Err(error) => error.to_string(),
    };
    Some(format!("The folder \"{}\" cannot be used: {refused}", folder.display()))
}

/// "Approve" (or the folder of a load the user took), on the worker: only if the place is still
/// `folder` and `identifier`.
pub(crate) fn approve(shelf: &Shelf, folder: Option<PathBuf>, identifier: Option<[u8; 12]>) -> Option<String> {
    let home = {
        let hold = shelf.lock();
        if hold.place.folder != folder || hold.place.identifier != identifier {
            return Some(SHOWN_CHANGED.to_string());
        }
        hold.place.home.clone()
    };
    let (Some(home), Some(folder)) = (home, folder) else { return None };
    {
        // With stems on disk, they go there first, as for Choose folder: the folder is approved
        // once they are all there (the worker's arrival). Approved now, it would be written to at
        // once, and its list would name stems it does not hold.
        let mut hold = shelf.lock();
        if hold.mover && hold.place.identifier.is_some() {
            hold.note = Some(moving_note(&Some(folder.clone())));
            (hold.moving, hold.owns) = (Some(Some(folder)), true);
            return None;
        }
    }
    match store::approve(&home, &folder) {
        Ok(_) => {
            shelf.lock().note = None;
            shelf.moved();
            None
        }
        Err(error) => Some(format!("The folder \"{}\" cannot be used: {error}", folder.display())),
    }
}

/// "Forget folder", on the worker: the approval goes if the folder still cannot be reached
/// (`store::forget`); no file is removed or moved.
pub(crate) fn forget(shelf: &Shelf, folder: &Path) -> Option<String> {
    let home = shelf.lock().place.home.clone()?;
    let name = place_name(&Some(folder.to_path_buf()));
    Some(match store::forget(&home, folder) {
        Ok(()) => format!("Forgot the folder {name}: nothing in it was removed, but its lists no longer keep stems on this computer, and Clean up may remove those (analysed again when needed); if it comes back, you are asked again"),
        Err(error) => format!("The folder {name} was not forgotten: {error}"),
    })
}

/// "Approve again", on the worker: the folder now at an approved path that held another folder is
/// approved in place of the one recorded (`store::reapprove`).
pub(crate) fn reapprove(shelf: &Shelf, folder: &Path, seen: &str) -> Option<String> {
    let home = shelf.lock().place.home.clone()?;
    let name = place_name(&Some(folder.to_path_buf()));
    Some(match store::reapprove(&home, folder, seen) {
        Ok(()) => format!("Approved the folder {name} again: its lists count from now on"),
        Err(error) => format!("The folder {name} was not approved again: {error}"),
    })
}

/// What the page says while the stems move to `to`.
pub(crate) fn moving_note(to: &Option<PathBuf>) -> String {
    format!("Moving the stems to {}…", place_name(to))
}

/// A place in the page's words.
pub(crate) fn place_name(to: &Option<PathBuf>) -> String {
    match to {
        Some(folder) => format!("\"{}\"", folder.file_name().map_or_else(|| folder.display().to_string(), |name| name.to_string_lossy().into_owned())),
        None => "this computer".to_string(),
    }
}

/// What the page says of a removal; `unreachable` are the approved folders that cannot be reached
/// (while there is one, what lists may name stays).
pub(crate) fn removal_note(done: Removal, unreachable: &[PathBuf]) -> String {
    match (done.left, unreachable.first()) {
        (0, _) => format!("Removed {} files", done.removed),
        (left, Some(folder)) => format!("Removed {} files; {left} left: the approved folder {} cannot be reached, and its lists may name them", done.removed, place_name(&Some(folder.clone()))),
        (left, None) => format!("Removed {} files; {left} left (in use, or not OpenLimiter's)", done.removed),
    }
}

pub(crate) const UNSAVED: &str = "Not saved in the session yet: the host has not taken it";

pub(crate) const SHOWN_CHANGED: &str = "Nothing was changed: the session changed since it was shown";

pub(crate) const PLACE_CHANGED: &str = "Nothing was removed: the place changed since it was shown";

#[derive(Default)]
pub(crate) struct Hold {
    pub(crate) place: Place,
    pub(crate) answer: Answer,
    /// This object has a place of its own: the session gave one, it analysed, or the user answered.
    pub(crate) owns: bool,
    /// A load that brought another record, waiting for the user's word.
    pub(crate) loaded: Option<Record>,
    pub(crate) session: Option<Arc<dyn SessionData>>,
    pub(crate) orders: Vec<Order>,
    /// What the last operation did, or why an answer was refused, in the user's words.
    pub(crate) note: Option<String>,
    /// An answer whose stems are on their way: to that folder, or (`None`) to this computer. The
    /// record names the new place only once they are all there (the worker's `arrived`).
    pub(crate) moving: Option<Option<PathBuf>>,
    /// A worker with stems on disk runs, which moves them.
    pub(crate) mover: bool,
    /// A worker was started: until then, whether there are stems on disk to move is not known.
    /// After it ended, not known again until the next one starts.
    pub(crate) started: bool,
    /// Which worker started last (each start counts one): the end of an older one, which may come
    /// after the next one's start, changes nothing.
    pub(crate) worker: u64,
    /// Workers of this instance still running: one let go may still hold its lists.
    pub(crate) running: u32,
    /// How the last workers ended, and failed starts (tests read them:
    /// `StemMaster::worker_ends_for_test`); the last 8.
    pub(crate) ends: std::collections::VecDeque<String>,
    /// The store's last write meant for the folder went to the holding place instead.
    pub(crate) fell_back: bool,
    /// What the worker last saw of the folders (`look`).
    pub(crate) look: Option<Look>,
}

impl Hold {
    /// Notes how a worker ended, or a start failed (`ends`).
    pub(crate) fn ended(&mut self, note: String) {
        if self.ends.len() == 8 {
            self.ends.pop_front();
        }
        self.ends.push_back(note);
    }

    /// What the instance's record says now; `None` while it has neither an identifier nor an answer.
    pub(crate) fn record(&self) -> Option<Record> {
        if self.place.identifier.is_none() && self.answer == Answer::NotAsked {
            return None;
        }
        let folder = self.place.folder.clone().filter(|_| self.answer == Answer::Folder);
        Some(Record { answer: self.answer, identifier: self.place.identifier, folder })
    }

    /// Writes the record into the session when the session says something else.
    pub(crate) fn write(&self) {
        let (Some(session), Some(record)) = (&self.session, self.record()) else { return };
        if Record::decode(&session.get()).as_ref() != Some(&record) {
            if let Some(bytes) = record.encode() {
                session.set(&bytes);
            }
        }
    }

    /// Takes a record's place, answer and identifier (this one's when it has none).
    pub(crate) fn take(&mut self, record: Record) {
        self.place.identifier = record.identifier.or(self.place.identifier);
        self.place.folder = record.folder;
        self.answer = record.answer;
    }
}

/// The hold, and a count that rises when the place changes, for the worker to look at cheaply.
#[derive(Default)]
pub(crate) struct Shelf {
    hold: Mutex<Hold>,
    pub(crate) version: AtomicU32,
    /// Which installed model is in use, counted from 1 (`Storage::model`).
    pub(crate) model: AtomicU32,
}

impl Shelf {
    pub(crate) fn lock(&self) -> MutexGuard<'_, Hold> {
        self.hold.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn moved(&self) {
        self.version.fetch_add(1, Release);
    }

    /// What a load brought (see the module's head).
    pub(crate) fn loaded(&self, bytes: &[u8]) {
        let mut hold = self.lock();
        let loaded = Record::decode(bytes);
        if loaded.is_some() && loaded == hold.record() {
            hold.loaded = None;
            return;
        }
        match loaded {
            // The latest load is what the user did: a question about an earlier one ends.
            None => {
                hold.loaded = None;
                hold.write();
            }
            Some(record) if !hold.owns => {
                let before = hold.place.clone();
                hold.owns = record.identifier.is_some() || record.answer != Answer::NotAsked;
                hold.take(record);
                hold.write();
                if hold.place != before {
                    self.moved();
                }
            }
            Some(record) => {
                hold.loaded = Some(record);
                hold.write();
            }
        }
    }

    /// The stems of the instance `identifier` are all at `to` (a folder, or this computer): the
    /// record names it from now on. Only while that move is still wanted and the instance is still
    /// this one: a move called off, or ended after a load named another instance, changes nothing
    /// (false).
    pub(crate) fn arrived(&self, to: Option<PathBuf>, identifier: [u8; 12]) -> bool {
        let mut hold = self.lock();
        if hold.moving.as_ref() != Some(&to) || hold.place.identifier != Some(identifier) {
            return false;
        }
        hold.moving = None;
        hold.note = Some(format!("Stems moved to {}", place_name(&to)));
        (hold.answer, hold.owns) = (if to.is_some() { Answer::Folder } else { Answer::KeepHere }, true);
        hold.place.folder = to;
        hold.write();
        true
    }

    /// The session holds the instance's record as it is now (or there is no session to hold it).
    pub(crate) fn saved(&self) -> bool {
        let hold = self.lock();
        match (&hold.session, hold.record()) {
            (None, _) => true,
            (Some(session), record) => record.is_some() && Record::decode(&session.get()) == record,
        }
    }

    /// The move to `to` could not be completed: the old place stays, and the page says why.
    pub(crate) fn not_moved(&self, to: Option<PathBuf>, why: &str) {
        let mut hold = self.lock();
        if hold.moving.as_ref() == Some(&to) {
            hold.moving = None;
        }
        hold.note = Some(format!("Moving the stems to {} failed: {why}. They stay where they were", place_name(&to)));
    }

    /// The user's answer: the record names it at once, or, while stems are kept on disk, once they
    /// are all there (the worker moves them).
    pub(crate) fn answer(&self, answer: Answer, folder: Option<PathBuf>) {
        let mut hold = self.lock();
        // Before the first worker (an answer before `prepare`), an instance with an identifier
        // may have stems on disk: the worker that starts takes it, as a move if there are.
        if (hold.mover || !hold.started) && hold.place.identifier.is_some() {
            // The stems go first; the record names the new place once they are all there.
            hold.note = Some(if hold.started {
                moving_note(&folder)
            } else {
                // Never prepared, it would say "Moving" for good: nothing moves until it starts.
                format!("The stems move to {} when the plug-in starts", place_name(&folder))
            });
            (hold.moving, hold.owns) = (Some(folder), true);
            return;
        }
        (hold.answer, hold.owns, hold.note) = (answer, true, None);
        hold.place.folder = folder;
        hold.write();
        self.moved();
    }

    /// The session from now on; what it holds is taken as a load is.
    pub(crate) fn attach(&self, session: Arc<dyn SessionData>) {
        self.lock().session = Some(Arc::clone(&session));
        self.loaded(&session.get());
    }
}

/// Where this instance's stems are kept, for the page, and the user's answers. Clones share it;
/// any thread but the audio thread. The answers are written into the session at once; the files
/// are moved and removed by the module's worker.
#[derive(Clone)]
pub struct Storage(pub(crate) Arc<Shelf>);

/// Whether the session's folder can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderState {
    /// No folder: the stems are in the holding place.
    None,
    Available,
    /// Not there (moved, deleted, or on a drive that is not connected): "Locate", "Choose another".
    Missing,
    /// There, but stems cannot be written into it: they are read from it, new ones go to the
    /// holding place.
    ReadOnly,
    /// There, and named by the session, but the user of this computer has not said yes to it:
    /// stems are read from it, new ones go to the holding place, nothing in it is removed.
    NotApproved,
}

/// What the page shows of the storage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageView {
    pub answer: Answer,
    pub folder: Option<PathBuf>,
    pub folder_state: FolderState,
    /// A load brought another place: "Use the loaded" or "Keep this instance's".
    pub loaded: Option<Record>,
    pub identifier: Option<[u8; 12]>,
    /// What the last operation did, or why an answer was refused.
    pub note: Option<String>,
    /// The approved folders that cannot be reached now: while there is one, Remove and Clean up
    /// remove nothing that lists may name. The page names it and offers to forget it.
    pub unreachable: Vec<PathBuf>,
    /// Of `unreachable`, the paths that are there but hold another folder than the one approved (the
    /// same folder after its drive was attached again, or another one): the page offers Approve
    /// again beside Forget. With what the look saw there: Approve again approves only that.
    pub changed: Vec<(PathBuf, String)>,
}

impl StorageView {
    /// The approved folder the page names while one is not reached: one with another folder at its
    /// path first (Approve again settles it, at no cost), else the first that cannot be reached.
    /// Forget folder and Approve again act on it; the next is named once it is settled.
    pub fn named_folder(&self) -> Option<&PathBuf> {
        self.changed.first().map(|(folder, _)| folder).or(self.unreachable.first())
    }
}

impl Storage {
    /// What the page shows, as the worker last saw the folders: no file system call, so the
    /// editor may call it on every frame.
    pub fn view(&self) -> StorageView {
        let hold = self.0.lock();
        let folder = hold.place.folder.clone().filter(|_| hold.answer == Answer::Folder);
        // As the worker last saw it (`look`): no file system call here, on the host's main thread.
        // Read-only also when a write meant for it went to the holding place. Not looked at yet
        // (the worker does within a pass): taken as there.
        let seen = hold.look.as_ref().filter(|look| look.folder == hold.place.folder).map(|look| look.state);
        let folder_state = match (&folder, seen) {
            (None, _) => FolderState::None,
            (Some(_), Some(FolderState::Available)) if hold.fell_back => FolderState::ReadOnly,
            (Some(_), Some(state)) => state,
            (Some(_), None) => FolderState::Available,
        };
        // A write the host refused (with ARA, one from the worker's thread) is done again from here:
        // the page asks on the host's main thread.
        if hold.record().is_some_and(|record| hold.session.as_ref().is_some_and(|session| Record::decode(&session.get()) != Some(record))) {
            hold.write();
        }
        // Still not taken (with ARA, every source another instance's, or no thread of the host's
        // has asked since): the page says so.
        let unsaved = hold.record().is_some_and(|record| hold.session.as_ref().is_some_and(|session| Record::decode(&session.get()) != Some(record)));
        let note = if unsaved { Some(UNSAVED.to_string()) } else { hold.note.clone() };
        let (unreachable, changed) = hold.look.as_ref().map(|look| (look.unreachable.clone(), look.changed.clone())).unwrap_or_default();
        StorageView { answer: hold.answer, folder, folder_state, loaded: hold.loaded.clone(), identifier: hold.place.identifier, note, unreachable, changed }
    }

    /// Which of the installed models the module was given (`set_checked_models`) is in use, as the
    /// worker last saw it (within a second, whether the host plays or not); `None`: none is there,
    /// or the module is not prepared. No file system call.
    pub fn model(&self) -> Option<usize> {
        (self.0.model.load(Acquire) as usize).checked_sub(1)
    }

    /// "Choose folder", "Locate", "Choose another": the stems are kept in `folder` from now on;
    /// what the holding place has of this instance is brought there.
    /// A folder the session cannot hold (its name is not text, or not `record::plain`) or that
    /// cannot be used is refused, and the page says so.
    pub fn choose_folder(&self, folder: PathBuf) {
        // Approved for writing by that act, on the worker (`choose`).
        self.0.lock().orders.push(Order::Choose { folder });
    }

    /// "Use this folder here": the session's folder, read until now, is written to and removed
    /// from from now on.
    /// "Approve": the session's folder, if it is still the one `shown` (the view the page showed
    /// when it was clicked); else nothing, and the note says why.
    pub fn approve_folder(&self, shown: &StorageView) {
        let mut hold = self.0.lock();
        if hold.place.folder != shown.folder || hold.place.identifier != shown.identifier {
            hold.note = Some(SHOWN_CHANGED.to_string());
            return;
        }
        let order = Order::Approve { folder: hold.place.folder.clone(), identifier: hold.place.identifier };
        hold.orders.push(order);
    }

    /// "Keep them on this computer": the holding place, and no more questions.
    pub fn keep_here(&self) {
        self.answer(Answer::KeepHere, None);
    }

    fn answer(&self, answer: Answer, folder: Option<PathBuf>) {
        self.0.answer(answer, folder);
    }

    /// The load's record replaces this instance's: its place, its answer, its identifier. The
    /// page names its folder on the button, so the click approves it.
    /// "Use the loaded": the record a load brought, if it is still the one `shown`; else nothing,
    /// and the note says why.
    pub fn use_loaded(&self, shown: &StorageView) {
        let mut hold = self.0.lock();
        if hold.loaded != shown.loaded {
            hold.note = Some(SHOWN_CHANGED.to_string());
            return;
        }
        let Some(record) = hold.loaded.take() else { return };
        // The loaded record names this very instance at the place its running move goes to: the
        // move goes on, and the record names that place once the stems are all there.
        if record.identifier.is_some() && record.identifier == hold.place.identifier && hold.moving.as_ref() == Some(&record.folder) {
            hold.write();
            return;
        }
        if hold.moving.take().is_some() {
            // The held move is called off: its note ("Moving...", or "... when the plug-in starts") too.
            hold.note = None;
        }
        let approve = record.folder.is_some();
        hold.take(record);
        if approve {
            // Approved on the worker, if the place is still this one then.
            let order = Order::Approve { folder: hold.place.folder.clone(), identifier: hold.place.identifier };
            hold.orders.push(order);
        }
        hold.write();
        self.0.moved();
    }

    /// This instance's record stays, and goes back into the session.
    pub fn keep_own(&self) {
        let mut hold = self.0.lock();
        hold.loaded = None;
        hold.write();
    }

    /// "Remove": this instance's stems go from its folders (only the store's files), if the place
    /// is still the one `shown` (the view the page showed when it was clicked). What plays now
    /// stays until the plugin is closed. The note says what was done.
    pub fn remove(&self, shown: &StorageView) {
        self.0.lock().orders.push(Order::Remove { folder: shown.folder.clone(), identifier: shown.identifier });
    }

    /// "Forget folder": the approval of the folder `shown` named (`StorageView::named_folder`) goes, if it
    /// still cannot be reached. No file is removed or moved; if the folder comes back, the page asks
    /// about it again. The note says what was done.
    pub fn forget_folder(&self, shown: &StorageView) {
        if let Some(folder) = shown.named_folder() {
            self.0.lock().orders.push(Order::Forget { folder: folder.clone() });
        }
    }

    /// "Approve again": the first folder `shown` said another folder is at (`StorageView::changed`,
    /// the one it names): the folder there is approved in its place, if it is still the one seen.
    /// The note says what was done.
    pub fn reapprove_folder(&self, shown: &StorageView) {
        if let Some((folder, seen)) = shown.changed.first() {
            self.0.lock().orders.push(Order::Reapprove { folder: folder.clone(), seen: seen.clone() });
        }
    }

    /// Removes the stems in the session's folder that no list names any more, if it is still `shown`'s.
    /// Tests only: the file system looks this thread made through the store (none from the page).
    #[doc(hidden)]
    pub fn looks_on_this_thread() -> u64 {
        store::looks_here()
    }

    pub fn remove_unused(&self, shown: &StorageView) {
        self.0.lock().orders.push(Order::RemoveUnused { folder: shown.folder.clone() });
    }
}

/// What `SessionData::on_load` takes.
type Listener = Box<dyn Fn(&[u8]) + Send + Sync>;

/// The session's listener: it reaches the shelf while the module lives, and nothing after.
pub(crate) fn listener(shelf: &Arc<Shelf>) -> Listener {
    let shelf: Weak<Shelf> = Arc::downgrade(shelf);
    Box::new(move |bytes| {
        if let Some(shelf) = shelf.upgrade() {
            shelf.loaded(bytes);
        }
    })
}

/// The worker's look: the place, when it changed since `seen`.
pub(crate) fn changed(shelf: &Shelf, seen: &mut u32) -> Option<Place> {
    let now = shelf.version.load(Acquire);
    (now != *seen).then(|| {
        *seen = now;
        shelf.lock().place.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Second look, item 1 (c): a move that ends after it was cancelled, or after a load named
    /// another instance, changes nothing.
    #[test]
    fn a_move_that_ends_after_it_was_called_off_changes_nothing() {
        let shelf = Shelf::default();
        shelf.lock().place.identifier = Some([1; 12]);
        let to = Some(PathBuf::from("/nowhere/b"));
        // Called off: nothing is moving any more.
        assert!(!shelf.arrived(to.clone(), [1; 12]));
        assert_eq!(shelf.lock().place.folder, None);
        // Another instance now: the move was this one's.
        shelf.lock().moving = Some(to.clone());
        shelf.lock().place.identifier = Some([2; 12]);
        assert!(!shelf.arrived(to.clone(), [1; 12]));
        let place = shelf.lock().place.clone();
        assert_eq!((place.folder, place.identifier), (None, Some([2; 12])));
        // Still wanted, by the same instance: it arrives.
        shelf.lock().place.identifier = Some([1; 12]);
        assert!(shelf.arrived(to.clone(), [1; 12]));
        assert_eq!(shelf.lock().place.folder, to);
    }
}
