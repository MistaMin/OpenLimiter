//! Stems on disk, so that they outlive the plugin object that made them.
//!
//! Two kinds of file in a folder. **Stem files** are written once and never changed: the pages
//! one analysis handed on, each with the key of the audio it was made from, a checksum, that
//! audio itself, and three of the four stems as 16-bit samples against a scale of their own (the
//! fourth, "other", is the audio less the three, here and wherever the page is read). **A list**
//! for each instance, named by the instance's identifier, says which page of which stem file
//! belongs where on the timeline, with the checksum of the page it means.
//!
//! Three rules hold here, because a session's folder sits in a user's project.
//!
//! 1. **Only the store's files are evicted.** A stem file with the store's name, header and
//!    exact length is its own even if the body is damaged. Lists must pass their format checks.
//!    The store also counts its temporary files and may remove abandoned ones after an hour.
//!    Open instances protect the files they hold across processes. Eviction only visits the
//!    holding place. Old formats and other files are left alone.
//! 2. **Nothing read from disk is used before it is checked.** Files are opened without waiting
//!    on pipes, checked on their opened handles and read in bounded pieces. Counts and lengths agree to
//!    the byte; every scale, every sample code, every decoded sample and the audio a page names
//!    must be a finite number; and the stems belong to a model by a hash of the whole of it.
//! 3. **Stems from disk are never heard over audio they were not made from.** A page comes with
//!    the audio it was made from (`Lent`), and the audio thread lets its stems in, sample by
//!    sample, after 64 consecutive equal samples, until the worker has seen the page's audio
//!    captured and has judged it against the same tolerance as its own pages. That judgment is
//!    approximate. A tool can ring out after the gate closes.
//!
//! None of this is the audio thread's work: files are read while the module is prepared, within
//! a budget, and by the worker; they are written by the worker.

use crate::{Page, OTHER, PAGE, STEMS};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, io};

pub(crate) type Key = [u8; 32];
/// The audio a page was made from.
pub(crate) type Mix = Box<[[f32; 2]; PAGE]>;

const STEMS_MARK: &[u8; 4] = b"OLST";
const LIST_MARK: &[u8; 4] = b"OLSL";
const VERSION: u32 = 2;
/// The most pages a stem file holds: what one analysis hands on at the most.
pub(crate) const FILE_PAGES: usize = 512;
/// The stems that are kept as samples. The last one, "other", is the audio less these.
const KEPT: usize = STEMS - 1;
const _: () = assert!(OTHER == KEPT, "the stem that is not kept is the last one");
/// A page in a stem file after its key and checksum: the audio, a scale for each kept stem, the samples.
const BODY: usize = PAGE * 2 * 4 + KEPT * 4 + KEPT * 2 * PAGE * 2;
const SLOT: usize = 32 + 8 + BODY;
const STEMS_HEAD: usize = 12;
/// A list: mark, version, rate, model, count; then the entries; then the hash of all before.
const LIST_HEAD: usize = 48;
/// An entry: the page's place on the timeline, its key, its stem file, its slot there, its checksum.
const ENTRY: usize = 4 + 32 + 32 + 4 + 8;
/// What the holding place may hold of the store's own files. Past it, those unused for the
/// longest time go first.
pub const HOLDING_PLACE_LIMIT: u64 = 4 << 30;
/// A file that was used this recently stays, whatever the limit says: another instance or
/// another host may be about to open it.
/// How many times the clearing of a move's old place is tried while its list's lock is held.
const LEAVE_TRIES: u32 = 30;

/// How many times Remove tries this instance's list while its lock is held, and the pause between
/// tries: half a second in all, for each of its two places at most.
const REMOVE_LIST_TRIES: u32 = 20;
const REMOVE_LIST_PAUSE: Duration = Duration::from_millis(25);

/// Copies still held after their tries (`Stranded`): at most this many are kept, the oldest going
/// first (left for Clean up). Each pass tries at most `STRAND_BUCKETS` buckets and reads at most
/// `STRAND_READS` stem files whole, once a minute while the worker idles.
const STRANDED_MOST: usize = 4096;
const STRAND_BUCKETS: usize = 32;
const STRAND_READS: usize = 8;
const STRAND_EVERY: Duration = Duration::from_secs(60);
/// The `.leaving` file is read up to this size: past it, the oldest copies waiting are not kept
/// in it (they are left for Clean up), so that the file can always be read back.
const LEAVING_MOST: usize = 1 << 20;

/// A copy of this instance's that a clearing or a take-back left because another open instance
/// held its bucket through every try: it goes once the bucket is free, no list names it, `guard`
/// holds it whole, and this instance's list beside it is still `was` (else it is dropped: the
/// place was worked on since, and what is left there is Clean up's).
#[derive(Clone)]
struct Stranded {
    /// The new place (a clearing's), or the place the move copied from (a take-back's).
    guard: PathBuf,
    was: Option<Key>,
    /// A take-back's: only the lists beside it count, but this instance's own (`take_back`). A
    /// clearing's: every place's lists count, but the guard's (`clear_places`).
    back: bool,
    /// Order of arrival: the oldest goes first past `STRANDED_MOST`.
    seq: u64,
}
const FRESH: Duration = Duration::from_secs(60);
const ABANDONED: Duration = Duration::from_secs(3600);
/// What `prepare` may spend on reading stems: so many bytes of stem files, and so long. What is
/// left arrives from the worker.
pub(crate) const PREPARE_BYTES: u64 = 96 << 20;
pub(crate) const PREPARE_TIME: Duration = Duration::from_millis(150);
/// A model of at most this many bytes is hashed where it is asked for; a larger one by the worker.
const SMALL_MODEL: u64 = 16 << 20;
/// No stem has a peak like this: sixteen bits against it would not be audio.
const MOST_SCALE: f32 = 1024.0;

/// Where an instance keeps its stems, and who it is. The host of this module says it before
/// `prepare`; later the session carries `folder` and `identifier` (the session's data without
/// ARA, the ARA document and audio source with it: the module does not know which). With no
/// `home` nothing is kept on disk at all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// The holding place: a folder on this computer that is always there (`holding_place`).
    /// Everything is kept here until the session has a folder of its own.
    pub home: Option<PathBuf>,
    /// The session's folder, once the user has chosen one.
    pub folder: Option<PathBuf>,
    /// The instance's identifier, from its session. Without one an object has no list: it finds
    /// stems by their content only, never through another instance's list.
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
pub(crate) fn checksum(bytes: &[u8]) -> [u8; 8] {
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

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Open straight to the handle that will be read. On Unix a FIFO must never hold the open.
fn cache_options() -> fs::OpenOptions {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // O_NONBLOCK on the supported Unix platforms (Linux and macOS).
        let nonblock = if cfg!(target_os = "linux") { 0o4000 } else { 0x0004 };
        options.custom_flags(nonblock);
    }
    options
}

fn ordinary(path: &Path, most: u64) -> Option<(fs::File, fs::Metadata)> {
    let file = cache_options().read(true).open(path).ok()?;
    let data = file.metadata().ok()?;
    (data.is_file() && data.len() <= most).then_some((file, data))
}

/// The whole of an ordinary file of at most `most` bytes, and not a byte more should it grow.
fn read_whole(path: &Path, most: u64) -> Option<Vec<u8>> {
    let (file, data) = ordinary(path, most)?;
    let mut bytes = Vec::with_capacity(data.len() as usize);
    file.take(most + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= most).then_some(bytes)
}

/// A file of the store's own, as `ordinary`, but never through a symbolic link at its name: one
/// there is not opened (`O_NOFOLLOW` on Unix, a look at the entry first everywhere).
fn own_file(path: &Path, most: u64) -> Option<(fs::File, fs::Metadata)> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut options = cache_options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // O_NONBLOCK and O_NOFOLLOW, on Linux and on macOS.
        let flags = if cfg!(target_os = "linux") { 0o4000 | 0o400000 } else { 0x0004 | 0x0100 };
        options.custom_flags(flags);
    }
    let file = options.read(true).open(path).ok()?;
    let data = file.metadata().ok()?;
    (data.is_file() && data.len() <= most).then_some((file, data))
}

/// The whole of a file of the store's own of at most `most` bytes (`own_file`).
fn read_own(path: &Path, most: u64) -> Option<Vec<u8>> {
    let (file, data) = own_file(path, most)?;
    let mut bytes = Vec::with_capacity(data.len() as usize);
    file.take(most + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= most).then_some(bytes)
}

/// The hash of a whole ordinary file, in pieces.
fn hash_file(path: &Path, hasher: &mut Sha256) -> Option<()> {
    let (mut file, _) = ordinary(path, u64::MAX)?;
    let mut piece = vec![0u8; 1 << 16];
    loop {
        match file.read(&mut piece).ok()? {
            0 => return Some(()),
            n => hasher.update(&piece[..n]),
        }
    }
}

/// The files a model is: its graph, and every file beside the graph that the graph names (a
/// graph with external weights holds their file's name). With each its length and when it was
/// last changed, which is what a remembered identity is good for.
fn model_files(path: &Path) -> Option<Vec<(PathBuf, u64, SystemTime)>> {
    let stamp = |path: &Path| ordinary(path, u64::MAX).and_then(|(_, data)| Some((path.to_path_buf(), data.len(), data.modified().ok()?)));
    let mut files = vec![stamp(path)?];
    // The graph is read to look for names only when it is small enough to be one with weights
    // beside it; one that holds its own weights names no other file.
    if let (Some(graph), Some(dir)) = (read_whole(path, SMALL_MODEL), path.parent()) {
        let mut beside: Vec<PathBuf> = fs::read_dir(dir).map(|read| read.flatten().map(|entry| entry.path()).collect()).unwrap_or_default();
        beside.sort();
        for other in beside.iter().filter(|other| other.as_path() != path) {
            let named = other.file_name().and_then(|name| name.to_str()).filter(|name| name.len() >= 4).is_some_and(|name| graph.windows(name.len()).any(|window| window == name.as_bytes()));
            if named {
                files.extend(stamp(other));
            }
        }
    }
    Some(files)
}

/// The identities that were worked out in this process, by the files they were worked out from.
type Remembered = Vec<(Vec<(PathBuf, u64, SystemTime)>, Key)>;
static IDENTITIES: Mutex<Remembered> = Mutex::new(Vec::new());

/// What tells one model from another: the SHA-256 of the whole of its graph and of every file of
/// weights the graph names. `wait` false gives it only when it is remembered or the model is
/// small: hashing a large model is the worker's work, not `prepare`'s.
pub(crate) fn model_identity(path: &Path, wait: bool) -> Option<Key> {
    let files = model_files(path)?;
    if let Some(known) = IDENTITIES.lock().ok().and_then(|known| known.iter().find(|(of, _)| *of == files).map(|(_, key)| *key)) {
        return Some(known);
    }
    if !wait && files.iter().map(|file| file.1).sum::<u64>() > SMALL_MODEL {
        return None;
    }
    let mut hasher = Sha256::new();
    for (file, _, _) in &files {
        hasher.update(file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default().as_bytes());
        hash_file(file, &mut hasher)?;
    }
    let key: Key = hasher.finalize().into();
    if let Ok(mut known) = IDENTITIES.lock() {
        known.retain(|(of, _)| of.first().map(|file| &file.0) != files.first().map(|file| &file.0));
        known.push((files, key));
    }
    Some(key)
}

/// The key of a page: the audio it is made from, sample for sample, at this rate, by this model.
pub(crate) fn page_key(audio: &[[f32; 2]], rate: u32, model: &Key) -> Key {
    let mut bytes = Vec::with_capacity(audio.len() * 8);
    audio.iter().flatten().for_each(|sample| bytes.extend_from_slice(&sample.to_le_bytes()));
    hash(&[&bytes, &rate.to_le_bytes(), model])
}

/// The stem that is not kept: the audio less the kept ones, added up as the audio thread adds
/// them. One place, so that a page is the same wherever it is made.
fn finish(page: &mut Page, mix: &[[f32; 2]]) -> bool {
    let (kept, other) = page.split_at_mut(KEPT * 2 * PAGE);
    for (channel, rest) in other.chunks_mut(PAGE).enumerate() {
        for (i, sample) in rest.iter_mut().enumerate() {
            let sum = (0..KEPT).fold(0.0f32, |sum, stem| sum + kept[(stem * 2 + channel) * PAGE + i]);
            *sample = mix[i][channel] - sum;
        }
    }
    page.iter().all(|sample| sample.is_finite())
}

/// A page as it is kept: the audio it was made from, and each kept stem as 16-bit samples
/// against that stem's largest sample in the page, so that a quiet stem beside a loud one keeps
/// all sixteen bits and a sample over full scale is not clipped. `page` is made what the file
/// gives back: the object that analysed and every object after it play the very same stems.
/// `None` when the page or its audio is not all finite numbers: such a page is not kept.
pub(crate) fn pack(page: &mut Page, mix: &[[f32; 2]]) -> Option<Vec<u8>> {
    if mix.len() != PAGE || !mix.iter().flatten().chain(page.iter()).all(|sample| sample.is_finite()) {
        return None;
    }
    let mut out = Vec::with_capacity(BODY);
    mix.iter().flatten().for_each(|sample| out.extend_from_slice(&sample.to_le_bytes()));
    let scales: Vec<f32> = page.chunks(2 * PAGE).take(KEPT).map(|stem| stem.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs())).clamp(f32::MIN_POSITIVE, MOST_SCALE)).collect();
    scales.iter().for_each(|scale| out.extend_from_slice(&scale.to_le_bytes()));
    for (stem, scale) in page.chunks_mut(2 * PAGE).take(KEPT).zip(&scales) {
        let step = scale / 32767.0;
        for sample in stem {
            let kept = (*sample / step).round().clamp(-32767.0, 32767.0) as i16;
            out.extend_from_slice(&kept.to_le_bytes());
            *sample = f32::from(kept) * step;
        }
    }
    finish(page, mix).then_some(out)
}

/// The page and the audio it was made from, out of a slot's body; `None` unless every part of
/// it is what `pack` writes: a finite audio, scales a stem can have, no sample code the writer
/// never uses, and four finite stems at the end.
fn unpack(body: &[u8]) -> Option<(Page, Mix)> {
    if body.len() != BODY {
        return None;
    }
    let (audio, rest) = body.split_at(PAGE * 2 * 4);
    let (scales, samples) = rest.split_at(KEPT * 4);
    let mix: Vec<[f32; 2]> = audio.chunks(8).map(|frame| [f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]), f32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]])]).collect();
    if !mix.iter().flatten().all(|sample| sample.is_finite()) {
        return None;
    }
    let mut page = Vec::with_capacity(STEMS * 2 * PAGE);
    for (scale, stem) in scales.chunks(4).zip(samples.chunks(2 * PAGE * 2)) {
        let scale = f32::from_le_bytes([scale[0], scale[1], scale[2], scale[3]]);
        if !(f32::MIN_POSITIVE..=MOST_SCALE).contains(&scale) {
            return None;
        }
        let step = scale / 32767.0;
        for pair in stem.chunks(2) {
            let code = i16::from_le_bytes([pair[0], pair[1]]);
            if code == i16::MIN {
                return None;
            }
            page.push(f32::from(code) * step);
        }
    }
    page.resize(STEMS * 2 * PAGE, 0.0);
    let mut page = Page::try_from(page.into_boxed_slice()).ok()?;
    let mix = Mix::try_from(mix.into_boxed_slice()).ok()?;
    finish(&mut page, &mix[..]).then_some((page, mix))
}

/// Writes `bytes` as `name` in `dir`: under a name no other writer has, on disk before it is
/// renamed. A writer that is stopped before the rename leaves that other name behind, which
/// nothing reads and nothing here removes. `dir` is not made: a folder that is gone (a drive
/// unplugged) stays gone, and the write fails. (The holding place is made with its locks, and
/// before stems are kept: `Disk::keep`.)
fn put(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let temporary = dir.join(format!("{name}.{}.part", hex(&new_identifier()[..8])));
    publish(&temporary, &dir.join(name), bytes, true)
}

/// As `put`, for a stem file: nothing that has its name is ever replaced. A stem file of the
/// store's own there holds these very pages (its name is their hash), so it is taken as written;
/// anything else there is left, and the write fails.
fn put_new(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let destination = dir.join(name);
    let taken = || if open_stems(&destination).is_some() { Ok(()) } else { Err(io::Error::other("a file that is not the store's has a stem file's name")) };
    if fs::symlink_metadata(&destination).is_ok() {
        return taken();
    }
    let temporary = dir.join(format!("{name}.{}.part", hex(&new_identifier()[..8])));
    match publish(&temporary, &destination, bytes, false) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => taken(),
        other => other,
    }
}

/// Writes `bytes` to `temporary`, on disk, then gives it the name `destination`: over what is
/// there when `replace`, else only while the name is free (a second name, which fails when it is
/// taken; on a drive without second names the name is looked at, then taken). The folder is
/// synced after, so the name is on disk too.
fn publish(temporary: &Path, destination: &Path, bytes: &[u8], replace: bool) -> io::Result<()> {
    let mut file = fs::File::options().write(true).create_new(true).open(temporary)?;
    let written = (|| {
        file.lock()?;
        file.write_all(bytes)?;
        file.sync_all()?;
        // Under its final name it is read at once, and on Windows a lock bars every read: the
        // lock ends here. The sweep takes only a temporary that is old (`ABANDONED`), and this
        // one was written just now.
        file.unlock()?;
        if replace {
            return fs::rename(temporary, destination);
        }
        match fs::hard_link(temporary, destination) {
            Ok(()) => fs::remove_file(temporary),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(error),
            Err(_) if fs::symlink_metadata(destination).is_err() => fs::rename(temporary, destination),
            Err(error) => Err(error),
        }
    })();
    if written.is_err() {
        let _ = fs::remove_file(temporary);
    } else if let Some(dir) = destination.parent() {
        sync_dir(dir);
    }
    #[cfg(test)]
    if written.is_ok() {
        if let Some(named) = NAMED.get() {
            named(destination);
        }
    }
    written
}

#[cfg(test)]
thread_local! {
    /// Tests only: called with a file's final name as soon as it has it, while its writer still
    /// has it open.
    static NAMED: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
}

fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(dir) = fs::File::open(dir) {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// One page of a list: its key, the stem file it is in and its slot there, and the checksum of
/// its body in that file, so that the list means this very page and no other with its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) key: Key,
    pub(crate) file: Key,
    pub(crate) slot: u32,
    pub(crate) sum: [u8; 8],
}

/// A page of an analysis on its way to disk: its place, its key, its stems, the audio it is of.
pub(crate) struct Fresh<'a> {
    pub(crate) index: usize,
    pub(crate) key: Key,
    pub(crate) page: &'a mut Page,
    pub(crate) mix: &'a [[f32; 2]],
}

fn stems_path(dir: &Path, file: &Key) -> PathBuf {
    dir.join(format!("{}.stems", hex(file)))
}

/// Writes pages as a stem file and returns, for each page that could be kept, its entry. Each
/// such page is made what the file holds, written or not. The file's name is the hash of its
/// pages' keys and checksums: another separation of the same audio is another file, and a file
/// with this name holds exactly this.
pub(crate) fn write_stems(dir: &Path, pages: &mut [Fresh]) -> (Vec<(usize, Entry)>, io::Result<()>) {
    let mut bytes = vec![0u8; STEMS_HEAD];
    let mut entries = Vec::new();
    for fresh in pages.iter_mut().take(FILE_PAGES) {
        let Some(body) = pack(fresh.page, fresh.mix) else { continue };
        let sum = checksum(&body);
        entries.push((fresh.index, Entry { key: fresh.key, file: [0; 32], slot: entries.len() as u32, sum }));
        bytes.extend_from_slice(&fresh.key);
        bytes.extend_from_slice(&sum);
        bytes.extend_from_slice(&body);
    }
    bytes[..4].copy_from_slice(STEMS_MARK);
    bytes[4..8].copy_from_slice(&VERSION.to_le_bytes());
    bytes[8..12].copy_from_slice(&(entries.len() as u32).to_le_bytes());
    let name = hash(&entries.iter().flat_map(|(_, entry)| [&entry.key[..], &entry.sum[..]]).collect::<Vec<_>>());
    entries.iter_mut().for_each(|(_, entry)| entry.file = name);
    let written = if entries.is_empty() { Ok(()) } else { put_new(dir, &format!("{}.stems", hex(&name)), &bytes) };
    (entries, written)
}

/// How many pages the stem file at `path` holds when it is one of this store's, complete: its
/// mark, its version, a count a writer can have written, and exactly the length that goes with it.
fn open_stems(path: &Path) -> Option<(fs::File, usize)> {
    let (mut file, data) = own_file(path, STEMS_MOST)?;
    let count = stems_count(&mut file, &data)?;
    Some((file, count))
}

const STEMS_MOST: u64 = (STEMS_HEAD + FILE_PAGES * SLOT) as u64;

/// `open_stems`'s judgment of a file opened at its start.
fn stems_count(file: &mut fs::File, data: &fs::Metadata) -> Option<usize> {
    let mut head = [0u8; STEMS_HEAD];
    file.read_exact(&mut head).ok()?;
    let count = word(&head, 8)? as usize;
    (&head[..4] == STEMS_MARK && word(&head, 4)? == VERSION && (1..=FILE_PAGES).contains(&count) && data.len() == (STEMS_HEAD + count * SLOT) as u64).then_some(count)
}

/// The pages of a stem file that `wanted` names, in that order, each with the audio it was made
/// from; `None` for one that is not there, is not the very page the entry means, or is not all
/// finite numbers. Only the wanted slots are read, each by its place in the file. A file that
/// is not this store's, or not whole, gives nothing: it is left as it is.
pub(crate) fn read_stems(dir: &Path, file: &Key, wanted: &[Entry]) -> Vec<Option<(Page, Mix)>> {
    let path = stems_path(dir, file);
    let none = || wanted.iter().map(|_| None).collect();
    let Some((mut source, count)) = open_stems(&path) else { return none() };
    let mut slot = vec![0u8; SLOT];
    let pages = wanted
        .iter()
        .map(|entry| {
            if entry.slot as usize >= count {
                return None;
            }
            source.seek(SeekFrom::Start((STEMS_HEAD + entry.slot as usize * SLOT) as u64)).ok()?;
            source.read_exact(&mut slot).ok()?;
            let (named, rest) = slot.split_at(32);
            let (sum, body) = rest.split_at(8);
            (named == entry.key && sum == entry.sum && sum == checksum(body)).then(|| unpack(body)).flatten()
        })
        .collect();
    // Used now: the last to go when the holding place is over its limit.
    let _ = source.set_modified(SystemTime::now());
    pages
}

/// How many frames at the start of a page the index of stored pages is keyed by.
pub(crate) const PREFIX: usize = 16;
/// The most pages the index of stored pages holds for one folder: about 100 minutes of song at
/// 44.1 kHz, about 6 MB. It takes stem files in newest first; when a new file comes and it is
/// full, it starts again from the newest. Pages of files that are not in it are found only by
/// their content, once their audio has gone by (and the page says so).
pub(crate) const INDEX_MOST: usize = 1 << 16;

/// The start of a page as a number, for the index: its first `PREFIX` frames, to the bit.
pub(crate) fn start_key(frames: &[[f32; 2]]) -> Option<u64> {
    (frames.len() >= PREFIX).then(|| frames[..PREFIX].iter().flatten().fold(0xcbf2_9ce4_8422_2325u64, |hash, sample| (hash ^ u64::from(sample.to_bits())).wrapping_mul(0x0100_0000_01b3)))
}

/// The stored pages of one folder by how their audio begins (`start_key`): what an offline
/// render looks a page up by when it has no stems for the audio that plays there.
#[derive(Default)]
pub(crate) struct Starts {
    pub(crate) pages: HashMap<u64, Vec<Entry>>,
    pub(crate) files: std::collections::HashSet<Key>,
    pub(crate) count: usize,
    looked: Option<Instant>,
    /// The folder's modification time when it was last taken in: a new stem file changes it.
    changed: Option<std::time::SystemTime>,
}

impl Starts {
    /// Takes in the stem files of `dir` it does not hold yet, newest first, up to `most` pages;
    /// when there are new ones and it is full, it starts again from the newest.
    /// Each file taken in counts a step on `beat`.
    pub(crate) fn take_in(&mut self, dir: &Path, most: usize, beat: &dyn Fn()) {
        let files = newest(dir, ".stems");
        let new = files.iter().any(|file| key_of(&file.2).is_some_and(|key| !self.files.contains(&key)));
        if !new {
            return;
        }
        if self.count >= most {
            (self.pages, self.files, self.count) = (HashMap::new(), std::collections::HashSet::new(), 0);
        }
        for (_, _, path) in files {
            if self.count >= most {
                break;
            }
            let Some(file) = key_of(&path).filter(|file| !self.files.contains(file)) else { continue };
            // A test's hold is a step of its own, before the file is read: each gap between steps
            // is then the hold or the read, in any build.
            index_hold(dir, beat);
            let starts = page_starts(&path);
            beat();
            let Some(starts) = starts else { continue };
            self.files.insert(file);
            for (start, entry) in starts.into_iter().take(most - self.count) {
                self.pages.entry(start).or_default().push(entry);
                self.count += 1;
            }
        }
    }
}

/// The index of each folder, shared by every instance in this process: filled when an offline
/// render first asks, and brought up to date once a second, and at once when a start is not in it
/// and the folder changed since (a song analysed and rendered within the second). On a file
/// system that keeps modification times in whole seconds, a file of the same second waits for the
/// next second's look.
/// Each folder's index has its own lock: one being filled holds up no lookup in another.
static STARTS: Mutex<Vec<(PathBuf, Arc<FolderIndex>)>> = Mutex::new(Vec::new());

/// A folder's index, and the files taken into it so far: a lookup that waits for the index
/// while another fills it counts those as its own steps.
#[derive(Default)]
struct FolderIndex {
    starts: Mutex<Starts>,
    steps: AtomicU64,
}

/// Tests only: each stem file of this folder takes this long to index (`StemMaster::hold_index`).
/// Per folder, so that tests that run at once keep their own holds: the folder, how long each
/// file is held, and how many files were held there so far.
pub(crate) static INDEX_HOLD: Mutex<Vec<(PathBuf, Duration, u64)>> = Mutex::new(Vec::new());

fn index_hold(dir: &Path, beat: &dyn Fn()) {
    let time = INDEX_HOLD.lock().ok().and_then(|mut holds| {
        let (_, time, held) = holds.iter_mut().find(|(folder, time, _)| folder == dir && !time.is_zero())?;
        *held += 1;
        Some(*time)
    });
    if let Some(time) = time {
        std::thread::sleep(time);
        beat();
    }
}

/// The stored pages in `dir` whose audio begins as `start` says. Each file taken into the index
/// counts a step on `beat` (the worker's passes), and so does each file another lookup takes in
/// while this one waits for it: a render waits for an index that makes progress, and an indexer
/// that hangs still counts against its bound.
fn by_start_in(dir: &Path, start: u64, beat: &AtomicU64) -> Vec<Entry> {
    let folder = {
        let Ok(mut all) = STARTS.lock() else { return Vec::new() };
        match all.iter().find(|(of, _)| of == dir) {
            Some((_, folder)) => Arc::clone(folder),
            None => {
                let folder = Arc::new(FolderIndex::default());
                all.push((dir.to_path_buf(), Arc::clone(&folder)));
                folder
            }
        }
    };
    let mut seen = folder.steps.load(Relaxed);
    let mut starts = loop {
        match folder.starts.try_lock() {
            Ok(starts) => break starts,
            Err(std::sync::TryLockError::WouldBlock) => {
                let steps = folder.steps.load(Relaxed);
                if steps != seen {
                    seen = steps;
                    beat.fetch_add(1, Relaxed);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(std::sync::TryLockError::Poisoned(_)) => return Vec::new(),
        }
    };
    let changed = || std::fs::metadata(dir).and_then(|meta| meta.modified()).ok();
    let due = starts.looked.is_none_or(|looked| looked.elapsed() >= Duration::from_secs(1));
    if due || (!starts.pages.contains_key(&start) && changed() != starts.changed) {
        (starts.looked, starts.changed) = (Some(Instant::now()), changed());
        starts.take_in(dir, INDEX_MOST, &|| {
            beat.fetch_add(1, Relaxed);
            folder.steps.fetch_add(1, Relaxed);
        });
    }
    starts.pages.get(&start).cloned().unwrap_or_default()
}

/// Each page of a stem file of this store's, with how its audio begins (`start_key`). Only the
/// head of each slot is read; what a page is, is checked when it is read whole.
fn page_starts(path: &Path) -> Option<Vec<(u64, Entry)>> {
    let file_key = key_of(path)?;
    let (mut file, count) = open_stems(path)?;
    let mut head = [0u8; 40 + PREFIX * 8];
    let mut out = Vec::with_capacity(count);
    for slot in 0..count {
        file.seek(SeekFrom::Start((STEMS_HEAD + slot * SLOT) as u64)).ok()?;
        file.read_exact(&mut head).ok()?;
        let frames: Vec<[f32; 2]> = head[40..].as_chunks::<8>().0.iter().map(|frame| [f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]), f32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]])]).collect();
        out.push((start_key(&frames)?, Entry { key: head[..32].try_into().ok()?, file: file_key, slot: slot as u32, sum: head[32..40].try_into().ok()? }));
    }
    Some(out)
}

/// A list as it is on disk: the rate and the model its stems belong to, and its pages by their
/// place on the timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct List {
    pub(crate) rate: u32,
    pub(crate) model: Key,
    pub(crate) entries: BTreeMap<usize, Entry>,
}

pub(crate) fn list_path(dir: &Path, identifier: &[u8; 12]) -> PathBuf {
    dir.join(format!("{}.list", hex(identifier)))
}

fn list_bytes(list: &List) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(LIST_HEAD + list.entries.len() * ENTRY + 32);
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
        bytes.extend_from_slice(&entry.sum);
    }
    let sum = hash(&[&bytes]);
    bytes.extend_from_slice(&sum);
    bytes
}

/// Writes the list of the instance `identifier`. The list that is on disk under that name is
/// read first, and its pages at places this list neither has nor gave up (`gone`) are kept:
/// two objects with one identifier then add to each other's list and do not replace it.
/// The read, the join and the replacing are one step for every process with this holding place
/// (`publication`); a file at the list's name that is not a list is never replaced. Gives the
/// bytes it put there.
/// `any`: stems of any model are joined (`Disk::installed`), else those of this list's only.
pub(crate) fn write_list(home: &Path, dir: &Path, identifier: &[u8; 12], list: &List, gone: &BTreeSet<usize>, pages: usize, any: bool) -> io::Result<Vec<u8>> {
    let _one = publication(home)?;
    let path = list_path(dir, identifier);
    let mut joined = list.clone();
    if fs::symlink_metadata(&path).is_ok() {
        let there = read_list(&path, ANY_PAGES).ok_or_else(|| io::Error::other("a file that is not a list has the list's name"))?;
        if there.rate == list.rate && (any || there.model == list.model) {
            for (index, entry) in there.entries {
                if index < pages && !gone.contains(&index) {
                    joined.entries.entry(index).or_insert(entry);
                }
            }
        }
    }
    let bytes = list_bytes(&joined);
    put(dir, &format!("{}.list", hex(identifier)), &bytes)?;
    Ok(bytes)
}

/// The list at `path` for a timeline of `pages` pages; `None` unless it is one of this store's
/// and whole: its mark, its version, a hash that is right, exactly as many entries as it says and
/// as its length holds, each at a place of its own inside the timeline, in a slot a stem file
/// can have. Repeated audio can name the same slot from distinct timeline positions.
pub(crate) fn read_list(path: &Path, pages: usize) -> Option<List> {
    parse_list(&read_own(path, list_most(pages))?, pages)
}

fn list_most(pages: usize) -> u64 {
    (LIST_HEAD + pages.min(u32::MAX as usize) * ENTRY + 32) as u64
}

/// A timeline no list of any instance is longer than, for the question whether a file is a list
/// at all, and which stem files lists name: two hours (the module's timeline) at up to 1.19 MHz in
/// pages of 4096 samples. A list longer than this (or one that cannot be read) may name any file:
/// nothing is removed while it is there (`names_in`).
const ANY_PAGES: usize = 1 << 21;

/// The stem files the lists in `dirs` name; `None` when one of them cannot be read: it may name
/// any file, so nothing may be removed on the strength of this answer.
/// The stem files the lists in `dir` name, but `except`; `None` when one of them cannot be read.
fn named_in(dir: &Path, except: Option<&Path>) -> Option<BTreeSet<Key>> {
    newest(dir, ".list").into_iter().map(|file| file.2).filter(|path| named(path, 24, ".list") && Some(path.as_path()) != except).try_fold(BTreeSet::new(), |mut all, path| {
        all.extend(read_list(&path, ANY_PAGES)?.entries.into_values().map(|entry| entry.file));
        Some(all)
    })
}

/// The hash of the instance's list in `dir` as it is now; none when it is not there.
fn list_hash(dir: &Path, identifier: &[u8; 12]) -> Option<Key> {
    fs::read(list_path(dir, identifier)).ok().map(|bytes| hash(&[&bytes]))
}

/// A path as text in which any path can be kept, and read back (`path_from`).
fn path_text(path: &Path) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Some(hex(path.as_os_str().as_bytes()))
    }
    // shortcut: a Windows path that is not Unicode (an unpaired surrogate) is not kept; such a name
    // cannot be typed, so upgrade only if one is seen.
    #[cfg(not(unix))]
    {
        Some(hex(path.to_str()?.as_bytes()))
    }
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    text.as_bytes().chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect()
}

fn path_from(text: &str) -> Option<PathBuf> {
    let bytes = unhex(text)?;
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(&bytes)))
    }
    #[cfg(not(unix))]
    {
        String::from_utf8(bytes).ok().map(PathBuf::from)
    }
}

fn names_in<'a>(dirs: impl Iterator<Item = &'a Path>) -> Option<BTreeSet<Key>> {
    let mut names = BTreeSet::new();
    for dir in dirs {
        // A place that cannot be listed may hold lists: what they name is not known.
        fs::read_dir(dir).ok()?;
        for file in newest(dir, ".list").into_iter().filter(|file| named(&file.2, 24, ".list")) {
            names.extend(read_list(&file.2, ANY_PAGES)?.entries.into_values().map(|entry| entry.file));
        }
    }
    Some(names)
}

fn parse_list(bytes: &[u8], pages: usize) -> Option<List> {
    let (body, sum) = bytes.split_at_checked(bytes.len().checked_sub(32)?)?;
    if body.get(..4)? != LIST_MARK || word(body, 4)? != VERSION || sum != hash(&[body]) {
        return None;
    }
    let (rate, model, count) = (word(body, 8)?, Key::try_from(body.get(12..44)?).ok()?, word(body, 44)? as usize);
    let entries = body.get(LIST_HEAD..)?;
    if count > pages || entries.len() != count.checked_mul(ENTRY)? {
        return None;
    }
    let mut list = List { rate, model, entries: BTreeMap::new() };
    for entry in entries.chunks(ENTRY) {
        let (index, slot) = (word(entry, 0)? as usize, word(entry, 68)?);
        let entry = Entry { key: Key::try_from(&entry[4..36]).ok()?, file: Key::try_from(&entry[36..68]).ok()?, slot, sum: <[u8; 8]>::try_from(&entry[72..80]).ok()? };
        if index >= pages || slot as usize >= FILE_PAGES || list.entries.insert(index, entry).is_some() {
            return None;
        }
    }
    Some(list)
}

/// The folders the user of this computer said yes to, as their canonical paths, kept in the holding
/// place and so outside any session: a session's folder is written to, and removed from, only when
/// it is one of them. A folder the user picks in the dialog is approved by that act.
// shortcut: the list lives in the holding place, so clearing the caches forgets the answers and the
// page asks again; move it to the preferences folder if users find that too often.
const APPROVED: &str = ".approved";

pub(crate) fn approved_folders(home: &Path) -> Vec<PathBuf> {
    approvals(home).into_iter().map(|(path, _)| path).collect()
}

/// Each approved folder: its canonical path and what it is (`identity`). A line of an older
/// form, without the identity, approves nothing: the page asks again.
fn approvals(home: &Path) -> Vec<(PathBuf, String)> {
    let Some(text) = read_whole(&home.join(APPROVED), 1 << 20).and_then(|bytes| String::from_utf8(bytes).ok()) else { return Vec::new() };
    text.lines().filter_map(|line| line.split_once('\t')).map(|(path, identity)| (PathBuf::from(path), identity.to_string())).collect()
}

/// The file that says which folder an approved folder is: a random ID (32 hexadecimal digits)
/// written into it when it is approved, and recorded with the approval as `m:<ID>`. It stays with
/// the folder through a remount, a restore or a copy put back at its path; another folder at the
/// path does not have it.
const MARKER: &str = ".stems-folder";

/// The marker `folder` carries (`MARKER`), as recorded: `m:<ID>`.
fn marker(folder: &Path) -> Option<String> {
    let text = String::from_utf8(read_whole(&folder.join(MARKER), 64)?).ok()?;
    let id = text.trim_end();
    (id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| format!("m:{}", id.to_ascii_lowercase()))
}

/// Where a folder is on its drive: on Unix its device and inode, on Windows its creation time.
/// Recorded as `d:<that>` for a folder no marker could be written to; an approval recorded before
/// markers has it without the `d:`. Another folder at the path is another folder; on macOS so is
/// the same folder after its drive was attached again (volumes are numbered as they are attached).
fn drive_identity(folder: &Path) -> Option<String> {
    let data = fs::metadata(folder).ok().filter(fs::Metadata::is_dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(format!("{}:{}", data.dev(), data.ino()))
    }
    #[cfg(not(unix))]
    {
        data.created().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok().map(|since| since.as_nanos().to_string())
    }
}

/// What `folder` is now, as an approval records it: its marker, else where it is on its drive.
pub(crate) fn identity(folder: &Path) -> Option<String> {
    fs::metadata(folder).ok().filter(fs::Metadata::is_dir)?;
    marker(folder).or_else(|| Some(format!("d:{}", drive_identity(folder)?)))
}

/// Whether `folder` is the folder recorded as `what` (`identity`): by its marker when one was
/// recorded, else by where it is on its drive.
fn is_folder(folder: &Path, what: &str) -> bool {
    if what.starts_with("m:") {
        fs::metadata(folder).is_ok_and(|data| data.is_dir()) && marker(folder).as_deref() == Some(what)
    } else {
        drive_identity(folder).is_some_and(|now| now == what.strip_prefix("d:").unwrap_or(what))
    }
}

/// The identity to record for `folder`, approved now while `all` are: the marker it carries,
/// unless another approved path records that one and holds, now, a folder with it that is
/// elsewhere on a drive (a copy of that folder), else a new marker written now. The same folder
/// under another spelling (macOS keeps the case it is given in a canonical path, and does not
/// resolve firmlinks) is not a copy. A folder that cannot be written keeps the marker it carries, or else is known by
/// where it is on its drive.
fn mark(folder: &Path, all: &[(PathBuf, String)]) -> Option<String> {
    let carried = marker(folder);
    let here = drive_identity(folder);
    if let Some(what) = carried.filter(|what| !all.iter().any(|(path, recorded)| path != folder && recorded == what && marker(path).as_ref() == Some(what) && drive_identity(path) != here)) {
        return Some(what);
    }
    let id = hex(&hash(&[&new_identifier()[..], &new_identifier()[..]])[..16]);
    if put_marker(folder, format!("{id}\n").as_bytes()).is_ok() && marker(folder).as_deref() == Some(format!("m:{id}").as_str()) {
        return Some(format!("m:{id}"));
    }
    Some(format!("d:{}", drive_identity(folder)?))
}

/// Writes the marker (`MARKER`) as `put` writes a file: whole, on disk, then named; hidden on
/// Windows, as the dot hides it elsewhere.
fn put_marker(folder: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = folder.join(format!("{MARKER}.{}.part", hex(&new_identifier()[..8])));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::attributes(&mut options, 0x2);
    let written = options.open(&temporary).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    let named = written.and_then(|()| fs::rename(&temporary, folder.join(MARKER)));
    if named.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    named
}

/// Adds `folder` to the approved folders: the folder that is at its canonical path now, which is
/// what is approved (an earlier approval of that path is replaced), with its marker (`mark`).
pub(crate) fn approve(home: &Path, folder: &Path) -> io::Result<PathBuf> {
    counted();
    let folder = fs::canonicalize(folder)?;
    let text = folder.to_str().filter(|text| !text.contains(['\n', '\r', '\t'])).ok_or_else(|| io::Error::other("the folder's name is not text"))?;
    fs::metadata(&folder).ok().filter(fs::Metadata::is_dir).ok_or_else(|| io::Error::other("it is not a folder"))?;
    let _one = publication(home)?;
    let all = approvals(home);
    let what = mark(&folder, &all).ok_or_else(|| io::Error::other("it is not a folder"))?;
    if !all.contains(&(folder.clone(), what.clone())) {
        let mut joined: String = all.iter().filter(|(path, _)| *path != folder).filter_map(|(path, identity)| Some(format!("{}\t{identity}\n", path.to_str()?))).collect();
        joined.push_str(&format!("{text}\t{what}\n"));
        put(home, APPROVED, joined.as_bytes())?;
    }
    Ok(folder)
}

/// Whether `folder` is one of the approved folders now: the very folder approved, at that path.
pub(crate) fn is_approved(home: &Path, folder: &Path) -> bool {
    counted();
    let Ok(folder) = fs::canonicalize(folder) else { return false };
    approvals(home).iter().any(|(path, what)| *path == folder && is_folder(&folder, what))
}

thread_local! {
    /// File system looks made on this thread by the store's approval and reachability calls
    /// (`Storage::looks_on_this_thread`): the page's thread must make none.
    static LOOKS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Counts one look on this thread (`LOOKS`).
pub(crate) fn counted() {
    LOOKS.with(|looks| looks.set(looks.get() + 1));
}

/// How many looks this thread made (`LOOKS`).
pub(crate) fn looks_here() -> u64 {
    LOOKS.with(std::cell::Cell::get)
}

/// Whether the lists in `folder` can be read: it is there and can be listed.
pub(crate) fn reachable(folder: &Path) -> bool {
    fs::canonicalize(folder).is_ok() && fs::read_dir(folder).is_ok()
}

/// Whether the approved folder at `folder` is reached as the folder approved (`identity`): another
/// folder at its path (a link changed, another volume mounted there) is not it, and counts as not
/// reached, so that nothing is removed on the account of its lists.
fn reached_as(folder: &Path, what: &str) -> bool {
    reachable(folder) && is_folder(folder, what)
}

/// The approved folders that cannot be reached now (a drive unplugged, a folder deleted or
/// renamed away, another folder at its path). While there is one, nothing that relies on lists is removed (`named_except`):
/// the page names it, and the user may forget it (`forget`).
pub(crate) fn unreachable_approved(home: &Path) -> Vec<PathBuf> {
    counted();
    approvals(home).into_iter().filter(|(folder, what)| !reached_as(folder, what)).map(|(folder, _)| folder).collect()
}

/// "Approve again": the folder now at `folder`, an approved path that holds another folder than
/// the one approved (the same folder after its drive was attached again, or another the user
/// takes), is approved in place of the one recorded. Kept at its canonical path, as `approve`
/// keeps it; the path's own approval goes. Refused once the path is not approved any more, and
/// when the folder there is not the one the page showed (`seen`, its `identity` as the look saw it).
pub(crate) fn reapprove(home: &Path, folder: &Path, seen: &str) -> io::Result<()> {
    counted();
    let canonical = fs::canonicalize(folder)?;
    let text = canonical.to_str().filter(|text| !text.contains(['\n', '\r', '\t'])).ok_or_else(|| io::Error::other("the folder's name is not text"))?;
    fs::metadata(&canonical).ok().filter(fs::Metadata::is_dir).ok_or_else(|| io::Error::other("it is not a folder"))?;
    let _one = publication(home)?;
    let all = approvals(home);
    if !all.iter().any(|(path, _)| path == folder) {
        return Err(io::Error::other("it is not approved any more"));
    }
    // Another folder put there since the page showed it is not approved by it.
    if identity(&canonical).as_deref() != Some(seen) {
        return Err(io::Error::other("another folder is there than the one shown"));
    }
    // Its marker, or a new one: the path's own approval, going now, does not count.
    let others: Vec<(PathBuf, String)> = all.iter().filter(|(path, _)| path != folder).cloned().collect();
    let what = mark(&canonical, &others).ok_or_else(|| io::Error::other("it is not a folder"))?;
    let mut kept: String = all.iter().filter(|(path, _)| path != folder && *path != canonical).filter_map(|(path, identity)| Some(format!("{}\t{identity}\n", path.to_str()?))).collect();
    kept.push_str(&format!("{text}\t{what}\n"));
    put(home, APPROVED, kept.as_bytes())
}

/// Forgets the approval of `folder` (as `approved_folders` gives it) while it cannot be reached:
/// the approval goes, nothing else; no file anywhere is removed or moved. Refused while the folder
/// approved can be reached. If it comes back, it is not approved: the page asks again.
pub(crate) fn forget(home: &Path, folder: &Path) -> io::Result<()> {
    counted();
    let _one = publication(home)?;
    if approvals(home).iter().any(|(path, what)| path == folder && reached_as(path, what)) {
        return Err(io::Error::other("the folder is there again"));
    }
    let kept: String = approvals(home).iter().filter(|(path, _)| path != folder).filter_map(|(path, identity)| Some(format!("{}\t{identity}\n", path.to_str()?))).collect();
    put(home, APPROVED, kept.as_bytes())
}

/// One at a time, in every process with this holding place: what reads a list and replaces it,
/// what removes, and what changes the approved folders. Neither sees the other half done.
fn publication(home: &Path) -> io::Result<fs::File> {
    let dir = home.join(".holds");
    fs::create_dir_all(&dir)?;
    let file = cache_options().read(true).write(true).create(true).truncate(false).open(dir.join("publish"))?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("not a cache lock file"));
    }
    file.lock()?;
    Ok(file)
}

/// The files of `dir` that end in `ending`, the newest first.
fn newest(dir: &Path, ending: &str) -> Vec<(SystemTime, u64, PathBuf)> {
    let Ok(read) = fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = read
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(ending))
        .filter_map(|entry| entry.metadata().ok().filter(fs::Metadata::is_file).and_then(|data| Some((data.modified().ok()?, data.len(), entry.path()))))
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.0));
    files
}

/// True when `name` is `digits` hexadecimal digits and then `ending`.
fn named(path: &Path, digits: usize, ending: &str) -> bool {
    path.file_name().and_then(|name| name.to_str()).and_then(|name| name.strip_suffix(ending)).is_some_and(|stem| lower_hex(stem, digits))
}

fn lower_hex(name: &str, digits: usize) -> bool {
    name.len() == digits && name.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn temporary(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else { return false };
    let Some((base, token)) = name.strip_suffix(".part").and_then(|name| name.rsplit_once('.')) else { return false };
    lower_hex(token, 16) && (named(Path::new(base), 64, ".stems") || named(Path::new(base), 24, ".list"))
}

/// A fixed set of lock names protects cache paths even when a list is atomically replaced.
/// Paths in the same bucket share the hold, so the sweep may conservatively keep extra files.
fn lock_bucket(path: &Path) -> Option<u8> {
    u8::from_str_radix(path.file_name()?.to_str()?.get(..2)?, 16).ok()
}

fn open_bucket(home: &Path, bucket: u8) -> io::Result<fs::File> {
    open_hold(home, &format!("{bucket:02x}"))
}

/// The locks of one list, by its folder and the list's name. An open copy of the instance holds
/// them all shared while it may write the list (`hold_list`); a clearing or Remove takes them all
/// whole before it removes the list. A folder gives two names: where it is on its drive (two
/// spellings of one folder, a link or another case, give one), and its marker when it carries
/// one. So a marker written, rewritten or deleted under a holder keeps the drive's name held, and
/// the folder put back at its path with its marker (another inode) keeps the marker's. The
/// holding place has one name. Left: the folder put back at its path, or its drive attached
/// again, with its marker deleted changes both. Other instances' holds on the list's bucket hold
/// their own files, and do not keep it. Never removed: one removed while another opens it would
/// let two hold two files.
pub(crate) fn list_locks(home: &Path, list: &Path) -> Vec<String> {
    let names = || -> Option<Vec<String>> {
        let canonical = fs::canonicalize(list.parent()?).ok()?;
        let name = list.file_name()?.to_str()?;
        if fs::canonicalize(home).is_ok_and(|home| home == canonical) {
            return Some(vec![format!("list-home-{name}")]);
        }
        let drive = drive_identity(&canonical)?;
        Some([Some(format!("d:{drive}")), marker(&canonical)].into_iter().flatten().map(|what| format!("list-{}-{name}", what.replace(':', "-"))).collect())
    };
    names().unwrap_or_default()
}

/// Holds `list` shared under each of its names (`list_locks`), as an open copy of its instance
/// does (`hold_list`).
pub(crate) fn list_hold(home: &Path, list: &Path) -> Option<Vec<fs::File>> {
    let names = list_locks(home, list);
    if names.is_empty() {
        return None;
    }
    names
        .iter()
        .map(|name| {
            let file = open_hold(home, name).ok()?;
            file.try_lock_shared().ok()?;
            Some(file)
        })
        .collect()
}

fn open_hold(home: &Path, name: &str) -> io::Result<fs::File> {
    let dir = home.join(".holds");
    fs::create_dir_all(&dir)?;
    let file = cache_options().read(true).write(true).create(true).truncate(false).open(dir.join(name))?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("not a cache lock file"));
    }
    Ok(file)
}

fn old_enough(used: SystemTime, now: SystemTime, age: Duration) -> bool {
    now.duration_since(used).is_ok_and(|since| since >= age)
}

fn remove_temporary(path: &Path, now: SystemTime) -> bool {
    let Some((file, data)) = own_file(path, u64::MAX) else { return false };
    file.try_lock().is_ok()
        && data.modified().is_ok_and(|used| old_enough(used, now, ABANDONED))
        && fs::remove_file(path).is_ok()
}

/// Counts recognized cache entries and temporaries. Evicts final entries under the limit and
/// reaps abandoned temporaries even below the limit. A failed removal leaves the bytes counted.
pub(crate) fn sweep(home: &Path, limit: u64, held: &BTreeSet<PathBuf>, pages: usize) -> u64 {
    let own = |path: &Path| (named(path, 64, ".stems") && open_stems(path).is_some()) || (named(path, 24, ".list") && read_list(path, pages).is_some());
    let files: Vec<_> = newest(home, "").into_iter().filter(|file| temporary(&file.2) || own(&file.2)).collect();
    let mut total: u64 = files.iter().map(|file| file.1).sum();
    let now = SystemTime::now();
    let mut finals = Vec::new();
    for (used, len, path) in files {
        if !temporary(&path) {
            finals.push((used, len, path));
        } else if old_enough(used, now, ABANDONED) && remove_temporary(&path, now) {
            total -= len;
        }
    }
    for (used, len, path) in finals.into_iter().rev() {
        if total <= limit { break; }
        if held.contains(&path) || !old_enough(used, now, FRESH) { continue; }
        let Some(bucket) = lock_bucket(&path) else { continue };
        let Ok(lock) = open_bucket(home, bucket) else { continue };
        if lock.try_lock().is_ok()
            && fs::symlink_metadata(&path).ok().filter(fs::Metadata::is_file).and_then(|data| data.modified().ok()).is_some_and(|used| old_enough(used, now, FRESH))
            && own(&path) && fs::remove_file(&path).is_ok()
        {
            total -= len;
        }
    }
    total
}

/// A page that came from disk: its place on the timeline, its stems, and the audio it was made
/// from. `proven` when that audio is known to be what is at its place (it was found by the key
/// of audio that was just captured there); else the audio thread proves it sample by sample.
pub(crate) struct Lent {
    pub(crate) index: usize,
    pub(crate) page: Page,
    pub(crate) mix: Mix,
    pub(crate) proven: bool,
}

/// Whether what an instance analysed is on disk: for the page's read-out.
pub const KEPT_NOTHING: u32 = 0;
pub const KEPT_ON_DISK: u32 = 1;
pub const KEPT_FAILED: u32 = 2;

/// Candidate pages in preference order and the folder timestamps at the time of the scan.
type Others = (HashMap<Key, Arc<Vec<Entry>>>, Vec<Option<SystemTime>>);

struct Pending {
    entries: Arc<Vec<Entry>>,
    next: usize,
    proven: bool,
}

impl Pending {
    fn add(&mut self, entry: Entry) {
        if !self.entries.contains(&entry) { Arc::make_mut(&mut self.entries).push(entry); }
    }

    fn choices(&self) -> &[Entry] {
        &self.entries[self.next..]
    }
}

/// Orphans still carry the audio key and checksum for every slot. Check the name against those
/// fields before indexing it. Restoration verifies the body when the slot is actually requested.
/// The stem file `file` in `dir` is this store's and whole: its name is its header's hash, and
/// every page in it is as its header says, to the last byte.
fn whole(dir: &Path, file: &Key) -> bool {
    stem_entries(&stems_path(dir, file)).is_some_and(|entries| !entries.is_empty() && read_stems(dir, file, &entries).iter().all(Option::is_some))
}

fn stem_entries(path: &Path) -> Option<Vec<Entry>> {
    if !named(path, 64, ".stems") { return None; }
    let (mut file, count) = open_stems(path)?;
    let mut sha = Sha256::new();
    let mut entries = Vec::with_capacity(count);
    for slot in 0..count {
        let mut header = [0; 40];
        file.seek(SeekFrom::Start((STEMS_HEAD + slot * SLOT) as u64)).ok()?;
        file.read_exact(&mut header).ok()?;
        sha.update(header);
        entries.push(Entry { key: header[..32].try_into().ok()?, file: [0; 32], slot: slot as u32, sum: header[32..].try_into().ok()? });
    }
    let key: Key = sha.finalize().into();
    if path.file_stem()?.to_str()? != hex(&key) { return None; }
    entries.iter_mut().for_each(|entry| entry.file = key);
    Some(entries)
}

/// What a removal did: files of the store's own it removed, and files it left (held by an open
/// instance, not the store's own, or not removable). For the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Removal {
    pub removed: usize,
    pub left: usize,
}

impl Removal {
    fn add(&mut self, other: Removal) {
        (self.removed, self.left) = (self.removed + other.removed, self.left + other.left);
    }
}

/// Removes the file at `path` when it is one of the store's own (a list, or a stem file), as judged
/// on the handle it was opened with, never through a symbolic link, and only while the name still
/// is that very file.
// shortcut: between the last look at the name and the unlink there is still a moment in which a
// folder above it could be swapped; Unix's unlinkat on an opened folder closes it, with a crate
// for the call (an owner's word), if that is ever wanted.
fn unlink_checked(path: &Path, list: bool) -> bool {
    let most = if list { list_most(ANY_PAGES) } else { STEMS_MOST };
    let Some((mut file, data)) = own_file(path, most) else { return false };
    let own = if list {
        let mut bytes = Vec::with_capacity(data.len() as usize);
        (&mut file).take(most + 1).read_to_end(&mut bytes).is_ok() && parse_list(&bytes, ANY_PAGES).is_some()
    } else {
        stems_count(&mut file, &data).is_some()
    };
    own && fs::symlink_metadata(path).is_ok_and(|now| now.is_file() && same_file(&now, &data)) && fs::remove_file(path).is_ok()
}

#[cfg(unix)]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

// shortcut: without a file's number on stable Rust for Windows, its length and time stand for it.
#[cfg(not(unix))]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

/// The stem file's key that `path` is named by.
fn key_of(path: &Path) -> Option<Key> {
    if !named(path, 64, ".stems") {
        return None;
    }
    let name = path.file_stem()?.to_str()?;
    let mut key = [0u8; 32];
    for (byte, pair) in key.iter_mut().zip(name.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(key)
}

/// An instance's stems on disk: where they are, which list is its own, and what the list says.
pub(crate) struct Disk {
    home: PathBuf,
    /// The session's folder when it is there; written to and removed from only while it is
    /// approved (`approved`), else only read.
    folder: Option<PathBuf>,
    /// The folder as the place named it, for the page's orders to be checked against.
    named_folder: Option<PathBuf>,
    pub(crate) identifier: [u8; 12],
    /// The model's file, and its identity once that is worked out (`identify`).
    model: PathBuf,
    /// Where the installed models are, when it is one of those: the stems of each are the
    /// instance's, and it may be changed for another. Empty: a file of the caller's, and only its
    /// own stems are.
    installed: Vec<PathBuf>,
    pub(crate) list: List,
    identified: bool,
    /// The page table's length: no page of a list is beyond it.
    pages: usize,
    /// The list is not what is on disk under this instance's name; places it gave up since it
    /// was written; and when writing may be tried again after it failed.
    dirty: bool,
    gone: BTreeSet<usize>,
    again: Option<Instant>,
    /// Pages the list names that are still to be read, with whether their audio is known to be
    /// at their place.
    waiting: BTreeMap<usize, Pending>,
    /// The place came with an identifier: the list is the instance's own, by name.
    named: bool,
    /// The last write meant for the session's folder went to the holding place: the folder
    /// refused it (a full drive, a sandbox, a folder that cannot be written whatever its
    /// permission bits say). The page shows the folder as read-only while it is so.
    pub(crate) fell_back: bool,
    /// The files of this instance found whole in a move's destination (`move_step`).
    whole_at: Option<(PathBuf, BTreeSet<Key>)>,
    /// The old places of moves, cleared once the session names the newest place (`leave_to`), each
    /// with the hash of this instance's list there that it is cleared with (none: no list).
    leaving: BTreeMap<PathBuf, Option<Key>>,
    /// The hash of this instance's list in each place (canonical) as this object last read or
    /// wrote it.
    known: BTreeMap<PathBuf, Key>,
    leave_to: Option<PathBuf>,
    /// When the clearing of the old places is tried again (a list's lock was held), and how many
    /// times it was tried.
    leave_again: Option<(Instant, u32)>,
    /// This instance's list in a move's destination as it was before the move wrote its own
    /// there: its path, and its bytes (`None`: there was none). Put back if the move is called
    /// off (`take_back`).
    list_before: Option<(PathBuf, Option<Vec<u8>>)>,
    /// What the move wrote as this instance's list there.
    list_wrote: Option<Vec<u8>>,
    /// How the last list write went (`end_state`).
    last_write: String,
    /// Copies a take-back found held, with what this instance's list beside each held then (its
    /// hash, or none): tried again once a second (`take_back_held`), `LEAVE_TRIES` times.
    held_copies: BTreeMap<PathBuf, (Option<[u8; 32]>, PathBuf)>,
    take_again: Option<(Instant, u32)>,
    /// The list a take-back was to remove (none was there before) and found held, with the hash
    /// of what the move wrote: tried again with the held copies while it is still that.
    list_back: Option<(PathBuf, Key)>,
    /// Tests only: retries every 50 ms (`StemMaster::quick_retries_for_test`).
    pub(crate) quick: bool,
    /// Copies left held after their tries (`retry_stranded`), kept in the `.leaving` file.
    stranded: BTreeMap<PathBuf, Stranded>,
    strand_seq: u64,
    /// When they are tried next; none: at the first idle pass (after an open).
    strand_at: Option<Instant>,
    /// The bucket the next pass starts from, so that 32 held ones do not starve the rest.
    strand_from: u8,
    /// Lines of the `.leaving` file an open did not take up (an older save's clearing, for another
    /// place): written back as they were while this object has no clearing of its own.
    unresumed: Option<String>,
    /// Pages of other lists in these folders, by key, and what the folders looked like then.
    others: Option<Others>,
    /// Locks for final names this instance is using in the holding place.
    held_lists: BTreeSet<PathBuf>,
    /// The locks of the lists it holds (`list_lock`), by their names.
    list_holds: BTreeMap<String, fs::File>,
    pins: BTreeMap<u8, fs::File>,
    pub(crate) kept: u32,
}

impl Disk {
    /// Opens the instance's place for stems at `rate` made by the model at `model` (one of
    /// `installed`, or a file of the caller's without them), for a timeline of `pages` pages. Reads
    /// lists at the most, and for a file of the caller's only when the model's identity is to hand;
    /// `restore` reads stems, and `identify` finishes what was put off.
    pub(crate) fn open_for(place: &Place, rate: u32, model: Option<&Path>, installed: Vec<PathBuf>, pages: usize) -> Option<Self> {
        let (home, model) = (place.home.clone()?, model?.to_path_buf());
        let mut disk = Self {
            home,
            folder: place.folder.clone().filter(|folder| folder.is_dir()),
            named_folder: place.folder.clone(),
            identifier: place.identifier.unwrap_or_else(new_identifier),
            model,
            installed,
            list: List { rate, model: [0; 32], entries: BTreeMap::new() },
            identified: false,
            pages,
            dirty: false,
            gone: BTreeSet::new(),
            again: None,
            waiting: BTreeMap::new(),
            named: place.identifier.is_some(),
            others: None,
            held_lists: BTreeSet::new(),
            list_holds: BTreeMap::new(),
            pins: BTreeMap::new(),
            kept: KEPT_NOTHING,
            fell_back: false,
            whole_at: None,
            leaving: BTreeMap::new(),
            known: BTreeMap::new(),
            leave_to: None,
            leave_again: None,
            list_before: None,
            list_wrote: None,
            last_write: String::from("none"),
            held_copies: BTreeMap::new(),
            take_again: None,
            list_back: None,
            quick: false,
            stranded: BTreeMap::new(),
            strand_seq: 0,
            strand_at: None,
            strand_from: 0,
            unresumed: None,
        };
        if !disk.installed.is_empty() {
            disk.own_lists();
        }
        disk.identify(false);
        if disk.named {
            disk.resume_leaving();
        }
        Some(disk)
    }

    /// Works out the model's identity, if it is not known yet, and finds the instance's list:
    /// its own by its identifier, from the session's folder and the holding place joined, the
    /// newer over the older. Without an identifier none: the list used last, or the newest, was
    /// another instance's as often as not (host round finding A7-F: two instances on two songs
    /// shared one). `wait`: hash a large model now (the worker's call). True when the identity is known.
    pub(crate) fn identify(&mut self, wait: bool) -> bool {
        if self.identified {
            return true;
        }
        let Some(model) = model_identity(&self.model, wait) else { return false };
        (self.list.model, self.identified) = (model, true);
        if self.installed.is_empty() {
            self.own_lists();
        }
        true
    }

    /// The list of a named instance, from each of its places.
    fn own_lists(&mut self) {
        if self.named {
            let dirs: Vec<PathBuf> = self.dirs().map(Path::to_path_buf).collect();
            self.read_lists(&dirs);
        }
        self.pin_waiting();
    }

    /// The instance's own lists in `dirs`, the newer over the older: their pages wait to be read.
    fn read_lists(&mut self, dirs: &[PathBuf]) {
        let (rate, model, pages, any) = (self.list.rate, self.list.model, self.pages, !self.installed.is_empty());
        let mut lists: Vec<_> = dirs.iter().filter_map(|dir| {
            let path = list_path(dir, &self.identifier);
            Some((fs::metadata(&path).ok()?.modified().ok()?, path))
        }).collect();
        lists.sort_by_key(|list| std::cmp::Reverse(list.0));
        for (_, path) in lists {
            if self.hold_list(&path) {
                if let Some((dir, bytes)) = path.parent().zip(fs::read(&path).ok()) {
                    self.knew(dir, &bytes);
                }
                if let Some(list) = read_list(&path, pages).filter(|list| list.rate == rate && (any || list.model == model)) {
                    for (index, entry) in list.entries {
                        self.waiting.entry(index).or_insert_with(|| Pending { entries: Arc::default(), next: 0, proven: false }).add(entry);
                    }
                }
            }
        }
    }

    fn pin(&mut self, path: &Path) -> bool {
        let Some(bucket) = lock_bucket(path) else { return false };
        self.pin_bucket(bucket)
    }

    fn pin_bucket(&mut self, bucket: u8) -> bool {
        let std::collections::btree_map::Entry::Vacant(slot) = self.pins.entry(bucket) else { return true };
        let Ok(file) = open_bucket(&self.home, bucket) else { return false };
        if file.try_lock_shared().is_err() { return false; }
        slot.insert(file);
        true
    }

    fn hold_list(&mut self, path: &Path) -> bool {
        if !self.pin(path) { return false; }
        // The list's own locks: a folder that is not there has no list to hold.
        for name in list_locks(&self.home, path) {
            if self.list_holds.contains_key(&name) {
                continue;
            }
            let Some(file) = open_hold(&self.home, &name).ok().filter(|file| file.try_lock_shared().is_ok()) else { return false };
            self.list_holds.insert(name, file);
        }
        self.held_lists.insert(path.to_path_buf());
        true
    }

    /// As `unlink_list_unheld`, tried again while the list's lock is held, for a short time
    /// (`REMOVE_LIST_TRIES`, `REMOVE_LIST_PAUSE`): a child process between fork and exec holds
    /// every lock of its parent a moment. A holder still there after that is another open copy of
    /// the instance, and the list stays. Remove's, under the publication lock, on the worker.
    fn unlink_list_waiting(&mut self, path: &Path) -> Option<bool> {
        for _ in 1..REMOVE_LIST_TRIES {
            if let Some(done) = self.unlink_list_unheld(path) {
                return Some(done);
            }
            std::thread::sleep(REMOVE_LIST_PAUSE);
        }
        self.unlink_list_unheld(path)
    }

    /// Unlinks this instance's list at `path` unless another open copy of the instance holds it
    /// (its lock, `list_lock`): `None` then. Its own hold is let go for that moment, and taken again.
    fn unlink_list_unheld(&mut self, path: &Path) -> Option<bool> {
        let names = list_locks(&self.home, path);
        if names.is_empty() {
            return None;
        }
        let had: Vec<String> = names.iter().filter(|name| self.list_holds.remove(*name).is_some()).cloned().collect();
        // Every name free: a holder under either keeps the list.
        let free: Option<Vec<fs::File>> = names.iter().map(|name| open_hold(&self.home, name).ok().filter(|lock| lock.try_lock().is_ok())).collect();
        let done = free.as_ref().map(|_| unlink_checked(path, true));
        drop(free);
        for name in had {
            if let Some(file) = open_hold(&self.home, &name).ok().filter(|file| file.try_lock_shared().is_ok()) {
                self.list_holds.insert(name, file);
            }
        }
        done
    }

    fn pin_waiting(&mut self) {
        let buckets: BTreeSet<u8> = self.waiting.values().filter_map(|pending| pending.choices().first()).map(|entry| entry.file[0]).collect();
        for bucket in buckets { self.pin_bucket(bucket); }
    }

    fn release_unused_pins(&mut self) {
        let held: BTreeSet<u8> = self.held_lists.iter().filter_map(|path| lock_bucket(path))
            .chain(self.list.entries.values().map(|entry| entry.file[0]))
            .chain(self.waiting.values().filter_map(|pending| pending.choices().first()).map(|entry| entry.file[0]))
            .collect();
        self.pins.retain(|bucket, _| held.contains(bucket));
    }

    /// Where files are looked for: the session's folder first, then the holding place.
    fn dirs(&self) -> impl Iterator<Item = &Path> {
        self.folder.as_deref().into_iter().chain([self.home.as_path()])
    }

    /// How many pages the list names that are still to be read.
    pub(crate) fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// The same for the audio thread's question whether pages are on their way: as long as the
    /// model's identity is not worked out, they may be.
    pub(crate) fn pending(&self) -> u32 {
        if self.identified { self.waiting.len().min(u32::MAX as usize) as u32 } else { u32::MAX }
    }

    /// Reads pages that are waiting, from the place `from` on (then from the start), until
    /// `bytes` of stem files are read or `time` has passed; at least one stem file's worth when
    /// there is any. A page that cannot be read, or is not what its entry means, is no longer
    /// waiting and is not in the list: it is analysed again when its audio plays.
    pub(crate) fn restore(&mut self, from: usize, bytes: u64, time: Duration) -> Vec<Lent> {
        let (begun, mut read, mut lent) = (Instant::now(), 0u64, Vec::new());
        while let Some(first) = self.waiting.range(from..).next().or_else(|| self.waiting.iter().next()).map(|(index, _)| *index) {
            let file = self.waiting[&first].choices()[0].file;
            let pinned = self.pin_bucket(file[0]);
            // One file at a time, each read once: its pages that are waiting, the nearest first.
            let room = ((bytes.saturating_sub(read)) as usize / SLOT).max(1);
            let wanted: Vec<_> = self.waiting.range(first..).chain(self.waiting.range(..first))
                .filter_map(|(index, pending)| {
                    let entry = *pending.choices().first()?;
                    (entry.file == file).then_some((*index, entry, pending.proven))
                }).take(room).collect();
            let entries: Vec<Entry> = wanted.iter().map(|(_, entry, _)| *entry).collect();
            let mut pages: Vec<_> = entries.iter().map(|_| None).collect();
            for dir in self.dirs().filter(|dir| *dir != self.home.as_path() || pinned) {
                for (page, from_dir) in pages.iter_mut().zip(read_stems(dir, &file, &entries)) {
                    if page.is_none() { *page = from_dir; }
                }
                if pages.iter().all(Option::is_some) { break; }
            }
            for ((index, entry, proven), page) in wanted.into_iter().zip(pages) {
                match page.filter(|(_, mix)| !proven || page_key(&mix[..], self.list.rate, &self.list.model) == entry.key) {
                    Some((page, mix)) => {
                        self.waiting.remove(&index);
                        self.list.entries.insert(index, entry);
                        lent.push(Lent { index, page, mix, proven });
                    }
                    None => {
                        if let Some(pending) = self.waiting.get_mut(&index) {
                            pending.next += 1;
                            if pending.choices().is_empty() {
                                self.waiting.remove(&index);
                                self.dirty |= self.list.entries.remove(&index).is_some();
                            }
                        }
                    }
                }
                read += SLOT as u64;
            }
            if read >= bytes || begun.elapsed() >= time {
                break;
            }
        }
        self.release_unused_pins();
        lent
    }

    /// Keeps the pages of one analysis. They are made what the file holds, written or not.
    pub(crate) fn keep(&mut self, pages: &mut [Fresh]) {
        if !self.identified {
            return;
        }
        let dir = self.write_dir();
        // The holding place is the store's own: made again if it went (caches cleared). No other
        // folder is ever made (`put`).
        let _ = fs::create_dir_all(&self.home);
        let (mut entries, mut written) = write_stems(&dir, pages);
        // The session's folder cannot be written (read-only, a drive gone): the holding place can.
        // Whether that is still so is said by the next flush, from where the list's stems are.
        if dir != self.home && written.is_err() {
            self.fell_back = true;
            (entries, written) = write_stems(&self.home, pages);
        }
        if written.is_ok() {
            for (index, entry) in entries {
                self.pin_bucket(entry.file[0]);
                self.list.entries.insert(index, entry);
                self.gone.remove(&index);
            }
            self.dirty = true;
            self.sweep();
        }
        self.kept = if written.is_ok() { KEPT_ON_DISK } else { KEPT_FAILED };
    }

    /// A page found by content still matches the worker's capture and can be listed here.
    pub(crate) fn adopt(&mut self) {
        self.dirty = true;
    }

    /// The page at `index` is no longer this instance's.
    pub(crate) fn forget(&mut self, index: usize) {
        self.waiting.remove(&index);
        if self.list.entries.remove(&index).is_some() {
            self.gone.insert(index);
            self.dirty = true;
        }
    }

    /// What a test reads of the store at the worker's end.
    pub(crate) fn end_state(&self) -> String {
        format!("dirty {} identified {} entries {} gone {} again {:?} last write {}", self.dirty, self.identified, self.list.entries.len(), self.gone.len(), self.again.map(|again| again.saturating_duration_since(Instant::now())), self.last_write)
    }

    /// The worker's last flush: not put off by the wait after a failed write (`again`), which would
    /// leave what it kept unlisted when it ends within a second of that failure.
    pub(crate) fn flush_at_end(&mut self) {
        self.again = None;
        self.flush();
    }

    /// Writes the list if it changed: where the stems go, and in the holding place when that is
    /// another folder and cannot be written. After a failure it waits a second before it tries
    /// again. The worker calls it between its other work, and when it ends.
    pub(crate) fn flush(&mut self) {
        if !self.dirty || !self.identified || self.again.is_some_and(|again| Instant::now() < again) {
            return;
        }
        self.release_unused_pins();
        let dir = self.write_dir();
        self.hold_list(&list_path(&self.home, &self.identifier));
        let home = self.home.clone();
        let any = !self.installed.is_empty();
        let mut written = write_list(&home, &dir, &self.identifier, &self.list, &self.gone, self.pages, any);
        let mut at = dir.clone();
        if dir != home {
            if written.is_err() {
                self.fell_back = true;
                at = home.clone();
                written = write_list(&home, &home, &self.identifier, &self.list, &self.gone, self.pages, any);
            } else {
                // The list is in the folder: the page says the stems are there only when every
                // stem file it names is.
                let files: BTreeSet<Key> = self.list.entries.values().map(|entry| entry.file).collect();
                self.fell_back = files.iter().any(|file| !stems_path(&dir, file).is_file());
            }
        }
        self.dirty = written.is_err();
        self.last_write = match &written {
            Ok(bytes) => format!("{} bytes at {}", bytes.len(), at.display()),
            Err(error) => format!("failed at {}: {error}", at.display()),
        };
        if let Ok(bytes) = &written {
            self.knew(&at, bytes);
            // Held as one found at open: another open copy's clearing leaves it.
            self.hold_list(&list_path(&at, &self.identifier));
        }
        if written.is_ok() {
            self.gone.clear();
            self.again = None;
        } else {
            (self.again, self.kept) = (Some(Instant::now() + Duration::from_secs(1)), KEPT_FAILED);
        }
    }

    /// Looks the pages `keys` (place, key) up in the other lists of these folders: those that
    /// were made from the very same audio wait to be read from now on, as proven. The other
    /// lists are read again when a folder has changed since. Returns how many were found.
    pub(crate) fn find(&mut self, keys: &[(usize, Key)]) -> usize {
        if !self.identified {
            return 0;
        }
        let looks: Vec<Option<SystemTime>> = self.dirs().map(|dir| fs::metadata(dir).ok().and_then(|data| data.modified().ok())).collect();
        if self.others.as_ref().is_none_or(|(_, then)| *then != looks) {
            let own = list_path(&self.home, &self.identifier).file_name().map(|name| name.to_os_string());
            let (rate, model) = (self.list.rate, self.list.model);
            let mut others: HashMap<Key, Vec<Entry>> = HashMap::new();
            // The newest list first, and the first entry for a key stays.
            let mut lists: Vec<(SystemTime, u64, PathBuf)> = self.dirs().flat_map(|dir| newest(dir, ".list")).filter(|file| file.2.file_name().map(|name| name.to_os_string()) != own).collect();
            lists.sort_by_key(|file| std::cmp::Reverse(file.0));
            for list in lists.iter().filter_map(|file| read_list(&file.2, self.pages)).filter(|list| list.rate == rate && list.model == model) {
                for entry in list.entries.into_values() {
                    let choices = others.entry(entry.key).or_default();
                    if !choices.contains(&entry) { choices.push(entry); }
                }
            }
            // A stem can outlive its list when two writers race or publishing is interrupted.
            for (_, _, path) in self.dirs().flat_map(|dir| newest(dir, ".stems")) {
                for entry in stem_entries(&path).into_iter().flatten() {
                    let choices = others.entry(entry.key).or_default();
                    if !choices.contains(&entry) { choices.push(entry); }
                }
            }
            self.others = Some((others.into_iter().map(|(key, entries)| (key, Arc::new(entries))).collect(), looks));
        }
        let Some((others, _)) = &self.others else { return 0 };
        let mut found = 0;
        for (index, key) in keys {
            if let Some(entries) = others.get(key) {
                self.waiting.insert(*index, Pending { entries: Arc::clone(entries), next: 0, proven: true });
                found += 1;
            }
        }
        self.pin_waiting();
        found
    }

    /// Another model, whose identity is worked out again. One of the installed models: what the
    /// instance has stays, and only what was found by a key of the model before is looked up again.
    /// A file of the caller's: nothing of the list is this instance's any more, and the list for
    /// that model is found.
    pub(crate) fn remodel(&mut self, model: &Path) {
        (self.model, self.identified, self.others) = (model.to_path_buf(), false, None);
        if !self.installed.is_empty() {
            self.waiting.retain(|_, pending| !pending.proven);
            return;
        }
        let all: Vec<usize> = self.list.entries.keys().copied().collect();
        all.into_iter().for_each(|index| self.forget(index));
        self.waiting.clear();
        self.held_lists.clear();
        self.list_holds.clear();
        self.pins.clear();
        // What was given up was the other model's: this model's list on disk is not touched by it.
        (self.gone, self.dirty) = (BTreeSet::new(), false);
    }

    /// The session's folder from now on (the user chose it, or located it): what is kept goes
    /// there, and `bring` puts what the holding place has of this instance into it.
    pub(crate) fn set_folder(&mut self, folder: Option<PathBuf>) {
        self.named_folder = folder.clone();
        self.folder = folder.filter(|folder| folder.is_dir());
        self.others = None;
        self.dirty |= !self.list.entries.is_empty();
    }

    /// `folder` is not the session's folder now and holds this instance's list.
    pub(crate) fn another_list_in(&self, folder: Option<&Path>) -> bool {
        folder.is_some_and(|folder| self.named_folder.as_deref() != Some(folder) && list_path(folder, &self.identifier).is_file())
    }

    /// The session's folder when it is there and approved now: what is approved is the folder
    /// itself (`identity`), looked at every time it is written to or removed from.
    fn approved(&self) -> Option<&Path> {
        self.folder.as_deref().filter(|folder| is_approved(&self.home, folder))
    }

    /// Where what is kept now is written: the session's folder when it is there and approved.
    fn write_dir(&self) -> PathBuf {
        self.approved().map(Path::to_path_buf).unwrap_or_else(|| self.home.clone())
    }

    /// The session's folder was not there and is now (a drive connected again): it is taken into
    /// use, and the instance's list in it read. True when that happened.
    pub(crate) fn relocate(&mut self) -> bool {
        if self.folder.is_some() || !self.identified || !self.named {
            return false;
        }
        let Some(folder) = self.named_folder.clone().filter(|folder| folder.is_dir()) else { return false };
        self.set_folder(Some(folder.clone()));
        self.read_lists(&[folder]);
        self.pin_waiting();
        true
    }

    /// For an offline render: a stored page, in this instance's folders, whose audio begins as
    /// `frames` does (`PREFIX` of them at least) and is these frames to the bit, of this rate and
    /// model, or else of another installed model; lent at `index`, with the pages after it in its
    /// file (an analysis is a run of the timeline), up to `ahead` more, each at the next place. All
    /// of them are proven as they play. Each stem file taken into the lookup index, and each model
    /// identified, counts a step on `beat` (the worker's passes).
    pub(crate) fn by_start(&mut self, index: usize, frames: &[[f32; 2]], ahead: usize, beat: &AtomicU64) -> Vec<Lent> {
        let Some(start) = start_key(frames).filter(|_| self.identified) else { return Vec::new() };
        let (rate, dirs) = (self.list.rate, self.dirs().map(Path::to_path_buf).collect::<Vec<_>>());
        // The other models are read only when there is a page that one of them may have made.
        let near = std::cell::Cell::new(false);
        let others = self.installed.iter().filter(|path| near.get() && **path != self.model).filter_map(|path| {
            beat.fetch_add(1, Relaxed);
            model_identity(path, true)
        });
        for (model, dir) in std::iter::once(self.list.model).chain(others).flat_map(|model| dirs.iter().map(move |dir| (model, dir))) {
            for entry in by_start_in(dir, start, beat) {
                let Some((page, mix)) = read_stems(dir, &entry.file, &[entry]).pop().flatten() else { continue };
                if mix[..frames.len()] != *frames {
                    continue;
                }
                near.set(true);
                if page_key(&mix[..], rate, &model) != entry.key {
                    continue;
                }
                let mut lent = vec![Lent { index, page, mix, proven: false }];
                let following: Vec<Entry> = stem_entries(&stems_path(dir, &entry.file)).unwrap_or_default().into_iter().skip(entry.slot as usize + 1).take(ahead).collect();
                for (next, read) in following.iter().zip(read_stems(dir, &entry.file, &following)) {
                    let Some((page, mix)) = read.filter(|(_, mix)| page_key(&mix[..], rate, &model) == next.key) else { break };
                    lent.push(Lent { index: index + lent.len(), page, mix, proven: false });
                }
                return lent;
            }
        }
        Vec::new()
    }

    /// The holding place.
    pub(crate) fn home(&self) -> &Path {
        &self.home
    }

    /// The session's folder as the place names it.
    pub(crate) fn named_folder(&self) -> Option<&Path> {
        self.named_folder.as_deref()
    }

    /// The stem files this instance's list names, and those it is still to read.
    fn own_files(&self) -> BTreeSet<Key> {
        self.list.entries.values().chain(self.waiting.values().filter_map(|pending| pending.choices().first())).map(|entry| entry.file).collect()
    }

    /// One step of moving this instance's stems to `to` (a folder the user chose, or the holding
    /// place): one stem file a call, from wherever it is (the session's folder or the holding
    /// place), as a second name on the same drive or a copy, each checked by its name's hash where
    /// it arrived; then the list there, checked. `placed` collects what was put there. Ok(true)
    /// while there is more, Ok(false) once all is there, Err with the reason in the user's words.
    /// Nothing at a name there that is not the store's own is replaced.
    pub(crate) fn move_step(&mut self, to: &Path, placed: &mut Vec<PathBuf>) -> Result<bool, String> {
        // What is still to be read comes first: the list there must name every page.
        if !self.identify(false) || self.waiting() > 0 {
            return Ok(true);
        }
        // The holding place is the store's own: made here, as for the first stems kept in it.
        if to == self.home {
            let _ = fs::create_dir_all(&self.home);
        }
        if !to.is_dir() {
            return Err("the folder is not there".into());
        }
        // Each file there is taken for the instance's only when it is whole (`whole`), read once.
        let mut there = match self.whole_at.take() {
            Some((dir, there)) if dir == to => there,
            _ => BTreeSet::new(),
        };
        let missing = self.own_files().into_iter().find(|file| {
            if !there.contains(file) && whole(to, file) {
                there.insert(*file);
            }
            !there.contains(file)
        });
        self.whole_at = Some((to.to_path_buf(), there));
        let Some(file) = missing else {
            // What was seen whole there may have gone since (another open copy of this instance
            // took back what it placed, or a hand): the list names only what is there, so look
            // again.
            if self.whole_at.as_ref().is_some_and(|(_, there)| there.iter().any(|file| fs::symlink_metadata(stems_path(to, file)).is_err())) {
                self.whole_at = None;
                return Ok(true);
            }
            let home = self.home.clone();
            let path = list_path(to, &self.identifier);
            if self.list_before.as_ref().is_none_or(|(before, _)| *before != path) {
                // A list there that cannot be read whole is not replaced: `write_list` refuses it.
                let bytes = fs::symlink_metadata(&path).is_ok().then(|| read_own(&path, list_most(ANY_PAGES))).flatten();
                self.list_before = Some((path, bytes));
            }
            match write_list(&home, to, &self.identifier, &self.list, &self.gone, self.pages, !self.installed.is_empty()) {
                Ok(bytes) => {
                    self.knew(to, &bytes);
                    self.list_wrote = Some(bytes);
                    self.hold_list(&list_path(to, &self.identifier));
                }
                // A place that cannot be written (a read-only copy of the session) may hold every
                // file already, and this instance's list naming them all: the move is there, and
                // that list is this object's to hold.
                Err(_) if placed.is_empty() && self.listed_whole(to) => {
                    self.hold_list(&list_path(to, &self.identifier));
                    return Ok(false);
                }
                Err(error) => return Err(error.to_string()),
            }
            return match read_list(&list_path(to, &self.identifier), self.pages) {
                Some(_) => Ok(false),
                None => Err("the list written there did not check".into()),
            };
        };
        let destination = stems_path(to, &file);
        if fs::symlink_metadata(&destination).is_ok() {
            return Err("a file there has the name of one of the stem files and is not that file".into());
        }
        let source = self.dirs().map(|dir| stems_path(dir, &file)).find(|path| stem_entries(path).is_some()).ok_or("a stem file of this instance is missing")?;
        if fs::hard_link(&source, &destination).is_err() {
            let bytes = read_own(&source, STEMS_MOST).ok_or("a stem file could not be read")?;
            put_new(to, &format!("{}.stems", hex(&file)), &bytes).map_err(|error| error.to_string())?;
        }
        placed.push(destination.clone());
        if !whole(to, &file) {
            return Err("a stem file did not arrive whole".into());
        }
        if let Some((_, there)) = &mut self.whole_at {
            there.insert(file);
        }
        Ok(true)
    }

    /// A move that did not complete, or was called off: `to` is left as it was before the move.
    /// This instance's list there is put back as it was (none, or the older one) only if it is
    /// still the one the move wrote: another object with this identifier (a duplicated track) may
    /// have written it since, and then the newer list stays. The files the move put there go,
    /// unless a list that stays there names them (one that cannot be read may: then they all stay).
    pub(crate) fn take_back(&mut self, to: &Path, placed: &[PathBuf]) {
        // What the move saw whole there is not there any more: a move tried again looks again.
        self.whole_at = None;
        let Ok(_one) = publication(&self.home) else { return };
        let own = list_path(to, &self.identifier);
        let wrote = self.list_wrote.take();
        let restore = self.list_before.take().filter(|(path, _)| *path == own && wrote.is_some() && fs::symlink_metadata(path).is_ok() && read_own(path, list_most(ANY_PAGES)) == wrote);
        let mut held = Vec::new();
        if let Some(named_there) = named_in(to, restore.as_ref().map(|_| own.as_path())) {
            // A copy another instance holds (one it took as its own and has not listed yet, or a
            // child process that inherited the lock between fork and exec) stays for now, as in
            // `remove_files`, and is tried again (`take_back_held`).
            for path in placed {
                if key_of(path).is_some_and(|key| !named_there.contains(&key)) && self.unlink_unheld(path, false).is_none() {
                    held.push(path.clone());
                }
            }
        }
        if let Some((path, before)) = restore {
            // What is there now is not what this object wrote.
            if let Ok(dir) = fs::canonicalize(to) {
                self.known.remove(&dir);
            }
            // None there before: removed only while no other open copy holds it (one that opened
            // since read it, and uses it).
            let _ = match before {
                Some(bytes) => put(to, &format!("{}.list", hex(&self.identifier)), &bytes).is_ok(),
                None => {
                    if self.unlink_list_unheld(&path).is_none() {
                        // Held a moment (a child process between fork and exec holds every lock
                        // of its parent), or by an open copy that uses it: tried again.
                        self.list_back = wrote.as_ref().map(|bytes| (path.clone(), hash(&[bytes.as_slice()])));
                    }
                    true
                }
            };
        }
        if self.list_back.is_some() {
            self.take_again.get_or_insert((Instant::now() + self.again(), 0));
        }
        if !held.is_empty() {
            let own_then = fs::read(&own).ok().map(|bytes| hash(&[&bytes]));
            let from = self.write_dir();
            self.held_copies.extend(held.into_iter().map(|path| (path, (own_then, from.clone()))));
            self.take_again.get_or_insert((Instant::now() + self.again(), 0));
        }
    }

    /// This object read or wrote `bytes` as the instance's list in `dir`.
    fn knew(&mut self, dir: &Path, bytes: &[u8]) {
        if let Ok(dir) = fs::canonicalize(dir) {
            self.known.insert(dir, hash(&[bytes]));
        }
    }

    fn known(&self, dir: &Path) -> Option<Key> {
        self.known.get(&fs::canonicalize(dir).ok()?).copied()
    }

    /// The last move step wrote the list there (else that place, which cannot be written, held
    /// every file and the list already: `move_step`).
    pub(crate) fn list_written(&self) -> bool {
        self.list_wrote.is_some()
    }

    /// This instance's list in `to` names every file of its own.
    fn listed_whole(&self, to: &Path) -> bool {
        let Some(list) = read_list(&list_path(to, &self.identifier), self.pages) else { return false };
        let named: BTreeSet<Key> = list.entries.into_values().map(|entry| entry.file).collect();
        self.own_files().iter().all(|file| named.contains(file))
    }

    /// Copies a take-back found held wait to be tried again (`take_back_held`).
    pub(crate) fn taking_back(&self) -> bool {
        (!self.held_copies.is_empty() || self.list_back.is_some()) && self.take_again.is_none_or(|(at, _)| Instant::now() >= at)
    }

    /// Tries again the copies a take-back found held: once a second, `LEAVE_TRIES` times, then they
    /// are left for Clean up. One that a list beside it names by then stays (the instance that held
    /// it listed it, or a later move of this one arrived there); this instance's list as the
    /// take-back left it does not count, as in `take_back`.
    pub(crate) fn take_back_held(&mut self) {
        let Ok(_one) = publication(&self.home) else { return };
        if let Some((path, wrote)) = self.list_back.take() {
            // Only while it is what the move wrote: else another copy wrote it since, and it stays.
            if fs::read(&path).ok().map(|bytes| hash(&[&bytes])) == Some(wrote) && self.unlink_list_unheld(&path).is_none() {
                self.list_back = Some((path, wrote));
            }
        }
        for (path, (own_then, from)) in std::mem::take(&mut self.held_copies) {
            let Some((dir, key)) = path.parent().zip(key_of(&path)) else { continue };
            let own = list_path(dir, &self.identifier);
            let unchanged = fs::read(&own).ok().map(|bytes| hash(&[&bytes])) == own_then;
            match named_in(dir, unchanged.then_some(own.as_path())) {
                Some(named) if named.contains(&key) => {}
                Some(_) if self.unlink_unheld(&path, false).is_some() => {}
                _ => {
                    self.held_copies.insert(path, (own_then, from));
                }
            }
        }
        let tries = self.take_again.map_or(0, |(_, tries)| tries) + 1;
        self.take_again = ((!self.held_copies.is_empty() || self.list_back.is_some()) && tries < LEAVE_TRIES).then(|| (Instant::now() + self.again(), tries));
        if self.take_again.is_none() {
            // Held all that time: an open copy uses it, and it stays.
            self.list_back = None;
        }
        if self.take_again.is_none() && !self.held_copies.is_empty() {
            // Still held: they wait for their bucket (`retry_stranded`).
            for (path, (own_then, from)) in std::mem::take(&mut self.held_copies) {
                self.strand(&path, &from, own_then, true);
            }
            self.keep_leaving();
        }
    }

    /// Keeps `path` waiting for its bucket (`Stranded`).
    fn strand(&mut self, path: &Path, guard: &Path, was: Option<Key>, back: bool) {
        let Some((dir, name)) = path.parent().zip(path.file_name()) else { return };
        let path = fs::canonicalize(dir).map_or_else(|_| path.to_path_buf(), |dir| dir.join(name));
        let guard = fs::canonicalize(guard).unwrap_or_else(|_| guard.to_path_buf());
        self.strand_seq += 1;
        self.stranded.insert(path, Stranded { guard, was, back, seq: self.strand_seq });
        if self.stranded.len() > STRANDED_MOST {
            if let Some(oldest) = self.stranded.iter().min_by_key(|(_, entry)| entry.seq).map(|(path, _)| path.clone()) {
                self.stranded.remove(&oldest);
            }
        }
    }

    /// Copies left held after their tries wait to be tried again (`retry_stranded`).
    pub(crate) fn stranding(&self) -> bool {
        !self.stranded.is_empty() && self.strand_at.is_none_or(|at| Instant::now() >= at)
    }

    /// Tries again the copies left held after their tries, cheapest first, and without the
    /// publication lock: one try of each bucket, no waiting (a held one keeps all its copies
    /// waiting); this instance's list beside the copy (`was`); the lists that count; the read of
    /// the copy whole at its guard. Then, under the lock (once a pass, and never through a read),
    /// again what may have changed meanwhile, and the unlink, which tries the bucket again. Only
    /// in folders the worker's look reached (home, and approved folders not `unreachable`), and
    /// lists are read only there. A take-back's copy in a folder counts the lists beside it but
    /// this instance's own (`take_back`); any other copy counts every place's lists but the
    /// guard's (a list in a folder may name a stem file that fell back to home), so it waits
    /// while a folder was not reached (`all`). Bounded per pass.
    pub(crate) fn retry_stranded(&mut self, unreachable: &[PathBuf], all: bool) {
        // Which lists count: those beside the copy but its own, or every place's but the guard's.
        type Rule = (Option<PathBuf>, Option<PathBuf>);
        self.strand_at = Some(Instant::now() + if self.quick { Duration::from_millis(500) } else { STRAND_EVERY });
        let (home, id) = (fs::canonicalize(&self.home).unwrap_or_else(|_| self.home.clone()), self.identifier);
        let approved = approved_folders(&self.home);
        let reached: Vec<&PathBuf> = approved.iter().filter(|folder| !unreachable.contains(folder)).collect();
        let covered = |dir: &Path| dir == home || reached.iter().any(|folder| *folder == dir);
        // The places: home, the approved folders as approved (canonical), and the session's
        // folder, which the look reached when `all`.
        let mut places: Vec<PathBuf> = [home.clone()].into_iter().chain(reached.iter().map(|folder| (*folder).clone())).collect();
        if all {
            places.extend(self.folder.as_deref().and_then(|folder| fs::canonicalize(folder).ok()));
        }
        places.sort();
        places.dedup();
        let lists = |rule: &Rule| match rule {
            (Some(dir), _) => named_in(dir, Some(&list_path(dir, &id))),
            (None, except) => names_in(places.iter().filter(|place| Some(*place) != except.as_ref()).map(PathBuf::as_path)),
        };
        let mut buckets: BTreeMap<u8, Vec<PathBuf>> = BTreeMap::new();
        for path in self.stranded.keys() {
            buckets.entry(lock_bucket(path).unwrap_or(0)).or_default().push(path.clone());
        }
        let order: Vec<u8> = buckets.keys().copied().filter(|bucket| *bucket >= self.strand_from).chain(buckets.keys().copied().filter(|bucket| *bucket < self.strand_from)).collect();
        let mut named: BTreeMap<Rule, Option<BTreeSet<Key>>> = BTreeMap::new();
        // Copies read whole at their guard, with what the guard's file was then.
        let mut ready: Vec<(PathBuf, Rule, (u64, u64))> = Vec::new();
        let (mut reads, mut changed) = (0, false);
        'pass: for (tried, bucket) in order.into_iter().enumerate() {
            if tried == STRAND_BUCKETS {
                break;
            }
            self.strand_from = bucket.wrapping_add(1);
            let had = self.pins.remove(&bucket).is_some();
            let free = open_bucket(&self.home, bucket).ok().is_some_and(|lock| lock.try_lock().is_ok());
            if had {
                self.pin_bucket(bucket);
            }
            if !free {
                continue;
            }
            for path in &buckets[&bucket] {
                let Some(entry) = self.stranded.get(path).cloned() else { continue };
                let Some((dir, key)) = path.parent().zip(key_of(path)) else {
                    self.stranded.remove(path);
                    changed = true;
                    continue;
                };
                let beside = entry.back && dir != home;
                if !covered(dir) || !covered(&entry.guard) || (!beside && !all) {
                    continue;
                }
                // The guard as the places are kept (canonical); it was reached, so it answers.
                let rule: Rule = if beside { (Some(dir.to_path_buf()), None) } else { (None, (!entry.back).then(|| fs::canonicalize(&entry.guard).unwrap_or_else(|_| entry.guard.clone()))) };
                if fs::symlink_metadata(path).is_err() || list_hash(dir, &id) != entry.was {
                    self.stranded.remove(path);
                    changed = true;
                    continue;
                }
                match named.entry(rule.clone()).or_insert_with(|| lists(&rule)) {
                    // A list that cannot be read may name it: it waits.
                    None => continue,
                    // Named by a list now (the instance that held it listed it): it stays.
                    Some(names) if names.contains(&key) => {
                        self.stranded.remove(path);
                        changed = true;
                        continue;
                    }
                    Some(_) => {}
                }
                if reads == STRAND_READS {
                    break 'pass;
                }
                reads += 1;
                let seen = guard_seen(&entry.guard, &key);
                if let Some(seen) = seen.filter(|_| whole(&entry.guard, &key)) {
                    ready.push((path.clone(), rule, seen));
                }
            }
        }
        if !ready.is_empty() {
            if let Ok(_one) = publication(&self.home) {
                // What may have changed since, read again: the lists, this instance's list beside
                // the copy, and the guard's file (a stem file's name is its content's hash and is
                // never written over: one that is still there, as it was, is still whole).
                let mut named: BTreeMap<Rule, Option<BTreeSet<Key>>> = BTreeMap::new();
                for (path, rule, seen) in ready {
                    let Some(entry) = self.stranded.get(&path).cloned() else { continue };
                    let Some((dir, key)) = path.parent().zip(key_of(&path)) else { continue };
                    if guard_seen(&entry.guard, &key) != Some(seen) {
                        continue;
                    }
                    if fs::symlink_metadata(&path).is_err() || list_hash(dir, &id) != entry.was {
                        self.stranded.remove(&path);
                        changed = true;
                        continue;
                    }
                    match named.entry(rule.clone()).or_insert_with(|| lists(&rule)) {
                        None => continue,
                        Some(names) if names.contains(&key) => {
                            self.stranded.remove(&path);
                            changed = true;
                            continue;
                        }
                        Some(_) => {}
                    }
                    if self.unlink_unheld(&path, false).is_some() {
                        self.stranded.remove(&path);
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.keep_leaving();
        }
    }

    /// The move to `to` (a folder, or the holding place) is complete: the stems are kept there from
    /// now on, and this instance's list and copies in the old place go, as Remove takes them,
    /// except that the new place's lists do not hold them there.
    pub(crate) fn arrive(&mut self, to: Option<PathBuf>) {
        // Copies a take-back left held there are not tried again: the list this move wrote there
        // may be the one the take-back left, byte for byte, and name them. What no list names
        // there is Clean up's.
        let there = fs::canonicalize(to.as_deref().unwrap_or(&self.home)).ok();
        self.held_copies.retain(|path, _| path.parent().and_then(|dir| fs::canonicalize(dir).ok()) != there);
        self.stranded.retain(|path, _| path.parent().map(Path::to_path_buf) != there);
        // The old places: where it wrote until now, and every place it may write to that holds its
        // list (the holding place's, from before the session's folder was approved, or after the
        // folder could not be written). Worked out now, the folder the move went to may be one of
        // them, already approved by the choice: it is not cleared.
        // The place the move leaves goes, as the user asked; another only while its list is the one
        // this object last read or wrote there (an older save of the project, or a copy with the
        // same identifier, may have worked there since). Each goes only while its list stays as it
        // is now (`clear_places`).
        let old = self.write_dir();
        let olds: Vec<(PathBuf, Option<Key>)> = [Some(self.home.clone()), self.approved().map(Path::to_path_buf)]
            .into_iter()
            .flatten()
            .filter_map(|dir| {
                let now = list_hash(&dir, &self.identifier);
                (dir == old || (now.is_some() && now == self.known(&dir))).then_some((dir, now))
            })
            .collect();
        self.set_folder(to);
        let new = self.write_dir();
        let same = |a: &Path, b: &Path| fs::canonicalize(a).ok() == fs::canonicalize(b).ok();
        if olds.iter().any(|(old, _)| !same(old, &new)) {
            // A clearing put off because a lock was held stays wanted (the session held the record
            // of the place it cleared for); one not begun yet goes, as before.
            if self.leave_again.is_none() {
                self.leaving.clear();
            }
            self.leaving.extend(olds);
            self.leaving.retain(|place, _| !same(place, &new));
            self.leave_to = Some(new);
        }
        self.keep_leaving();
        self.whole_at = None;
        (self.list_before, self.list_wrote) = (None, None);
        self.dirty = true;
    }

    /// The clearings still to do outlive this object (the plug-in closed, prepared again, or
    /// another instance loaded before they were done): kept in the holding place, in
    /// `<identifier>.leaving` (the new place, then each old one after the hash of its list, or `-`;
    /// paths in hexadecimal, so that any path is kept), until they are done.
    fn keep_leaving(&self) {
        let path = self.home.join(format!("{}.leaving", hex(&self.identifier)));
        let olds: Vec<String> = self.leaving.iter().filter_map(|(place, was)| Some(format!("{} {}", was.map_or_else(|| "-".to_string(), |was| hex(&was)), path_text(place)?))).collect();
        let mut lines: Vec<String> = match self.leave_to.as_deref().and_then(path_text).filter(|_| !olds.is_empty()) {
            Some(to) => [to].into_iter().chain(olds).collect(),
            None => self.unresumed.iter().flat_map(|text| text.lines().map(str::to_string)).collect(),
        };
        let mut waiting: Vec<(&PathBuf, &Stranded)> = self.stranded.iter().collect();
        waiting.sort_by_key(|(_, entry)| entry.seq);
        let waiting: Vec<String> = waiting.into_iter().filter_map(|(copy, entry)| Some(format!("+ {} {} {} {}", entry.was.map_or_else(|| "-".to_string(), |was| hex(&was)), if entry.back { "b" } else { "c" }, path_text(&entry.guard)?, path_text(copy)?))).collect();
        if lines.is_empty() && !waiting.is_empty() {
            // No clearing: a first line that names no place.
            lines.push("-".to_string());
        }
        let mut size: usize = lines.iter().chain(&waiting).map(|line| line.len() + 1).sum();
        lines.extend(waiting.into_iter().skip_while(|line| {
            let over = size > LEAVING_MOST;
            if over {
                size -= line.len() + 1;
            }
            over
        }));
        if lines.is_empty() {
            let _ = fs::remove_file(path);
        } else {
            let _ = put(&self.home, &format!("{}.leaving", hex(&self.identifier)), lines.join("\n").as_bytes());
        }
    }

    /// The clearings an earlier object of this instance left (`keep_leaving`): taken up while the
    /// place written to now is the one they were for. Else (the session names another place, an
    /// older version of the project) nothing is cleared, and they stay for later.
    fn resume_leaving(&mut self) {
        let path = self.home.join(format!("{}.leaving", hex(&self.identifier)));
        let Some(text) = read_whole(&path, LEAVING_MOST as u64).and_then(|bytes| String::from_utf8(bytes).ok()) else { return };
        // The copies waiting for their bucket are taken up whatever place the session names.
        let (waiting, rest): (Vec<&str>, Vec<&str>) = text.lines().partition(|line| line.starts_with("+ "));
        let parse = |line: &str| -> Option<(PathBuf, PathBuf, Option<Key>, bool)> {
            let fields: Vec<&str> = line.get(2..)?.split(' ').collect();
            let [was, kind, guard, copy] = fields[..] else { return None };
            let was = if was == "-" { None } else { Some(unhex(was)?.try_into().ok()?) };
            Some((path_from(copy)?, path_from(guard)?, was, kind == "b"))
        };
        for (copy, guard, was, back) in waiting.into_iter().filter_map(parse) {
            self.strand_seq += 1;
            self.stranded.insert(copy, Stranded { guard, was, back, seq: self.strand_seq });
        }
        let mut lines = rest.iter().copied();
        let Some(to) = lines.next().and_then(path_from) else { return };
        let same = |a: &Path, b: &Path| fs::canonicalize(a).ok() == fs::canonicalize(b).ok();
        if !same(&to, &self.write_dir()) {
            self.unresumed = Some(rest.join("\n"));
            return;
        }
        self.leaving = lines
            .filter_map(|line| {
                let (was, place) = line.split_once(' ')?;
                let was = if was == "-" { None } else { Some(unhex(was)?.try_into().ok()?) };
                Some((path_from(place)?, was))
            })
            .filter(|(place, _)| !same(place, &to))
            .collect();
        self.leave_to = Some(to);
    }

    /// When a held list or copy is tried again.
    fn again(&self) -> Duration {
        if self.quick { Duration::from_millis(50) } else { Duration::from_secs(1) }
    }

    /// The old place of the last move waits to be cleared (`leave`).
    pub(crate) fn leaving(&self) -> bool {
        // Not before its list is read: the clearing removes only what the list names.
        !self.leaving.is_empty() && self.identified && self.leave_again.is_none_or(|(at, _)| Instant::now() >= at)
    }

    /// Clears the old place of the last move: once the session holds the record that names the
    /// new one, so that a saved session never names a place that was emptied. Another move before
    /// that leaves the older place as it is (its files are then only removed by Clean up).
    pub(crate) fn leave(&mut self) {
        let Some(new) = self.leave_to.clone() else { return };
        let mut olds = std::mem::take(&mut self.leaving);
        let tries = self.leave_again.map_or(0, |(_, tries)| tries) + 1;
        if self.clear_places(&mut olds, &new, tries >= LEAVE_TRIES) {
            // A list's lock was held a moment (by another instance, or by a child process the
            // host started, which holds every lock of its parent until its program runs): again
            // in a second, through any move meanwhile. The list would name the old copies, and
            // keep them, for good. Held all that time, it is another open copy of this
            // instance's, and it stays.
            self.leaving = olds;
            self.leave_again = Some((Instant::now() + self.again(), tries));
        } else {
            self.leave_again = None;
        }
        self.keep_leaving();
    }

    /// This instance's lists in `olds` go first, all of them, then its copies there that no list
    /// names but those in `new`. True when a list's lock, or a copy's, was held and it is to be
    /// tried again (never on the `last` try, which takes the copies no other list names and leaves
    /// the rest).
    fn clear_places(&mut self, places: &mut BTreeMap<PathBuf, Option<Key>>, new: &Path, last: bool) -> bool {
        let files = self.own_files();
        let mut put_off = false;
        if let Ok(_one) = publication(&self.home) {
            // A place whose list is not the one it is cleared with (an older save of the project, or
            // a copy with the same identifier, worked there since) is left as it is.
            places.retain(|place, was| list_hash(place, &self.identifier) == *was);
            let olds: Vec<(PathBuf, PathBuf)> = places.keys().filter_map(|old| Some((old.clone(), fs::canonicalize(old).ok()?))).collect();
            let mut held = false;
            for (place, old) in &olds {
                let own = list_path(old, &self.identifier);
                if fs::symlink_metadata(&own).is_ok() {
                    match self.unlink_list_unheld(&own) {
                        None => held = true,
                        // Its list gone, a place tried again is cleared without one.
                        Some(_) => {
                            places.insert(place.clone(), list_hash(old, &self.identifier));
                        }
                    }
                }
            }
            let olds: Vec<PathBuf> = olds.into_iter().map(|(_, old)| old).collect();
            if held && !last {
                put_off = true;
            } else if let Some(named) = self.named_except(Some(new)) {
                // A list that cannot be read may name them (`named_except` is none): the old
                // copies stay.
                for old in &olds {
                    // Only what is whole at the new place now: no cache of what was seen there (a
                    // move's, or another open copy's) costs a stem file.
                    let paths: Vec<PathBuf> = files.iter().filter(|file| !named.contains(*file) && whole(new, file)).map(|file| stems_path(old, file)).collect();
                    let done = self.remove_files(old, paths.clone());
                    // A copy held a moment is tried again, as a list is; after the last try it
                    // waits for its bucket (`retry_stranded`).
                    put_off |= done.left > 0 && !last;
                    if done.left > 0 && last {
                        let was = list_hash(old, &self.identifier);
                        for path in paths.iter().filter(|path| fs::symlink_metadata(path).is_ok()) {
                            self.strand(path, new, was, false);
                        }
                    }
                }
            }
        }
        put_off
    }

    /// Unlinks `path` (`unlink_checked`) unless another open instance holds its bucket: `None` then.
    /// Its own hold on that bucket would keep it from its own file: let go for that moment only,
    /// and taken again, so that no other file of its own is left to another instance's sweep.
    fn unlink_unheld(&mut self, path: &Path, list: bool) -> Option<bool> {
        let bucket = lock_bucket(path)?;
        let had = self.pins.remove(&bucket).is_some();
        let free = open_bucket(&self.home, bucket).ok().filter(|lock| lock.try_lock().is_ok());
        let done = free.as_ref().map(|_| unlink_checked(path, list));
        drop(free);
        if had {
            self.pin_bucket(bucket);
        }
        done
    }

    /// "Remove": this instance's list goes from its folders, then the stem files it named that no
    /// list in any place names (`named_anywhere`). A list another open copy of this instance holds
    /// stays, and so do its files; so does a file another open instance holds, and anything that
    /// is not a file of the store's own as eviction judges it, checked on the handle that is then
    /// removed (`unlink_checked`). All of it while no list is published (`publication`). What is
    /// analysed from now on is kept again.
    pub(crate) fn remove(&mut self) -> Removal {
        let files = self.own_files();
        let mut done = Removal::default();
        let dirs: Vec<PathBuf> = [Some(self.home.clone()), self.approved().map(Path::to_path_buf)].into_iter().flatten().filter_map(|dir| fs::canonicalize(dir).ok()).collect();
        let Ok(_one) = publication(&self.home) else {
            done.left += 1;
            return done;
        };
        // Its own holds would keep it from its own files; let go only once nothing can stop it.
        self.pins.clear();
        self.held_lists.clear();
        self.list_holds.clear();
        for dir in &dirs {
            let own = list_path(dir, &self.identifier);
            if fs::symlink_metadata(&own).is_err() {
                continue;
            }
            if self.unlink_list_waiting(&own) == Some(true) {
                done.removed += 1;
            } else {
                done.left += 1;
            }
        }
        let Some(named) = self.named_anywhere() else {
            // A list that cannot be read may name any of them: they stay, and the page says so.
            done.left += files.len();
            self.list.entries.clear();
            self.waiting.clear();
            (self.gone, self.dirty, self.others, self.kept) = (BTreeSet::new(), false, None, KEPT_NOTHING);
            return done;
        };
        for dir in &dirs {
            done.add(self.remove_files(dir, files.iter().filter(|file| !named.contains(*file)).map(|file| stems_path(dir, file)).collect()));
        }
        self.list.entries.clear();
        self.waiting.clear();
        (self.gone, self.dirty, self.others, self.kept) = (BTreeSet::new(), false, None, KEPT_NOTHING);
        done
    }

    /// Removes the stem files in the session's folder that no list in any place names.
    pub(crate) fn remove_unused(&mut self) -> Removal {
        let Some(folder) = self.approved().and_then(|folder| fs::canonicalize(folder).ok()) else { return Removal::default() };
        let Ok(_one) = publication(&self.home) else { return Removal { removed: 0, left: 1 } };
        let Some(named) = self.named_anywhere() else { return Removal { removed: 0, left: 1 } };
        let unused = newest(&folder, ".stems").into_iter().map(|file| file.2).filter(|path| key_of(path).is_some_and(|key| !named.contains(&key))).collect();
        self.remove_files(&folder, unused)
    }

    /// The stem files that a list in any place names: the holding place, every approved folder,
    /// and this instance's folders; `None` when a list there cannot be read (`names_in`).
    fn named_anywhere(&self) -> Option<BTreeSet<Key>> {
        self.named_except(None)
    }

    /// As `named_anywhere`, without the lists in `except`.
    fn named_except(&self, except: Option<&Path>) -> Option<BTreeSet<Key>> {
        let except = except.and_then(|dir| fs::canonicalize(dir).ok());
        // A place that cannot be reached (a drive unplugged, a folder renamed away) may hold a list
        // naming stems that fell back to the holding place: like a list that cannot be read, it
        // stops every removal that relies on lists; so does another folder at an approved one's
        // path (`reached_as`): the lists of the folder approved, wherever it is, are not read.
        let mut places: Vec<PathBuf> = [self.home.clone()].into_iter().chain(approvals(&self.home).into_iter().map(|(path, what)| is_folder(&path, &what).then_some(path)).collect::<Option<Vec<_>>>()?).chain(self.folder.clone()).map(|dir| fs::canonicalize(dir).ok()).collect::<Option<_>>()?;
        places.retain(|dir| Some(dir) != except.as_ref());
        places.sort();
        places.dedup();
        names_in(places.iter().map(PathBuf::as_path))
    }

    /// Removes those of `paths` that no open instance holds (the holding place's locks, as
    /// eviction takes them) and that are the store's own stem files.
    fn remove_files(&mut self, dir: &Path, paths: Vec<PathBuf>) -> Removal {
        let mut done = Removal::default();
        for path in paths.into_iter().filter(|path| fs::symlink_metadata(path).is_ok() && path.parent() == Some(dir)) {
            if self.unlink_unheld(&path, false) == Some(true) {
                done.removed += 1;
            } else {
                done.left += 1;
            }
        }
        done
    }

    /// Keeps the holding place to its limit. Never the session's folder.
    pub(crate) fn sweep(&self) -> u64 {
        let mut held = self.held_lists.clone();
        held.extend(self.list.entries.values().chain(self.waiting.values().filter_map(|pending| pending.choices().first())).map(|entry| stems_path(&self.home, &entry.file)));
        held.insert(list_path(&self.home, &self.identifier));
        sweep(&self.home, HOLDING_PLACE_LIMIT, &held, self.pages)
    }
}

/// The guard's stem file for `key` as it is now (its length and which file it is: a read marks
/// its time), to tell whether it was replaced.
fn guard_seen(guard: &Path, key: &Key) -> Option<(u64, u64)> {
    let data = fs::symlink_metadata(stems_path(guard, key)).ok()?;
    #[cfg(unix)]
    let which = std::os::unix::fs::MetadataExt::ino(&data);
    #[cfg(not(unix))]
    let which = data.created().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as u64;
    Some((data.len(), which))
}

/// Tests only (store_rules, which builds this file as its own module): the copies waiting.
#[cfg(test)]
#[allow(dead_code)]
impl Disk {
    pub(crate) fn named_anywhere_for_test(&self) -> Option<Vec<String>> {
        self.named_anywhere().map(|names| names.iter().map(|key| hex(key)).collect())
    }
    pub(crate) fn strand_for_test(&mut self, path: &Path, guard: &Path, back: bool) {
        self.strand(path, guard, None, back);
    }
    pub(crate) fn stranded_for_test(&self) -> Vec<PathBuf> {
        self.stranded.keys().cloned().collect()
    }
    pub(crate) fn strand_from_for_test(&self) -> u8 {
        self.strand_from
    }
    pub(crate) fn keep_leaving_for_test(&self) {
        self.keep_leaving();
    }
    pub(crate) fn resume_leaving_for_test(&mut self) {
        self.resume_leaving();
    }
}

/// An identifier for a new instance: nothing about it matters but that no other has it.
fn new_identifier() -> [u8; 12] {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let here = &COUNT as *const AtomicU64 as usize;
    let unique = hash(&[&now.to_le_bytes(), &std::process::id().to_le_bytes(), &COUNT.fetch_add(1, Relaxed).to_le_bytes(), &here.to_le_bytes()]);
    let mut identifier = [0; 12];
    identifier.copy_from_slice(&unique[..12]);
    identifier
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_exclusive_create_leaves_the_other_writers_file() {
        let dir = std::env::temp_dir().join(hex(&new_identifier()));
        fs::create_dir(&dir).unwrap();
        let part = dir.join("writer.part");
        let final_name = dir.join("written.stems");
        fs::write(&part, b"other writer").unwrap();
        assert_eq!(publish(&part, &final_name, b"new writer", true).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&part).unwrap(), b"other writer");
        assert!(!final_name.exists());
        fs::remove_dir_all(dir).unwrap();
    }
    /// A write never makes a folder that is gone: one renamed away, or a drive unplugged between
    /// the check before a write and the write (on macOS a folder made then under /Volumes would
    /// take the drive's place on the startup disk). The write fails; the folder stays gone.
    #[test]
    fn a_write_never_makes_a_folder_that_is_gone() {
        let dir = std::env::temp_dir().join(hex(&new_identifier()));
        fs::create_dir(&dir).unwrap();
        let gone = dir.join("unplugged");
        assert!(put(&gone, "x.list", b"list").is_err(), "a list into a folder that is gone");
        assert!(put_new(&gone, "x.stems", b"stems").is_err(), "a stem file into a folder that is gone");
        assert!(!gone.exists(), "a write made the folder again");
        fs::remove_dir_all(dir).unwrap();
    }

    /// Another instance reads a list or a stem file as soon as it has its name: nothing of its
    /// writing may bar the read. (On Windows a lock bars every read of the file, under any of its
    /// names: one still held then made a list read as none, and a stem file's pages unreadable.)
    #[test]
    fn a_published_file_can_be_read_as_soon_as_it_has_its_name() {
        let dir = std::env::temp_dir().join(hex(&new_identifier()));
        fs::create_dir(&dir).unwrap();
        NAMED.set(Some(|path| assert_eq!(fs::read(path).ok().as_deref(), Some(&b"written"[..]), "{} could not be read under its name", path.display())));
        let written = (put(&dir, "x.list", b"written"), put(&dir, "x.list", b"written"), put_new(&dir, "x.stems", b"written"));
        NAMED.set(None);
        assert!(written.0.is_ok() && written.1.is_ok() && written.2.is_ok(), "{written:?}");
        fs::remove_dir_all(dir).unwrap();
    }
}
