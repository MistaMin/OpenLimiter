//! The models folder, opened once and then used through that handle, so that every name is
//! resolved in that very folder: no symbolic link is followed at the folder or at any file in it,
//! a file the installer opens is a plain file with one link, owned by this user, and what it makes
//! is private to the user.
//!
//! Unix: the folder by `open(O_DIRECTORY | O_NOFOLLOW)`, its files by `openat` / `renameat` /
//! `unlinkat` relative to it; folders made `0700`, files `0600`, an install makes the models
//! folder `0700` again, and a file opened to be written is made `0600` again. Windows: the folder
//! is held open without delete sharing, so neither it nor a folder above it can be renamed or
//! replaced while it is used; its files are opened by `NtCreateFile` relative to that handle, a
//! reparse point (a link or a junction) is refused at the folder and opened as itself, never
//! followed, at every file. The files keep the access the user's `%LOCALAPPDATA%` gives them (the
//! user, SYSTEM and Administrators). The folders above the models folder are not checked for
//! links: the folder is opened once through them, by its path.
//!
//! A rename renames the file that was checked: Windows renames the open handle itself; Unix
//! refuses when `from` no longer names the open file, which in a `0700` folder only a process of
//! the same user can change between that check and the `renameat`.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// How a file is opened in the folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Read,
    /// Read and write, made when missing, never truncated by the open.
    Update,
    /// A new file: the name must not exist (`O_EXCL`, `CREATE_NEW`).
    CreateNew,
}

/// What a name in the folder is, without following a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub plain: bool,
    pub len: u64,
    pub modified: SystemTime,
}

pub(crate) struct Dir {
    #[cfg_attr(unix, allow(dead_code))]
    path: PathBuf,
    #[cfg(unix)]
    fd: std::os::fd::OwnedFd,
    #[cfg(windows)]
    handle: File,
}

fn refused(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, what.to_string())
}

#[cfg(unix)]
mod imp {
    use super::*;
    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::DirBuilderExt;

    fn c_path(path: &Path) -> io::Result<CString> {
        CString::new(path.as_os_str().as_bytes()).map_err(|_| refused("a NUL in the path"))
    }

    fn c_name(name: &str) -> io::Result<CString> {
        if name.is_empty() || name.contains('/') || name == "." || name == ".." {
            return Err(refused("not a plain name"));
        }
        CString::new(name).map_err(|_| refused("a NUL in the name"))
    }

    fn check(result: libc::c_int) -> io::Result<libc::c_int> {
        if result < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(result)
        }
    }

    fn fstat(fd: RawFd) -> io::Result<libc::stat> {
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        check(unsafe { libc::fstat(fd, &mut st) })?;
        Ok(st)
    }

    fn is(st: &libc::stat, kind: libc::mode_t) -> bool {
        (st.st_mode as libc::mode_t & libc::S_IFMT) == kind
    }

    fn mine(st: &libc::stat) -> bool {
        st.st_uid == unsafe { libc::geteuid() }
    }

    fn time_of(seconds: i64) -> SystemTime {
        u64::try_from(seconds).map_or(SystemTime::UNIX_EPOCH, |s| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s))
    }

    /// A plain file with one link, owned by this user: anything else is refused before use.
    fn check_plain(file: &File) -> io::Result<()> {
        let st = fstat(file.as_raw_fd())?;
        if !is(&st, libc::S_IFREG) || st.st_nlink != 1 || !mine(&st) {
            return Err(refused("not a plain private file"));
        }
        Ok(())
    }

    impl Dir {
        /// Opens the folder without following a link at it. `create`: make it (and missing
        /// folders above it, `0700`) and take the group's and others' access away (an install);
        /// otherwise it must exist.
        pub fn open(path: &Path, create: bool) -> io::Result<Dir> {
            if create {
                std::fs::DirBuilder::new().recursive(true).mode(0o700).create(path)?;
            }
            let c = c_path(path)?;
            let fd = check(unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) })?;
            let fd = unsafe { OwnedFd::from_raw_fd(fd) };
            let st = fstat(fd.as_raw_fd())?;
            if !is(&st, libc::S_IFDIR) || !mine(&st) {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the models folder is not the user's own"));
            }
            // Private: no access for the group or others; the owner's own bits stay (a folder
            // the user made read-only stays read-only).
            let mode = st.st_mode as libc::mode_t & 0o7777;
            if create && mode & 0o077 != 0 {
                check(unsafe { libc::fchmod(fd.as_raw_fd(), mode & 0o700) })?;
            }
            Ok(Dir { path: path.to_path_buf(), fd })
        }

        /// Opens a file of the folder (never a link; non-blocking, so a FIFO cannot stall the
        /// open) and checks it is a plain private file. New files are `0600`.
        pub fn file(&self, name: &str, mode: Mode) -> io::Result<File> {
            let c = c_name(name)?;
            let access = match mode {
                Mode::Read => libc::O_RDONLY,
                Mode::Update => libc::O_RDWR | libc::O_CREAT,
                Mode::CreateNew => libc::O_RDWR | libc::O_CREAT | libc::O_EXCL,
            };
            let flags = access | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
            let fd = check(unsafe { libc::openat(self.fd.as_raw_fd(), c.as_ptr(), flags, 0o600 as libc::c_uint) })?;
            let file = unsafe { File::from_raw_fd(fd) };
            check_plain(&file)?;
            if mode != Mode::Read {
                check(unsafe { libc::fchmod(fd, 0o600) })?;
            }
            // Plain files ignore O_NONBLOCK; cleared all the same.
            let status = check(unsafe { libc::fcntl(fd, libc::F_GETFL) })?;
            check(unsafe { libc::fcntl(fd, libc::F_SETFL, status & !libc::O_NONBLOCK) })?;
            Ok(file)
        }

        /// What a name is, without following a link; `None` when it does not exist.
        pub fn entry(&self, name: &str) -> io::Result<Option<Entry>> {
            let c = c_name(name)?;
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            if unsafe { libc::fstatat(self.fd.as_raw_fd(), c.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) } < 0 {
                let e = io::Error::last_os_error();
                return if e.kind() == io::ErrorKind::NotFound { Ok(None) } else { Err(e) };
            }
            let plain = is(&st, libc::S_IFREG) && st.st_nlink == 1 && mine(&st);
            Ok(Some(Entry { plain, len: st.st_size as u64, modified: time_of(st.st_mtime as i64) }))
        }

        /// Renames the open `file`, which `from` must still name (refused otherwise), to `to`,
        /// replacing `to` (a link there is replaced, never followed).
        pub fn rename(&self, file: &File, from: &str, to: &str) -> io::Result<()> {
            if !self.same(file, from)? {
                return Err(refused("the file changed before the rename"));
            }
            let (from, to) = (c_name(from)?, c_name(to)?);
            check(unsafe { libc::renameat(self.fd.as_raw_fd(), from.as_ptr(), self.fd.as_raw_fd(), to.as_ptr()) }).map(|_| ())
        }

        /// Removes a name (a link itself, never its target); a missing name is not an error.
        pub fn remove(&self, name: &str) -> io::Result<()> {
            let c = c_name(name)?;
            match check(unsafe { libc::unlinkat(self.fd.as_raw_fd(), c.as_ptr(), 0) }) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                other => other.map(|_| ()),
            }
        }

        /// Makes the folder's entries durable (after a rename).
        pub fn sync(&self) -> io::Result<()> {
            check(unsafe { libc::fsync(self.fd.as_raw_fd()) }).map(|_| ())
        }

        /// Whether `file` is what `name` is now (the same inode on the same device).
        pub fn same(&self, file: &File, name: &str) -> io::Result<bool> {
            let st = fstat(file.as_raw_fd())?;
            let c = c_name(name)?;
            let mut at: libc::stat = unsafe { std::mem::zeroed() };
            check(unsafe { libc::fstatat(self.fd.as_raw_fd(), c.as_ptr(), &mut at, libc::AT_SYMLINK_NOFOLLOW) })?;
            Ok(st.st_dev == at.st_dev && st.st_ino == at.st_ino)
        }

        /// The names in the folder.
        pub fn names(&self) -> io::Result<Vec<String>> {
            let fd = check(unsafe { libc::dup(self.fd.as_raw_fd()) })?;
            let stream = unsafe { libc::fdopendir(fd) };
            if stream.is_null() {
                let e = io::Error::last_os_error();
                unsafe { libc::close(fd) };
                return Err(e);
            }
            // The duplicate shares its position with the folder's own descriptor: start at the top.
            unsafe { libc::rewinddir(stream) };
            let mut names = Vec::new();
            loop {
                let entry = unsafe { libc::readdir(stream) };
                if entry.is_null() {
                    break;
                }
                let name = unsafe { std::ffi::CStr::from_ptr((*entry).d_name.as_ptr()) };
                if let Ok(name) = name.to_str() {
                    if name != "." && name != ".." {
                        names.push(name.to_string());
                    }
                }
            }
            unsafe { libc::closedir(stream) };
            Ok(names)
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};

    type Handle = *mut c_void;

    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const FILE_SHARE_DELETE: u32 = 4;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const DELETE: u32 = 0x0001_0000;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    // `NtCreateFile`'s dispositions and options.
    const FILE_OPEN: u32 = 1;
    const FILE_CREATE: u32 = 2;
    const FILE_OPEN_IF: u32 = 3;
    const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;
    const FILE_NON_DIRECTORY_FILE: u32 = 0x40;
    const FILE_DELETE_ON_CLOSE: u32 = 0x1000;
    const FILE_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const OBJ_CASE_INSENSITIVE: u32 = 0x40;
    const FILE_RENAME_INFORMATION: u32 = 10;

    #[repr(C)]
    #[derive(Default)]
    struct FileInfo {
        attributes: u32,
        times: [u32; 6],
        volume: u32,
        size_high: u32,
        size_low: u32,
        links: u32,
        index_high: u32,
        index_low: u32,
    }

    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum: u16,
        buffer: *const u16,
    }

    #[repr(C)]
    struct ObjectAttributes {
        length: u32,
        root: Handle,
        name: *const UnicodeString,
        attributes: u32,
        security: *const c_void,
        quality: *const c_void,
    }

    #[repr(C)]
    #[derive(Default)]
    struct IoStatus {
        status: usize,
        information: usize,
    }

    /// `FILE_RENAME_INFORMATION` up to its name, which follows `length`.
    #[repr(C)]
    struct RenameHead {
        replace: u32,
        root: Handle,
        length: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandle(file: Handle, info: *mut FileInfo) -> i32;
    }

    #[link(name = "ntdll")]
    extern "system" {
        fn NtCreateFile(
            handle: *mut Handle,
            access: u32,
            attributes: *const ObjectAttributes,
            io: *mut IoStatus,
            allocation: *const i64,
            file_attributes: u32,
            share: u32,
            disposition: u32,
            options: u32,
            ea: *const c_void,
            ea_length: u32,
        ) -> i32;
        fn NtSetInformationFile(handle: Handle, io: *mut IoStatus, info: *const c_void, length: u32, class: u32) -> i32;
        fn RtlNtStatusToDosError(status: i32) -> u32;
    }

    fn nt_error(status: i32) -> io::Error {
        io::Error::from_raw_os_error(unsafe { RtlNtStatusToDosError(status) } as i32)
    }

    fn info(file: &File) -> io::Result<FileInfo> {
        let mut info = FileInfo::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(info)
    }

    fn checked_name(name: &str) -> io::Result<Vec<u16>> {
        if name.is_empty() || name.len() > 255 || name.contains(['/', '\\', ':']) || name == "." || name == ".." {
            return Err(refused("not a plain name"));
        }
        Ok(name.encode_utf16().collect())
    }

    fn is_plain(info: &FileInfo) -> bool {
        info.attributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) == 0 && info.links == 1
    }

    /// A plain file with one link, not a reparse point: anything else is refused before use.
    fn check_plain(file: &File) -> io::Result<()> {
        if !is_plain(&info(file)?) {
            return Err(refused("not a plain private file"));
        }
        Ok(())
    }

    /// The last write time (100 ns ticks since 1601).
    fn modified(info: &FileInfo) -> SystemTime {
        let ticks = (u64::from(info.times[5]) << 32) | u64::from(info.times[4]);
        let since_1970 = ticks.saturating_sub(116_444_736_000_000_000);
        SystemTime::UNIX_EPOCH + std::time::Duration::from_nanos(since_1970.saturating_mul(100))
    }

    impl Dir {
        /// Opens the folder (not a reparse point), held without delete sharing: it cannot be
        /// renamed or replaced while this handle lives, nor can a folder above it. `create`: make
        /// it first.
        pub fn open(path: &Path, create: bool) -> io::Result<Dir> {
            if create {
                std::fs::create_dir_all(path)?;
            }
            let handle = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(path)?;
            let attributes = info(&handle)?.attributes;
            if attributes & FILE_ATTRIBUTE_DIRECTORY == 0 || attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(refused("the models folder is a link"));
            }
            Ok(Dir { path: path.to_path_buf(), handle })
        }

        /// `NtCreateFile` of `name` relative to the folder's handle (never a path through the
        /// folders above it); a reparse point is opened as itself, never followed.
        fn open_at(&self, name: &str, access: u32, disposition: u32, options: u32) -> io::Result<File> {
            let wide = checked_name(name)?;
            let bytes = (wide.len() * 2) as u16;
            let unicode = UnicodeString { length: bytes, maximum: bytes, buffer: wide.as_ptr() };
            let attributes = ObjectAttributes {
                length: std::mem::size_of::<ObjectAttributes>() as u32,
                root: self.handle.as_raw_handle().cast(),
                name: &unicode,
                attributes: OBJ_CASE_INSENSITIVE,
                security: std::ptr::null(),
                quality: std::ptr::null(),
            };
            let mut handle: Handle = std::ptr::null_mut();
            let mut io = IoStatus::default();
            let status = unsafe {
                NtCreateFile(
                    &mut handle,
                    access | SYNCHRONIZE,
                    &attributes,
                    &mut io,
                    std::ptr::null(),
                    FILE_ATTRIBUTE_NORMAL,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    disposition,
                    options | FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_REPARSE_POINT,
                    std::ptr::null(),
                    0,
                )
            };
            if status < 0 {
                return Err(nt_error(status));
            }
            Ok(unsafe { File::from_raw_handle(handle as RawHandle) })
        }

        /// Opens a file of the folder through the folder's handle and checks it is a plain file
        /// with one link. `Update` and `CreateNew` may also rename it ([`Dir::rename`]). Never
        /// truncated by the open.
        pub fn file(&self, name: &str, mode: Mode) -> io::Result<File> {
            let (access, disposition) = match mode {
                Mode::Read => (GENERIC_READ, FILE_OPEN),
                Mode::Update => (GENERIC_READ | GENERIC_WRITE | DELETE, FILE_OPEN_IF),
                Mode::CreateNew => (GENERIC_READ | GENERIC_WRITE | DELETE, FILE_CREATE),
            };
            let file = self.open_at(name, access, disposition, FILE_NON_DIRECTORY_FILE)?;
            check_plain(&file)?;
            Ok(file)
        }

        /// What a name is, read through the folder's handle without following a reparse point;
        /// `None` when it does not exist.
        pub fn entry(&self, name: &str) -> io::Result<Option<Entry>> {
            let file = match self.open_at(name, FILE_READ_ATTRIBUTES, FILE_OPEN, 0) {
                Ok(file) => file,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e),
            };
            let info = info(&file)?;
            let len = (u64::from(info.size_high) << 32) | u64::from(info.size_low);
            Ok(Some(Entry { plain: is_plain(&info), len, modified: modified(&info) }))
        }

        /// Renames the open `file` (opened `Update` or `CreateNew` as `from`) to `to` in the
        /// folder, replacing `to` (a reparse point there is replaced, never followed). The handle
        /// itself is renamed, so the file renamed is the file that was checked, whatever `from`
        /// names by then; then flushed. Two renames onto one name at once (two ticks of the
        /// terms) refuse each other for a moment (`ERROR_ACCESS_DENIED`,
        /// `ERROR_SHARING_VIOLATION`): tried again, at most 20 times 5 ms apart.
        pub fn rename(&self, file: &File, _from: &str, to: &str) -> io::Result<()> {
            let wide = checked_name(to)?;
            let at = std::mem::offset_of!(RenameHead, length) + 4;
            let length = at + wide.len() * 2;
            let words = length.max(std::mem::size_of::<RenameHead>()).div_ceil(8);
            let mut buffer = vec![0u64; words];
            unsafe {
                let head = RenameHead { replace: 1, root: self.handle.as_raw_handle().cast(), length: (wide.len() * 2) as u32 };
                buffer.as_mut_ptr().cast::<RenameHead>().write(head);
                std::ptr::copy_nonoverlapping(wide.as_ptr(), buffer.as_mut_ptr().cast::<u8>().add(at).cast::<u16>(), wide.len());
            }
            let mut tries = 0;
            loop {
                let mut io = IoStatus::default();
                let status = unsafe {
                    NtSetInformationFile(file.as_raw_handle().cast(), &mut io, buffer.as_ptr().cast(), length as u32, FILE_RENAME_INFORMATION)
                };
                if status >= 0 {
                    return file.sync_all();
                }
                let e = nt_error(status);
                tries += 1;
                if tries >= 20 || !matches!(e.raw_os_error(), Some(5 | 32)) {
                    return Err(e);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }

        /// Removes a name through the folder's handle (a reparse point itself, never its target);
        /// a missing name is not an error.
        pub fn remove(&self, name: &str) -> io::Result<()> {
            match self.open_at(name, DELETE, FILE_OPEN, FILE_NON_DIRECTORY_FILE | FILE_DELETE_ON_CLOSE) {
                Ok(file) => {
                    drop(file);
                    Ok(())
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e),
            }
        }

        /// Renames are flushed by [`Dir::rename`]; there is no folder to sync.
        pub fn sync(&self) -> io::Result<()> {
            Ok(())
        }

        /// Whether `file` is what `name` is now (the same file id on the same volume).
        pub fn same(&self, file: &File, name: &str) -> io::Result<bool> {
            let now = self.open_at(name, FILE_READ_ATTRIBUTES, FILE_OPEN, 0)?;
            let (a, b) = (info(file)?, info(&now)?);
            Ok((a.volume, a.index_high, a.index_low) == (b.volume, b.index_high, b.index_low))
        }

        /// The names in the folder. Listed by its path, which the held handle keeps in place;
        /// every use of a name opens it through the handle.
        pub fn names(&self) -> io::Result<Vec<String>> {
            let mut names = Vec::new();
            for entry in std::fs::read_dir(&self.path)? {
                if let Ok(name) = entry?.file_name().into_string() {
                    names.push(name);
                }
            }
            Ok(names)
        }
    }
}
