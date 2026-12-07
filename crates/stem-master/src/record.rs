//! The module's part of the session's bytes (`olm_api::SessionData`): where the user wants the
//! session's stems kept, and the instance's identifier. About twenty bytes and the folder's path:
//!
//! | Field | Size | Meaning |
//! |---|---|---|
//! | mark and version | 4 + 1 bytes | "OLSM", 1. Another mark or version reads as no record |
//! | answer | 1 byte | 0 not asked yet, 1 a folder was chosen, 2 "keep them on this computer" |
//! | identifier | 12 bytes | the instance's own, made once at the first analysis; all zero: none yet |
//! | folder | 2 bytes of length (little-endian), then UTF-8 | the chosen folder, a plain absolute path of at most 4096 bytes; empty unless the answer is 1 |
//!
//! A record is a reference to check, never the truth: a preset a host saved carries the record of
//! its moment, so a folder that is not there, or holds no list for this identifier, is simply not
//! available. With ARA the same record is split by what it belongs to: the answer and the folder go
//! to the ARA document, the identifier to each audio source; the module does not know which fed it.

use std::path::PathBuf;

/// The first four bytes of a record.
pub const MARK: &[u8; 4] = b"OLSM";
/// The layout [`Record::encode`] writes and [`Record::decode`] reads.
pub const VERSION: u8 = 1;
const HEAD: usize = 4 + 1 + 1 + 12 + 2;
/// The longest folder a record holds, in bytes.
const MOST_FOLDER: usize = 4096;

/// A folder a record may hold: absolute, without `..` or `.`, without a NUL, at most `MOST_FOLDER` bytes.
pub(crate) fn plain(folder: &str) -> bool {
    use std::path::{Component, Path};
    let path = Path::new(folder);
    !folder.is_empty() && folder.len() <= MOST_FOLDER && !folder.contains('\0') && path.has_root()
        && path.components().all(|part| !matches!(part, Component::ParentDir | Component::CurDir))
}

/// What the user answered to "Where should this session's stems be kept?".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    /// Not asked yet: the stems stay in the holding place, and the page asks.
    #[default]
    NotAsked,
    /// A folder was chosen ([`Record::folder`]).
    Folder,
    /// "Keep them on this computer": the holding place, and the page asks no more.
    KeepHere,
}

/// The module's record in the session's bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub answer: Answer,
    /// The instance's identifier; `None` until the first analysis made one.
    pub identifier: Option<[u8; 12]>,
    /// The chosen folder: `Some` exactly when the answer is [`Answer::Folder`].
    pub folder: Option<PathBuf>,
}

impl Record {
    /// The bytes of this record, or `None` when it cannot be one: a folder that is not UTF-8 or
    /// not `plain`, a folder with another answer than [`Answer::Folder`], or that
    /// answer without one.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let folder = match (&self.answer, &self.folder) {
            (Answer::Folder, Some(folder)) => folder.to_str().filter(|text| plain(text))?.as_bytes(),
            (Answer::NotAsked | Answer::KeepHere, None) => &[][..],
            _ => return None,
        };
        let length = u16::try_from(folder.len()).ok()?;
        let mut bytes = Vec::with_capacity(HEAD + folder.len());
        bytes.extend_from_slice(MARK);
        bytes.push(VERSION);
        bytes.push(match self.answer {
            Answer::NotAsked => 0,
            Answer::Folder => 1,
            Answer::KeepHere => 2,
        });
        bytes.extend_from_slice(&self.identifier.unwrap_or([0; 12]));
        bytes.extend_from_slice(&length.to_le_bytes());
        bytes.extend_from_slice(folder);
        Some(bytes)
    }

    /// The record in `bytes`, or `None` for anything [`Self::encode`] would not have written:
    /// another mark or version, a length that is not exactly what follows, an unknown answer, a
    /// folder that is not UTF-8 or not `plain`, or a folder and an answer that do not go together. Never panics
    /// and allocates only the folder's path.
    pub fn decode(bytes: &[u8]) -> Option<Record> {
        if bytes.len() < HEAD || &bytes[0..4] != MARK || bytes[4] != VERSION {
            return None;
        }
        let answer = match bytes[5] {
            0 => Answer::NotAsked,
            1 => Answer::Folder,
            2 => Answer::KeepHere,
            _ => return None,
        };
        let mut identifier = [0u8; 12];
        identifier.copy_from_slice(&bytes[6..18]);
        let length = usize::from(u16::from_le_bytes([bytes[18], bytes[19]]));
        let folder = &bytes[HEAD..];
        if folder.len() != length {
            return None;
        }
        let folder = match (answer, folder.is_empty()) {
            (Answer::Folder, false) => Some(PathBuf::from(std::str::from_utf8(folder).ok().filter(|text| plain(text))?)),
            (Answer::NotAsked | Answer::KeepHere, true) => None,
            _ => return None,
        };
        Some(Record { answer, identifier: (identifier != [0; 12]).then_some(identifier), folder })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen() -> Record {
        Record { answer: Answer::Folder, identifier: Some(*b"abcdefghijkl"), folder: Some(PathBuf::from("/Music/Session/Stems ü")) }
    }

    #[test]
    fn records_round_trip_with_the_layout_of_the_design() {
        let bytes = chosen().encode().unwrap();
        assert_eq!(&bytes[0..4], b"OLSM");
        assert_eq!(bytes[4..6], [1, 1]);
        assert_eq!(&bytes[6..18], b"abcdefghijkl");
        let path = "/Music/Session/Stems ü".as_bytes();
        assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]) as usize, path.len());
        assert_eq!(&bytes[20..], path);
        assert_eq!(Record::decode(&bytes), Some(chosen()));
        // Not asked yet, before the first analysis: twenty bytes, all after the mark zero but the version.
        let fresh = Record::default().encode().unwrap();
        assert_eq!(fresh.len(), 20);
        assert_eq!(Record::decode(&fresh), Some(Record::default()));
        let kept = Record { answer: Answer::KeepHere, identifier: Some([7; 12]), folder: None };
        assert_eq!(Record::decode(&kept.encode().unwrap()), Some(kept));
    }

    #[test]
    fn what_encode_would_not_write_is_no_record() {
        let good = chosen().encode().unwrap();
        // Every cut, an extra byte, another mark, version or answer.
        for cut in 0..good.len() {
            assert_eq!(Record::decode(&good[..cut]), None, "cut at {cut}");
        }
        let mut longer = good.clone();
        longer.push(b'x');
        assert_eq!(Record::decode(&longer), None);
        for (at, value) in [(0, b'X'), (4, 2), (4, 0), (5, 3)] {
            let mut bad = good.clone();
            bad[at] = value;
            assert_eq!(Record::decode(&bad), None, "byte {at} = {value}");
        }
        // A folder that is not UTF-8.
        let mut latin = good[..18].to_vec();
        latin.extend_from_slice(&2u16.to_le_bytes());
        latin.extend_from_slice(&[0xFF, 0xFE]);
        assert_eq!(Record::decode(&latin), None);
        // A folder with another answer, and the answer "folder" without one.
        let mut kept_with_folder = good.clone();
        kept_with_folder[5] = 2;
        assert_eq!(Record::decode(&kept_with_folder), None);
        let empty_folder = Record { answer: Answer::NotAsked, ..Record::default() }.encode().unwrap();
        let mut folder_without = empty_folder.clone();
        folder_without[5] = 1;
        assert_eq!(Record::decode(&folder_without), None);
        // Nothing at all, and the SDK's own record in its place.
        assert_eq!(Record::decode(b""), None);
        assert_eq!(Record::decode(b"OPSD\x01\x00\x05\x00\x00\x00hello"), None);
    }

    #[test]
    fn a_record_that_cannot_be_one_is_not_written() {
        let no_folder = Record { answer: Answer::Folder, identifier: None, folder: None };
        assert_eq!(no_folder.encode(), None);
        let stray = Record { answer: Answer::KeepHere, identifier: None, folder: Some(PathBuf::from("/x")) };
        assert_eq!(stray.encode(), None);
        let long = Record { answer: Answer::Folder, identifier: None, folder: Some(PathBuf::from("/".repeat(70_000))) };
        assert_eq!(long.encode(), None);
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let latin = Record { answer: Answer::Folder, identifier: None, folder: Some(PathBuf::from(std::ffi::OsStr::from_bytes(b"/st\xe9ms"))) };
            assert_eq!(latin.encode(), None, "a folder that is not UTF-8 is not written");
        }
    }

    /// Review of the session storage, finding 11: a record's folder is a plain absolute path of a
    /// reasonable length, without a NUL: anything else is no record, either way.
    #[test]
    fn a_folder_that_is_not_a_plain_absolute_path_is_refused() {
        let long = format!("/{}", "a".repeat(4096));
        for folder in ["relative/Stems", "../Stems", "/Music/../Stems", "/Music/Ste\0ms", long.as_str()] {
            let record = Record { answer: Answer::Folder, identifier: None, folder: Some(PathBuf::from(folder)) };
            assert_eq!(record.encode(), None, "{folder:?}");
            let mut bytes = chosen().encode().unwrap();
            bytes.truncate(HEAD - 2);
            bytes.extend_from_slice(&(folder.len() as u16).to_le_bytes());
            bytes.extend_from_slice(folder.as_bytes());
            assert_eq!(Record::decode(&bytes), None, "{folder:?}");
        }
    }
}
