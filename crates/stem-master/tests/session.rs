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

type Listener = Arc<dyn Fn(&[u8]) + Send + Sync>;

/// The SDK's session data as a host drives it: `load` is a session or a preset loaded.
#[derive(Default)]
struct Memory {
    bytes: Mutex<Vec<u8>>,
    listeners: Mutex<Vec<Listener>>,
    generation: AtomicU64,
    sets: AtomicU32,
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
        assert!(begun.elapsed() < Duration::from_secs(10), "no list was written");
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
    assert_eq!(m.place(), &Place { home: Some(home.clone()), folder: Some(folder.clone()), identifier: Some(*b"identifier12") });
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
