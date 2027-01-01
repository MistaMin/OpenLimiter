//! The store's three rules and the faults an independent review found in its first form
//! (`design/p0/review-stem-store.md`), each as the reviewer reproduced it, turned round: what was
//! observed there must not happen here. The store is taken in by its source, as the review did.
#[allow(dead_code)]
#[path = "../src/store.rs"]
mod store;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::time::{Duration, SystemTime};
use store::*;

const STEMS: usize = 4;
const PAGE: usize = 4096;
const OTHER: usize = 3;
type Page = Box<[f32; STEMS * 2 * PAGE]>;
/// The page table of these tests.
const PAGES: usize = 64;
/// A page in a stem file, and where its parts begin in a file of one page.
const SLOT: usize = 32 + 8 + PAGE * 8 + 12 + 3 * 2 * PAGE * 2;
const BODY_AT: usize = 12 + 32 + 8;
const SCALES_AT: usize = BODY_AT + PAGE * 8;

/// The largest single allocation of this thread since it was last set to 0.
struct CountLargest;
thread_local! { static MAX_ALLOC: Cell<usize> = const { Cell::new(0) }; }
unsafe impl GlobalAlloc for CountLargest {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = MAX_ALLOC.try_with(|max| max.set(max.get().max(layout.size())));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: CountLargest = CountLargest;

fn largest_allocation(work: impl FnOnce()) -> usize {
    MAX_ALLOC.with(|max| max.set(0));
    work();
    MAX_ALLOC.with(Cell::get)
}

impl Disk {
    /// For a model that is a file of the caller's.
    fn open(place: &Place, rate: u32, model: Option<&Path>, pages: usize) -> Option<Self> {
        Self::open_for(place, rate, model, Vec::new(), pages)
    }
}

struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("stem-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn model(&self) -> PathBuf {
        let model = self.0.join("model");
        if !model.exists() {
            fs::write(&model, b"model fixture").unwrap();
        }
        model
    }
    fn disk(&self, id: Option<[u8; 12]>) -> Disk {
        let place = Place { home: Some(self.0.join("home")), folder: None, identifier: id };
        Disk::open(&place, 48_000, Some(&self.model()), PAGES).unwrap()
    }
    fn home(&self) -> PathBuf {
        self.0.join("home")
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A page whose four stems are `levels`, and the audio they add up to.
fn page(levels: [f32; STEMS]) -> (Page, Vec<[f32; 2]>) {
    let samples: Vec<f32> = (0..STEMS * 2 * PAGE).map(|i| levels[i / (2 * PAGE)]).collect();
    (samples.into_boxed_slice().try_into().unwrap(), vec![[levels.iter().sum(); 2]; PAGE])
}

/// Keeps one page at `index` under `key`; returns it as it was made by being kept.
fn keep(disk: &mut Disk, index: usize, key: Key, levels: [f32; STEMS]) -> Page {
    let (mut page, mix) = page(levels);
    disk.keep(&mut [Fresh { index, key, page: &mut page, mix: &mix }]);
    page
}

fn stems_files(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir).unwrap().flatten().map(|entry| entry.path()).filter(|path| path.to_string_lossy().ends_with(".stems")).collect();
    files.sort();
    files
}

/// Rule 2. A file of the wrong kind is asked for its length before it is opened and costs no
/// memory of its size. (Observed: 75,497,472 bytes allocated in each reader for a 72 MiB file.)
#[test]
fn a_file_of_the_wrong_kind_costs_no_memory() {
    let dir = Scratch::new("size");
    let length = 72 << 20;
    let list = list_path(&dir.0, &[1; 12]);
    fs::File::create(&list).unwrap().set_len(length).unwrap();
    let stem = dir.0.join(format!("{}.stems", "00".repeat(32)));
    fs::File::create(&stem).unwrap().set_len(length).unwrap();
    let entry = Entry { key: [0; 32], file: [0; 32], slot: 0, sum: [0; 8] };
    let for_list = largest_allocation(|| assert!(read_list(&list, PAGES).is_none()));
    let for_stems = largest_allocation(|| assert!(read_stems(&dir.0, &[0; 32], &[entry])[0].is_none()));
    println!("a 72 MiB file at a list's name: largest allocation {for_list} bytes; at a stem file's name: {for_stems} bytes");
    assert!(for_list < 1 << 16 && for_stems < 1 << 20, "{for_list}, {for_stems}");
}

/// Rule 2. A pipe at a stem file's name or at the model's path does not hold the reader.
/// (Observed: a child that opened either was still blocked after 300 ms.)
#[cfg(unix)]
#[test]
fn pipe_probe_child() {
    let Some(dir) = std::env::var_os("STEM_STORE_PIPE_DIR").map(PathBuf::from) else { return };
    let pipe = dir.join(format!("{}.stems", "00".repeat(32)));
    if std::env::var_os("STEM_STORE_PIPE_IS_MODEL").is_some() {
        let place = Place { home: Some(dir.join("home")), folder: None, identifier: None };
        assert!(Disk::open(&Place::default(), 48_000, Some(&pipe), PAGES).is_none());
        Disk::open(&place, 48_000, Some(&pipe), PAGES).unwrap().identify(true);
    } else {
        read_stems(&dir, &[0; 32], &[Entry { key: [1; 32], file: [0; 32], slot: 0, sum: [0; 8] }]);
    }
    fs::write(dir.join("done"), b"done").unwrap();
}

#[cfg(unix)]
#[test]
fn a_pipe_at_a_files_name_does_not_hold_the_reader() {
    use std::process::{Command, Stdio};
    for as_model in [false, true] {
        let dir = Scratch::new(if as_model { "pipe-model" } else { "pipe" });
        assert!(Command::new("mkfifo").arg(dir.0.join(format!("{}.stems", "00".repeat(32)))).status().unwrap().success());
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", "pipe_probe_child"]).env("STEM_STORE_PIPE_DIR", &dir.0).stdout(Stdio::null());
        if as_model {
            command.env("STEM_STORE_PIPE_IS_MODEL", "1");
        }
        let mut reader = command.spawn().unwrap();
        let begun = std::time::Instant::now();
        while reader.try_wait().unwrap().is_none() && begun.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let held = reader.try_wait().unwrap().is_none();
        if held {
            reader.kill().unwrap();
        }
        reader.wait().unwrap();
        assert!(!held && dir.0.join("done").exists(), "the reader was held by a pipe (as the model: {as_model})");
    }
}

/// Rule 2. A list is taken only whole and as it says: exactly the entries it declares, each at
/// a place of its own inside the timeline. (Observed: a list declaring 4,294,967,295 entries
/// with one entry and a trailing byte was read as one entry.)
#[test]
fn a_list_is_taken_only_whole_and_as_it_says() {
    let dir = Scratch::new("fields");
    let id = [1; 12];
    let mut disk = dir.disk(Some(id));
    keep(&mut disk, 0, [2; 32], [0.25; 4]);
    keep(&mut disk, 5, [3; 32], [0.25; 4]);
    disk.flush();
    let list = list_path(&dir.home(), &id);
    let original = fs::read(&list).unwrap();
    assert_eq!(read_list(&list, PAGES).unwrap().entries.len(), 2);
    let rewrite = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut body = original[..original.len() - 32].to_vec();
        change(&mut body);
        let digest = hash(&[&body]);
        body.extend_from_slice(&digest);
        fs::write(&list, body).unwrap();
        read_list(&list, PAGES)
    };
    assert!(rewrite(&|_| ()).is_some(), "the list as it was written");
    assert!(rewrite(&|body| { body[44..48].copy_from_slice(&u32::MAX.to_le_bytes()); body.push(0x55) }).is_none(), "a count it does not hold, and a byte too many");
    assert!(rewrite(&|body| body.push(0x55)).is_none(), "a byte too many");
    assert!(rewrite(&|body| body[44..48].copy_from_slice(&1u32.to_le_bytes())).is_none(), "fewer entries declared than are there");
    assert!(rewrite(&|body| body[4..8].copy_from_slice(&1u32.to_le_bytes())).is_none(), "another version");
    assert!(rewrite(&|body| body[48 + 80..48 + 84].copy_from_slice(&0u32.to_le_bytes())).is_none(), "two entries at one place");
    assert!(rewrite(&|body| body[48..52].copy_from_slice(&(PAGES as u32).to_le_bytes())).is_none(), "a place beyond the timeline");
    // One page of one file at two places: a list must not make a timeline's worth of memory out
    // of one page on disk. (Read from the source in the review: about 13.8 GB for two hours.)
    assert!(rewrite(&|body| { let first = body[48 + 4..48 + 80].to_vec(); body[48 + 84..48 + 160].copy_from_slice(&first) }).is_some(), "repeated audio may use one slot at different timeline positions");
    assert!(rewrite(&|body| body[48 + 68..48 + 72].copy_from_slice(&(FILE_PAGES as u32).to_le_bytes())).is_none(), "a slot no stem file has");
    for len in [0, 3, 11, 48, original.len() - 1] {
        fs::write(&list, &original[..len]).unwrap();
        assert!(read_list(&list, PAGES).is_none(), "cut at {len}");
    }
    fs::write(&list, &original).unwrap();
    assert!(read_list(&list, 1).is_none(), "more entries than the timeline has pages");
}

/// Rule 2. A page is refused unless every part of it is what the writer writes. (Observed: a
/// scale of f32::MAX with the sample code i16::MIN, under a matching checksum, came out as minus
/// infinity and went into the page table.)
#[test]
fn a_page_no_writer_wrote_is_refused() {
    let dir = Scratch::new("scale");
    let (mut first, mix) = page([0.25, 0.125, 0.5, 0.0625]);
    let (entries, written) = write_stems(&dir.0, &mut [Fresh { index: 0, key: [1; 32], page: &mut first, mix: &mix }]);
    written.unwrap();
    let entry = entries[0].1;
    let file = stems_files(&dir.0).pop().unwrap();
    let original = fs::read(&file).unwrap();
    assert_eq!(original.len(), 12 + SLOT);
    let read = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = original.clone();
        change(&mut bytes);
        let sum = checksum(&bytes[BODY_AT..]);
        bytes[44..52].copy_from_slice(&sum);
        fs::write(&file, &bytes).unwrap();
        read_stems(&dir.0, &entry.file, &[Entry { sum, ..entry }]).pop().flatten()
    };
    let (page, audio) = read(&|_| ()).expect("the page as it was written");
    assert!(page[..] == first[..] && audio[..] == mix[..], "what is read is what was kept, and the audio it was made from");
    assert!(read(&|bytes| bytes[SCALES_AT..SCALES_AT + 4].copy_from_slice(&f32::MAX.to_le_bytes())).is_none(), "a scale no stem has");
    assert!(read(&|bytes| bytes[SCALES_AT..SCALES_AT + 4].copy_from_slice(&f32::NAN.to_le_bytes())).is_none(), "a scale that is not a number");
    assert!(read(&|bytes| bytes[SCALES_AT..SCALES_AT + 4].copy_from_slice(&(-1.0f32).to_le_bytes())).is_none(), "a scale under zero");
    assert!(read(&|bytes| bytes[SCALES_AT..SCALES_AT + 4].copy_from_slice(&f32::from_bits(1).to_le_bytes())).is_none(), "a scale below the writer's floor");
    assert!(read(&|bytes| bytes[SCALES_AT + 12..SCALES_AT + 14].copy_from_slice(&i16::MIN.to_le_bytes())).is_none(), "a sample code the writer never uses");
    assert!(read(&|bytes| bytes[BODY_AT..BODY_AT + 4].copy_from_slice(&f32::INFINITY.to_le_bytes())).is_none(), "audio that is not a number");
    // The entry's own checksum is part of what it means: the same file under another sum is not it.
    fs::write(&file, &original).unwrap();
    assert!(read_stems(&dir.0, &entry.file, &[Entry { sum: [9; 8], ..entry }])[0].is_none());
    // A file that is cut short, or is another kind or version, gives nothing and is left alone.
    for len in [0, 3, 11, 12, 52, original.len() - 1] {
        fs::write(&file, &original[..len]).unwrap();
        assert!(read_stems(&dir.0, &entry.file, &[entry])[0].is_none() && file.exists(), "cut at {len}");
    }
    for (offset, bad) in [(0, *b"test"), (4, 3u32.to_le_bytes()), (8, u32::MAX.to_le_bytes())] {
        let mut bytes = original.clone();
        bytes[offset..offset + 4].copy_from_slice(&bad);
        fs::write(&file, bytes).unwrap();
        assert!(read_stems(&dir.0, &entry.file, &[entry])[0].is_none() && file.exists(), "another mark, version or count");
    }
}

/// What is kept comes back to the bit, with the audio it was made from; each kept stem is within
/// half a step of sixteen bits of its own peak, and the four add up to the audio.
#[test]
fn a_page_comes_back_as_it_was_kept() {
    let dir = Scratch::new("page");
    let mut state = 7u32;
    let mut noise = move |level: f32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state as f32 / u32::MAX as f32 - 0.5) * level
    };
    // Each stem at a level of its own, one of them over full scale.
    let original: Page = (0..STEMS * 2 * PAGE).map(|i| noise([3.0, 0.5, 0.01, 0.2][i / (2 * PAGE)])).collect::<Vec<f32>>().into_boxed_slice().try_into().unwrap();
    let mix: Vec<[f32; 2]> = (0..PAGE).map(|i| [0, 1].map(|c| (0..STEMS).map(|stem| original[(stem * 2 + c) * PAGE + i]).sum())).collect();
    let mut kept = original.clone();
    let (entries, written) = write_stems(&dir.0, &mut [Fresh { index: 3, key: [7; 32], page: &mut kept, mix: &mix }]);
    written.unwrap();
    let (read, audio) = read_stems(&dir.0, &entries[0].1.file, &[entries[0].1]).pop().flatten().unwrap();
    assert!(read[..] == kept[..] && audio[..] == mix[..]);
    for (stem, (now, was)) in kept.chunks(2 * PAGE).zip(original.chunks(2 * PAGE)).enumerate().take(3) {
        let peak = was.iter().fold(0.0f32, |peak, v| peak.max(v.abs()));
        let worst = now.iter().zip(was).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(worst <= peak / 65_534.0 * 1.01, "stem {stem}: {worst} off at a peak of {peak}");
    }
    let off = (0..PAGE).map(|i| ((0..STEMS).fold(0.0f32, |sum, stem| sum + kept[stem * 2 * PAGE + i]) - mix[i][0]).abs()).fold(0.0f32, f32::max);
    assert!(off < 1e-6, "the four stems add up to the audio: {off}");
}

/// Rule 2. A model is told from another by the whole of it, and by the files beside it that it
/// names. (Observed: a byte changed in the middle of a model kept its tag.)
#[test]
fn a_model_is_told_apart_by_the_whole_of_it() {
    let dir = Scratch::new("model");
    let path = dir.0.join("graph");
    let mut file = fs::File::create(&path).unwrap();
    file.set_len(192 << 10).unwrap();
    file.write_all(b"the graph names weights.bin as its weights").unwrap();
    fs::write(dir.0.join("weights.bin"), vec![3u8; 4096]).unwrap();
    fs::write(dir.0.join("unrelated"), b"not named").unwrap();
    let first = model_identity(&path, true).unwrap();
    assert_eq!(model_identity(&path, false), Some(first), "remembered");
    file.seek(SeekFrom::Start(96 << 10)).unwrap();
    file.write_all(&[1]).unwrap();
    file.sync_all().unwrap();
    let second = model_identity(&path, true).unwrap();
    assert_ne!(second, first, "a byte in the middle of the graph");
    fs::write(dir.0.join("unrelated"), b"changed").unwrap();
    assert_eq!(model_identity(&path, true), Some(second), "a file the graph does not name is not the model");
    fs::write(dir.0.join("weights.bin"), vec![4u8; 4096]).unwrap();
    assert_ne!(model_identity(&path, true), Some(second), "the weights the graph names");
}

/// Rule 1. The sweep removes only files it has recognised as the store's own, whole, by name and
/// by what is in them. (Observed: it removed notes.txt and a file that was still being written,
/// and counted a removal that failed as done.)
#[test]
fn the_sweep_removes_only_what_is_the_stores_own_and_whole() {
    let dir = Scratch::new("sweep");
    let home = dir.home();
    let mut disk = dir.disk(Some([1; 12]));
    keep(&mut disk, 0, [2; 32], [0.25; 4]);
    keep(&mut disk, 1, [3; 32], [0.5, 0.25, 0.25, 0.0]);
    disk.flush();
    drop(disk);
    let own = stems_files(&home);
    assert_eq!(own.len(), 2);
    let note = home.join("notes.txt");
    let part = home.join(format!("{}.stems.0123456789abcdef.part", "ff".repeat(32)));
    let like_ours = home.join(format!("{}.stems", "ab".repeat(32)));
    let cut_short = home.join(format!("{}.stems", "cd".repeat(32)));
    let bad_list = home.join(format!("{}.list", "ef".repeat(12)));
    let folder = home.join("a folder");
    fs::write(&note, b"note").unwrap();
    let mut active = fs::File::options().write(true).create_new(true).open(&part).unwrap();
    active.lock().unwrap();
    active.write_all(b"being written").unwrap();
    fs::write(&like_ours, [0u8; 8]).unwrap();
    fs::write(&cut_short, &fs::read(&own[0]).unwrap()[..1000]).unwrap();
    fs::write(&bad_list, b"OLSL not a list").unwrap();
    fs::create_dir(&folder).unwrap();
    let old = SystemTime::now() - Duration::from_secs(600);
    for path in fs::read_dir(&home).unwrap().flatten().map(|entry| entry.path()).filter(|path| path.is_file()) {
        fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
    }
    // What an open instance holds stays, whatever the limit.
    let held: BTreeSet<PathBuf> = [own[0].clone()].into();
    let left = sweep(&home, 0, &held, PAGES);
    assert!(own[0].exists() && !own[1].exists(), "its own file that is held stays; its own file that is not goes");
    assert!(!list_path(&home, &[1; 12]).exists(), "its own list goes with the limit at 0");
    for other in [&note, &part, &like_ours, &cut_short, &bad_list, &folder] {
        assert!(other.exists(), "{} is not the store's own, whole: it stays", other.display());
    }
    assert_eq!(left, fs::metadata(&own[0]).unwrap().len() + fs::metadata(&part).unwrap().len(), "the kept file and temporary both count");
    // A file that was used a moment ago stays as well.
    fs::File::options().write(true).open(&own[0]).unwrap().set_modified(SystemTime::now()).unwrap();
    assert_eq!(sweep(&home, 0, &BTreeSet::new(), PAGES), left);
    assert!(own[0].exists());
}

#[test]
fn sweep_probe_child() {
    if let Some(home) = std::env::var_os("STEM_SWEEP_PROBE") {
        assert!(sweep(std::path::Path::new(&home), 0, &BTreeSet::new(), PAGES) > 0);
    }
}

#[test]
fn one_instances_sweep_respects_another_instances_holds() {
    let dir = Scratch::new("held-by-another");
    let id = [1; 12];
    let mut writer = dir.disk(Some(id));
    keep(&mut writer, 0, [2; 32], [0.25; 4]);
    writer.flush();
    drop(writer);
    let mut reader = dir.disk(Some(id));
    assert_eq!(reader.restore(0, SLOT as u64, Duration::from_secs(5)).len(), 1);
    let home = dir.home();
    let file = stems_files(&home).pop().unwrap();
    let list = list_path(&home, &id);
    for path in [&file, &list] {
        fs::File::options().write(true).open(path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(600)).unwrap();
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "sweep_probe_child"])
        .env("STEM_SWEEP_PROBE", &home)
        .status().unwrap();
    assert!(status.success());
    assert!(file.exists() && list.exists());
    drop(reader);
    assert_eq!(sweep(&home, 0, &BTreeSet::new(), PAGES), 0);
    assert!(!file.exists() && !list.exists());
}

#[test]
fn a_sweep_counts_temporaries_and_reaps_only_old_inactive_ones() {
    let dir = Scratch::new("temp-age");
    let whose = format!("{}.stems", "ab".repeat(32));
    let path = |id: u64| dir.0.join(format!("{whose}.{id:016x}.part"));
    let old = path(1);
    let young = path(2);
    let active = path(3);
    let mut writing = fs::File::options().write(true).create_new(true).open(&active).unwrap();
    writing.lock().unwrap();
    writing.write_all(b"abc").unwrap();
    writing.sync_all().unwrap();
    fs::write(&old, b"abc").unwrap();
    fs::write(&young, b"abc").unwrap();
    // An hour and more ago, set by a handle that writes nothing, after the data is on disk: the
    // system may stamp a file again when a handle that wrote it closes (seen once under a load of
    // 46 to 65), and the test is about the lock and the age, not about when that happens.
    let age = |file: &PathBuf| fs::File::options().write(true).open(file).unwrap().set_modified(SystemTime::now() - Duration::from_secs(3700)).unwrap();
    age(&old);
    age(&active);
    assert_eq!(sweep(&dir.0, u64::MAX, &BTreeSet::new(), PAGES), 6);
    assert!(!old.exists() && young.exists() && active.exists());
    drop(writing);
    age(&active);
    assert_eq!(sweep(&dir.0, 0, &BTreeSet::new(), PAGES), 3);
    assert!(!active.exists() && young.exists());
}

#[test]
fn a_repeated_orphan_page_can_be_found_and_listed_twice() {
    let dir = Scratch::new("repeat-orphan");
    let mut writer = dir.disk(Some([1; 12]));
    let levels = [0.25; 4];
    let (_, audio) = page(levels);
    let key = page_key(&audio, writer.list.rate, &writer.list.model);
    keep(&mut writer, 0, key, levels);
    assert!(!list_path(&dir.home(), &[1; 12]).exists());
    let id = [2; 12];
    let mut next = dir.disk(Some(id));
    assert_eq!(next.find(&[(0, key), (1, key)]), 2);
    assert_eq!(next.restore(0, 3 * SLOT as u64, Duration::from_secs(5)).len(), 2);
    keep(&mut next, 2, [3; 32], [0.125; 4]);
    next.flush();
    let list = read_list(&list_path(&dir.home(), &id), PAGES).unwrap();
    assert_eq!(list.entries.len(), 3);
    assert_eq!(list.entries[&0], list.entries[&1]);
}

#[test]
fn a_lookup_by_content_tries_the_next_candidate_after_a_missing_file() {
    let dir = Scratch::new("missing-stems");
    let mut older = dir.disk(Some([1; 12]));
    let mut newer = dir.disk(Some([2; 12]));
    let (_, audio) = page([0.25; 4]);
    let key = page_key(&audio, older.list.rate, &older.list.model);
    keep(&mut older, 0, key, [0.25; 4]);
    older.flush();
    keep(&mut newer, 0, key, [0.5, 0.125, 0.125, 0.25]);
    newer.flush();
    let missing = newer.list.entries[&0].file;
    let old = older.list.entries[&0].file;
    assert_ne!(old, missing);
    let files = stems_files(&dir.home());
    let name = format!("{}.stems", missing.iter().map(|byte| format!("{byte:02x}")).collect::<String>());
    fs::remove_file(files.iter().find(|file| file.ends_with(&name)).unwrap()).unwrap();
    let mut by_audio = dir.disk(Some([3; 12]));
    assert_eq!(by_audio.find(&[(0, key)]), 1);
    assert_eq!(by_audio.restore(0, 3 * SLOT as u64, Duration::from_secs(5)).len(), 1);
    assert_eq!(by_audio.list.entries[&0].file, old);
}

/// Rule 1. A removal that fails is not counted as done. (Observed: 72 bytes left against a
/// budget of 8.)
#[cfg(unix)]
#[test]
fn a_removal_that_fails_is_not_counted() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Scratch::new("sweep-fail");
    let home = dir.home();
    let mut disk = dir.disk(Some([1; 12]));
    keep(&mut disk, 0, [2; 32], [0.25; 4]);
    drop(disk);
    let file = stems_files(&home).pop().unwrap();
    fs::File::options().write(true).open(&file).unwrap().set_modified(SystemTime::now() - Duration::from_secs(600)).unwrap();
    fs::set_permissions(&home, fs::Permissions::from_mode(0o555)).unwrap();
    let left = sweep(&home, 0, &BTreeSet::new(), PAGES);
    fs::set_permissions(&home, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(file.exists());
    assert_eq!(left, fs::metadata(&file).unwrap().len(), "the file is still there and still counted");
}

/// Another separation of the same audio is another file, and a list restores the very page it
/// named. (Observed: the second replaced the first under one name; the first object played 0.25
/// for a sample and a reopened one 0.5.)
#[test]
fn another_separation_of_the_same_audio_is_another_file() {
    let dir = Scratch::new("replace");
    let id = [1; 12];
    let mut first = dir.disk(Some(id));
    let kept = keep(&mut first, 0, [1; 32], [0.25, 0.25, 0.25, 0.25]);
    first.flush();
    let mut second = dir.disk(Some([2; 12]));
    keep(&mut second, 0, [1; 32], [0.5, 0.0, 0.25, 0.25]);
    second.flush();
    assert_eq!(stems_files(&dir.home()).len(), 2, "two files");
    let mut reopened = dir.disk(Some(id));
    let lent = reopened.restore(0, u64::MAX, Duration::from_secs(5));
    assert_eq!(lent.len(), 1);
    assert!(lent[0].page[..] == kept[..] && (lent[0].page[0] - 0.25).abs() < 1e-6, "the first list restores the first separation");
}

/// Two objects with one identifier add to each other's list. (Observed: after one wrote page 0
/// and the other page 1, the list held only page 1.) What one of them gave up stays given up.
#[test]
fn two_objects_with_one_identifier_add_to_each_others_list() {
    let dir = Scratch::new("writers");
    let id = [4; 12];
    let (mut a, mut b) = (dir.disk(Some(id)), dir.disk(Some(id)));
    keep(&mut a, 0, [2; 32], [0.25; 4]);
    keep(&mut b, 1, [3; 32], [0.25; 4]);
    a.flush();
    b.flush();
    let list = || read_list(&list_path(&dir.home(), &id), PAGES).unwrap().entries.keys().copied().collect::<Vec<_>>();
    assert_eq!(list(), [0, 1]);
    b.forget(1);
    keep(&mut b, 2, [5; 32], [0.25; 4]);
    b.flush();
    assert_eq!(list(), [0, 2], "what was given up is not brought back by the list on disk");
}

/// A lookup by content sees a list that was written since it last looked. (Observed: an
/// existing index missed a newly published list.)
#[test]
fn a_lookup_sees_a_list_that_was_written_since() {
    let dir = Scratch::new("index");
    let mut reader = dir.disk(Some([1; 12]));
    let (_, audio) = page([0.25; 4]);
    let key = page_key(&audio, reader.list.rate, &reader.list.model);
    assert_eq!(reader.find(&[(4, key)]), 0);
    let mut writer = dir.disk(Some([3; 12]));
    let kept = keep(&mut writer, 0, key, [0.25; 4]);
    writer.flush();
    assert_eq!(reader.find(&[(4, key)]), 1);
    let lent = reader.restore(0, u64::MAX, Duration::from_secs(5));
    assert!(lent.len() == 1 && lent[0].index == 4 && lent[0].proven && lent[0].page[..] == kept[..], "found by its key: proven, at the place that was asked for");
}

/// Stems for another rate or another model are not taken.
#[test]
fn stems_for_another_rate_or_model_are_not_taken() {
    let dir = Scratch::new("rate-model");
    let id = [1; 12];
    let mut disk = dir.disk(Some(id));
    let (_, audio) = page([0.25; 4]);
    let old_key = page_key(&audio, disk.list.rate, &disk.list.model);
    keep(&mut disk, 0, old_key, [0.25; 4]);
    disk.flush();
    let place = Place { home: Some(dir.home()), folder: None, identifier: Some(id) };
    let other = dir.0.join("other-model");
    fs::write(&other, b"another model").unwrap();
    assert_eq!(Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap().waiting(), 1);
    for (rate, model) in [(44_100, dir.model()), (48_000, other)] {
        let mut disk = Disk::open(&place, rate, Some(&model), PAGES).unwrap();
        assert_eq!(disk.waiting(), 0);
        let key = page_key(&audio, rate, &disk.list.model);
        assert_eq!(disk.find(&[(0, key)]), 0);
    }
    // And after a change of model in an open place nothing of the old one is its own.
    let mut open = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    assert_eq!(open.restore(0, u64::MAX, Duration::from_secs(5)).len(), 1);
    open.remodel(&dir.0.join("other-model"));
    assert!(open.identify(true) && open.waiting() == 0 && open.list.entries.is_empty());
    assert_eq!(open.find(&[(0, old_key)]), 1, "the orphan index can offer an old stored key");
    assert!(open.restore(0, u64::MAX, Duration::from_secs(5)).is_empty(), "the payload key cannot validate against another model");
}

/// Of the installed models they are: a list is taken whichever of them made it, and joined with
/// nothing lost while its pages still wait to be read; a change in an open place keeps what it has;
/// and an offline render finds the pages of each by how they begin.
#[test]
fn stems_of_every_installed_model_are_taken() {
    let dir = Scratch::new("installed");
    let models = [dir.model(), dir.0.join("other-model")];
    fs::write(&models[1], b"another model").unwrap();
    let place = Place { home: Some(dir.home()), folder: None, identifier: Some([1; 12]) };
    let open = |place: &Place, model: usize| Disk::open_for(place, 48_000, Some(&models[model]), models.to_vec(), PAGES).unwrap();
    let levels = [[0.25; 4], [0.125; 4]];
    for (model, levels) in levels.into_iter().enumerate() {
        let mut disk = open(&place, model);
        assert_eq!(disk.waiting(), model, "the page of the model before waits");
        let key = page_key(&page(levels).1, 48_000, &disk.list.model);
        keep(&mut disk, model, key, levels);
        disk.flush();
    }
    let mut disk = open(&place, 1);
    assert_eq!(disk.restore(0, u64::MAX, Duration::from_secs(5)).len(), 2, "both are in the list");
    disk.remodel(&models[0]);
    assert!(disk.identify(true) && disk.list.entries.len() == 2);
    let mut render = open(&Place { identifier: None, ..place }, 1);
    for levels in levels {
        assert_eq!(render.by_start(0, &page(levels).1, 0, &AtomicU64::new(0)).len(), 1);
    }
}

/// With a session folder that cannot be written, what went to the holding place is found again.
/// (Observed: the holding place's list held pages 0 and 1, and a reopened place took the
/// session folder's older list with page 0 alone.)
#[cfg(unix)]
#[test]
fn a_read_only_session_folder_does_not_hide_what_went_to_the_holding_place() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Scratch::new("fallback");
    let folder = dir.0.join("session");
    fs::create_dir(&folder).unwrap();
    let id = [1; 12];
    let place = Place { home: Some(dir.home()), folder: Some(folder.clone()), identifier: Some(id) };
    let open = || Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    let mut disk = open();
    keep(&mut disk, 0, [2; 32], [0.25; 4]);
    disk.flush();
    assert_eq!(disk.kept, KEPT_ON_DISK);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    keep(&mut disk, 1, [3; 32], [0.25; 4]);
    disk.flush();
    let mut reopened = open();
    let restored: Vec<usize> = reopened.restore(0, u64::MAX, Duration::from_secs(5)).iter().map(|lent| lent.index).collect();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(restored, [0, 1]);
}

/// A write that fails is told. (Observed: with a file where the holding place should be, the
/// analysis was usable and nothing said that it was not kept.)
#[test]
fn a_write_that_fails_is_told() {
    let dir = Scratch::new("failed-write");
    fs::write(dir.home(), b"an ordinary file where the folder should be").unwrap();
    let mut disk = dir.disk(None);
    let (mut made, mix) = page([0.25; 4]);
    let was = made.clone();
    disk.keep(&mut [Fresh { index: 0, key: [2; 32], page: &mut made, mix: &mix }]);
    assert_eq!(disk.kept, KEPT_FAILED);
    assert!(made[..3 * 2 * PAGE].iter().zip(&was[..]).all(|(a, b)| (a - b).abs() < 1e-5), "the page is still good to play");
}

/// One page of a large stem file is read by its place, not the file. (Read from the source in
/// the review: looking pages up one by one read the whole file each time.)
#[test]
fn a_page_is_read_by_its_place_not_the_whole_file() {
    let dir = Scratch::new("offset");
    let made: Vec<(Page, Vec<[f32; 2]>)> = (0..48).map(|k| page([0.25, 0.01 * k as f32, 0.125, 0.0])).collect();
    let mut pages: Vec<Page> = made.iter().map(|(page, _)| page.clone()).collect();
    let mut fresh: Vec<Fresh> = pages.iter_mut().zip(&made).enumerate().map(|(k, (page, (_, mix)))| Fresh { index: k, key: [k as u8; 32], page, mix }).collect();
    let (entries, written) = write_stems(&dir.0, &mut fresh);
    written.unwrap();
    drop(fresh);
    let entry = entries[40].1;
    let mut read = None;
    let largest = largest_allocation(|| read = read_stems(&dir.0, &entry.file, &[entry]).pop().flatten());
    println!("one page of a file of 48 pages ({} bytes): largest allocation {largest} bytes", 12 + 48 * SLOT);
    assert!(read.unwrap().0[..] == pages[40][..]);
    assert!(largest < 3 * SLOT, "{largest}");
}

/// Reading back keeps to its budget: so many bytes a call, the nearest pages first, the rest
/// stays waiting.
#[test]
fn a_restore_keeps_to_its_budget() {
    let dir = Scratch::new("budget");
    let id = [1; 12];
    let mut disk = dir.disk(Some(id));
    let made: Vec<(Page, Vec<[f32; 2]>)> = (0..16).map(|k| page([0.25, 0.01 * k as f32, 0.125, 0.0])).collect();
    let mut pages: Vec<Page> = made.iter().map(|(page, _)| page.clone()).collect();
    let mut fresh: Vec<Fresh> = pages.iter_mut().zip(&made).enumerate().map(|(k, (page, (_, mix)))| Fresh { index: k, key: [k as u8; 32], page, mix }).collect();
    disk.keep(&mut fresh);
    drop(fresh);
    disk.flush();
    let mut reopened = dir.disk(Some(id));
    assert_eq!(reopened.waiting(), 16);
    let first: Vec<usize> = reopened.restore(10, (4 * SLOT) as u64, Duration::from_secs(5)).iter().map(|lent| lent.index).collect();
    assert_eq!((first, reopened.waiting()), (vec![10, 11, 12, 13], 12), "four pages' worth, from the place that was asked for");
    let rest = reopened.restore(10, u64::MAX, Duration::from_secs(5));
    assert_eq!((rest.len(), reopened.waiting()), (12, 0));
    // With no room and no time at all, one page at the least, so that a call always gets on.
    let mut again = dir.disk(Some(id));
    assert!(!again.restore(0, 1, Duration::ZERO).is_empty());
}

/// Review of the session storage (design/p0/review-stems-session.md), finding 1: whatever else has
/// a list's name stays. (Read in the source: a failed list check did not stop the rename over it.)
#[test]
fn a_list_is_not_written_over_a_file_that_is_not_one() {
    let dir = Scratch::new("foreign-list");
    let id = [6; 12];
    let mut disk = dir.disk(Some(id));
    fs::create_dir_all(dir.home()).unwrap();
    let path = list_path(&dir.home(), &id);
    fs::write(&path, b"the user's notes").unwrap();
    keep(&mut disk, 0, [2; 32], [0.25; 4]);
    disk.flush();
    assert_eq!(fs::read(&path).unwrap(), b"the user's notes");
    assert_eq!(disk.kept, KEPT_FAILED, "the list could not be written, and that is told");
}

/// Finding 1: whatever else has a stem file's name stays. (Read in the source: publication renamed
/// over it.)
#[test]
fn a_stem_file_is_not_written_over_a_file_that_is_not_one() {
    let named = Scratch::new("foreign-stems-name");
    keep(&mut named.disk(Some([7; 12])), 0, [2; 32], [0.25; 4]);
    let name = stems_files(&named.home())[0].file_name().unwrap().to_owned();
    let dir = Scratch::new("foreign-stems");
    fs::create_dir_all(dir.home()).unwrap();
    let path = dir.home().join(&name);
    fs::write(&path, b"not a stem file").unwrap();
    let mut disk = dir.disk(Some([7; 12]));
    keep(&mut disk, 0, [2; 32], [0.25; 4]);
    assert_eq!(fs::read(&path).unwrap(), b"not a stem file");
    assert_eq!(disk.kept, KEPT_FAILED);
}

/// Finding 6: two writers of one list at the same moment both keep what they added. (Confirmed in a
/// model of the order of events: both read the old list, and the later rename dropped a page.)
#[test]
fn two_writers_at_once_lose_nothing_of_the_list() {
    let dir = Scratch::new("racing-writers");
    let id = [8; 12];
    let key = |n: usize| {
        let mut key = [1u8; 32];
        key[..8].copy_from_slice(&(n as u64).to_le_bytes());
        key
    };
    for round in 0..PAGES / 2 {
        let (mut a, mut b) = (dir.disk(Some(id)), dir.disk(Some(id)));
        keep(&mut a, 2 * round, key(2 * round), [0.25; 4]);
        keep(&mut b, 2 * round + 1, key(2 * round + 1), [0.25; 4]);
        let both = std::sync::Barrier::new(2);
        std::thread::scope(|threads| {
            threads.spawn(|| {
                both.wait();
                a.flush();
            });
            threads.spawn(|| {
                both.wait();
                b.flush();
            });
        });
        let list = read_list(&list_path(&dir.home(), &id), PAGES).unwrap();
        assert!((0..2 * round + 2).all(|index| list.entries.contains_key(&index)), "round {round}: {:?}", list.entries.keys().collect::<Vec<_>>());
    }
}

/// Finding 3: Remove leaves a stem file that a list in another place names. (Read in the source: the
/// check looked only in the folder being cleaned, so the copy in the holding place that a closed
/// session's folder list names was removed.)
#[test]
fn remove_keeps_what_a_list_in_another_approved_place_names() {
    let dir = Scratch::new("remove-elsewhere");
    let folder = dir.0.join("session");
    fs::create_dir(&folder).unwrap();
    // A closed session: its list in its folder, its stem file still in the holding place.
    let mut closed = dir.disk(Some([9; 12]));
    keep(&mut closed, 0, [2; 32], [0.25; 4]);
    approve(&dir.home(), &folder).unwrap();
    closed.set_folder(Some(folder.clone()));
    closed.flush();
    drop(closed);
    assert!(list_path(&folder, &[9; 12]).exists() && stems_files(&folder).is_empty());
    // Another instance made the very same stems, and removes its own.
    let mut other = dir.disk(Some([10; 12]));
    keep(&mut other, 0, [2; 32], [0.25; 4]);
    other.flush();
    other.remove();
    assert!(!list_path(&dir.home(), &[10; 12]).exists(), "its own list goes");
    assert_eq!(stems_files(&dir.home()).len(), 1, "the closed session's list still names the stem file");
}

/// Finding 3: Remove-unused leaves a stem file that a list names at a place past this instance's
/// timeline. (Read in the source: lists were read with the caller's page bound, and a longer one
/// counted as no list.)
#[test]
fn remove_unused_keeps_what_a_longer_list_names() {
    let dir = Scratch::new("unused-bounds");
    let folder = dir.0.join("session");
    fs::create_dir(&folder).unwrap();
    approve(&dir.home(), &folder).unwrap();
    let place = Place { home: Some(dir.home()), folder: Some(folder.clone()), identifier: Some([11; 12]) };
    let mut long = Disk::open(&place, 48_000, Some(&dir.model()), 4 * PAGES).unwrap();
    keep(&mut long, 3 * PAGES, [2; 32], [0.25; 4]);
    long.flush();
    drop(long);
    let place = Place { identifier: Some([12; 12]), ..place };
    Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap().remove_unused();
    assert_eq!(stems_files(&folder).len(), 1);
}

/// Second look, item 3: the same for a list of two hours at 768 kHz (1,350,000 pages, more than
/// the bound lists were read with), and for a list that cannot be read at all: what such a list
/// may name is never removed.
#[test]
fn remove_unused_keeps_what_a_list_of_any_length_or_one_it_cannot_read_names() {
    let dir = Scratch::new("unused-768k");
    let folder = dir.0.join("session");
    fs::create_dir(&folder).unwrap();
    approve(&dir.home(), &folder).unwrap();
    let pages = (2.0 * 3600.0 * 768_000.0) as usize / 4096;
    let place = Place { home: Some(dir.home()), folder: Some(folder.clone()), identifier: Some([15; 12]) };
    let mut long = Disk::open(&place, 768_000, Some(&dir.model()), pages).unwrap();
    keep(&mut long, pages - 1, [2; 32], [0.25; 4]);
    long.flush();
    drop(long);
    let place = Place { identifier: Some([16; 12]), ..place };
    Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap().remove_unused();
    assert_eq!(stems_files(&folder).len(), 1, "the long list names it");
    // That list damaged: it may still name the file.
    let list = list_path(&folder, &[15; 12]);
    let mut bytes = fs::read(&list).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    fs::write(&list, &bytes).unwrap();
    let done = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap().remove_unused();
    assert_eq!(stems_files(&folder).len(), 1, "a list it cannot read may name it");
    assert!(done.left > 0, "and the page says something was left");
}

/// Finding 3: Remove leaves a list that another open copy of the instance holds. (Read in the
/// source: the list was unlinked without its lock.)
#[test]
fn remove_leaves_a_list_another_open_copy_holds() {
    let dir = Scratch::new("remove-held");
    let id = [13; 12];
    let (mut a, mut b) = (dir.disk(Some(id)), dir.disk(Some(id)));
    keep(&mut a, 0, [2; 32], [0.25; 4]);
    a.flush();
    keep(&mut b, 1, [3; 32], [0.25; 4]);
    b.flush();
    a.remove();
    assert!(list_path(&dir.home(), &id).exists(), "the other copy still uses it");
    assert_eq!(stems_files(&dir.home()).len(), 2, "and the files it names");
    drop(b);
    a.remove();
    assert!(!list_path(&dir.home(), &id).exists());
}

/// Finding 4: Remove does not act through a symbolic link. (Read in the source: the checks followed
/// the link, and the unlink then took the link's name.)
#[cfg(unix)]
#[test]
fn remove_does_not_go_through_a_symbolic_link() {
    let dir = Scratch::new("remove-link");
    let mut disk = dir.disk(Some([14; 12]));
    keep(&mut disk, 0, [2; 32], [0.25; 4]);
    disk.flush();
    let real = stems_files(&dir.home())[0].clone();
    let aside = dir.0.join("aside.stems");
    fs::rename(&real, &aside).unwrap();
    std::os::unix::fs::symlink(&aside, &real).unwrap();
    disk.remove();
    assert!(fs::symlink_metadata(&real).unwrap().file_type().is_symlink(), "an entry that is a link is left as it is");
    assert!(aside.exists());
}

/// Finding 1: a session's folder that the user of this computer has not approved is read, never
/// written: new stems and the list go to the holding place until it is approved. (Read in the
/// source: an instance wrote into whatever folder a session named.)
#[test]
fn a_folder_that_is_not_approved_is_read_but_never_written() {
    let dir = Scratch::new("unapproved");
    let folder = dir.0.join("session");
    fs::create_dir(&folder).unwrap();
    let id = [15; 12];
    let place = Place { home: Some(dir.home()), folder: Some(folder.clone()), identifier: Some(id) };
    let mut disk = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut disk, 0, [2; 32], [0.25; 4]);
    disk.flush();
    assert!(fs::read_dir(&folder).unwrap().next().is_none(), "nothing is written into the folder");
    assert!(list_path(&dir.home(), &id).exists());
    approve(&dir.home(), &folder).unwrap();
    disk.set_folder(Some(folder.clone()));
    keep(&mut disk, 1, [3; 32], [0.25; 4]);
    disk.flush();
    assert_eq!(stems_files(&folder).len(), 1, "once approved, new stems go there");
    assert!(list_path(&folder, &id).exists());
}

/// Review finding 10: a write the session's folder refuses (here something that is not a stem
/// file holds the stem file's name) goes to the holding place, and the store tells so.
#[test]
fn a_write_the_folder_refuses_goes_to_the_holding_place_and_is_told() {
    let dir = Scratch::new("refused");
    let folder = dir.0.join("session");
    fs::create_dir(&folder).unwrap();
    approve(&dir.home(), &folder).unwrap();
    let id = [21; 12];
    let probe = Scratch::new("refused-probe");
    let mut elsewhere = probe.disk(Some(id));
    keep(&mut elsewhere, 0, [5; 32], [0.25; 4]);
    let name = stems_files(&probe.home())[0].file_name().unwrap().to_owned();
    fs::create_dir(folder.join(&name)).unwrap();
    let place = Place { home: Some(dir.home()), folder: Some(folder.clone()), identifier: Some(id) };
    let mut disk = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut disk, 0, [5; 32], [0.25; 4]);
    assert!(disk.fell_back, "the folder refused the write, and that is told");
    assert_eq!(stems_files(&dir.home()).len(), 1, "the stems are kept on this computer");
    // Second look, item 10: the list itself can be written to the folder; the stems it names are
    // still on this computer, and the store keeps saying so.
    disk.flush();
    assert!(list_path(&folder, &id).exists(), "the list went to the folder");
    assert!(disk.fell_back, "its stems did not: that is still told");
    // Once the folder takes them (the file in the way is gone), it no longer is.
    fs::remove_dir(folder.join(&name)).unwrap();
    keep(&mut disk, 1, [6; 32], [0.5; 4]);
    disk.flush();
    assert!(disk.fell_back, "page 0 is still only on this computer");
}

/// Review finding 10: a session's folder that was not there when the instance opened (a drive not
/// connected) and comes back is taken into use, and its list read, without opening again.
#[test]
fn a_folder_that_comes_back_is_read_again() {
    let dir = Scratch::new("comes-back");
    let folder = dir.0.join("session");
    fs::create_dir(&folder).unwrap();
    approve(&dir.home(), &folder).unwrap();
    let id = [22; 12];
    let place = Place { home: Some(dir.home()), folder: Some(folder.clone()), identifier: Some(id) };
    let mut first = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    let kept = keep(&mut first, 0, [6; 32], [0.25; 4]);
    first.flush();
    drop(first);
    let away = dir.0.join("away");
    fs::rename(&folder, &away).unwrap();
    let mut next = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    assert!(next.restore(0, u64::MAX, Duration::from_secs(5)).is_empty(), "nothing while the folder is gone");
    assert!(!next.relocate(), "still gone");
    fs::rename(&away, &folder).unwrap();
    assert!(next.relocate(), "back");
    let lent = next.restore(0, u64::MAX, Duration::from_secs(5));
    assert!(lent.len() == 1 && lent[0].page[..] == kept[..], "its stems are read");
}

/// Host round finding A7-F: the index of stored pages by how they begin holds at most `most`
/// pages, the newest files' first; a new file when it is full starts it again from the newest.
#[test]
fn the_index_of_page_starts_is_bounded_and_holds_the_newest() {
    let dir = Scratch::new("starts");
    let mut disk = dir.disk(Some([30; 12]));
    fs::create_dir_all(dir.home()).unwrap();
    let levels = [[0.25, 0.0, 0.0, 0.0], [0.5, 0.0, 0.0, 0.0], [0.125, 0.0, 0.0, 0.0], [0.375, 0.0, 0.0, 0.0]];
    let base = SystemTime::now() - Duration::from_secs(100);
    let mut add = |k: usize| {
        let before = stems_files(&dir.home());
        keep(&mut disk, k, [40 + k as u8; 32], levels[k]);
        let file = stems_files(&dir.home()).into_iter().find(|file| !before.contains(file)).unwrap();
        fs::File::options().write(true).open(&file).unwrap().set_modified(base + Duration::from_secs(k as u64)).unwrap();
    };
    (0..3).for_each(&mut add);
    let start = |k: usize| start_key(&[[levels[k].iter().sum::<f32>(); 2]; PREFIX]).unwrap();
    let mut starts = Starts::default();
    starts.take_in(&dir.home(), 2, &|| ());
    assert_eq!(starts.count, 2);
    assert!(starts.pages.contains_key(&start(2)) && starts.pages.contains_key(&start(1)) && !starts.pages.contains_key(&start(0)), "the newest two");
    add(3);
    starts.take_in(&dir.home(), 2, &|| ());
    assert_eq!(starts.count, 2);
    assert!(starts.pages.contains_key(&start(3)) && starts.pages.contains_key(&start(2)) && !starts.pages.contains_key(&start(1)), "full: started again from the newest");
}

/// Second look, item 1: what is approved is the folder the user picked, not its name: another
/// folder put under that name (the first renamed away, or a link changed) is not written to,
/// whether that happened before the store opened or while it was open.
#[test]
fn approval_is_of_the_folder_itself_not_of_its_name() {
    let dir = Scratch::new("approval-identity");
    let folder = dir.0.join("session");
    fs::create_dir(&folder).unwrap();
    approve(&dir.home(), &folder).unwrap();
    let place = Place { home: Some(dir.home()), folder: Some(folder.clone()), identifier: Some([17; 12]) };
    let mut open = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    fs::rename(&folder, dir.0.join("session-old")).unwrap();
    fs::create_dir(&folder).unwrap();
    assert!(!is_approved(&dir.home(), &folder), "the folder now at that name was never approved");
    keep(&mut open, 0, [2; 32], [0.25; 4]);
    open.flush();
    assert!(stems_files(&folder).is_empty() && !list_path(&folder, &[17; 12]).exists(), "nothing goes into it while open");
    let mut later = Disk::open(&Place { identifier: Some([18; 12]), ..place }, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut later, 0, [3; 32], [0.25; 4]);
    later.flush();
    assert!(stems_files(&folder).is_empty(), "nor when opened after");
    assert_eq!(stems_files(&dir.home()).len(), 2, "both are kept on this computer");
}

/// Confirm of the last round, 1c: a move called off when it is complete (its list written there,
/// the session not yet naming the folder) leaves the destination exactly as it was: no file the
/// move placed, and this instance's list there as it was before, absent or older.
#[test]
fn a_move_called_off_at_its_end_leaves_the_destination_as_it_was() {
    let dir = Scratch::new("move-called-off");
    let to = dir.0.join("chosen");
    fs::create_dir(&to).unwrap();
    fs::write(to.join("notes.txt"), b"the user's").unwrap();
    let id = [21; 12];
    let place = Place { home: Some(dir.home()), folder: None, identifier: Some(id) };
    let mut open = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut open, 0, [4; 32], [0.25; 4]);
    open.flush();
    let snapshot = |d: &std::path::Path| -> std::collections::BTreeMap<std::ffi::OsString, Vec<u8>> { fs::read_dir(d).unwrap().flatten().map(|entry| (entry.file_name(), fs::read(entry.path()).unwrap())).collect() };
    for older_list in [false, true] {
        if older_list {
            // An older list of this instance there, naming the first page only; the instance has
            // a second page since.
            fs::copy(list_path(&dir.home(), &id), list_path(&to, &id)).unwrap();
            keep(&mut open, 1, [5; 32], [0.5; 4]);
            open.flush();
        }
        let before = snapshot(&to);
        let mut placed = Vec::new();
        while open.move_step(&to, &mut placed).unwrap() {}
        assert!(!placed.is_empty() && list_path(&to, &id).is_file(), "the move is complete: its files and its list are there");
        open.take_back(&to, &placed);
        // A copy held a moment (a child process started meanwhile inherits the locks between fork
        // and exec) is taken back once free: tried again once a second.
        let begun = std::time::Instant::now();
        while snapshot(&to) != before && begun.elapsed() < Duration::from_secs(40) {
            if open.taking_back() {
                open.take_back_held();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let after = snapshot(&to);
        assert!(after == before, "older list {older_list}: before {:?}, after {:?}", before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>());
    }
}

/// A move called off at its end, where there was no list before: the list it wrote is not removed
/// while another open copy of the instance holds it (one that opened meanwhile, and uses it), and
/// goes once that copy lets go, through the take-back's tries.
#[test]
fn a_take_back_leaves_a_list_another_copy_holds_until_free() {
    let dir = Scratch::new("take-back-held-list");
    let to = dir.0.join("chosen");
    fs::create_dir(&to).unwrap();
    let id = [26; 12];
    let place = Place { home: Some(dir.home()), folder: None, identifier: Some(id) };
    let mut open = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut open, 0, [6; 32], [0.25; 4]);
    open.flush();
    let mut placed = Vec::new();
    while open.move_step(&to, &mut placed).unwrap() {}
    let other = list_hold(&dir.home(), &list_path(&to, &id)).unwrap();
    open.take_back(&to, &placed);
    assert!(list_path(&to, &id).is_file(), "the list another open copy holds was removed");
    drop(other);
    let begun = std::time::Instant::now();
    while list_path(&to, &id).is_file() && begun.elapsed() < Duration::from_secs(10) {
        if open.taking_back() {
            open.take_back_held();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!list_path(&to, &id).is_file(), "the list stayed once free");
}

/// The `.leaving` file stays within what is read back of it (1 MiB): past that, the oldest copies
/// waiting are left out, and the newest are read back whole by the next open.
#[test]
fn the_leaving_file_keeps_the_newest_waiting_copies_within_its_size() {
    let dir = Scratch::new("leaving-size");
    let id = [27; 12];
    fs::create_dir_all(dir.home()).unwrap();
    let mut open = dir.disk(Some(id));
    // Paths of about 1 KiB: each line holds two, as hex, so 2000 of them come to about 7 MiB.
    let deep = (0..4).fold(dir.0.join("far"), |path, _| path.join("d".repeat(250)));
    let copy = |n: usize| deep.join(format!("{n:064x}.stems"));
    for n in 0..2000 {
        open.strand_for_test(&copy(n), &deep, false);
    }
    open.keep_leaving_for_test();
    let file = list_path(&dir.home(), &id).with_extension("leaving");
    let size = fs::metadata(&file).unwrap().len();
    assert!(size <= 1 << 20 && size > 1 << 19, "the file is {size} bytes");
    let mut next = dir.disk(Some(id));
    next.resume_leaving_for_test();
    let kept = next.stranded_for_test();
    assert!(!kept.is_empty() && kept.len() < 2000, "{} read back", kept.len());
    let newest: BTreeSet<PathBuf> = (2000 - kept.len()..2000).map(copy).collect();
    assert_eq!(kept.into_iter().collect::<BTreeSet<_>>(), newest, "not the newest that were kept");
}

/// One pass over the copies waiting tries at most 32 buckets and reads at most 8 copies whole,
/// and the next pass starts where it stopped.
#[test]
fn a_pass_over_waiting_copies_stops_at_its_bounds() {
    let dir = Scratch::new("strand-bounds");
    let id = [28; 12];
    fs::create_dir_all(dir.home()).unwrap();
    let mut open = dir.disk(Some(id));
    // 40 stem files of this instance, each in a bucket of its own.
    let mut chosen: std::collections::BTreeMap<String, PathBuf> = std::collections::BTreeMap::new();
    for n in 0..=255u8 {
        if chosen.len() == 40 {
            break;
        }
        let before = stems_files(&dir.home());
        keep(&mut open, n as usize % PAGES, [n; 32], [f32::from(n) / 512.0; STEMS]);
        for path in stems_files(&dir.home()).into_iter().filter(|path| !before.contains(path)) {
            let bucket = path.file_name().unwrap().to_string_lossy()[..2].to_string();
            chosen.entry(bucket).or_insert(path);
        }
    }
    assert_eq!(chosen.len(), 40);
    // Each waits, guarded by the holding place itself (which holds it whole).
    for path in chosen.values() {
        open.strand_for_test(path, &dir.home(), false);
    }
    let buckets: Vec<String> = chosen.keys().cloned().collect();
    // Every bucket held by another instance: 32 are tried, and nothing goes.
    let holds: Vec<fs::File> = buckets.iter().map(|bucket| {
        let file = fs::File::options().read(true).write(true).create(true).truncate(false).open(dir.home().join(".holds").join(bucket)).unwrap();
        file.lock_shared().unwrap();
        file
    }).collect();
    open.retry_stranded(&[], true);
    assert_eq!(open.stranded_for_test().len(), 40, "a copy in a held bucket went");
    assert_eq!(format!("{:02x}", open.strand_from_for_test().wrapping_sub(1)), buckets[31], "not 32 buckets tried");
    drop(holds);
    // All free: the next pass starts after the 32nd bucket, and stops after 8 copies read whole.
    open.retry_stranded(&[], true);
    let gone: Vec<&String> = chosen.iter().filter(|(_, path)| !path.exists()).map(|(bucket, _)| bucket).collect();
    assert_eq!(gone, buckets[32..40].iter().collect::<Vec<_>>(), "not the 8 copies after where the last pass stopped");
    assert_eq!(open.stranded_for_test().len(), 32);
}

/// At most 4096 copies wait; past that the oldest goes first (left for Clean up).
#[test]
fn at_most_4096_copies_wait_and_the_oldest_go_first() {
    let dir = Scratch::new("strand-cap");
    let mut open = dir.disk(Some([29; 12]));
    let copy = |n: usize| dir.0.join("far").join(format!("{n:064x}.stems"));
    for n in 0..4100 {
        open.strand_for_test(&copy(n), &dir.0, false);
    }
    let kept: BTreeSet<PathBuf> = open.stranded_for_test().into_iter().collect();
    assert_eq!(kept, (4..4100).map(copy).collect::<BTreeSet<_>>());
}

/// A copy a take-back still finds held after its tries waits, and goes once its bucket is free.
#[test]
fn a_take_backs_copy_held_past_its_tries_waits_and_goes_once_free() {
    let dir = Scratch::new("take-back-waits");
    let to = dir.0.join("chosen");
    fs::create_dir(&to).unwrap();
    let id = [30; 12];
    let mut open = dir.disk(Some(id));
    keep(&mut open, 0, [7; 32], [0.25; 4]);
    open.flush();
    approve(&dir.home(), &to).unwrap();
    let mut placed = Vec::new();
    while open.move_step(&to, &mut placed).unwrap() {}
    let copy = placed.iter().find(|path| path.to_string_lossy().ends_with(".stems")).unwrap().clone();
    let bucket = copy.file_name().unwrap().to_string_lossy()[..2].to_string();
    let held = fs::File::options().read(true).write(true).create(true).truncate(false).open(dir.home().join(".holds").join(&bucket)).unwrap();
    held.lock_shared().unwrap();
    open.quick = true;
    open.take_back(&to, &placed);
    let begun = std::time::Instant::now();
    while open.stranded_for_test().is_empty() && begun.elapsed() < Duration::from_secs(10) {
        if open.taking_back() {
            open.take_back_held();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(copy.exists(), "the copy held was taken while held");
    assert_eq!(open.stranded_for_test(), vec![fs::canonicalize(&to).unwrap().join(copy.file_name().unwrap())], "the copy does not wait");
    drop(held);
    open.retry_stranded(&[], true);
    assert!(!copy.exists(), "the copy stayed once free");
}

/// A move that arrives in a folder takes back what waits there: those copies are its own again.
#[test]
fn a_move_that_arrives_in_its_folder_drops_a_waiting_copy() {
    let dir = Scratch::new("arrive-drops");
    let to = dir.0.join("chosen");
    fs::create_dir(&to).unwrap();
    let mut open = dir.disk(Some([31; 12]));
    open.strand_for_test(&to.join(format!("{}.stems", "ab".repeat(32))), &dir.home(), false);
    open.arrive(Some(to.clone()));
    assert!(open.stranded_for_test().is_empty(), "a copy in the folder arrived at still waits");
}

/// A take-back's copy waiting in home goes only while no list in any place names it: a list in an
/// approved folder may name a stem file that fell back to home (read of f4e9801, item 2).
#[test]
fn a_take_backs_copy_in_home_stays_while_a_folders_list_names_it() {
    let dir = Scratch::new("take-back-home-named");
    let folder = dir.0.join("folder");
    fs::create_dir(&folder).unwrap();
    let id = [32; 12];
    let mut open = dir.disk(Some(id));
    keep(&mut open, 0, [8; 32], [0.25; 4]);
    open.flush();
    let copy = stems_files(&dir.home())[0].clone();
    approve(&dir.home(), &folder).unwrap();
    // A list in the folder names it (its stem files fell back to home); none in home does.
    fs::copy(list_path(&dir.home(), &id), list_path(&folder, &id)).unwrap();
    fs::remove_file(list_path(&dir.home(), &id)).unwrap();
    open.strand_for_test(&copy, &dir.home(), true);
    open.retry_stranded(&[], true);
    assert!(copy.exists(), "a copy a folder's list names was removed");
}

/// A take-back lets go of no hold but that of each copy it removes, for that moment: the pages
/// still waiting to be read stay held, so another instance's sweep cannot evict them.
#[test]
fn a_take_back_keeps_the_holds_of_pages_waiting() {
    let dir = Scratch::new("take-back-holds");
    let id = [22; 12];
    let place = Place { home: Some(dir.home()), folder: None, identifier: Some(id) };
    let mut first = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut first, 0, [6; 32], [0.25; 4]);
    first.flush();
    drop(first);
    let bucket = stems_files(&dir.home())[0].file_name().unwrap().to_string_lossy()[..2].to_string();
    let mut open = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    assert_eq!(open.waiting(), 1, "the page waits to be read");
    let to = dir.0.join("chosen");
    fs::create_dir(&to).unwrap();
    let free = || fs::File::options().read(true).write(true).open(dir.home().join(".holds").join(&bucket)).unwrap().try_lock().is_ok();
    assert!(!free(), "the waiting page is held");
    open.take_back(&to, &[]);
    assert!(!free(), "the take-back let go of the waiting page's hold");
}

/// A copy a take-back left held is not tried again once a later move arrives in that place: the
/// list that move writes there may be, byte for byte, the one the take-back left, and name it.
#[test]
fn a_move_arriving_where_a_held_copy_waits_keeps_it() {
    let dir = Scratch::new("held-then-arrived");
    let to = dir.0.join("chosen");
    fs::create_dir(&to).unwrap();
    let id = [23; 12];
    let place = Place { home: Some(dir.home()), folder: None, identifier: Some(id) };
    let mut open = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut open, 0, [7; 32], [0.25; 4]);
    open.flush();
    // This instance's list there already, as it is now: a move writes it again byte for byte.
    fs::copy(list_path(&dir.home(), &id), list_path(&to, &id)).unwrap();
    let file = stems_files(&dir.home())[0].file_name().unwrap().to_owned();
    let lock = fs::File::options().read(true).write(true).open(dir.home().join(".holds").join(&file.to_string_lossy()[..2])).unwrap();
    lock.lock_shared().unwrap();
    let mut placed = Vec::new();
    while open.move_step(&to, &mut placed).unwrap() {}
    open.take_back(&to, &placed);
    assert!(to.join(&file).exists(), "the held copy stays for now");
    let mut again = Vec::new();
    while open.move_step(&to, &mut again).unwrap() {}
    open.arrive(Some(to.clone()));
    drop(lock);
    let begun = std::time::Instant::now();
    while begun.elapsed() < Duration::from_millis(2500) {
        if open.taking_back() {
            open.take_back_held();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(list_path(&to, &id).is_file(), "the arrived list is there");
    assert!(to.join(&file).exists(), "the copy the arrived list names was taken back");
}

/// Remove that cannot take the publication lock removes nothing, and lets go of no hold: the
/// instance's files stay safe from another instance's sweep.
#[test]
fn a_remove_that_cannot_lock_keeps_its_holds() {
    let dir = Scratch::new("remove-unlocked");
    let id = [24; 12];
    let place = Place { home: Some(dir.home()), folder: None, identifier: Some(id) };
    let mut open = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut open, 0, [8; 32], [0.25; 4]);
    open.flush();
    let bucket = stems_files(&dir.home())[0].file_name().unwrap().to_string_lossy()[..2].to_string();
    let free = || fs::File::options().read(true).write(true).open(dir.home().join(".holds").join(&bucket)).unwrap().try_lock().is_ok();
    assert!(!free(), "the instance's file is held");
    // The publication lock cannot be taken: a folder has its name.
    let publish = dir.home().join(".holds").join("publish");
    let _ = fs::remove_file(&publish);
    fs::create_dir(&publish).unwrap();
    let done = open.remove();
    assert_eq!((done.removed, done.left), (0, 1));
    assert!(!free(), "a remove that did nothing let go of the instance's hold");
}

/// A list's lock is the folder's and the name's: two spellings of one folder (a link, a
/// trailing part) give one lock, so a clearing sees a hold taken through either.
#[cfg(unix)]
#[test]
fn two_spellings_of_one_folder_give_one_list_lock() {
    let dir = Scratch::new("list-lock-spellings");
    let folder = dir.0.join("folder");
    fs::create_dir(&folder).unwrap();
    let link = dir.0.join("link");
    std::os::unix::fs::symlink(&folder, &link).unwrap();
    let id = [25; 12];
    let held = list_hold(&dir.home(), &list_path(&link, &id)).unwrap();
    let whole = fs::File::options().read(true).write(true).open(dir.home().join(".holds").join(&list_locks(&dir.home(), &list_path(&folder.join("."), &id))[0])).unwrap();
    assert!(whole.try_lock().is_err(), "a hold through the link is not seen through the folder's own path");
    drop(held);
    assert!(whole.try_lock().is_ok());
}

/// Confirm of the last round: an approved folder that cannot be read (a drive unplugged, a folder
/// renamed away) may hold a list naming stems in the holding place (they fell back there when the
/// folder refused them). Every removal that relies on lists stops: another instance's Remove
/// and the clearing after another instance's move keep those stems.
#[test]
fn an_approved_folder_that_cannot_be_read_stops_removal() {
    let dir = Scratch::new("offline-folder");
    let home = dir.home();
    let folder = dir.0.join("session-a");
    fs::create_dir(&folder).unwrap();
    approve(&home, &folder).unwrap();
    let mut a = Disk::open(&Place { home: Some(home.clone()), folder: Some(folder.clone()), identifier: Some([31; 12]) }, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut a, 0, [6; 32], [0.25; 4]);
    a.flush();
    drop(a);
    // Its stems fell back to the holding place: only its list is in the folder.
    for file in stems_files(&folder) {
        fs::rename(&file, home.join(file.file_name().unwrap())).unwrap();
    }
    assert_eq!(stems_files(&home).len(), 1);
    fs::rename(&folder, dir.0.join("session-a-unplugged")).unwrap();

    // Another instance with the same audio: the same stem file. Its Remove keeps it.
    let mut b = Disk::open(&Place { home: Some(home.clone()), folder: None, identifier: Some([32; 12]) }, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut b, 0, [6; 32], [0.25; 4]);
    b.flush();
    assert_eq!(stems_files(&home).len(), 1, "one file for both");
    b.remove();
    assert_eq!(stems_files(&home).len(), 1, "Remove: the list in the folder that cannot be read may name it");
    drop(b);

    // A third moves to a folder of its own; clearing the holding place after keeps the file.
    let other = dir.0.join("session-c");
    fs::create_dir(&other).unwrap();
    approve(&home, &other).unwrap();
    let mut c = Disk::open(&Place { home: Some(home.clone()), folder: None, identifier: Some([33; 12]) }, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut c, 0, [6; 32], [0.25; 4]);
    c.flush();
    let mut placed = Vec::new();
    while c.move_step(&other, &mut placed).unwrap() {}
    c.arrive(Some(other.clone()));
    assert!(c.leaving());
    c.leave();
    assert_eq!(stems_files(&home).len(), 1, "a move's clearing: the list in the folder that cannot be read may name it");
}

/// Confirm of the last round (`review-stems-session-4.md`): a move taken back must not write an
/// older list over a change another object with the same identifier (a duplicated track) made to
/// it since the move wrote it. The newer list stays, and so does every file a list there names.
#[test]
fn a_move_taken_back_keeps_a_list_changed_since_by_an_object_with_its_identifier() {
    let dir = Scratch::new("move-taken-back-twin");
    let home = dir.home();
    let to = dir.0.join("chosen");
    fs::create_dir(&to).unwrap();
    approve(&home, &to).unwrap();
    let id = [22; 12];
    let mut open = Disk::open(&Place { home: Some(home.clone()), folder: None, identifier: Some(id) }, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut open, 0, [7; 32], [0.25; 4]);
    open.flush();
    let mut placed = Vec::new();
    while open.move_step(&to, &mut placed).unwrap() {}
    assert!(list_path(&to, &id).is_file(), "the move wrote its list there");

    // The duplicated track, its stems kept in that folder, adds a page of its own to the list.
    let mut twin = Disk::open(&Place { home: Some(home.clone()), folder: Some(to.clone()), identifier: Some(id) }, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut twin, 1, [8; 32], [0.5; 4]);
    twin.flush();
    let newer = fs::read(list_path(&to, &id)).unwrap();
    let names: Vec<usize> = read_list(&list_path(&to, &id), PAGES).unwrap().entries.keys().copied().collect();
    assert_eq!(names, [0, 1], "the twin joined the list the move wrote");
    let files = stems_files(&to);

    open.take_back(&to, &placed);
    assert_eq!(fs::read(list_path(&to, &id)).ok(), Some(newer), "the newer list is kept, not the older one put back");
    assert_eq!(stems_files(&to), files, "every file a list there names stays");
}

/// An approved folder that cannot be reached stops every removal that relies on lists. Gone for
/// good, its approval can be forgotten: only the approval goes, no file anywhere; while the folder
/// is there it cannot be forgotten; back after it was, it is not approved (the page asks again).
#[test]
fn an_approval_is_forgotten_only_while_its_folder_cannot_be_reached_and_takes_no_file() {
    let dir = Scratch::new("forget-approval");
    let home = dir.home();
    fs::create_dir(dir.0.join("session-gone")).unwrap();
    let folder = approve(&home, &dir.0.join("session-gone")).unwrap();
    let mut a = Disk::open(&Place { home: Some(home.clone()), folder: Some(folder.clone()), identifier: Some([41; 12]) }, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut a, 0, [9; 32], [0.25; 4]);
    a.flush();
    drop(a);
    let (in_folder, in_home) = (fs::read_dir(&folder).unwrap().count(), stems_files(&home));
    assert!(in_folder >= 2, "its list and its stem file are there");
    assert!(unreachable_approved(&home).is_empty());
    assert!(forget(&home, &folder).is_err(), "refused while the folder is there");
    assert!(is_approved(&home, &folder));

    let away = dir.0.join("session-gone-away");
    fs::rename(&folder, &away).unwrap();
    assert_eq!(unreachable_approved(&home), std::slice::from_ref(&folder), "named while it cannot be reached");
    forget(&home, &folder).unwrap();
    assert!(unreachable_approved(&home).is_empty() && approved_folders(&home).is_empty());
    assert_eq!(fs::read_dir(&away).unwrap().count(), in_folder, "no file of the folder was touched");
    assert_eq!(stems_files(&home), in_home, "nor of the holding place");

    fs::rename(&away, &folder).unwrap();
    assert!(!is_approved(&home, &folder), "back, it is asked about again");
}

/// An approved folder's path that now leads to another folder (a link changed, another volume
/// mounted there) counts as not reached: the list of the folder approved, wherever it went, may
/// name stems, and nothing is removed on its account. Its approval can be forgotten.
#[cfg(unix)]
#[test]
fn an_approved_path_that_leads_to_another_folder_counts_as_unreachable() {
    let dir = Scratch::new("approval-swapped");
    let home = dir.home();
    fs::create_dir(dir.0.join("session")).unwrap();
    // A closed session: its list in its folder, its stem file still in the holding place.
    let mut closed = dir.disk(Some([9; 12]));
    keep(&mut closed, 0, [2; 32], [0.25; 4]);
    let folder = approve(&home, &dir.0.join("session")).unwrap();
    closed.set_folder(Some(folder.clone()));
    closed.flush();
    drop(closed);
    assert!(list_path(&folder, &[9; 12]).exists() && stems_files(&folder).is_empty());
    // The folder moved away, and its path is now a link to an empty folder.
    fs::rename(&folder, dir.0.join("session-away")).unwrap();
    fs::create_dir(dir.0.join("empty")).unwrap();
    std::os::unix::fs::symlink(dir.0.join("empty"), &folder).unwrap();
    // Another instance made the very same stems, and removes its own.
    let mut other = dir.disk(Some([10; 12]));
    keep(&mut other, 0, [2; 32], [0.25; 4]);
    other.flush();
    other.remove();
    assert_eq!(stems_files(&home).len(), 1, "the stem file the moved folder's list names was removed");
    assert_eq!(unreachable_approved(&home), std::slice::from_ref(&folder), "another folder at the approved path counts as reached");
    forget(&home, &folder).unwrap();
    assert!(approved_folders(&home).is_empty());
}

/// Approve again: the folder an approved path leads to now (here through a link) is approved in
/// place of the path's approval, at its canonical path; the path then counts as reached.
#[cfg(unix)]
#[test]
fn approve_again_takes_the_folder_an_approved_path_leads_to_now() {
    let dir = Scratch::new("approval-again");
    let home = dir.home();
    fs::create_dir(dir.0.join("session")).unwrap();
    let folder = approve(&home, &dir.0.join("session")).unwrap();
    fs::rename(&folder, dir.0.join("session-away")).unwrap();
    fs::create_dir(dir.0.join("now")).unwrap();
    std::os::unix::fs::symlink(dir.0.join("now"), &folder).unwrap();
    assert_eq!(unreachable_approved(&home), std::slice::from_ref(&folder));
    assert!(reapprove(&home, &folder, "d:0:0").is_err(), "approved again though another folder is there than the one seen");
    let seen = identity(&folder).unwrap();
    reapprove(&home, &folder, &seen).unwrap();
    assert!(unreachable_approved(&home).is_empty(), "the path still counts as not reached");
    assert_eq!(approved_folders(&home), [fs::canonicalize(dir.0.join("now")).unwrap()]);
    assert!(is_approved(&home, &folder));
    assert!(reapprove(&home, &dir.0.join("session-away"), &seen).is_err(), "a path not approved is not approved by it");
}

/// Copies the files of `from` into a new folder `to`, as a restore or a copy back gives.
fn copy_folder(from: &std::path::Path, to: &std::path::Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
}

/// The marker (a): a folder put back at its path as a copy of itself (another inode, its files
/// and its marker copied, as a restore gives, or a remount that numbers its drive anew) is still
/// the folder approved, and its lists count.
#[test]
fn a_copy_of_the_approved_folder_put_back_at_its_path_is_still_the_folder_approved() {
    let dir = Scratch::new("marker-restore");
    let home = dir.home();
    fs::create_dir(dir.0.join("session")).unwrap();
    // A closed session: its list in its folder names a stem file in the holding place.
    let mut closed = dir.disk(Some([9; 12]));
    keep(&mut closed, 0, [2; 32], [0.25; 4]);
    let folder = approve(&home, &dir.0.join("session")).unwrap();
    closed.set_folder(Some(folder.clone()));
    closed.flush();
    drop(closed);
    let named = stems_files(&home)[0].file_stem().unwrap().to_string_lossy().into_owned();
    fs::rename(&folder, dir.0.join("session-before")).unwrap();
    copy_folder(&dir.0.join("session-before"), &folder);
    assert!(unreachable_approved(&home).is_empty(), "the copy put back is taken for another folder");
    assert!(is_approved(&home, &folder));
    // Its list counts, and nothing stops the removals that rely on lists. (Not through a Remove:
    // a child process another test starts holds this one's locks a moment, and a list held then
    // stays.)
    let other = dir.disk(Some([10; 12]));
    assert!(other.named_anywhere_for_test().is_some_and(|names| names.contains(&named)), "the folder's list is not counted");
}

/// The marker (b): another folder at the approved path, without the marker or with another one,
/// is not the folder approved: it is there, and counts as not reached (the page offers Approve
/// again, `StorageView::changed`).
#[test]
fn another_folder_at_the_approved_path_is_not_the_folder_approved_whatever_its_marker() {
    let dir = Scratch::new("marker-other");
    let home = dir.home();
    fs::create_dir(dir.0.join("session")).unwrap();
    let folder = approve(&home, &dir.0.join("session")).unwrap();
    fs::rename(&folder, dir.0.join("session-before")).unwrap();
    fs::create_dir(&folder).unwrap();
    assert_eq!(unreachable_approved(&home), std::slice::from_ref(&folder), "a folder without the marker");
    assert!(reachable(&folder) && !is_approved(&home, &folder));
    fs::write(folder.join(".stems-folder"), "0123456789abcdef0123456789abcdef\n").unwrap();
    assert_eq!(unreachable_approved(&home), std::slice::from_ref(&folder), "a folder with another marker");
}

/// The marker (c): a copy of an approved folder (its marker copied) approved at a second path gets
/// a marker of its own; the first approval still holds.
#[test]
fn a_copy_approved_at_a_second_path_gets_a_marker_of_its_own() {
    let dir = Scratch::new("marker-copy");
    let home = dir.home();
    fs::create_dir(dir.0.join("first")).unwrap();
    let first = approve(&home, &dir.0.join("first")).unwrap();
    let id = fs::read_to_string(first.join(".stems-folder")).unwrap();
    copy_folder(&first, &dir.0.join("second"));
    let second = approve(&home, &dir.0.join("second")).unwrap();
    assert_ne!(fs::read_to_string(second.join(".stems-folder")).unwrap(), id, "the copy keeps the first folder's marker");
    assert_eq!(fs::read_to_string(first.join(".stems-folder")).unwrap(), id);
    assert!(is_approved(&home, &first) && is_approved(&home, &second));
    assert!(unreachable_approved(&home).is_empty());
}

/// The marker (d): two instances in one process, one opened before its folder was put back as a
/// copy of itself (the marker kept, as a restore or a remount gives): the list's lock is one, so
/// the second one's Remove leaves the list the first one holds.
#[test]
fn a_folder_put_back_with_its_marker_keeps_its_list_lock() {
    let dir = Scratch::new("marker-lock");
    let home = dir.home();
    fs::create_dir(dir.0.join("session")).unwrap();
    let folder = approve(&home, &dir.0.join("session")).unwrap();
    let place = Place { home: Some(home.clone()), folder: Some(folder.clone()), identifier: Some([43; 12]) };
    let mut a = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    keep(&mut a, 0, [9; 32], [0.25; 4]);
    a.flush();
    assert!(list_path(&folder, &[43; 12]).exists());
    fs::rename(&folder, dir.0.join("session-before")).unwrap();
    copy_folder(&dir.0.join("session-before"), &folder);
    assert!(is_approved(&home, &folder), "the folder put back is not the folder approved");
    let mut b = Disk::open(&place, 48_000, Some(&dir.model()), PAGES).unwrap();
    b.remove();
    assert!(list_path(&folder, &[43; 12]).exists(), "the second instance removed the list the first one holds");
    drop(a);
}

/// The copy rule: one folder approved under two spellings (another case, on a drive that ignores
/// case: macOS keeps the case it is given in a canonical path) is one folder, not a copy: its
/// marker stays, and both approvals hold. On a drive that minds case there is nothing to test.
#[test]
fn one_folder_approved_under_two_spellings_keeps_its_marker() {
    let dir = Scratch::new("marker-case");
    let home = dir.home();
    // Two spellings that both stay canonical (a firmlink path, or a path in the case it was given):
    // the second recorded here by hand, as a link to the folder, which `approve` would resolve.
    #[cfg(unix)]
    {
        fs::create_dir(dir.0.join("Linked")).unwrap();
        let folder = approve(&home, &dir.0.join("Linked")).unwrap();
        let id = fs::read_to_string(folder.join(".stems-folder")).unwrap();
        let spelling = dir.0.join("linked-spelling");
        std::os::unix::fs::symlink(&folder, &spelling).unwrap();
        let mut lines = fs::read_to_string(home.join(".approved")).unwrap();
        lines.push_str(&format!("{}\tm:{}\n", spelling.display(), id.trim_end()));
        fs::write(home.join(".approved"), lines).unwrap();
        approve(&home, &folder).unwrap();
        assert_eq!(fs::read_to_string(folder.join(".stems-folder")).unwrap(), id, "the marker of the one folder, recorded under two spellings, was rewritten");
        assert!(unreachable_approved(&home).is_empty(), "an approval of the one folder no longer holds");
    }
    fs::create_dir(dir.0.join("CaseFolder")).unwrap();
    if !dir.0.join("casefolder").exists() {
        eprintln!("SPELLINGS the drive minds case: nothing to test");
        return;
    }
    let first = approve(&home, &dir.0.join("CaseFolder")).unwrap();
    let id = fs::read_to_string(first.join(".stems-folder")).unwrap();
    let second = approve(&home, &dir.0.join("casefolder")).unwrap();
    eprintln!("SPELLINGS {first:?} and {second:?}: {}", if first == second { "one canonical path" } else { "two canonical paths" });
    assert_eq!(fs::read_to_string(first.join(".stems-folder")).unwrap(), id, "the marker of the one folder was rewritten");
    assert!(is_approved(&home, &first) && is_approved(&home, &second), "an approval of the one folder no longer holds");
    assert!(unreachable_approved(&home).is_empty());
}

/// Remove: a hold on its list's lock for a moment (a child process between fork and exec holds
/// every lock of its parent) does not leave the list: Remove tries it again a short while, and the
/// list and its stem files go. A hold that stays (another open copy of the instance) still leaves
/// the list and the files it names.
#[test]
fn a_hold_on_the_list_for_a_moment_does_not_leave_it_at_remove() {
    let dir = Scratch::new("remove-brief-hold");
    let home = dir.home();
    let id = [44; 12];
    let mut disk = dir.disk(Some(id));
    keep(&mut disk, 0, [6; 32], [0.25; 4]);
    disk.flush();
    let list = list_path(&home, &id);
    assert!(list.exists() && stems_files(&home).len() == 1);
    let held = list_hold(&home, &list).unwrap();
    let letting_go = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        drop(held);
    });
    let done = disk.remove();
    letting_go.join().unwrap();
    assert!(!list.exists(), "a hold of a moment left the list: {:?}", (done.removed, done.left));
    assert!(stems_files(&home).is_empty(), "its stem file stays");

    let mut disk = dir.disk(Some(id));
    keep(&mut disk, 0, [6; 32], [0.25; 4]);
    disk.flush();
    let _stays = list_hold(&home, &list).unwrap();
    let done = disk.remove();
    assert!(list.exists() && done.left >= 1, "a hold that stays did not keep the list");
    assert_eq!(stems_files(&home).len(), 1, "the files the held list names went");
}
