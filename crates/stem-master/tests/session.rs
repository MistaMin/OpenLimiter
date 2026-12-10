//! The module's record in the host's session (`olm_api::SessionData`): where the user wants the
//! stems kept and who the instance is. The session names the place, the module writes its
//! identifier into it once it has one, and a session that comes after `prepare` (VST3, the Audio
//! Unit and AAX prepare a new object first) still brings the instance's stems before the first
//! block.
mod common;
use common::*;
use olm_api::{Module, SessionData};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use stem_master::*;

const PAGES: usize = 12;
/// How long a test waits for the worker: long, for a debug build on a loaded machine. Only a wait.
const WAIT: Duration = Duration::from_secs(60);

type Listener = Arc<dyn Fn(&[u8]) + Send + Sync>;

/// The SDK's session data as a host drives it: `load` is a session or a preset loaded.
#[derive(Default)]
struct Memory {
    bytes: Mutex<Vec<u8>>,
    listeners: Mutex<Vec<Listener>>,
    generation: AtomicU64,
    sets: AtomicU32,
    /// The host refuses every write (with ARA, a write from a thread it does not take one on).
    refuse: std::sync::atomic::AtomicBool,
}

impl Memory {
    fn with(bytes: &[u8]) -> Arc<Self> {
        let memory = Self::default();
        *memory.bytes.lock().unwrap() = bytes.to_vec();
        Arc::new(memory)
    }
    fn record(&self) -> Option<Record> {
        Record::decode(&self.bytes.lock().unwrap())
    }
    #[allow(dead_code)]
    fn load(&self, bytes: &[u8]) {
        *self.bytes.lock().unwrap() = bytes.to_vec();
        self.generation.fetch_add(1, SeqCst);
        let listeners: Vec<Listener> = self.listeners.lock().unwrap().clone();
        listeners.iter().for_each(|listener| listener(bytes));
    }
}

impl SessionData for Memory {
    fn get(&self) -> Arc<[u8]> {
        Arc::from(self.bytes.lock().unwrap().as_slice())
    }
    fn set(&self, bytes: &[u8]) -> bool {
        if self.refuse.load(SeqCst) {
            return false;
        }
        *self.bytes.lock().unwrap() = bytes.to_vec();
        self.generation.fetch_add(1, SeqCst);
        self.sets.fetch_add(1, SeqCst);
        true
    }
    fn on_load(&self, listener: Box<dyn Fn(&[u8]) + Send + Sync>) -> Box<dyn std::any::Any + Send> {
        self.listeners.lock().unwrap().push(Arc::from(listener));
        Box::new(())
    }
    fn generation(&self) -> u64 {
        self.generation.load(SeqCst)
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("stem-master-session-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn lists(dir: &Path) -> usize {
    std::fs::read_dir(dir).map(|read| read.flatten().filter(|entry| entry.path().to_string_lossy().ends_with(".list")).count()).unwrap_or(0)
}

/// An instance that analysed `PAGES` pages of music in `home` and wrote its list: its identifier.
fn analysed(home: &Path, seed: u64) -> [u8; 12] {
    let mut first = StemMaster::default();
    first.set_place(Place { home: Some(home.to_path_buf()), ..Place::default() });
    let before = lists(home);
    let (first, _, _) = ready_with(first, PAGES, seed);
    let identifier = first.place().identifier.expect("a prepared object has an identifier");
    let begun = Instant::now();
    while lists(home) == before {
        assert!(begun.elapsed() < WAIT, "no list was written");
        std::thread::sleep(Duration::from_millis(5));
    }
    identifier
}

fn home_only(home: &Path) -> StemMaster {
    let mut m = StemMaster::default();
    m.set_place(Place { home: Some(home.to_path_buf()), ..Place::default() });
    m
}

#[test]
fn a_new_instance_writes_its_identifier_into_the_session() {
    let home = scratch("new");
    let session = Memory::with(&[]);
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let m = start(m, RATE);
    let identifier = m.place().identifier.expect("a prepared object has an identifier");
    assert_eq!(session.record(), Some(Record { answer: Answer::NotAsked, identifier: Some(identifier), folder: None }));
    assert_eq!(session.sets.load(SeqCst), 1, "written once");
    // Prepared again at the same rate: nothing new to say.
    let mut m = m;
    m.prepare(RATE, BLOCK);
    assert_eq!(session.sets.load(SeqCst), 1);
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_record_in_the_session_names_the_place_and_is_not_rewritten() {
    let home = scratch("named");
    let folder = home.join("Song Stems");
    std::fs::create_dir_all(&folder).unwrap();
    let record = Record { answer: Answer::Folder, identifier: Some(*b"identifier12"), folder: Some(folder.clone()) };
    let session = Memory::with(&record.encode().unwrap());
    let mut m = home_only(&home);
    m.set_session(session.clone());
    assert_eq!(m.place(), Place { home: Some(home.clone()), folder: Some(folder.clone()), identifier: Some(*b"identifier12") });
    let m = start(m, RATE);
    assert_eq!(m.place().identifier, Some(*b"identifier12"));
    assert_eq!(session.record(), Some(record));
    assert_eq!(session.sets.load(SeqCst), 0, "a record that says what is in use is not written again");
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_record_that_is_not_one_is_replaced_by_the_instances_own() {
    let home = scratch("damaged");
    let session = Memory::with(b"OLSM\x09 not a record of this layout");
    let mut m = home_only(&home);
    m.set_session(session.clone());
    assert_eq!(m.place().identifier, None);
    let m = start(m, RATE);
    let identifier = m.place().identifier.unwrap();
    assert_eq!(session.record(), Some(Record { identifier: Some(identifier), ..Record::default() }));
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

/// VST3, the Audio Unit and AAX prepare a new plugin object before they hand it the session. The
/// object prepared without one takes the list used last in this process, which is another
/// instance's here; the session that follows names this instance, whose stems are then in before
/// the first block, and nothing is analysed.
#[test]
fn a_session_after_prepare_brings_the_instances_stems_before_the_first_block() {
    let home = scratch("late");
    let own = analysed(&home, 11);
    let other = analysed(&home, 12);
    assert_ne!(own, other);
    let session = Memory::with(&Record { identifier: Some(own), ..Record::default() }.encode().unwrap());
    let mut m = start(home_only(&home), RATE);
    m.set_session(session.clone());
    assert_eq!(m.place().identifier, Some(own));
    let all = (PAGES * PAGE) as f32 / RATE;
    let v = view(&m);
    assert!((v[VIEW_RESTORED_S] - all).abs() < 1e-3, "the instance's stems are in before the first block: {v:?}");
    let (l, r) = music(PAGES * PAGE, 11);
    m.set_transport(true, 0);
    let (mut x, mut y) = (l[..BLOCK].to_vec(), r[..BLOCK].to_vec());
    m.process(&mut x, &mut y);
    assert_eq!(view(&m)[VIEW_ACTIVE], 1.0, "and in use in the first block");
    assert_eq!(m.analyses(), 0);
    assert_eq!(session.sets.load(SeqCst), 0);
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

/// Processes stopped blocks until `done` holds, or panics after ten seconds.
fn until(m: &mut StemMaster, what: &str, done: impl Fn(&StemMaster) -> bool) {
    let begun = Instant::now();
    while !done(m) {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        assert!(begun.elapsed() < WAIT, "{what}: {:?}\nNOTE {:?}", view(m), m.storage().view().note);
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn record_of(identifier: [u8; 12]) -> Vec<u8> {
    Record { identifier: Some(identifier), ..Record::default() }.encode().unwrap()
}

/// VST3 can load the session into an object that was handed the session data while it was still
/// empty: that load is the instance's own, taken without a question, and its stems come.
#[test]
fn a_load_into_an_object_with_nothing_of_its_own_is_taken() {
    let home = scratch("load-fresh");
    let own = analysed(&home, 21);
    let session = Memory::with(&[]);
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    assert_ne!(m.place().identifier, Some(own));
    session.load(&record_of(own));
    assert_eq!(m.place().identifier, Some(own));
    assert_eq!(m.storage().view().loaded, None, "no question");
    let all = (PAGES * PAGE) as f32 / RATE;
    until(&mut m, "the loaded instance's stems come", |m| (view(m)[VIEW_READY_S] - all).abs() < 1e-3);
    assert_eq!(m.analyses(), 0);
    assert_eq!(session.record().and_then(|record| record.identifier), Some(own));
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

/// A preset recalled on an instance that has a place of its own: another record waits for the
/// user's word, and the instance keeps its place meanwhile; "Keep" writes it back, "Use" takes it.
#[test]
fn a_load_that_brings_another_record_waits_for_the_users_word() {
    let home = scratch("load-ask");
    let session = Memory::with(&record_of(*b"own instance"));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let m = start(m, RATE);
    let storage = m.storage();
    let other = Record { answer: Answer::KeepHere, identifier: Some(*b"other one 12"), folder: None };
    session.load(&other.encode().unwrap());
    assert_eq!(m.place().identifier, Some(*b"own instance"));
    assert_eq!(storage.view().loaded, Some(other.clone()));
    storage.keep_own();
    assert_eq!(storage.view().loaded, None);
    assert_eq!(session.record().and_then(|record| record.identifier), Some(*b"own instance"));
    session.load(&other.encode().unwrap());
    storage.use_loaded(&storage.view());
    assert_eq!(m.place().identifier, Some(*b"other one 12"));
    assert_eq!(storage.view().answer, Answer::KeepHere);
    assert_eq!(session.record(), Some(other));
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

/// A preset from before session data empties the data: the instance's record stays, with the
/// folder the user chose, and is written back.
#[test]
fn a_load_without_a_record_changes_nothing() {
    let home = scratch("load-empty");
    let folder = home.join("Stems");
    std::fs::create_dir_all(&folder).unwrap();
    let chosen = Record { answer: Answer::Folder, identifier: Some(*b"own instance"), folder: Some(folder.clone()) };
    let session = Memory::with(&chosen.encode().unwrap());
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let m = start(m, RATE);
    session.load(&[]);
    assert_eq!(m.place().folder, Some(folder.clone()));
    assert_eq!(m.storage().view().loaded, None);
    assert_eq!(session.record(), Some(chosen), "written back");
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

/// "Choose folder" puts the instance's stems into the folder and writes the answer: a later
/// object with that record finds them there with the holding place gone. "Remove" then takes
/// them out again, and leaves the user's own file and another instance's stems alone.
#[test]
fn a_chosen_folder_gets_the_stems_and_remove_takes_only_the_instances() {
    let home = scratch("choose");
    let own = analysed(&home, 31);
    let folder = scratch("choose-folder");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("notes.txt"), b"the user's").unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    assert_eq!(storage.view().folder_state, FolderState::None);
    let stems_in = |dir: &Path| std::fs::read_dir(dir).unwrap().flatten().filter(|entry| entry.path().to_string_lossy().ends_with(".stems")).count();
    let wanted = stems_in(&home);
    storage.choose_folder(folder.clone());
    let chosen = Record { answer: Answer::Folder, identifier: Some(own), folder: Some(folder.clone()) };
    until(&mut m, "the stems are moved into the folder", |_| session.record() == Some(chosen.clone()));
    assert_eq!((stems_in(&folder), lists(&folder)), (wanted, 1), "everything is there when the record names it");
    assert_eq!(storage.view().folder_state, FolderState::Available);
    drop(m);

    // The holding place is gone (caches cleared): the folder has everything.
    let _ = std::fs::remove_dir_all(&home);
    let later = Memory::with(&chosen.encode().unwrap());
    let mut next = home_only(&home);
    next.set_session(later.clone());
    let mut next = start(next, RATE);
    let all = (PAGES * PAGE) as f32 / RATE;
    assert!((view(&next)[VIEW_RESTORED_S] - all).abs() < 1e-3, "restored from the folder: {:?}", view(&next));

    // Another instance's stems in the same folder stay.
    let other = scratch("choose-other");
    let theirs = analysed(&other, 32);
    for entry in std::fs::read_dir(&other).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".stems") || name.ends_with(".list") {
            std::fs::copy(entry.path(), folder.join(&name)).unwrap();
        }
    }
    let before = stems_in(&folder);
    // The approval went with the holding place: the page asks again, and nothing is removed before.
    until(&mut next, "the page asks again", |m| m.storage().view().folder_state == FolderState::NotApproved);
    // A click on Approve that the page painted for another place (it changed between the paint
    // and the click) approves nothing, and says why.
    let mut stale = next.storage().view();
    stale.folder = Some(other.clone());
    next.storage().approve_folder(&stale);
    assert_eq!(next.storage().view().folder_state, FolderState::NotApproved, "Approve acted on a place it did not show");
    assert!(next.storage().view().note.is_some_and(|note| note.contains("changed since")), "{:?}", next.storage().view().note);
    next.storage().approve_folder(&next.storage().view());
    until(&mut next, "approved", |m| m.storage().view().folder_state == FolderState::Available);
    next.storage().remove(&next.storage().view());
    until(&mut next, "Remove takes the instance's stems", |_| lists(&folder) == 1 && stems_in(&folder) < before);
    assert!(stems_in(&folder) > 0, "only the instance's own stem files go");
    assert!(folder.join("notes.txt").exists());
    assert!(folder.join(format!("{}.list", theirs.iter().map(|b| format!("{b:02x}")).collect::<String>())).exists());
    drop(next);
    for dir in [home, folder, other] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Review of the session storage, finding 7: while another record waits for the user's word, the
/// session holds the instance's own, so a save keeps what the user accepted; and a load without a
/// record (the latest thing the user did) ends the question.
#[test]
fn a_waiting_load_leaves_the_instances_record_in_the_session() {
    let home = scratch("wait-save");
    let session = Memory::with(&record_of(*b"own instance"));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let m = start(m, RATE);
    let other = Record { answer: Answer::KeepHere, identifier: Some(*b"other one 12"), folder: None };
    session.load(&other.encode().unwrap());
    assert_eq!(m.storage().view().loaded, Some(other));
    assert_eq!(session.record().and_then(|record| record.identifier), Some(*b"own instance"), "what a save would keep");
    session.load(&[]);
    assert_eq!(m.storage().view().loaded, None);
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

/// Finding 7: an answer is the instance's own even before it has an identifier, and a new session
/// handle that brings another record does not replace it: that record waits.
#[test]
fn an_answer_is_the_instances_own_and_a_new_handle_does_not_replace_it() {
    let home = scratch("answer-own");
    let mut m = home_only(&home);
    let first = Memory::with(&Record { answer: Answer::KeepHere, identifier: None, folder: None }.encode().unwrap());
    m.set_session(first.clone());
    let other = Record { answer: Answer::KeepHere, identifier: Some(*b"other one 12"), folder: None };
    first.load(&other.encode().unwrap());
    assert_eq!(m.storage().view().loaded, Some(other.clone()), "the answer was the instance's own: another record waits");
    m.storage().keep_own();
    let second = Memory::with(&other.encode().unwrap());
    m.set_session(second.clone());
    assert_ne!(m.place().identifier, Some(*b"other one 12"));
    assert_eq!(m.storage().view().loaded, Some(other));
    assert_eq!(second.record().map(|record| record.answer), Some(Answer::KeepHere));
    assert_eq!(second.record().and_then(|record| record.identifier), None, "the instance's own record went into the new session");
    let _ = std::fs::remove_dir_all(&home);
}

/// Remove clicked right after a load named another instance, while the worker is between its look
/// at the place and its taking of the orders (seen under load: the old instance's list went): the
/// order waits for the new place and is refused there.
#[test]
fn remove_after_a_load_waits_for_the_new_place() {
    let home = scratch("remove-after-load");
    let own = analysed(&home, 43);
    let theirs = analysed(&home, 44);
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    let shown = storage.view();
    // Held past the old fixed wait of 1.5 s (a busy machine): the test waits for the orders.
    m.pause_before_orders(Duration::from_millis(2000));
    std::thread::sleep(Duration::from_millis(200));
    session.load(&record_of(theirs));
    storage.use_loaded(&storage.view());
    storage.remove(&shown);
    until(&mut m, "the orders are carried out", |_| storage.view().note.is_some());
    assert_eq!(lists(&home), 2, "neither list is removed");
    assert!(storage.view().note.is_some_and(|note| note.contains("place changed")), "{:?}", storage.view().note);
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

/// Finding 2: Remove acts on the place the page showed when it was clicked, and on no other.
#[test]
fn remove_acts_only_on_the_place_the_page_showed() {
    let home = scratch("remove-shown");
    let own = analysed(&home, 41);
    let theirs = analysed(&home, 42);
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    let shown = storage.view();
    // A worker that is late (a busy machine) takes the orders late.
    m.pause_before_orders(Duration::from_millis(600));
    // The place changes before the click is carried out: another instance's record is used.
    session.load(&record_of(theirs));
    storage.use_loaded(&storage.view());
    storage.remove(&shown);
    until(&mut m, "the orders are carried out", |_| storage.view().note.is_some());
    assert_eq!(lists(&home), 2, "neither list is removed");
    assert!(storage.view().note.is_some_and(|note| note.contains("place changed")), "{:?}", storage.view().note);
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

/// Finding 11: a folder whose name cannot be saved in the session is refused, and the page says so.
#[test]
fn a_folder_that_cannot_be_saved_is_refused_out_loud() {
    // A name that is not text: a byte that is not UTF-8 (Unix), an unpaired surrogate (Windows).
    #[cfg(unix)]
    let unsaveable = { use std::os::unix::ffi::OsStrExt; PathBuf::from(std::ffi::OsStr::from_bytes(b"/Volumes/Music/\xffStems")) };
    #[cfg(windows)]
    let unsaveable = { use std::os::windows::ffi::OsStringExt; PathBuf::from(std::ffi::OsString::from_wide(&[0x43, 0x3a, 0x5c, 0xd800, 0x53])) };
    let home = scratch("unsaveable");
    let session = Memory::with(&record_of(*b"own instance"));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    storage.choose_folder(unsaveable);
    until(&mut m, "the refusal is told", |m| m.storage().view().note.is_some());
    assert_eq!(storage.view().answer, Answer::NotAsked, "nothing the session cannot hold is taken");
    assert_eq!(session.record().map(|record| record.answer), Some(Answer::NotAsked));
    assert!(storage.view().note.is_some_and(|note| note.contains("cannot be used")), "{:?}", storage.view().note);
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

fn stems_in(dir: &Path) -> usize {
    std::fs::read_dir(dir).map(|read| read.flatten().filter(|entry| entry.path().to_string_lossy().ends_with(".stems")).count()).unwrap_or(0)
}

/// Review of the session storage, finding 5: a new folder gets every stem file of the instance,
/// those that were only in the old folder too, and the record names it once they and the list are
/// there; the old folder's copies go. (Confirmed in a model of the order of events: the record
/// changed first, and only the holding place's files were brought.)
#[test]
fn a_new_folder_gets_the_stems_that_were_only_in_the_old_one() {
    let home = scratch("move-home");
    let own = analysed(&home, 51);
    let wanted = stems_in(&home);
    let (a, b) = (scratch("move-a"), scratch("move-b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    storage.choose_folder(a.clone());
    until(&mut m, "the stems go to the first folder", |_| session.record().and_then(|record| record.folder).is_some() && stems_in(&a) == wanted);
    // The holding place's copies are gone (caches cleared): the stems are only in the first folder.
    for entry in std::fs::read_dir(&home).unwrap().flatten() {
        if entry.path().to_string_lossy().ends_with(".stems") {
            // The worker may have taken it away meanwhile.
            if let Err(error) = std::fs::remove_file(entry.path()) {
                assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
            }
        }
    }
    storage.choose_folder(b.clone());
    let named_b = |session: &Memory| session.record().and_then(|record| record.folder).is_some_and(|folder| folder.ends_with(b.file_name().unwrap()));
    // The old copies go once the session holds the record that names the new folder.
    until(&mut m, "the record names the second folder, and the first is emptied", |_| named_b(&session) && stems_in(&a) == 0 && lists(&a) == 0);
    assert_eq!((stems_in(&b), lists(&b)), (wanted, 1), "everything is there when the record names it");
    assert_eq!((stems_in(&a), lists(&a)), (0, 0), "a move takes the old folder's copies away");
    drop(m);
    for dir in [home, a, b] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Finding 5: a move that cannot be completed keeps the old place, takes back what it put into the
/// new folder, and says so. (Read in the source: a failed copy was marked tried, the list was
/// published without it, and the page said "Stems in".)
#[test]
fn a_move_that_fails_keeps_the_old_place_and_says_so() {
    let home = scratch("move-fails");
    let own = analysed(&home, 52);
    let b = scratch("move-fails-b");
    std::fs::create_dir_all(&b).unwrap();
    // A file that is not a stem file has the name of one of them in the new folder.
    let mut names: Vec<_> = std::fs::read_dir(&home).unwrap().flatten().map(|entry| entry.file_name()).filter(|name| name.to_string_lossy().ends_with(".stems")).collect();
    names.sort();
    std::fs::write(b.join(names.last().unwrap()), b"the user's file").unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    // A worker that is late (a busy machine) takes the answer late: the test waits for the end
    // of the move, whichever way it ends, and not for a time.
    m.stall_worker(Duration::from_millis(1600));
    storage.choose_folder(b.clone());
    until(&mut m, "the move ends", |_| storage.view().note.is_some_and(|note| note.contains("failed") || note.starts_with("Stems moved")));
    assert_eq!(session.record().map(|record| record.answer), Some(Answer::NotAsked), "the record still names the holding place");
    assert_eq!(storage.view().answer, Answer::NotAsked);
    assert!(storage.view().note.is_some_and(|note| note.contains("failed")), "{:?}", storage.view().note);
    assert_eq!((stems_in(&b), lists(&b)), (1, 0), "only the user's file is left in the new folder");
    assert_eq!(std::fs::read(b.join(names.last().unwrap())).unwrap(), b"the user's file");
    drop(m);
    for dir in [home, b] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The old place of a move is cleared even when the lock of the instance's list there was held
/// at that moment: by another instance a moment, or by a child process the host started, which
/// holds every lock of its parent until its program runs. (Caught under load: the clearing gave
/// up for good, the old list and copies stayed, and that list then kept the next move's old
/// copies too: a_new_folder_gets_the_stems_that_were_only_in_the_old_one.)
#[test]
fn a_move_clears_the_old_place_after_its_lock_was_held_a_moment() {
    let home = scratch("held-home");
    let own = analysed(&home, 53);
    let a = scratch("held-a");
    std::fs::create_dir_all(&a).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    // The list's lock, held from outside as such a process holds it: shared, as the instance's
    // own holds are, so only the clearing, which takes it whole, is kept out.
    let lock = StemMaster::hold_list_for_test(&home, &home, own).unwrap();
    m.storage().choose_folder(a.clone());
    until(&mut m, "the record names the folder", |_| session.record().and_then(|record| record.folder).is_some());
    let held = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < held {
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(lists(&home), 1, "the list there was taken while its lock was held");
    drop(lock);
    until(&mut m, "the holding place is cleared once the lock is let go", |_| lists(&home) == 0 && stems_in(&home) == 0);
    assert_eq!((lists(&a), stems_in(&a)), (1, 1));
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// "Keep on this computer" before anything was ever kept on it: the holding place is made, as it
/// is for the first stems kept there, and the answer holds. (The move there refused it as "not
/// there"; the plug-in's ARA test of a refused write failed so when it ran before any test had
/// kept stems.)
#[test]
fn keeping_here_makes_the_holding_place_when_it_is_not_there_yet() {
    let home = scratch("keep-here-new");
    let session = Memory::with(&[]);
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    assert!(!home.exists(), "nothing was kept yet");
    storage.keep_here();
    until(&mut m, "the move ends", |_| storage.view().answer == Answer::KeepHere || storage.view().note.is_some_and(|note| note.contains("failed")));
    assert_eq!(storage.view().answer, Answer::KeepHere, "{:?}", storage.view().note);
    assert_eq!(session.record().map(|record| record.answer), Some(Answer::KeepHere));
    assert!(home.is_dir());
    drop(m);
    let _ = std::fs::remove_dir_all(home);
}

/// An answer given before the worker's first pass is a move like any other: an instance whose
/// stems are in a folder, opened again, is told at once to keep them on this computer. The stems
/// come here before the record names it. (Caught under load: the answer was taken as if nothing
/// were on disk, the record named this computer at once, and nothing was moved.)
#[test]
fn an_answer_before_the_workers_first_pass_moves_the_stems() {
    let home = scratch("first-pass-home");
    let own = analysed(&home, 54);
    let wanted = stems_in(&home);
    let a = scratch("first-pass-a");
    std::fs::create_dir_all(&a).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.storage().choose_folder(a.clone());
    until(&mut m, "the stems go to the folder and leave this computer", |_| session.record().and_then(|record| record.folder).is_some() && stems_in(&a) == wanted && stems_in(&home) == 0 && lists(&home) == 0);
    drop(m);
    // The project opened again, and the answer given at once.
    let mut m = home_only(&home);
    m.set_session(session.clone());
    StemMaster::stall_next_worker(Duration::from_millis(500));
    let mut m = start(m, RATE);
    m.storage().keep_here();
    until(&mut m, "the record names this computer", |_| session.record().is_some_and(|record| record.answer == Answer::KeepHere));
    assert_eq!((stems_in(&home), lists(&home)), (wanted, 1), "the record named this computer before the stems were here");
    // Back to the folder; then the project opened again, and the answer given before `prepare`.
    m.storage().choose_folder(a.clone());
    until(&mut m, "the stems go back to the folder", |_| session.record().and_then(|record| record.folder).is_some() && stems_in(&a) == wanted && stems_in(&home) == 0 && lists(&home) == 0);
    drop(m);
    let mut m = home_only(&home);
    m.set_session(session.clone());
    m.storage().keep_here();
    // Nothing moves before the plug-in starts, and the page says so.
    let note = m.storage().view().note;
    assert!(note.as_deref().is_some_and(|note| note.contains("when the plug-in starts")), "{note:?}");
    // Started, with stems on disk to move: they are moving (its first pass held a moment).
    StemMaster::stall_next_worker(Duration::from_millis(500));
    let mut m = start(m, RATE);
    let note = m.storage().view().note;
    assert!(note.as_deref().is_some_and(|note| note.starts_with("Moving the stems to")), "once started: {note:?}");
    until(&mut m, "the record names this computer", |_| session.record().is_some_and(|record| record.answer == Answer::KeepHere));
    assert_eq!((stems_in(&home), lists(&home)), (wanted, 1), "before prepare: the record named this computer before the stems were here");
    drop(m);
    // An answer held before `prepare`, then "Use the loaded": the move is called off, and so is its note.
    let mut m = home_only(&home);
    m.set_session(session.clone());
    m.storage().choose_folder(a.clone());
    session.load(&record_of(own));
    m.storage().use_loaded(&m.storage().view());
    let note = m.storage().view().note;
    assert!(!note.as_deref().is_some_and(|note| note.contains("when the plug-in starts")), "after Use the loaded: {note:?}");
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// An instance with `files` stem files and its list in `home`: its identifier.
fn analysed_files(home: &Path, files: usize, seed: u64) -> [u8; 12] {
    let (mut first, _, _) = ready_with(home_only(home), PAGES, seed);
    let identifier = first.place().identifier.unwrap();
    for k in 1..files {
        let (l, r) = music(PAGES * PAGE, seed + k as u64);
        play(&mut first, &l, &r, (k * PAGES * PAGE) as i64);
        until(&mut first, "another stem file", |_| stems_in(home) > k);
    }
    // Its list names them all before the object goes.
    idle(&mut first, 1500);
    drop(first);
    assert_eq!((stems_in(home), lists(home)), (files, 1));
    identifier
}

fn stem_names(dir: &Path) -> std::collections::BTreeSet<std::ffi::OsString> {
    std::fs::read_dir(dir).map(|read| read.flatten().map(|entry| entry.file_name()).filter(|name| name.to_string_lossy().ends_with(".stems")).collect()).unwrap_or_default()
}

/// The audit's P8: two open copies of one instance (a duplicated track) choose the same folder a
/// pass apart, and each takes the other's copies there as whole. One is answered "Keep on this
/// computer" and takes back the copies it placed; the other went on trusting them, wrote its list
/// and arrived, and its clearing then removed the holding place's copies: 3 of 4 stem files were
/// nowhere. No stem file may be lost, and the place the record names holds them all.
#[test]
fn two_open_copies_one_taking_back_what_the_other_trusts_lose_no_stem_file() {
    let home = scratch("p8-home");
    let own = analysed_files(&home, 4, 171);
    let all = stem_names(&home);
    let a = scratch("p8-a");
    std::fs::create_dir_all(&a).unwrap();
    let (s1, s2) = (Memory::with(&record_of(own)), Memory::with(&record_of(own)));
    let mut x1 = home_only(&home);
    x1.set_session(s1.clone());
    let mut x1 = start(x1, RATE);
    let mut x2 = home_only(&home);
    x2.set_session(s2.clone());
    let mut x2 = start(x2, RATE);
    x1.slow_worker(Duration::from_millis(1000));
    x2.slow_worker(Duration::from_millis(1000));
    idle(&mut x1, 1200);
    x1.storage().choose_folder(a.clone());
    until(&mut x1, "a first copy in A", |_| stems_in(&a) >= 1);
    std::thread::sleep(Duration::from_millis(400));
    x2.storage().choose_folder(a.clone());
    until(&mut x2, "three copies in A", |_| stems_in(&a) >= 3);
    x1.storage().keep_here();
    let named_a = |session: &Memory| session.record().and_then(|record| record.folder).is_some();
    until(&mut x2, "the second copy's move ends", |x| named_a(&s2) || x.storage().view().note.is_some_and(|note| note.contains("failed")));
    drop(x1);
    x2.slow_worker(Duration::ZERO);
    if named_a(&s2) {
        until(&mut x2, "the holding place is cleared", |_| lists(&home) == 0);
    }
    let anywhere: std::collections::BTreeSet<_> = stem_names(&a).union(&stem_names(&home)).cloned().collect();
    let left = (stem_names(&a).len(), lists(&a), stem_names(&home).len(), lists(&home));
    assert!(all.is_subset(&anywhere), "stem files gone everywhere: {} of {}; A and home hold {left:?}", all.difference(&anywhere).count(), all.len());
    let there = if named_a(&s2) { &a } else { &home };
    assert!(all.is_subset(&stem_names(there)), "the place the record names holds them all: A and home hold {left:?}");
    drop(x2);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A copy that goes from the destination while the move is under way (after the move saw it whole,
/// before it writes its list) is copied again, and no old copy goes before its new one is there.
#[test]
fn a_copy_gone_from_the_destination_mid_move_is_copied_again() {
    let home = scratch("gone-mid-move-home");
    let own = analysed_files(&home, 3, 181);
    let all = stem_names(&home);
    let a = scratch("gone-mid-move-a");
    std::fs::create_dir_all(&a).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    // A second a pass: the copies are all there a pass before the list is written.
    m.slow_worker(Duration::from_millis(1000));
    idle(&mut m, 1200);
    m.storage().choose_folder(a.clone());
    until(&mut m, "every copy in A", |_| stem_names(&a) == all);
    std::fs::remove_file(a.join(all.iter().next().unwrap())).unwrap();
    m.slow_worker(Duration::ZERO);
    until(&mut m, "the record names A, and the holding place is cleared", |_| session.record().and_then(|record| record.folder).is_some() && lists(&home) == 0);
    let anywhere: std::collections::BTreeSet<_> = stem_names(&a).union(&stem_names(&home)).cloned().collect();
    let left = (stem_names(&a).len(), lists(&a), stem_names(&home).len(), lists(&home));
    assert!(all.is_subset(&anywhere), "stem files gone everywhere: {} of {}; A and home hold {left:?}", all.difference(&anywhere).count(), all.len());
    assert!(all.is_subset(&stem_names(&a)), "A, which the record names, holds them all: A and home hold {left:?}");
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The audit's point 8: a copy a move placed and then takes back stays when another instance holds
/// it (one that took it as its own and has not listed it yet), as `remove_files` leaves it.
#[test]
fn a_copy_another_instance_holds_is_not_taken_back() {
    let home = scratch("held-copy-home");
    let own = analysed_files(&home, 2, 191);
    let mut names: Vec<PathBuf> = std::fs::read_dir(&home).unwrap().flatten().map(|entry| entry.path()).filter(|path| path.to_string_lossy().ends_with(".stems")).collect();
    names.sort();
    let a = scratch("held-copy-a");
    std::fs::create_dir_all(&a).unwrap();
    // A file that is not a stem file at the name of the second: the move fails after it placed
    // the first, and takes it back.
    std::fs::write(a.join(names[1].file_name().unwrap()), b"not a stem file").unwrap();
    // Another instance holds the first file's bucket, as one that took that copy as its own does.
    let first = names[0].file_name().unwrap().to_string_lossy().into_owned();
    std::fs::create_dir_all(home.join(".holds")).unwrap();
    let held = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(home.join(".holds").join(&first[..2])).unwrap();
    held.lock_shared().unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.storage().choose_folder(a.clone());
    until(&mut m, "the move failed", |m| m.storage().view().note.as_deref().is_some_and(|note| note.contains("failed")));
    assert!(a.join(&first).exists(), "the copy another instance holds was taken back");
    drop(held);
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A copy a take-back found held a moment (a child process another thread started inherits the
/// lock between fork and exec, as another instance's hold) is taken back once it is free.
#[test]
fn a_copy_held_a_moment_is_taken_back_once_free() {
    let home = scratch("held-moment-home");
    let own = analysed_files(&home, 2, 193);
    let mut names: Vec<PathBuf> = std::fs::read_dir(&home).unwrap().flatten().map(|entry| entry.path()).filter(|path| path.to_string_lossy().ends_with(".stems")).collect();
    names.sort();
    let a = scratch("held-moment-a");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::write(a.join(names[1].file_name().unwrap()), b"not a stem file").unwrap();
    let first = names[0].file_name().unwrap().to_string_lossy().into_owned();
    std::fs::create_dir_all(home.join(".holds")).unwrap();
    let held = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(home.join(".holds").join(&first[..2])).unwrap();
    held.lock_shared().unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.storage().choose_folder(a.clone());
    until(&mut m, "the move failed", |m| m.storage().view().note.as_deref().is_some_and(|note| note.contains("failed")));
    assert!(a.join(&first).exists(), "the copy held was taken back while held");
    drop(held);
    until(&mut m, "the copy taken back once free", |_| !a.join(&first).exists());
    assert!(a.join(names[1].file_name().unwrap()).exists(), "the file that is not the store's stays");
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The audit's P5: "Use the loaded" on a load of this instance's record that names the place its
/// running move goes to. The move was called off and took back its copies there, and the record
/// named the folder, which held a list and no stem file. The move goes on and arrives.
#[test]
fn use_the_loaded_naming_the_running_moves_destination_lets_the_move_arrive() {
    let home = scratch("p5-home");
    let own = analysed_files(&home, 3, 141);
    let wanted = stems_in(&home);
    let a = scratch("p5-a");
    std::fs::create_dir_all(&a).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    m.slow_worker(Duration::from_millis(300));
    storage.choose_folder(a.clone());
    until(&mut m, "a first copy in A", |_| stems_in(&a) >= 1);
    session.load(&Record { answer: Answer::Folder, identifier: Some(own), folder: Some(a.clone()) }.encode().unwrap());
    storage.use_loaded(&storage.view());
    m.slow_worker(Duration::ZERO);
    until(&mut m, "the record names A, its list is there, and no move is under way", |_| {
        session.record().and_then(|record| record.folder).is_some() && lists(&a) == 1 && !storage.view().note.is_some_and(|note| note.starts_with("Moving"))
    });
    assert_eq!(stems_in(&a), wanted, "A, which the record names, holds every stem file: {:?}", storage.view());
    until(&mut m, "the holding place is cleared", |_| (stems_in(&home), lists(&home)) == (0, 0));
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Approve (`how` false) or Use the loaded with a folder (`how` true) for a folder this computer
/// has not approved, while the stems are in the holding place: the stems go there first, as with
/// Choose folder. (The audit's P3: the approval made the folder the place written to at once, and
/// its list named stems it did not hold; the page showed it read-only.)
fn approved_folder_gets_the_stems(name: &str, seed: u64, loaded: bool) {
    let home = scratch(&format!("{name}-home"));
    let own = analysed_files(&home, 2, seed);
    let wanted = stems_in(&home);
    let a = scratch(&format!("{name}-a"));
    std::fs::create_dir_all(&a).unwrap();
    let named_a = Record { answer: Answer::Folder, identifier: Some(own), folder: Some(a.clone()) }.encode().unwrap();
    let session = Memory::with(&if loaded { record_of(own) } else { named_a.clone() });
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    if loaded {
        session.load(&named_a);
        until(&mut m, "the load is shown", |_| storage.view().loaded.is_some());
        storage.use_loaded(&storage.view());
    } else {
        until(&mut m, "the folder shown as not approved", |_| storage.view().folder_state == FolderState::NotApproved);
        storage.approve_folder(&storage.view());
    }
    until(&mut m, "a list in A, and no move under way", |_| lists(&a) == 1 && !storage.view().note.is_some_and(|note| note.starts_with("Moving")));
    assert_eq!(stems_in(&a), wanted, "A, which the record names, holds every stem file: {:?}", storage.view());
    assert!(session.record().and_then(|record| record.folder).is_some(), "the record names A");
    until(&mut m, "the page shows A in use", |_| storage.view().folder_state == FolderState::Available);
    let cleared = within(&mut m, 10, || (stems_in(&home), lists(&home)) == (0, 0));
    assert!(cleared, "the holding place keeps its list and copies: {:?}", (stems_in(&home), lists(&home)));
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn approving_the_sessions_folder_brings_the_stems_there_first() {
    approved_folder_gets_the_stems("p3-approve", 121, false);
}

#[test]
fn using_a_loaded_record_with_a_folder_brings_the_stems_there_first() {
    approved_folder_gets_the_stems("p3-loaded", 125, true);
}

/// The audit's point 9: an answer given once the worker has ended (the plug-in closed, or prepared
/// again at another rate) was taken at once, with no move: the record named this computer, which
/// held no stem file. It is held for the next worker, which moves the stems.
#[test]
fn an_answer_after_the_workers_end_waits_for_the_next_worker() {
    let home = scratch("ended-home");
    let own = analysed(&home, 58);
    let wanted = stems_in(&home);
    let a = scratch("ended-a");
    std::fs::create_dir_all(&a).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.storage().choose_folder(a.clone());
    until(&mut m, "the stems in A, and the holding place cleared", |_| session.record().and_then(|record| record.folder).is_some() && stems_in(&a) == wanted && lists(&home) == 0);
    let storage = m.storage();
    drop(m);
    // The worker's end comes just after the object's (it is not waited for).
    std::thread::sleep(Duration::from_millis(300));
    storage.keep_here();
    assert_eq!(session.record().map(|record| record.answer), Some(Answer::Folder), "the record named this computer, which holds no stem file");
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Processes `m` until `done` holds, for at most `seconds`: whether it held.
fn within(m: &mut StemMaster, seconds: u64, done: impl Fn() -> bool) -> bool {
    let begun = Instant::now();
    while !done() && begun.elapsed() < Duration::from_secs(seconds) {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(Duration::from_millis(5));
    }
    done()
}

/// The audit's P1: the plug-in closed while a move copies. The worker's end did not take back what
/// the move placed, so those copies stayed in the folder with no list naming them, and nothing
/// cleared them (the record names the old place). The worker's end takes them back.
#[test]
fn a_move_cut_short_by_the_workers_end_takes_back_its_copies() {
    let home = scratch("cut-short-home");
    let own = analysed_files(&home, 3, 101);
    let wanted = stems_in(&home);
    let a = scratch("cut-short-a");
    std::fs::create_dir_all(&a).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.slow_worker(Duration::from_millis(300));
    m.storage().choose_folder(a.clone());
    until(&mut m, "a first copy in A", |_| stems_in(&a) >= 1);
    drop(m);
    let begun = Instant::now();
    while (stems_in(&a), lists(&a)) != (0, 0) && begun.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!((stems_in(&a), lists(&a)), (0, 0), "copies the move placed stay in A, with no list naming them");
    assert_eq!((stems_in(&home), lists(&home)), (wanted, 1), "the stems stay where the record names");
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The audit's P2: a move from a folder back to this computer arrives, its clearing is put off by
/// a lock held a moment, and the plug-in is closed within that second. The pending clearing lived
/// only in memory, so the folder kept its list and copies for good. It is kept in the holding
/// place, and the next object of the instance finishes it.
#[test]
fn a_clearing_put_off_at_the_plug_ins_end_is_finished_at_the_next_open() {
    let home = scratch("put-off-end-home");
    let own = analysed_files(&home, 1, 111);
    let wanted = stems_in(&home);
    let a = scratch("put-off-end-a");
    std::fs::create_dir_all(&a).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.storage().choose_folder(a.clone());
    until(&mut m, "the stems go to A and leave home", |_| session.record().and_then(|record| record.folder).is_some() && stems_in(&a) == wanted && lists(&home) == 0 && stems_in(&home) == 0);
    let lock = StemMaster::hold_list_for_test(&home, &a, own).unwrap();
    m.storage().keep_here();
    until(&mut m, "the record names this computer", |_| session.record().is_some_and(|record| record.answer == Answer::KeepHere));
    idle(&mut m, 100);
    drop(m);
    drop(lock);
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let cleared = within(&mut m, 10, || (stems_in(&a), lists(&a)) == (0, 0));
    assert!(cleared, "A keeps a list and copies nothing clears: A holds {:?}", (stems_in(&a), lists(&a)));
    assert_eq!((stems_in(&home), lists(&home)), (wanted, 1));
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The audit's P4: the session's folder is not approved here, and Choose folder picks that very
/// folder. The choice approved it before the move's old place was worked out, so the old place
/// was the new one, and the holding place kept its list and copies. Every place that holds this
/// instance's list is cleared but the new one.
#[test]
fn choosing_the_sessions_own_folder_clears_the_holding_place() {
    let home = scratch("p4-home");
    let own = analysed_files(&home, 2, 131);
    let wanted = stems_in(&home);
    let a = scratch("p4-a");
    std::fs::create_dir_all(&a).unwrap();
    let record = Record { answer: Answer::Folder, identifier: Some(own), folder: Some(a.clone()) };
    let session = Memory::with(&record.encode().unwrap());
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    until(&mut m, "the folder shown as not approved", |_| storage.view().folder_state == FolderState::NotApproved);
    storage.choose_folder(a.clone());
    until(&mut m, "the stems in A", |_| stems_in(&a) == wanted && lists(&a) == 1);
    let cleared = within(&mut m, 10, || (stems_in(&home), lists(&home)) == (0, 0));
    assert!(cleared, "the holding place keeps its list and copies: {:?} ({:?})", (stems_in(&home), lists(&home)), storage.view().note);
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Approve of a folder that cannot be written, which holds every stem file and this instance's
/// list naming them all (a read-only copy of the session): approved and shown read-only, as
/// before Approve moved the stems first; the list write it cannot do is no failure.
#[cfg(target_os = "macos")]
#[test]
fn approving_a_read_only_folder_that_holds_everything_uses_it() {
    let home = scratch("ro-approve-home");
    let own = analysed_files(&home, 2, 151);
    let wanted = stems_in(&home);
    let a = scratch("ro-approve-a");
    std::fs::create_dir_all(&a).unwrap();
    for entry in std::fs::read_dir(&home).unwrap().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.ends_with(".stems") || name.ends_with(".list") {
            std::fs::copy(entry.path(), a.join(&*name)).unwrap();
        }
    }
    let flags = |flag: &str| std::process::Command::new("chflags").arg(flag).arg(&a).status().unwrap().success();
    assert!(flags("uchg"));
    let session = Memory::with(&Record { answer: Answer::Folder, identifier: Some(own), folder: Some(a.clone()) }.encode().unwrap());
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    until(&mut m, "the folder shown as not approved", |_| storage.view().folder_state == FolderState::NotApproved);
    storage.approve_folder(&storage.view());
    let begun = Instant::now();
    while storage.view().folder_state != FolderState::ReadOnly && !storage.view().note.is_some_and(|note| note.contains("failed")) && begun.elapsed() < Duration::from_secs(60) {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let shown = storage.view();
    drop(m);
    assert!(flags("nouchg"));
    assert_eq!(shown.folder_state, FolderState::ReadOnly, "{shown:?}");
    assert!(!shown.note.as_deref().is_some_and(|note| note.contains("failed")), "{shown:?}");
    assert!(!shown.note.as_deref().is_some_and(|note| note.starts_with("Stems moved")), "nothing moved: {shown:?}");
    assert!(session.record().and_then(|record| record.folder).is_some(), "the record names A");
    assert_eq!(stems_in(&a), wanted);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A worker that cannot be started after one that was let go (it did not end in time): an
/// answer then waits for a worker, as before the first start, and the page does not say
/// "Moving" while nothing moves.
#[test]
fn an_answer_when_no_worker_could_start_does_not_say_moving() {
    let home = scratch("no-spawn-home");
    let own = analysed(&home, 161);
    let a = scratch("no-spawn-a");
    std::fs::create_dir_all(&a).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    // Deaf for longer than the wait for its end: it is let go.
    m.stall_worker(Duration::from_millis(4000));
    stall_taken(&m);
    StemMaster::fail_next_worker();
    m.prepare(RATE * 2.0, BLOCK);
    // An answer the shelf takes at once (Choose folder waits for a worker to take its order).
    storage.keep_here();
    let note = storage.view().note;
    assert!(!note.as_deref().is_some_and(|note| note.starts_with("Moving")), "{note:?}");
    drop(m);
    std::thread::sleep(Duration::from_millis(4000));
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A worker let go (deaf for longer than the wait for its end) that wakes while a newer worker
/// runs takes none of the page's orders: Remove goes to the newer worker, and works there.
#[test]
fn a_worker_let_go_takes_none_of_the_pages_orders() {
    let home = scratch("let-go-home");
    let own = analysed(&home, 171);
    let wanted = stems_in(&home);
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    let begun = Instant::now();
    // Deaf for 3 s: the prepare below waits a second for its end, then lets it go.
    m.stall_worker(Duration::from_millis(3000));
    stall_taken(&m);
    m.prepare(RATE * 2.0, BLOCK);
    // The newer worker takes orders 6 s from now; the one let go wakes about 2 s from now, and
    // ends (a loaded machine may take a while: its holds keep the list from a Remove until then).
    m.pause_before_orders(Duration::from_millis(6000));
    storage.remove(&storage.view());
    while begun.elapsed() < Duration::from_millis(5000) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!((stems_in(&home), lists(&home)), (wanted, 1), "the worker let go took Remove: {:?}", storage.view().note);
    let done = within(&mut m, 60, || lists(&home) == 0 && storage.view().note.is_some());
    assert!(done, "Remove done by the newer worker: {:?}", storage.view().note);
    drop(m);
    let _ = std::fs::remove_dir_all(home);
}

/// A copy the clearing of an old place finds held a moment (a child process another thread
/// started holds every lock of its parent until its program runs) is cleared once free, as a held
/// list is. (Caught under load: the folder kept a copy and no list, for good.)
#[test]
fn a_clearing_takes_a_copy_held_a_moment_once_free() {
    let home = scratch("copy-held-home");
    let own = analysed(&home, 59);
    let a = scratch("copy-held-a");
    std::fs::create_dir_all(&a).unwrap();
    let mut names: Vec<String> = std::fs::read_dir(&home).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).filter(|name| name.ends_with(".stems")).collect();
    names.sort();
    std::fs::create_dir_all(home.join(".holds")).unwrap();
    let held = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(home.join(".holds").join(&names[0][..2])).unwrap();
    held.lock_shared().unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.storage().choose_folder(a.clone());
    // Not the list: one time in 256 it shares the bucket held, and waits for it too.
    until(&mut m, "the record names A", |_| session.record().and_then(|record| record.folder).is_some());
    idle(&mut m, 300);
    assert!(home.join(&names[0]).exists(), "the copy held was taken while held");
    drop(held);
    until(&mut m, "the copy and the list cleared once free", |_| !home.join(&names[0]).exists() && lists(&home) == 0);
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The audit's P11 (the read of piece 3): a move's clearing kept for the next open (`.leaving`)
/// was taken up after the project went back to an older save, which names the holding place and
/// was worked on there: the holding place lost its list and a stem file the older save needs. A
/// place is cleared only while its list is the one the clearing was for.
#[test]
fn a_kept_clearing_leaves_a_place_worked_on_since() {
    let home = scratch("kept-revert-home");
    let own = analysed_files(&home, 1, 221);
    let t0 = Instant::now();
    let mut notes: Vec<String> = Vec::new();
    let snap = |tag: &str| format!("{tag} @{} ms: stems {:?} lists {:?}", t0.elapsed().as_millis(), std::fs::read_dir(&home).unwrap().flatten().filter_map(|e| { let n = e.file_name().to_string_lossy().into_owned(); n.ends_with(".stems").then(|| n[..4].to_string()) }).collect::<Vec<_>>(), std::fs::read_dir(&home).unwrap().flatten().filter_map(|e| { let n = e.file_name().to_string_lossy().into_owned(); n.ends_with(".list").then(|| (n[..4].to_string(), e.metadata().unwrap().len())) }).collect::<Vec<_>>());
    let a = scratch("kept-revert-a");
    std::fs::create_dir_all(&a).unwrap();
    let newer = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(newer.clone());
    let mut m = start(m, RATE);
    let lock = StemMaster::hold_list_for_test(&home, &home, own).unwrap();
    m.storage().choose_folder(a.clone());
    until(&mut m, "the record names A", |_| newer.record().and_then(|record| record.folder).is_some());
    idle(&mut m, 100);
    drop(m);
    drop(lock);
    assert_eq!(lists(&home), 1, "the clearing was put off");
    // The older save, which names the holding place, is worked on: a second stem file.
    let older = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(older.clone());
    let mut m = start(m, RATE);
    let (l, r) = music(PAGES * PAGE, 222);
    play(&mut m, &l, &r, (PAGES * PAGE) as i64);
    until(&mut m, "a second stem file here", |_| stems_in(&home) >= 2);
    notes.push(snap("older: second file seen"));
    idle(&mut m, 1500);
    notes.push(snap("older: before drop"));
    notes.push(format!("older ends before drop {:?}", m.worker_ends_for_test()));
    drop(m);
    notes.push(snap("older: dropped"));
    // The newer save again: its open finds the kept clearing.
    let mut m = home_only(&home);
    m.set_session(newer.clone());
    let mut m = start(m, RATE);
    let cleared = within(&mut m, 3, || lists(&home) == 0);
    drop(m);
    notes.push(snap("newer: dropped"));
    assert!(!cleared, "the holding place lost its list: {:?}", (stems_in(&home), lists(&home)));
    let mut m = home_only(&home);
    m.set_session(older.clone());
    let m = start(m, RATE);
    let restored = view(&m)[VIEW_RESTORED_S];
    drop(m);
    let full = (2 * PAGES * PAGE) as f32 / RATE;
    notes.push(snap("older again: dropped"));
    assert!((restored - full).abs() < 1e-3, "the older save gets {restored:.3} s of {full:.3} s back\nNOTES\n{}", notes.join("\n"));
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// P4's wider old places (the read of piece 3, item 4): choosing the session's own folder clears
/// the holding place only while its list is the one this object read there. Work done there since
/// by a copy of the instance (an older save open beside it) stays.
#[test]
fn choosing_the_sessions_own_folder_keeps_work_done_in_the_holding_place_since() {
    let home = scratch("p4-since-home");
    let own = analysed_files(&home, 1, 231);
    let wanted = stems_in(&home);
    let a = scratch("p4-since-a");
    std::fs::create_dir_all(&a).unwrap();
    let session = Memory::with(&Record { answer: Answer::Folder, identifier: Some(own), folder: Some(a.clone()) }.encode().unwrap());
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    until(&mut m, "the folder shown as not approved", |_| storage.view().folder_state == FolderState::NotApproved);
    // A copy of the instance that names the holding place works there meanwhile.
    let mut y = home_only(&home);
    y.set_session(Memory::with(&record_of(own)));
    let mut y = start(y, RATE);
    let (l, r) = music(PAGES * PAGE, 232);
    play(&mut y, &l, &r, (PAGES * PAGE) as i64);
    until(&mut y, "a second stem file here", |_| stems_in(&home) > wanted);
    idle(&mut y, 1500);
    drop(y);
    storage.choose_folder(a.clone());
    until(&mut m, "the stems in A", |_| stems_in(&a) == wanted && lists(&a) == 1);
    let cleared = within(&mut m, 3, || lists(&home) == 0);
    assert!(!cleared, "the holding place lost its list, which names the copy's work: {:?}", (stems_in(&home), lists(&home)));
    assert_eq!(stems_in(&home), wanted + 1);
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A worker let go that ends after a newer worker started does not write its list at its end:
/// the list is the newer worker's (at another rate, `write_list` replaces the newer one).
#[test]
fn a_worker_let_go_leaves_the_list_to_the_newer_worker() {
    let home = scratch("let-go-flush-home");
    let own = analysed(&home, 173);
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let list = std::fs::read_dir(&home).unwrap().flatten().map(|entry| entry.path()).find(|path| path.to_string_lossy().ends_with(".list")).unwrap();
    let before = std::fs::read(&list).unwrap();
    // No list can be written for now: what the worker keeps waits to be listed.
    let publish = home.join(".holds").join("publish");
    let _ = std::fs::remove_file(&publish);
    std::fs::create_dir_all(&publish).unwrap();
    let stems = stems_in(&home);
    let (l, r) = music(PAGES * PAGE, 174);
    play(&mut m, &l, &r, (PAGES * PAGE) as i64);
    until(&mut m, "a stem file kept, not listed", |_| stems_in(&home) > stems);
    // Deaf for 3 s: the prepare below waits a second for its end, then lets it go.
    m.stall_worker(Duration::from_millis(3000));
    stall_taken(&m);
    m.prepare(RATE * 2.0, BLOCK);
    std::fs::remove_dir(&publish).unwrap();
    // The worker let go wakes about 2 s from now, and ends: only the newer one runs then.
    let running = m.workers_running_for_test();
    let ended = within(&mut m, 30, || running() == 1);
    assert!(ended, "the worker let go did not end");
    assert_eq!(std::fs::read(&list).unwrap(), before, "the worker let go wrote its list at its end: {:#?}", m.worker_ends_for_test());
    drop(m);
    let _ = std::fs::remove_dir_all(home);
}

/// The audit's P7: another open instance whose files share the lock bucket of this instance's
/// list (one bucket in 256; a large session holds about 100) held that bucket for its whole life.
/// The clearing took it for a hold of the list, put itself off 30 times and gave up, and the old
/// place kept the list and its copies for good. Only a hold of the list itself puts it off now.
#[test]
fn another_instance_in_the_lists_bucket_does_not_keep_the_old_place() {
    let home = scratch("same-bucket-home");
    let own = analysed(&home, 181);
    let wanted = stems_in(&home);
    let a = scratch("same-bucket-a");
    std::fs::create_dir_all(&a).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.storage().choose_folder(a.clone());
    until(&mut m, "the stems in A, and the holding place cleared", |_| session.record().and_then(|record| record.folder).is_some() && stems_in(&a) == wanted && lists(&home) == 0 && stems_in(&home) == 0);
    // Another instance's hold on the bucket of this instance's list, for as long as it is open.
    let bucket = format!("{:02x}", own[0]);
    std::fs::create_dir_all(home.join(".holds")).unwrap();
    let other = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(home.join(".holds").join(&bucket)).unwrap();
    other.lock_shared().unwrap();
    m.storage().keep_here();
    until(&mut m, "the record names this computer", |_| session.record().is_some_and(|record| record.answer == Answer::KeepHere));
    // A stem file of its own may be in that bucket too (its name is its content's hash): that
    // one stays while the other instance holds the bucket, and goes once it lets go.
    let left = |dir: &Path| -> Vec<String> { std::fs::read_dir(dir).unwrap().filter_map(|entry| entry.ok()?.file_name().into_string().ok()).filter(|name| name.ends_with(".stems")).collect() };
    let cleared = within(&mut m, 10, || lists(&a) == 0 && left(&a).iter().all(|name| name.starts_with(&bucket)));
    assert!(cleared, "A keeps this instance's list, or copies the other instance does not hold: {:?}", (left(&a), lists(&a), &bucket));
    assert_eq!((stems_in(&home), lists(&home)), (wanted, 1));
    drop(other);
    let gone = within(&mut m, 10, || stems_in(&a) == 0);
    assert!(gone, "a copy in the bucket let go stays: {:?}", left(&a));
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// P12 (read of the list lock). Two open copies of one instance. X1 chooses A: its list there is
/// written after X1 opened. X2 opens on a record naming A, then chooses B; its clearing of A must
/// not take A's list while X1, whose record names A, is open (X1 holds it as one it wrote).
#[test]
fn a_list_written_after_open_is_held() {
    let home = scratch("p12-home");
    let own = analysed_files(&home, 1, 231);
    let wanted = stems_in(&home);
    let (a, b) = (scratch("p12-a"), scratch("p12-b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let s1 = Memory::with(&record_of(own));
    let mut x1 = home_only(&home);
    x1.set_session(s1.clone());
    let mut x1 = start(x1, RATE);
    x1.storage().choose_folder(a.clone());
    until(&mut x1, "X1 in A, and home cleared", |_| s1.record().and_then(|record| record.folder).is_some() && lists(&home) == 0 && stems_in(&a) == wanted);
    let s2 = Memory::with(&Record { answer: Answer::Folder, identifier: Some(own), folder: Some(a.clone()) }.encode().unwrap());
    let mut x2 = home_only(&home);
    x2.set_session(s2.clone());
    let mut x2 = start(x2, RATE);
    idle(&mut x2, 500);
    x2.storage().choose_folder(b.clone());
    until(&mut x2, "X2's record names B", |_| s2.record().and_then(|record| record.folder).is_some_and(|folder| folder.ends_with(b.file_name().unwrap())));
    idle(&mut x2, 3000);
    idle(&mut x1, 200);
    let a_now = (stems_in(&a), lists(&a));
    drop(x2);
    drop(x1);
    let mut x1 = home_only(&home);
    x1.set_session(s1.clone());
    let x1 = start(x1, RATE);
    let restored = view(&x1)[VIEW_RESTORED_S];
    drop(x1);
    assert_eq!(a_now.1, 1, "A's list, which the open copy X1 uses, was cleared: A holds {a_now:?}; X1 reopened gets {restored:.3} s back");
    for dir in [home, a, b] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A worker let go whose successor could not be started still owns the list: it writes it at its
/// end (no other worker will).
#[test]
fn a_worker_let_go_writes_its_list_when_no_newer_one_started() {
    let home = scratch("let-go-unstarted-home");
    let own = analysed(&home, 175);
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let list = std::fs::read_dir(&home).unwrap().flatten().map(|entry| entry.path()).find(|path| path.to_string_lossy().ends_with(".list")).unwrap();
    let before = std::fs::read(&list).unwrap();
    // No list can be written for now: what the worker keeps waits to be listed.
    let publish = home.join(".holds").join("publish");
    let _ = std::fs::remove_file(&publish);
    std::fs::create_dir_all(&publish).unwrap();
    let stems = stems_in(&home);
    let (l, r) = music(PAGES * PAGE, 176);
    play(&mut m, &l, &r, (PAGES * PAGE) as i64);
    until(&mut m, "a stem file kept, not listed", |_| stems_in(&home) > stems);
    m.stall_worker(Duration::from_millis(3000));
    stall_taken(&m);
    StemMaster::fail_next_worker();
    m.prepare(RATE * 2.0, BLOCK);
    std::fs::remove_dir(&publish).unwrap();
    // The worker let go wakes about 2 s from now, and ends: then none runs.
    let running = m.workers_running_for_test();
    let ended = within(&mut m, 30, || running() == 0);
    assert!(ended, "the worker let go did not end: {:#?}", m.worker_ends_for_test());
    assert_ne!(std::fs::read(&list).unwrap(), before, "the worker let go did not write its list, and no other worker runs: {:#?}", m.worker_ends_for_test());
    drop(m);
    let _ = std::fs::remove_dir_all(home);
}

/// Remove given while a worker let go still holds the list (deaf for a while) waits for that
/// worker's end, then removes it: it does not act once and leave the list.
#[test]
fn remove_waits_for_a_worker_let_go() {
    let home = scratch("remove-let-go-home");
    let own = analysed(&home, 177);
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.stall_worker(Duration::from_millis(3000));
    stall_taken(&m);
    m.prepare(RATE * 2.0, BLOCK);
    let storage = m.storage();
    storage.remove(&storage.view());
    let done = within(&mut m, 10, || lists(&home) == 0);
    assert!(done, "Remove left the list: {:?}", storage.view().note);
    drop(m);
    let _ = std::fs::remove_dir_all(home);
}

/// A copy the clearing of an old place still finds held after its tries (an unrelated open
/// instance pins its bucket for its whole life) waits, and goes once that instance closes.
#[test]
fn a_copy_held_past_its_tries_goes_once_free() {
    let home = scratch("stranded-home");
    let own = analysed(&home, 61);
    let a = scratch("stranded-a");
    std::fs::create_dir_all(&a).unwrap();
    let mut names: Vec<String> = std::fs::read_dir(&home).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).filter(|name| name.ends_with(".stems")).collect();
    names.sort();
    std::fs::create_dir_all(home.join(".holds")).unwrap();
    let held = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(home.join(".holds").join(&names[0][..2])).unwrap();
    held.lock_shared().unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.quick_retries_for_test();
    // In real time: nothing of this is tried while the host renders offline.
    m.set_offline(false);
    m.storage().choose_folder(a.clone());
    until(&mut m, "the record names A, and the holding place's list is gone", |_| session.record().and_then(|record| record.folder).is_some() && lists(&home) == 0);
    // The clearing waits for the held copy (its first line names the new place), until its tries
    // are spent: then no clearing is left in the file.
    let clearing = |home: &Path| std::fs::read_dir(home).unwrap().flatten().map(|entry| entry.path()).find(|path| path.to_string_lossy().ends_with(".leaving")).and_then(|path| std::fs::read_to_string(path).ok()).is_some_and(|text| text.lines().next().is_some_and(|first| first != "-"));
    until(&mut m, "the clearing waits for the held copy", |_| clearing(&home));
    until(&mut m, "the clearing's tries spent", |_| !clearing(&home));
    idle(&mut m, 300);
    assert!(home.join(&names[0]).exists(), "the copy held was taken while held");
    drop(held);
    until(&mut m, "the copy cleared once free", |_| !home.join(&names[0]).exists());
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A Remove that waits for a worker let go keeps its place among the orders: a Choose given after
/// it is not taken first (it would change the place, and the Remove would then do nothing).
#[test]
fn a_waiting_remove_keeps_its_place_among_the_orders() {
    let home = scratch("remove-order-home");
    let own = analysed(&home, 179);
    let a = scratch("remove-order-a");
    std::fs::create_dir_all(&a).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.stall_worker(Duration::from_millis(3000));
    stall_taken(&m);
    m.prepare(RATE * 2.0, BLOCK);
    let storage = m.storage();
    storage.remove(&storage.view());
    storage.choose_folder(a.clone());
    let seen = std::cell::RefCell::new(None);
    within(&mut m, 12, || {
        let note = storage.view().note.filter(|note| note.starts_with("Removed") || note.starts_with("Nothing was removed"));
        if seen.borrow().is_none() {
            *seen.borrow_mut() = note;
        }
        seen.borrow().is_some()
    });
    let seen = seen.into_inner();
    assert!(seen.as_deref().is_some_and(|note| note.starts_with("Removed")), "the Remove came after the Choose, or never: {seen:?}");
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A copy waiting for its bucket when the plug-in closes is taken up by the next open of the
/// instance (the `.leaving` file's own section), and goes once the bucket is free.
#[test]
fn a_waiting_copy_is_taken_up_at_the_next_open() {
    let home = scratch("stranded-reopen-home");
    let own = analysed(&home, 63);
    let a = scratch("stranded-reopen-a");
    std::fs::create_dir_all(&a).unwrap();
    let mut names: Vec<String> = std::fs::read_dir(&home).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).filter(|name| name.ends_with(".stems")).collect();
    names.sort();
    std::fs::create_dir_all(home.join(".holds")).unwrap();
    let held = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(home.join(".holds").join(&names[0][..2])).unwrap();
    held.lock_shared().unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.quick_retries_for_test();
    m.set_offline(false);
    m.storage().choose_folder(a.clone());
    until(&mut m, "the record names A, and the holding place's list is gone", |_| session.record().and_then(|record| record.folder).is_some() && lists(&home) == 0);
    let clearing = |home: &Path| std::fs::read_dir(home).unwrap().flatten().map(|entry| entry.path()).find(|path| path.to_string_lossy().ends_with(".leaving")).and_then(|path| std::fs::read_to_string(path).ok()).is_some_and(|text| text.lines().next().is_some_and(|first| first != "-"));
    until(&mut m, "the clearing waits for the held copy", |_| clearing(&home));
    until(&mut m, "the clearing's tries spent", |_| !clearing(&home));
    // The plug-in closes with the copy waiting; the next object of the instance opens.
    drop(m);
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.quick_retries_for_test();
    m.set_offline(false);
    idle(&mut m, 300);
    assert!(home.join(&names[0]).exists(), "the copy held was taken while held");
    drop(held);
    until(&mut m, "the waiting copy cleared once free, after the reopen", |_| !home.join(&names[0]).exists());
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A move that failed, tried again: the copies the failed move placed and took back are not
/// trusted as there. (From the read of wip/stems-2c, item 2d: the retry trusted what it had seen
/// whole before the failure, wrote a list naming both files and arrived; the folder held one of
/// them and the holding place none, so one stem file was gone everywhere.)
#[test]
fn a_failed_move_tried_again_keeps_the_stems() {
    let home = scratch("retry-home");
    // Two stem files: a first analysis, then more music later on the timeline.
    let own = {
        let mut first = home_only(&home);
        first.set_place(Place { home: Some(home.to_path_buf()), ..Place::default() });
        let (mut first, _, _) = ready_with(first, PAGES, 52);
        let identifier = first.place().identifier.unwrap();
        let (l, r) = music(PAGES * PAGE, 53);
        play(&mut first, &l, &r, (PAGES * PAGE) as i64);
        until(&mut first, "a second stem file", |_| stems_in(&home) >= 2);
        // Its list names both before the object goes.
        idle(&mut first, 1500);
        drop(first);
        identifier
    };
    let wanted = stems_in(&home);
    assert_eq!(wanted, 2);
    let mut names: Vec<PathBuf> = std::fs::read_dir(&home).unwrap().flatten().map(|entry| entry.path()).filter(|path| path.to_string_lossy().ends_with(".stems")).collect();
    names.sort();
    let a = scratch("retry-a");
    std::fs::create_dir_all(&a).unwrap();
    // A file that is not a stem file, at the name of the last stem file: the move fails there,
    // after it placed the first.
    let planted = a.join(names.last().unwrap().file_name().unwrap());
    std::fs::write(&planted, b"not a stem file").unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.storage().choose_folder(a.clone());
    until(&mut m, "the move failed", |m| m.storage().view().note.as_deref().is_some_and(|note| note.contains("failed")));
    assert!(!a.join(names[0].file_name().unwrap()).exists() && lists(&a) == 0, "what the failed move placed is taken back");
    std::fs::remove_file(&planted).unwrap();
    m.storage().choose_folder(a.clone());
    until(&mut m, "the record names the folder, and the holding place is cleared", |_| session.record().is_some_and(|record| record.folder.is_some()) && lists(&home) == 0);
    assert_eq!((stems_in(&a), lists(&a)), (wanted, 1), "the stems are all at the place the record names");
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A move back to a place whose clearing was put off, with the lock let go while the move copies:
/// the clearing waits for the move's end, and never takes the copies the move just placed there.
/// (From the read of c263553, item 2c: the retry cleared the move's destination, its list and the
/// copies just placed, the move then wrote its list from what it had seen there and arrived, and
/// the other place was cleared: no stem file was left anywhere.)
#[test]
fn a_clearing_that_waits_never_takes_what_a_move_back_placed() {
    let home = scratch("move-back-home");
    let own = analysed(&home, 57);
    let wanted = stems_in(&home);
    let a = scratch("move-back-a");
    std::fs::create_dir_all(&a).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let lock = StemMaster::hold_list_for_test(&home, &home, own).unwrap();
    m.storage().choose_folder(a.clone());
    until(&mut m, "the record names the folder", |_| session.record().and_then(|record| record.folder).is_some());
    // The clearing of the holding place finds the lock held, and waits a second.
    idle(&mut m, 300);
    // Its copies gone (pages made after the move would be the same): the move back has files to copy.
    for file in std::fs::read_dir(&home).unwrap().flatten().map(|entry| entry.path()).filter(|path| path.to_string_lossy().ends_with(".stems")) {
        std::fs::remove_file(file).unwrap();
    }
    // Each pass of the worker a second long, so that the clearing is due again in every one; the
    // lock is let go while the worker waits for its next pass, and the answer comes with it.
    m.slow_worker(Duration::from_millis(1100));
    idle(&mut m, 50);
    m.storage().keep_here();
    drop(lock);
    until(&mut m, "the stems are back here, and the folder is cleared", |_| session.record().is_some_and(|record| record.answer == Answer::KeepHere) && lists(&a) == 0 && stems_in(&a) == 0);
    assert_eq!((stems_in(&home), lists(&home)), (wanted, 1), "the stems the move placed here, and its list");
    m.slow_worker(Duration::ZERO);
    drop(m);
    for dir in [home, a] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A clearing put off because its list's lock was held is not dropped by the next move: the user
/// chose one folder, then at once another. Both old places are cleared once the lock is let go.
/// (Caught under load with diagnostics: the next move replaced the clearing that waited, the
/// holding place's list stayed, and it then kept the first folder's copies too:
/// a_new_folder_gets_the_stems_that_were_only_in_the_old_one.)
#[test]
fn a_clearing_put_off_is_not_dropped_by_the_next_move() {
    let home = scratch("put-off-home");
    let own = analysed(&home, 55);
    let wanted = stems_in(&home);
    let (a, b) = (scratch("put-off-a"), scratch("put-off-b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let lock = StemMaster::hold_list_for_test(&home, &home, own).unwrap();
    let names = |session: &Memory, dir: &Path| session.record().and_then(|record| record.folder).is_some_and(|folder| folder.ends_with(dir.file_name().unwrap()));
    m.storage().choose_folder(a.clone());
    until(&mut m, "the record names the first folder", |_| names(&session, &a));
    // The clearing of the holding place finds the lock held, and waits a second.
    let held = Instant::now() + Duration::from_millis(300);
    while Instant::now() < held {
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(Duration::from_millis(5));
    }
    m.storage().choose_folder(b.clone());
    until(&mut m, "the record names the second folder", |_| names(&session, &b));
    drop(lock);
    until(&mut m, "both old places are cleared", |_| (lists(&home), stems_in(&home), lists(&a), stems_in(&a)) == (0, 0, 0, 0));
    assert_eq!((lists(&b), stems_in(&b)), (1, wanted));
    drop(m);
    for dir in [home, a, b] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Finding 8: a load that names another instance after its stems were restored brings all of the
/// loaded instance's pages. (Confirmed in a model of the order of events: the drops of the pages
/// that were lent erased the same places from the new list's waiting pages.)
#[test]
fn a_late_load_restores_all_of_the_loaded_instances_pages() {
    let home = scratch("late-load");
    let first = analysed(&home, 61);
    let second = analysed(&home, 62);
    let session = Memory::with(&record_of(first));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let all = (PAGES * PAGE) as f32 / RATE;
    until(&mut m, "the first instance's stems come", |m| (view(m)[VIEW_READY_S] - all).abs() < 1e-3);
    session.load(&record_of(second));
    m.storage().use_loaded(&m.storage().view());
    assert_eq!(m.place().identifier, Some(second));
    // Long enough for the worker to have changed lists and the audio thread to have dropped the
    // first one's pages: what is ready after this is the second one's.
    let settle = Instant::now() + Duration::from_millis(1000);
    while Instant::now() < settle {
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(Duration::from_millis(5));
    }
    until(&mut m, "the second instance's stems come", |m| (view(m)[VIEW_READY_S] - all).abs() < 1e-3);
    assert_eq!(m.analyses(), 0);
    assert_eq!(view(&m)[VIEW_MISSED_S], 0.0, "stems lent from the instance's list were not missed");
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

/// Review finding 10: a folder that refuses writes though its permission bits allow them (here an
/// immutable folder) is shown as read-only once a write went to this computer instead.
#[cfg(target_os = "macos")]
#[test]
fn a_folder_that_refuses_a_write_is_shown_as_read_only() {
    let home = scratch("refusing-home");
    let folder = scratch("refusing");
    std::fs::create_dir_all(&folder).unwrap();
    let session = Arc::new(Memory::default());
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    storage.choose_folder(folder.clone());
    until(&mut m, "the folder is in use", |_| session.record().and_then(|record| record.folder).is_some() && storage.view().folder_state == FolderState::Available);
    let flags = |flag: &str| std::process::Command::new("chflags").arg(flag).arg(&folder).status().unwrap().success();
    assert!(flags("uchg"));
    let (l, r) = music(PAGES * PAGE, 54);
    play(&mut m, &l, &r, 0);
    let begun = Instant::now();
    while storage.view().folder_state != FolderState::ReadOnly && begun.elapsed() < WAIT {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(Duration::from_millis(2));
    }
    let shown = storage.view();
    assert!(flags("nouchg"));
    assert_eq!(shown.folder_state, FolderState::ReadOnly, "{shown:?}");
    drop(m);
    for dir in [home, folder] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Second look, item 8: a load that names this very instance with another folder, which holds the
/// instance's own list (a copy of the project, a backup put back): that list is read, and the
/// stems in memory are never flushed into it.
#[test]
fn a_load_naming_the_same_instance_in_another_folder_reads_that_folders_list() {
    let home = scratch("same-id-home");
    let own = analysed(&home, 71);
    let (a, b) = (scratch("same-id-a"), scratch("same-id-b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    // Both folders approved, as by the user's choices: the instance's stems end in A.
    let named = |session: &Memory, dir: &Path| session.record().and_then(|record| record.folder).is_some_and(|folder| folder.ends_with(dir.file_name().unwrap()));
    storage.choose_folder(b.clone());
    until(&mut m, "the stems go to B", |_| named(&session, &b));
    storage.choose_folder(a.clone());
    until(&mut m, "then to A", |_| named(&session, &a) && lists(&b) == 0);
    // B gets this instance's list of another song.
    let other = scratch("same-id-other");
    let mut o = StemMaster::default();
    o.set_place(Place { home: Some(other.clone()), identifier: Some(own), ..Place::default() });
    let (o, _, _) = ready_with(o, PAGES, 72);
    let begun = Instant::now();
    while lists(&other) == 0 {
        assert!(begun.elapsed() < WAIT, "no list was written");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(o);
    for entry in std::fs::read_dir(&other).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".stems") || name.ends_with(".list") {
            std::fs::copy(entry.path(), b.join(&name)).unwrap();
        }
    }
    let list_b = std::fs::read_dir(&b).unwrap().flatten().map(|entry| entry.path()).find(|path| path.to_string_lossy().ends_with(".list")).unwrap();
    let before = std::fs::read(&list_b).unwrap();
    session.load(&Record { answer: Answer::Folder, identifier: Some(own), folder: Some(b.clone()) }.encode().unwrap());
    if storage.view().answer != Answer::Folder || !named(&session, &b) {
        storage.use_loaded(&storage.view());
    }
    let settle = Instant::now() + Duration::from_millis(2500);
    while Instant::now() < settle {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(std::fs::read(&list_b).unwrap() == before, "the loaded folder's list is read, not overwritten");
    let all = (PAGES * PAGE) as f32 / RATE;
    until(&mut m, "the loaded list's stems come", |m| (view(m)[VIEW_READY_S] - all).abs() < 1e-3);
    drop(m);
    for dir in [home, a, b, other] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Waits until the worker took the stall it was given (`stall_worker`): a pass under way when it
/// was given sees a stop given meanwhile first, and the worker ends at once instead.
fn stall_taken(m: &StemMaster) {
    let begun = Instant::now();
    while !m.stall_taken_for_test() {
        assert!(begun.elapsed() < WAIT, "the worker never took its stall");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn idle(m: &mut StemMaster, for_ms: u64) {
    let until = Instant::now() + Duration::from_millis(for_ms);
    while Instant::now() < until {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Second look, item 1 (a): while the host has not taken the record that names the new folder, a
/// saved session names the old one: its stems stay there until the host takes it.
#[test]
fn the_old_folder_keeps_its_stems_until_the_session_names_the_new_one() {
    let home = scratch("refused-move-home");
    let own = analysed(&home, 81);
    let wanted = stems_in(&home);
    let (a, b) = (scratch("refused-move-a"), scratch("refused-move-b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    let named = |session: &Memory, dir: &Path| session.record().and_then(|record| record.folder).is_some_and(|folder| folder.ends_with(dir.file_name().unwrap()));
    storage.choose_folder(a.clone());
    until(&mut m, "the stems go to A", |_| named(&session, &a));
    session.refuse.store(true, SeqCst);
    storage.choose_folder(b.clone());
    until(&mut m, "the stems are copied to B", |_| stems_in(&b) == wanted && lists(&b) == 1);
    idle(&mut m, 1500);
    assert!(named(&session, &a), "the host has not taken the new record");
    assert_eq!((stems_in(&a), lists(&a)), (wanted, 1), "so the folder the session names keeps its stems");
    session.refuse.store(false, SeqCst);
    let _ = storage.view();
    until(&mut m, "the host takes the record, and the old copies go", |_| named(&session, &b) && stems_in(&a) == 0 && lists(&a) == 0);
    assert_eq!(stems_in(&b), wanted);
    drop(m);
    for dir in [home, a, b] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Second look, item 1 (b): a stem file already in the new folder under the right name, whose
/// header checks but whose audio is damaged, is not taken for the instance's: the move fails, and
/// the good copy stays.
#[test]
fn a_damaged_copy_in_the_new_folder_is_not_taken_and_the_good_one_stays() {
    let home = scratch("damaged-dest-home");
    let own = analysed(&home, 82);
    let wanted = stems_in(&home);
    let b = scratch("damaged-dest-b");
    std::fs::create_dir_all(&b).unwrap();
    let mut names: Vec<_> = std::fs::read_dir(&home).unwrap().flatten().map(|entry| entry.file_name()).filter(|name| name.to_string_lossy().ends_with(".stems")).collect();
    names.sort();
    for name in &names {
        std::fs::copy(home.join(name), b.join(name)).unwrap();
    }
    // One byte of audio, near the end of the last file: the header, and so its name, still check.
    let damaged = b.join(names.last().unwrap());
    let mut bytes = std::fs::read(&damaged).unwrap();
    let at = bytes.len() - 100;
    bytes[at] ^= 0x40;
    std::fs::write(&damaged, &bytes).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    let storage = m.storage();
    // A worker that is late (a busy machine) takes the answer late: the test waits for the end
    // of the move, whichever way it ends, and not for a time.
    m.stall_worker(Duration::from_millis(2100));
    storage.choose_folder(b.clone());
    until(&mut m, "the move ends", |_| storage.view().note.is_some_and(|note| note.contains("failed") || note.starts_with("Stems moved")));
    assert_eq!(session.record().and_then(|record| record.folder), None, "the record still names the holding place");
    assert!(storage.view().note.is_some_and(|note| note.contains("failed")), "{:?}", storage.view().note);
    assert_eq!(stems_in(&home), wanted, "the good copies stay");
    drop(m);
    for dir in [home, b] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Second look, item 2: "Use the loaded" acts on the record the page showed; a load that came
/// between the paint and the click is not taken by it.
#[test]
fn use_the_loaded_takes_only_the_record_that_was_shown() {
    let home = scratch("shown-load");
    let (own, first, second) = (analysed(&home, 121), analysed(&home, 122), analysed(&home, 123));
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let m = start(m, RATE);
    let storage = m.storage();
    session.load(&record_of(first));
    let shown = storage.view();
    assert_eq!(shown.loaded.as_ref().and_then(|record| record.identifier), Some(first));
    session.load(&record_of(second));
    storage.use_loaded(&shown);
    assert_eq!(m.place().identifier, Some(own), "the second load was never shown: nothing is taken");
    assert!(storage.view().note.is_some_and(|note| note.contains("changed since")), "{:?}", storage.view().note);
    storage.use_loaded(&storage.view());
    assert_eq!(m.place().identifier, Some(second));
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

/// The session names the folder as the user picked it, not as the system resolves it (on Windows
/// a verbatim path; here a folder picked through a link): what is approved is the folder it leads
/// to, checked each time it is written to.
#[cfg(unix)]
#[test]
fn the_session_names_the_folder_as_it_was_picked() {
    let home = scratch("picked");
    let own = analysed(&home, 131);
    let real = scratch("picked-real");
    std::fs::create_dir_all(&real).unwrap();
    let picked = scratch("picked-link");
    std::os::unix::fs::symlink(&real, &picked).unwrap();
    let session = Memory::with(&record_of(own));
    let mut m = home_only(&home);
    m.set_session(session.clone());
    let mut m = start(m, RATE);
    m.storage().choose_folder(picked.clone());
    let chosen = Record { answer: Answer::Folder, identifier: Some(own), folder: Some(picked.clone()) };
    until(&mut m, "the record names the folder as picked", |_| session.record() == Some(chosen.clone()));
    assert!(lists(&real) == 1, "the stems are in the folder it leads to");
    drop(m);
    for dir in [&home, &picked, &real] {
        let _ = std::fs::remove_file(dir);
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// While an approved folder cannot be reached, Remove and Clean up remove nothing that its lists
/// may name: the page is told which folder, and the user can forget its approval. Forgetting takes
/// only the approval, no file; the folder, back, is asked about again.
#[test]
fn an_approved_folder_that_cannot_be_reached_is_named_and_can_be_forgotten() {
    let home = scratch("forget");
    let own = analysed(&home, 41);
    let gone = scratch("forget-gone");
    std::fs::create_dir_all(&gone).unwrap();
    std::fs::write(gone.join("notes.txt"), b"the user's").unwrap();
    // Approved on this computer, by a pick in another session.
    let mut pick = start(home_only(&home), RATE);
    pick.storage().choose_folder(gone.clone());
    until(&mut pick, "the pick is approved", |m| m.storage().view().answer == Answer::Folder && m.storage().view().folder_state == FolderState::Available);
    drop(pick);
    let gone = std::fs::canonicalize(&gone).unwrap();
    let mut m = home_only(&home);
    m.set_session(Memory::with(&record_of(own)));
    let mut m = start(m, RATE);
    let storage = m.storage();
    assert!(storage.view().unreachable.is_empty());
    let stems_in = |dir: &Path| std::fs::read_dir(dir).unwrap().flatten().filter(|entry| entry.path().to_string_lossy().ends_with(".stems")).count();
    let held = stems_in(&home);
    assert!(held > 0);

    let away = scratch("forget-gone-unplugged");
    std::fs::rename(&gone, &away).unwrap();
    until(&mut m, "the page is told which folder", |m| m.storage().view().unreachable == std::slice::from_ref(&gone));
    let view = storage.view();
    assert!(view.changed.is_empty(), "a folder that is not there is not another folder");
    // A Remove clicked just before the page showed it: no stem file goes, and the note says why.
    storage.remove(&view);
    until(&mut m, "the removal is told", |m| m.storage().view().note.is_some_and(|note| note.contains("cannot be reached")));
    assert!(storage.view().note.unwrap().contains("forget-gone"), "the note names the folder");
    assert_eq!(stems_in(&home), held, "nothing its lists may name is removed");

    storage.forget_folder(&storage.view());
    until(&mut m, "forgotten", |m| m.storage().view().unreachable.is_empty() && m.storage().view().note.as_deref().is_some_and(|note| note.starts_with("Forgot")));
    assert_eq!(stems_in(&home), held, "forgetting removes no file");
    assert!(storage.view().note.is_some_and(|note| note.contains("Clean up may remove")), "the note says what forgetting costs");
    assert!(away.join("notes.txt").exists());

    // Back: a session that keeps its stems there asks again before anything is written there.
    std::fs::rename(&away, &gone).unwrap();
    let mut back = home_only(&home);
    back.set_session(Memory::with(&Record { answer: Answer::Folder, identifier: Some([42; 12]), folder: Some(gone.clone()) }.encode().unwrap()));
    let mut back = start(back, RATE);
    until(&mut back, "the page asks again", |m| m.storage().view().folder_state == FolderState::NotApproved);
    drop((m, back));
    for dir in [home, gone, away] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// An approved path that is there but holds another folder than the one approved (the same folder
/// after its drive was attached again, or another one): the page is told it is there, and Approve
/// again approves the folder there now in its place.
#[test]
fn an_approved_path_with_another_folder_is_named_and_can_be_approved_again() {
    let home = scratch("reapprove");
    let own = analysed(&home, 43);
    let folder = scratch("reapprove-folder");
    std::fs::create_dir_all(&folder).unwrap();
    // Approved on this computer, by a pick in another session.
    let mut pick = start(home_only(&home), RATE);
    pick.storage().choose_folder(folder.clone());
    until(&mut pick, "the pick is approved", |m| m.storage().view().answer == Answer::Folder && m.storage().view().folder_state == FolderState::Available);
    drop(pick);
    let folder = std::fs::canonicalize(&folder).unwrap();
    let mut m = home_only(&home);
    m.set_session(Memory::with(&record_of(own)));
    let mut m = start(m, RATE);
    let storage = m.storage();
    // Another folder at its path, as after a remount that numbers the drive anew.
    let before = scratch("reapprove-folder-before");
    std::fs::rename(&folder, &before).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    until(&mut m, "the page is told the folder there is another", |m| {
        let view = m.storage().view();
        view.unreachable == std::slice::from_ref(&folder) && view.changed.iter().map(|(path, _)| path).eq(view.unreachable.iter())
    });
    // Refused when the folder at the path is not the one the page showed: another put there since.
    let shown = storage.view();
    let second = scratch("reapprove-folder-second");
    std::fs::rename(&folder, &second).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    storage.reapprove_folder(&shown);
    until(&mut m, "refused: another folder is there than the one shown", |m| m.storage().view().note.as_deref().is_some_and(|note| note.contains("not approved again") && note.contains("than the one shown")));
    until(&mut m, "the page is told the folder there now", |m| m.storage().view().changed.first().is_some_and(|(_, seen)| *seen != shown.changed[0].1));
    storage.reapprove_folder(&storage.view());
    until(&mut m, "approved again", |m| m.storage().view().unreachable.is_empty() && m.storage().view().note.as_deref().is_some_and(|note| note.starts_with("Approved")));
    // Refused when the path is not approved any more at the order (forgotten just before).
    let third = scratch("reapprove-folder-third");
    std::fs::rename(&folder, &third).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    until(&mut m, "another folder there again", |m| !m.storage().view().changed.is_empty());
    let shown = storage.view();
    storage.forget_folder(&shown);
    storage.reapprove_folder(&shown);
    until(&mut m, "refused: not approved any more", |m| m.storage().view().note.as_deref().is_some_and(|note| note.contains("not approved any more")));
    drop(m);
    for dir in [home, folder, before, second, third] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Review of the marker, P14: a marker written under a holder does not take its lock away. X1
/// chooses A (marker m1) and holds A's list. The marker is deleted; X2 opens on a record naming A,
/// approves it (a new marker m2) and chooses B: its clearing of A finds the list held (by the
/// drive's name, which did not change) and leaves it.
#[test]
fn a_new_marker_does_not_take_the_list_lock_from_its_holder() {
    let home = scratch("p14-home");
    let own = analysed_files(&home, 1, 231);
    let wanted = stems_in(&home);
    let (a, b) = (scratch("p14-a"), scratch("p14-b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let s1 = Memory::with(&record_of(own));
    let mut x1 = home_only(&home);
    x1.set_session(s1.clone());
    let mut x1 = start(x1, RATE);
    x1.storage().choose_folder(a.clone());
    until(&mut x1, "X1 in A, and home cleared", |_| s1.record().and_then(|record| record.folder).is_some() && lists(&home) == 0 && stems_in(&a) == wanted);
    std::fs::remove_file(a.join(".stems-folder")).unwrap();
    let s2 = Memory::with(&Record { answer: Answer::Folder, identifier: Some(own), folder: Some(a.clone()) }.encode().unwrap());
    let mut x2 = home_only(&home);
    x2.set_session(s2.clone());
    let mut x2 = start(x2, RATE);
    idle(&mut x2, 1500);
    let shown = x2.storage().view();
    x2.storage().approve_folder(&shown);
    until(&mut x2, "A approved again, with a new marker", |_| a.join(".stems-folder").exists());
    idle(&mut x2, 1500);
    x2.storage().choose_folder(b.clone());
    until(&mut x2, "X2's record names B", |_| s2.record().and_then(|record| record.folder).is_some_and(|folder| folder.ends_with(b.file_name().unwrap())));
    idle(&mut x2, 3000);
    idle(&mut x1, 200);
    let a_now = (stems_in(&a), lists(&a));
    drop(x2);
    drop(x1);
    let mut x1 = home_only(&home);
    x1.set_session(s1.clone());
    let x1 = start(x1, RATE);
    let restored = view(&x1)[VIEW_RESTORED_S];
    drop(x1);
    assert_eq!(a_now.1, 1, "A's list, which the open copy X1 holds, was cleared: A holds {a_now:?}; X1 reopened gets {restored:.3} s back");
    for dir in [home, a, b] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Review of stems-forget, 2a: the page's view, called by the editor on every frame on the host's
/// main thread, and the page's actions make no file system call on the caller's thread (a network
/// share that hangs would freeze the host): the worker looks, at its own pace.
#[test]
fn the_view_and_the_page_actions_touch_no_file_on_the_callers_thread() {
    let home = scratch("no-look-here");
    let folder = scratch("no-look-here-folder");
    std::fs::create_dir_all(&folder).unwrap();
    let mut m = start(home_only(&home), RATE);
    let storage = m.storage();
    let before = stem_master::Storage::looks_on_this_thread();
    storage.choose_folder(folder.clone());
    for _ in 0..1000 {
        let _ = storage.view();
    }
    let shown = storage.view();
    storage.approve_folder(&shown);
    storage.use_loaded(&shown);
    storage.forget_folder(&shown);
    assert_eq!(stem_master::Storage::looks_on_this_thread(), before, "the page's thread looked at the disk");
    until(&mut m, "the worker takes the folder in", |m| m.storage().view().answer == Answer::Folder && m.storage().view().folder_state == FolderState::Available);
    drop(m);
    for dir in [home, folder] {
        let _ = std::fs::remove_dir_all(dir);
    }
}


/// Review of stems-forget, 2a: a look at the folders that hangs (a network share) holds up
/// neither the view nor the page, and the page learns of an approved folder gone once the look
/// comes back. (The folder that goes is approved and not in use: Windows does not rename a folder
/// in use.)
#[test]
fn a_stalled_look_at_the_folders_holds_up_neither_the_view_nor_the_page() {
    let home = scratch("stalled-look");
    let (other, folder) = (scratch("stalled-look-other"), scratch("stalled-look-folder"));
    std::fs::create_dir_all(&other).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    let mut m = start(home_only(&home), RATE);
    let storage = m.storage();
    // Picked once, so approved; then the stems are kept in another folder.
    for picked in [&other, &folder] {
        storage.choose_folder(picked.clone());
        until(&mut m, "the folder is in use", |m| m.storage().view().folder.as_ref() == Some(picked) && m.storage().view().folder_state == FolderState::Available);
    }
    let gone = std::fs::canonicalize(&other).unwrap();
    m.hold_storage_look(Duration::from_millis(1500));
    let away = scratch("stalled-look-away");
    std::fs::rename(&other, &away).unwrap();
    // The page goes on asking, as the editor does each frame, until it learns the folder is gone.
    let begun = Instant::now();
    let mut slowest = Duration::ZERO;
    loop {
        let asked = Instant::now();
        let unreachable = storage.view().unreachable;
        slowest = slowest.max(asked.elapsed());
        if unreachable == std::slice::from_ref(&gone) {
            break;
        }
        assert!(begun.elapsed() < WAIT, "the page did not learn the folder is gone: {:?}", storage.view());
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(begun.elapsed() >= Duration::from_millis(1400), "the look was held meanwhile");
    assert!(slowest < Duration::from_millis(50), "the view waited {slowest:?} for the look");
    drop(m);
    for dir in [home, other, folder, away] {
        let _ = std::fs::remove_dir_all(dir);
    }
}
