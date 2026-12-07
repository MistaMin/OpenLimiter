//! Where the instance's stems are, as the module, the session, the worker and the page share it.
//!
//! The host's session data is a reference the module keeps its own copy of. A load (a session
//! or a preset: `on_load` cannot tell them apart) is taken as it comes while this object has
//! nothing of its own yet: no record came with the session, nothing was analysed, the user has
//! not answered. After that a load that brings another record waits for the user's word on the
//! page, and a load without one (a preset from before session data, which empties the data)
//! changes nothing: the instance's record is written back. Nothing is moved, removed or replaced
//! without the user's word.

use crate::record::{Answer, Record};
use crate::store::Place;
use olm_api::SessionData;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering::{Acquire, Release}};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

/// What the page tells the worker to do with the files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    /// Remove this instance's stems from its folders.
    Remove,
    /// Remove the stems in the session's folder that no list there names.
    RemoveUnused,
}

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
}

impl Hold {
    /// What the instance's record says now; `None` before it has an identifier.
    pub(crate) fn record(&self) -> Option<Record> {
        let identifier = self.place.identifier?;
        let folder = self.place.folder.clone().filter(|_| self.answer == Answer::Folder);
        Some(Record { answer: self.answer, identifier: Some(identifier), folder })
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
            None => hold.write(),
            Some(record) if !hold.owns => {
                let before = hold.place.clone();
                hold.owns = record.identifier.is_some();
                hold.take(record);
                hold.write();
                if hold.place != before {
                    self.moved();
                }
            }
            Some(record) => hold.loaded = Some(record),
        }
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
}

impl Storage {
    /// What the page shows. Looks at the folder on disk: call it at the page's pace, not per sample.
    pub fn view(&self) -> StorageView {
        let hold = self.0.lock();
        let folder = hold.place.folder.clone().filter(|_| hold.answer == Answer::Folder);
        // shortcut: read-only is the folder's permission bits; a write that fails anyway falls back
        // to the holding place (the store's rule). Upgrade if a host's sandbox needs a real probe.
        let folder_state = match &folder {
            None => FolderState::None,
            Some(path) => match std::fs::metadata(path) {
                Ok(data) if data.is_dir() && data.permissions().readonly() => FolderState::ReadOnly,
                Ok(data) if data.is_dir() => FolderState::Available,
                _ => FolderState::Missing,
            },
        };
        StorageView { answer: hold.answer, folder, folder_state, loaded: hold.loaded.clone(), identifier: hold.place.identifier }
    }

    /// "Choose folder", "Locate", "Choose another": the stems are kept in `folder` from now on;
    /// what the holding place has of this instance is brought there.
    pub fn choose_folder(&self, folder: PathBuf) {
        // Picked by the user on this computer: approved for writing by that act.
        let home = self.0.lock().place.home.clone();
        let folder = home.and_then(|home| crate::store::approve(&home, &folder).ok()).unwrap_or(folder);
        self.answer(Answer::Folder, Some(folder));
    }

    /// "Keep them on this computer": the holding place, and no more questions.
    pub fn keep_here(&self) {
        self.answer(Answer::KeepHere, None);
    }

    fn answer(&self, answer: Answer, folder: Option<PathBuf>) {
        let mut hold = self.0.lock();
        (hold.answer, hold.owns) = (answer, true);
        hold.place.folder = folder;
        hold.write();
        drop(hold);
        self.0.moved();
    }

    /// The load's record replaces this instance's: its place, its answer, its identifier.
    pub fn use_loaded(&self) {
        let mut hold = self.0.lock();
        let Some(record) = hold.loaded.take() else { return };
        hold.take(record);
        hold.write();
        drop(hold);
        self.0.moved();
    }

    /// This instance's record stays, and goes back into the session.
    pub fn keep_own(&self) {
        let mut hold = self.0.lock();
        hold.loaded = None;
        hold.write();
    }

    /// "Remove": this instance's stems go from its folders (only the store's files). What plays
    /// now stays until the plugin is closed.
    pub fn remove(&self) {
        self.0.lock().orders.push(Order::Remove);
    }

    /// Removes the stems in the session's folder that no list there names any more.
    pub fn remove_unused(&self) {
        self.0.lock().orders.push(Order::RemoveUnused);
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
