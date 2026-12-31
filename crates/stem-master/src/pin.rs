//! Keeps the binary this crate is linked into (the plug-in) loaded until the process ends, so that
//! a worker thread left to end on its own after a bounded wait (`Worker`'s drop) never runs in
//! code that was unloaded under it. A plug-in that stays loaded until the host quits harms nobody;
//! a thread in unmapped code crashes the host. The program itself (a standalone build, a test) is
//! never unloaded and counts as pinned. (The same as the model installer's, which is that crate's
//! own.)
//!
//! Unix: `dlopen(<own image>, RTLD_NOLOAD | RTLD_NODELETE)`, the handle never closed. Windows:
//! `GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN)`.
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};

static PINNED: AtomicBool = AtomicBool::new(false);

/// Pins this binary (once). Returns whether it is pinned. Not on the audio thread.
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

#[cfg(unix)]
fn pin_now() -> bool {
    // SAFETY: a zeroed Dl_info is a valid out-parameter; dladdr fills it or returns 0.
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

#[cfg(test)]
mod tests {
    /// A test program is never unloaded: it counts as pinned.
    #[test]
    fn the_program_counts_as_pinned() {
        assert!(super::pin());
    }
}
