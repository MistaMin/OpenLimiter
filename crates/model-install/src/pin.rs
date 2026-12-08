//! Keeps the binary this crate is linked into (the plug-in) loaded until the process ends, before
//! the first worker starts; no worker starts unless it is pinned. Dropping an [`crate::Installer`]
//! waits for its worker briefly; should a worker or a callback of the system outlive that wait, its
//! code stays mapped instead of being unloaded under it. A plug-in that stays loaded until the host
//! quits harms nobody; a thread in unmapped code crashes the host. The program itself (a
//! standalone build, a test) is never unloaded and counts as pinned.
//!
//! Unix: `dlopen(<own image>, RTLD_NOLOAD | RTLD_NODELETE)`, the handle never closed. Windows:
//! `GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN)`.

use std::sync::atomic::{AtomicBool, Ordering};

static PINNED: AtomicBool = AtomicBool::new(false);

/// Pins this binary (once). Returns whether it is pinned.
pub(crate) fn pin() -> bool {
    if PINNED.load(Ordering::Acquire) {
        return true;
    }
    let done = pin_now();
    if done {
        PINNED.store(true, Ordering::Release);
    }
    done
}

/// Whether [`pin`] has succeeded in this process.
#[cfg(test)]
pub(crate) fn pinned() -> bool {
    PINNED.load(Ordering::Acquire)
}

#[cfg(unix)]
fn pin_now() -> bool {
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    let here = pin as *const libc::c_void;
    if unsafe { libc::dladdr(here, &mut info) } == 0 || info.dli_fname.is_null() {
        return false;
    }
    // Never closed: the handle's reference is what keeps the image.
    let handle = unsafe { libc::dlopen(info.dli_fname, libc::RTLD_LAZY | libc::RTLD_NOLOAD | libc::RTLD_NODELETE) };
    !handle.is_null() || is_program(unsafe { std::ffi::CStr::from_ptr(info.dli_fname) })
}

/// Whether the image named is the program itself (on Linux `dlopen` does not find it by name).
#[cfg(unix)]
fn is_program(name: &std::ffi::CStr) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let image = std::fs::canonicalize(std::ffi::OsStr::from_bytes(name.to_bytes()));
    let program = std::env::current_exe().and_then(std::fs::canonicalize);
    matches!((image, program), (Ok(a), Ok(b)) if a == b)
}

#[cfg(windows)]
fn pin_now() -> bool {
    const FROM_ADDRESS: u32 = 0x4;
    const PIN: u32 = 0x1;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut *mut std::ffi::c_void) -> i32;
    }
    let mut module = std::ptr::null_mut();
    let here = pin as *const u16;
    unsafe { GetModuleHandleExW(FROM_ADDRESS | PIN, here, &mut module) != 0 }
}

#[cfg(not(any(unix, windows)))]
fn pin_now() -> bool {
    false
}
