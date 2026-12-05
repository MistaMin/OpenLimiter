//! Stems on disk, so that they outlive the plugin object that made them.
//!
//! Two kinds of file in a folder. **Stem files** are written once and never changed: the pages
//! one analysis handed on, each with the key of the audio it was made from and a checksum of its
//! samples, the four stems as 16-bit samples against a scale of their own. A stem file's name is
//! the hash of its pages' keys, so the same analysis written twice is the same file. **A list**
//! for each instance, named by the instance's identifier, says which page of which stem file
//! belongs where on the timeline. It is rewritten whole, under a temporary name, then renamed:
//! a crash leaves no half file under a real name.
//!
//! What is read from disk is never trusted further than this: a page must carry the key the list
//! names and the checksum of its own samples, and the audio thread still lets it in only where it
//! is what plays. Nothing here is the audio thread's: files are read while the module is prepared
//! and written by the worker.

use crate::{Page, PAGE, STEMS};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::SystemTime;
use std::{fs, io};

pub(crate) type Key = [u8; 32];
/// Pages that were read from disk: each one's place on the timeline and the audio it was made from.
pub(crate) type Restored = Vec<(usize, Box<[[f32; 2]]>)>;

const STEMS_MARK: &[u8; 4] = b"OLST";
const LIST_MARK: &[u8; 4] = b"OLSL";
const VERSION: u32 = 1;
/// The samples of one page.
const SAMPLES: usize = STEMS * 2 * PAGE;
/// One page in a stem file: its key, the checksum of what follows, a scale for each stem, the samples.
const SLOT: usize = 32 + 8 + STEMS * 4 + SAMPLES * 2;
/// One entry of a list: the page's place on the timeline, its key, its stem file and its slot there.
const ENTRY: usize = 4 + 32 + 32 + 4;
/// What the holding place may hold. Past it, the files unused for the longest time go first.
pub const HOLDING_PLACE_LIMIT: u64 = 4 << 30;

/// Where an instance keeps its stems, and who it is. The host of this module says it before
/// `prepare`; later the session will carry `folder` and `identifier`. With no `home` nothing is
/// kept on disk at all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// The holding place: a folder on this computer that is always there (`holding_place`).
    /// Everything is kept here until the session has a folder of its own.
    pub home: Option<PathBuf>,
    /// The session's folder, once the user has chosen one.
    pub folder: Option<PathBuf>,
    /// The instance's identifier. Without one, a new object takes the list that was used last
    /// in `home`: its stems are let in only where they are what plays.
    pub identifier: Option<[u8; 12]>,
}

/// The holding place for this user: the system's cache folder.
pub fn holding_place() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Caches/OpenLimiter/stems"))
    } else if cfg!(windows) {
        var("LOCALAPPDATA").map(|data| data.join("OpenLimiter").join("stems"))
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|home| home.join(".cache"))).map(|cache| cache.join("openlimiter/stems"))
    }
}

pub(crate) fn hash(parts: &[&[u8]]) -> Key {
    let mut hasher = Sha256::new();
    parts.iter().for_each(|part| hasher.update(part));
    hasher.finalize().into()
}

/// A checksum of a page as it is in its file: against a file that was cut short or changed on
/// disk, which is all it is for (a page's key and a file's name are SHA-256). Eight bytes at a
/// time, because reading a song's stems back must not take as long as hashing them does: half
/// a second for four minutes, against a twentieth with this.
fn checksum(bytes: &[u8]) -> [u8; 8] {
    let mut sum = bytes.len() as u64;
    for word in bytes.chunks(8) {
        let mut whole = [0u8; 8];
        whole[..word.len()].copy_from_slice(word);
        sum = (sum ^ u64::from_le_bytes(whole)).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
    }
    sum.to_le_bytes()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What tells one model from another without reading all of it: its length and its two ends.
pub(crate) fn model_tag(path: &Path) -> Option<Key> {
    use io::{Read, Seek};
    const END: u64 = 64 << 10;
    let mut file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut ends = vec![0u8; len.min(END) as usize];
    file.read_exact(&mut ends).ok()?;
    let mut tail = vec![0u8; len.min(END) as usize];
    file.seek(io::SeekFrom::End(-(tail.len() as i64))).ok()?;
    file.read_exact(&mut tail).ok()?;
    Some(hash(&[&len.to_le_bytes(), &ends, &tail]))
}

/// The key of a page: the audio it is made from, sample for sample, at this rate, by this model.
pub(crate) fn page_key(audio: &[[f32; 2]], rate: u32, model: &Key) -> Key {
    let mut bytes = Vec::with_capacity(audio.len() * 8);
    audio.iter().flatten().for_each(|sample| bytes.extend_from_slice(&sample.to_le_bytes()));
    hash(&[&bytes, &rate.to_le_bytes(), model])
}

/// A page as it is kept: each stem as 16-bit samples against that stem's largest sample in the
/// page, so that a quiet stem beside a loud one keeps all sixteen bits and a sample over full
/// scale is not clipped. `page` is made what the file gives back: the object that analysed and
/// every object after it then play the very same stems.
pub(crate) fn pack(page: &mut Page) -> Vec<u8> {
    let mut out = Vec::with_capacity(STEMS * 4 + SAMPLES * 2);
    for stem in page.chunks(2 * PAGE) {
        let peak = stem.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        out.extend_from_slice(&(if peak > 0.0 && peak.is_finite() { peak } else { 1.0 }).to_le_bytes());
    }
    for (index, stem) in page.chunks_mut(2 * PAGE).enumerate() {
        let scale = f32::from_le_bytes([out[index * 4], out[index * 4 + 1], out[index * 4 + 2], out[index * 4 + 3]]);
        let step = scale / 32767.0;
        for sample in stem {
            let kept = (*sample / step).round().clamp(-32767.0, 32767.0) as i16;
            out.extend_from_slice(&kept.to_le_bytes());
            *sample = f32::from(kept) * step;
        }
    }
    out
}

fn unpack(bytes: &[u8]) -> Option<Page> {
    let (scales, samples) = bytes.split_at_checked(STEMS * 4)?;
    if samples.len() != SAMPLES * 2 {
        return None;
    }
    let mut page = Vec::with_capacity(SAMPLES);
    for (scale, stem) in scales.chunks(4).zip(samples.chunks(2 * PAGE * 2)) {
        let scale = f32::from_le_bytes([scale[0], scale[1], scale[2], scale[3]]);
        // A scale that is not a number would be one in the audio.
        if !scale.is_finite() {
            return None;
        }
        let step = scale / 32767.0;
        page.extend(stem.chunks(2).map(|pair| f32::from(i16::from_le_bytes([pair[0], pair[1]])) * step));
    }
    Page::try_from(page.into_boxed_slice()).ok()
}

/// The sum of a page's stems: the audio it was made from, to about 90 dB, which is what the
/// worker needs to tell later whether the same audio plays.
pub(crate) fn mixture(page: &Page) -> Box<[[f32; 2]]> {
    let mut audio = vec![[0.0f32; 2]; PAGE].into_boxed_slice();
    for stem in page.chunks(2 * PAGE) {
        for (frame, (left, right)) in audio.iter_mut().zip(stem[..PAGE].iter().zip(&stem[PAGE..])) {
            (frame[0], frame[1]) = (frame[0] + left, frame[1] + right);
        }
    }
    audio
}

/// Writes `bytes` as `name` in `dir`: under a name of its own first, then renamed.
fn put(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    fs::create_dir_all(dir)?;
    let temporary = dir.join(format!("{name}.{}-{}.part", std::process::id(), COUNT.fetch_add(1, Relaxed)));
    let done = fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, dir.join(name)));
    if done.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    done
}

/// One page of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) key: Key,
    pub(crate) file: Key,
    pub(crate) slot: u32,
}

/// Writes the pages of one analysis as a stem file and returns its name. The pages are made what
/// the file holds (`pack`) whether the file could be written or not.
pub(crate) fn write_stems(dir: &Path, pages: &mut [(Key, Page)]) -> (Key, io::Result<()>) {
    let name = hash(&pages.iter().map(|(key, _)| &key[..]).collect::<Vec<_>>());
    let mut bytes = Vec::with_capacity(12 + pages.len() * SLOT);
    bytes.extend_from_slice(STEMS_MARK);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&(pages.len() as u32).to_le_bytes());
    for (key, page) in pages.iter_mut() {
        let body = pack(page);
        bytes.extend_from_slice(key);
        bytes.extend_from_slice(&checksum(&body));
        bytes.extend_from_slice(&body);
    }
    (name, put(dir, &format!("{}.stems", hex(&name)), &bytes))
}

/// The pages of the stem file `file` that `wanted` names (slot, key), in that order; `None` for
/// one that is not there or is not the page the key names. A file that is damaged (cut short,
/// or a page that fails its checksum) gives nothing at all and is removed: its pages count as
/// not analysed, and none of them is left in use without a file behind it.
pub(crate) fn read_stems(dir: &Path, file: &Key, wanted: &[(u32, Key)]) -> Vec<Option<Page>> {
    let path = dir.join(format!("{}.stems", hex(file)));
    let Ok(bytes) = fs::read(&path) else { return wanted.iter().map(|_| None).collect() };
    let count = bytes.get(8..12).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let whole = bytes.len() == 12 + count * SLOT && &bytes[..4] == STEMS_MARK && bytes[4..8] == VERSION.to_le_bytes();
    let mut damaged = !whole;
    let pages: Vec<Option<Page>> = wanted
        .iter()
        .map(|(slot, key)| {
            let slot = bytes.get(12..)?.chunks(SLOT).nth(*slot as usize).filter(|slot| whole && slot.len() == SLOT)?;
            let (named, rest) = slot.split_at(32);
            let (sum, body) = rest.split_at(8);
            if named != key {
                return None;
            }
            let page = (sum == checksum(body)).then(|| unpack(body)).flatten();
            damaged |= page.is_none();
            page
        })
        .collect();
    if damaged {
        let _ = fs::remove_file(&path);
        return wanted.iter().map(|_| None).collect();
    } else {
        // Used now: the last to go when the holding place is over its limit.
        let _ = fs::File::options().write(true).open(&path).and_then(|file| file.set_modified(SystemTime::now()));
    }
    pages
}

/// A list as it is on disk: the rate and the model its stems belong to, and its pages by their
/// place on the timeline.
pub(crate) struct List {
    pub(crate) rate: u32,
    pub(crate) model: Key,
    pub(crate) entries: BTreeMap<usize, Entry>,
}

pub(crate) fn list_path(dir: &Path, identifier: &[u8; 12]) -> PathBuf {
    dir.join(format!("{}.list", hex(identifier)))
}

pub(crate) fn write_list(dir: &Path, identifier: &[u8; 12], list: &List) -> io::Result<()> {
    let mut bytes = Vec::with_capacity(48 + list.entries.len() * ENTRY + 32);
    bytes.extend_from_slice(LIST_MARK);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&list.rate.to_le_bytes());
    bytes.extend_from_slice(&list.model);
    bytes.extend_from_slice(&(list.entries.len() as u32).to_le_bytes());
    for (index, entry) in &list.entries {
        bytes.extend_from_slice(&(*index as u32).to_le_bytes());
        bytes.extend_from_slice(&entry.key);
        bytes.extend_from_slice(&entry.file);
        bytes.extend_from_slice(&entry.slot.to_le_bytes());
    }
    let checksum = hash(&[&bytes]);
    bytes.extend_from_slice(&checksum);
    put(dir, &format!("{}.list", hex(identifier)), &bytes)?;
    remember(dir, list_path(dir, identifier));
    Ok(())
}

pub(crate) fn read_list(path: &Path) -> Option<List> {
    let bytes = fs::read(path).ok()?;
    let (body, checksum) = bytes.split_at_checked(bytes.len().checked_sub(32)?)?;
    let word = |at: usize| body.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if body.get(..4)? != LIST_MARK || word(4)? != VERSION || checksum != hash(&[body]) {
        return None;
    }
    let (rate, model, count) = (word(8)?, Key::try_from(body.get(12..44)?).ok()?, word(44)? as usize);
    let entries = body.get(48..)?.chunks(ENTRY).take(count).filter(|entry| entry.len() == ENTRY).map(|entry| {
        let index = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]) as usize;
        let slot = u32::from_le_bytes([entry[68], entry[69], entry[70], entry[71]]);
        (index, Entry { key: Key::try_from(&entry[4..36]).unwrap_or([0; 32]), file: Key::try_from(&entry[36..68]).unwrap_or([0; 32]), slot })
    });
    Some(List { rate, model, entries: entries.collect() })
}

/// The list that was used last in each holding place, in this process: what a new object without
/// an identifier takes (the object a host builds in place of another for a render).
static LAST: Mutex<Vec<(PathBuf, PathBuf)>> = Mutex::new(Vec::new());

fn remember(home: &Path, list: PathBuf) {
    if let Ok(mut last) = LAST.lock() {
        last.retain(|(place, _)| place != home);
        last.push((home.to_path_buf(), list));
    }
}

/// The files of `dir` that end in `ending`, the newest first.
fn newest(dir: &Path, ending: &str) -> Vec<(SystemTime, u64, PathBuf)> {
    let Ok(read) = fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = read
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(ending))
        .filter_map(|entry| entry.metadata().ok().and_then(|data| Some((data.modified().ok()?, data.len(), entry.path()))))
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.0));
    files
}

/// Keeps the holding place to `limit` bytes: the files unused for the longest time go first.
/// A file that went costs an analysis later, nothing else.
pub(crate) fn sweep(home: &Path, limit: u64) {
    let mut files = newest(home, "");
    let mut total: u64 = files.iter().map(|file| file.1).sum();
    while total > limit {
        let Some((_, len, path)) = files.pop() else { break };
        let _ = fs::remove_file(path);
        total -= len;
    }
}

/// An instance's stems on disk: where they are, which list is its own, and what the list says.
pub(crate) struct Disk {
    home: PathBuf,
    folder: Option<PathBuf>,
    pub(crate) identifier: [u8; 12],
    pub(crate) list: List,
    /// The list is not what is on disk under this instance's name.
    dirty: bool,
    /// The pages it started with are another list's, taken without an identifier: whether they
    /// are this instance's audio is not known until some of it has played.
    pub(crate) taken: bool,
    /// Pages of other lists in these folders, by key: for a page that is found by its content.
    others: Option<HashMap<Key, Entry>>,
}

impl Disk {
    /// Opens the instance's place for stems at `rate` made by the model at `model`, and puts
    /// the pages its list names into `pages`. Returns, for each page it put there, its place on
    /// the timeline and the audio it was made from. Reads files: for `prepare`, not for audio.
    pub(crate) fn open(place: &Place, rate: u32, model: Option<&Path>, pages: &mut [Option<Page>]) -> (Option<Self>, Restored) {
        let (Some(home), Some(model)) = (place.home.clone(), model.and_then(model_tag)) else { return (None, Vec::new()) };
        let folder = place.folder.clone().filter(|folder| folder.is_dir());
        // Its own list, in the session's folder or the holding place. Without an identifier: the
        // list used last here in this process, or else the newest there is.
        let own = place.identifier.and_then(|identifier| folder.iter().chain([&home]).map(|dir| list_path(dir, &identifier)).find(|path| path.is_file()));
        let last = || LAST.lock().ok().and_then(|last| last.iter().find(|(place, _)| *place == home).map(|(_, list)| list.clone()));
        let path = match place.identifier {
            Some(_) => own,
            None => last().or_else(|| newest(&home, ".list").into_iter().next().map(|file| file.2)),
        };
        let found = path.as_deref().and_then(read_list).filter(|list| list.rate == rate && list.model == model);
        let mut disk = Self {
            home,
            folder,
            identifier: place.identifier.unwrap_or_else(new_identifier),
            list: List { rate, model, entries: BTreeMap::new() },
            dirty: false,
            taken: false,
            others: None,
        };
        let Some(found) = found else { return (Some(disk), Vec::new()) };
        if let Some(path) = path {
            remember(&disk.home, path);
        }
        // File by file: each is read once.
        let mut by_file: BTreeMap<Key, Vec<(usize, Entry)>> = BTreeMap::new();
        for (index, entry) in found.entries {
            by_file.entry(entry.file).or_default().push((index, entry));
        }
        let mut restored = Vec::new();
        for (file, wanted) in by_file {
            let slots: Vec<(u32, Key)> = wanted.iter().map(|(_, entry)| (entry.slot, entry.key)).collect();
            let Some(read) = disk.dirs().map(|dir| read_stems(dir, &file, &slots)).find(|read| read.iter().any(Option::is_some)) else { continue };
            for ((index, entry), page) in wanted.into_iter().zip(read) {
                if let (Some(page), Some(slot)) = (page, pages.get_mut(index)) {
                    restored.push((index, mixture(&page)));
                    *slot = Some(page);
                    disk.list.entries.insert(index, entry);
                }
            }
        }
        // A list of another instance was taken as it is: this one's own is written when it differs.
        disk.taken = place.identifier.is_none() && !restored.is_empty();
        (Some(disk), restored)
    }

    /// Where files are looked for: the session's folder first, then the holding place.
    fn dirs(&self) -> impl Iterator<Item = &Path> {
        self.folder.as_deref().into_iter().chain([self.home.as_path()])
    }

    /// Keeps the pages of one analysis, each with its place on the timeline and its key. They are
    /// made what the file holds, written or not.
    pub(crate) fn keep(&mut self, pages: &mut [(Key, Page)], places: &[usize]) {
        let dir = self.folder.clone().unwrap_or_else(|| self.home.clone());
        let (file, mut written) = write_stems(&dir, pages);
        // The session's folder cannot be written (read-only, a drive gone): the holding place can.
        if written.is_err() && self.folder.is_some() {
            written = write_stems(&self.home, pages).1;
        }
        if written.is_ok() {
            for (slot, ((key, _), index)) in pages.iter().zip(places).enumerate() {
                self.list.entries.insert(*index, Entry { key: *key, file, slot: slot as u32 });
            }
            self.dirty = true;
        }
    }

    /// The page at `index` is no longer this instance's.
    pub(crate) fn forget(&mut self, index: usize) {
        self.dirty |= self.list.entries.remove(&index).is_some();
    }

    /// Writes the list if it changed. The worker calls it between its other work.
    pub(crate) fn flush(&mut self) {
        if self.dirty {
            let dir = self.folder.clone().unwrap_or_else(|| self.home.clone());
            let written = write_list(&dir, &self.identifier, &self.list).or_else(|_| write_list(&self.home, &self.identifier, &self.list));
            self.dirty = written.is_err();
        }
    }

    /// A page of another list in these folders that was made from the very same audio.
    pub(crate) fn by_content(&mut self, key: &Key) -> Option<Page> {
        if self.others.is_none() {
            let own = list_path(&self.home, &self.identifier).file_name().map(|name| name.to_os_string());
            let lists = self.dirs().flat_map(|dir| newest(dir, ".list")).filter(|file| file.2.file_name().map(|name| name.to_os_string()) != own);
            let (rate, model) = (self.list.rate, self.list.model);
            let entries = lists.filter_map(|file| read_list(&file.2)).filter(|list| list.rate == rate && list.model == model).flat_map(|list| list.entries.into_values());
            self.others = Some(entries.map(|entry| (entry.key, entry)).collect());
        }
        let entry = *self.others.as_ref()?.get(key)?;
        let page = self.dirs().find_map(|dir| read_stems(dir, &entry.file, &[(entry.slot, entry.key)]).pop().flatten())?;
        Some(page)
    }

    /// Notes that the page at `index` is `entry` of a stem file that is already there.
    pub(crate) fn adopt(&mut self, index: usize, key: &Key) {
        if let Some(entry) = self.others.as_ref().and_then(|others| others.get(key)) {
            self.list.entries.insert(index, *entry);
            self.dirty = true;
        }
    }

    /// Keeps the holding place to its limit.
    pub(crate) fn sweep(&self) {
        sweep(&self.home, HOLDING_PLACE_LIMIT);
    }
}

/// An identifier for a new instance: nothing about it matters but that no other has it.
fn new_identifier() -> [u8; 12] {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let unique = hash(&[&now.to_le_bytes(), &std::process::id().to_le_bytes(), &COUNT.fetch_add(1, Relaxed).to_le_bytes()]);
    let mut identifier = [0; 12];
    identifier.copy_from_slice(&unique[..12]);
    identifier
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("stem-master-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn page(seed: u32) -> Page {
        let mut state = seed.wrapping_mul(2_654_435_761).max(1);
        let samples: Vec<f32> = (0..SAMPLES)
            .map(|i| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                // Each stem at a level of its own, one of them over full scale.
                (state as f32 / u32::MAX as f32 - 0.5) * [3.0, 0.5, 0.01, 0.2][i / (2 * PAGE)]
            })
            .collect();
        Page::try_from(samples.into_boxed_slice()).unwrap()
    }

    /// A page comes back from its file as it was kept, each stem to 16 bits of its own level,
    /// and the page that was written is made the same.
    #[test]
    fn a_page_comes_back_as_it_was_kept() {
        let dir = scratch("page");
        let original = page(1);
        let mut pages = [([7; 32], original.clone()), ([8; 32], page(2))];
        let (file, written) = write_stems(&dir, &mut pages);
        written.unwrap();
        let read = read_stems(&dir, &file, &[(1, [8; 32]), (0, [7; 32]), (0, [9; 32]), (2, [7; 32])]);
        assert_eq!(read.iter().map(Option::is_some).collect::<Vec<_>>(), [true, true, false, false], "the wrong key and a slot that is not there give nothing");
        assert!(read[1].as_ref().unwrap()[..] == pages[0].1[..], "what is read is what the kept page was made");
        for (stem, (kept, was)) in pages[0].1.chunks(2 * PAGE).zip(original.chunks(2 * PAGE)).enumerate() {
            let peak = was.iter().fold(0.0f32, |peak, v| peak.max(v.abs()));
            let worst = kept.iter().zip(was).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
            // Half a step of sixteen bits of this stem's own peak, and what f32 adds to that.
            assert!(worst <= peak / 65_534.0 * 1.01, "stem {stem}: {worst} off at a peak of {peak}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// A stem file that was cut short or changed gives nothing, and is removed.
    #[test]
    fn a_damaged_stem_file_gives_nothing_and_goes() {
        let dir = scratch("damaged");
        let mut pages = [([1; 32], page(3))];
        let (file, written) = write_stems(&dir, &mut pages);
        written.unwrap();
        let path = dir.join(format!("{}.stems", hex(&file)));
        let mut bytes = fs::read(&path).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        fs::write(&path, &bytes).unwrap();
        assert!(read_stems(&dir, &file, &[(0, [1; 32])])[0].is_none());
        assert!(!path.exists(), "the damaged file is gone");
        let _ = fs::remove_dir_all(&dir);
    }

    /// A list comes back as it was written; one that was changed is no list.
    #[test]
    fn a_list_comes_back_and_a_changed_one_does_not() {
        let dir = scratch("list");
        let entries = [(3usize, Entry { key: [1; 32], file: [2; 32], slot: 4 }), (70_000, Entry { key: [5; 32], file: [6; 32], slot: 0 })];
        let list = List { rate: 48_000, model: [9; 32], entries: entries.into_iter().collect() };
        write_list(&dir, &[4; 12], &list).unwrap();
        let path = list_path(&dir, &[4; 12]);
        let read = read_list(&path).unwrap();
        assert_eq!((read.rate, read.model, read.entries), (48_000, [9; 32], list.entries));
        let mut bytes = fs::read(&path).unwrap();
        bytes[50] ^= 1;
        fs::write(&path, &bytes).unwrap();
        assert!(read_list(&path).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    /// Over its limit the holding place loses the files unused for the longest time, and only those.
    #[test]
    fn the_holding_place_keeps_to_its_limit() {
        let dir = scratch("limit");
        fs::create_dir_all(&dir).unwrap();
        for (name, age) in [("old.stems", 300), ("middle.stems", 200), ("new.stems", 100), ("own.list", 50)] {
            fs::write(dir.join(name), vec![0u8; 1000]).unwrap();
            let then = SystemTime::now() - std::time::Duration::from_secs(age);
            fs::File::options().write(true).open(dir.join(name)).unwrap().set_modified(then).unwrap();
        }
        sweep(&dir, 2500);
        let left: Vec<bool> = ["old.stems", "middle.stems", "new.stems", "own.list"].iter().map(|name| dir.join(name).exists()).collect();
        assert_eq!(left, [false, false, true, true]);
        let _ = fs::remove_dir_all(&dir);
    }
}
