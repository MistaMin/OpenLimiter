//! The Windows backend: WinHTTP, synchronous, by plain FFI to `winhttp.dll` (no crate).
//!
//! The system's proxy settings, its TLS and its certificate roots; no cookies, no automatic
//! authentication and no automatic logon (credentials are never sent); redirects followed here (at
//! most [`MAX_REDIRECTS`], relative locations resolved) and only to addresses [`check_address`]
//! accepts. Every option and header call is checked: a refused one fails the request.
//!
//! Cancel: every handle has one owner, the worker, which closes it; no other thread touches it.
//! The worker sees `cancel` between WinHTTP calls: at once while bytes come (each read returns
//! with what has arrived), else when the call it is in returns, which its timeout bounds. Every
//! timeout (resolve, connect, send, receive) is 30 s, so a stalled server or network holds a
//! cancelled request at most 30 s per step of the call it is in (`WinHttpSendRequest` resolves,
//! connects and sends: at most 90 s; in practice one step stalls).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::fetch::{check_address, content_range, resolve, validator, Address, Fetch, FetchError, Head, Sink, MAX_HEADER, MAX_REDIRECTS, USER_AGENT};

type Handle = *mut c_void;

// raw-dylib: the import entries travel in the Rust library, so a C++ shell that links it (the
// VST3) needs no winhttp.lib of its own.
#[link(name = "winhttp", kind = "raw-dylib")]
extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> Handle;
    fn WinHttpConnect(session: Handle, server: *const u16, port: u16, reserved: u32) -> Handle;
    fn WinHttpOpenRequest(
        connect: Handle,
        verb: *const u16,
        object: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> Handle;
    fn WinHttpSetTimeouts(handle: Handle, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpSetOption(handle: Handle, option: u32, buffer: *const c_void, length: u32) -> i32;
    fn WinHttpAddRequestHeaders(request: Handle, headers: *const u16, length: u32, modifiers: u32) -> i32;
    fn WinHttpSendRequest(request: Handle, headers: *const u16, length: u32, optional: *const c_void, optional_length: u32, total: u32, context: usize) -> i32;
    fn WinHttpReceiveResponse(request: Handle, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(request: Handle, level: u32, name: *const u16, buffer: *mut c_void, length: *mut u32, index: *mut u32) -> i32;
    fn WinHttpReadData(request: Handle, buffer: *mut c_void, to_read: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(handle: Handle) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLastError() -> u32;
}

const ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
const ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const FLAG_SECURE: u32 = 0x0080_0000;
const OPTION_DISABLE_FEATURE: u32 = 63;
const DISABLE_COOKIES: u32 = 0x1;
const DISABLE_REDIRECTS: u32 = 0x2;
const DISABLE_AUTHENTICATION: u32 = 0x4;
const OPTION_AUTOLOGON_POLICY: u32 = 77;
/// `WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH`: default credentials are never sent.
const AUTOLOGON_NEVER: u32 = 2;
const QUERY_STATUS_CODE: u32 = 19;
const QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
const QUERY_CONTENT_LENGTH: u32 = 5;
const QUERY_LOCATION: u32 = 33;
const QUERY_CUSTOM: u32 = 65535;
const ADDREQ_FLAG_ADD: u32 = 0x2000_0000;
const ADDREQ_FLAG_REPLACE: u32 = 0x8000_0000;
const TIMEOUT_MS: i32 = 30_000;
/// Longest `Location` read.
const MAX_LOCATION: usize = 2048;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn last_error() -> FetchError {
    FetchError::Network(i64::from(unsafe { GetLastError() }))
}

fn checked(result: i32) -> Result<(), FetchError> {
    if result == 0 {
        Err(last_error())
    } else {
        Ok(())
    }
}

/// Closes a WinHTTP handle when dropped.
struct Owned(Handle);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// The WinHTTP backend.
pub(crate) struct WinHttp;

impl Fetch for WinHttp {
    fn get(&self, address: &str, from: u64, if_range: Option<&str>, cancel: &AtomicBool, sink: &mut dyn Sink) -> Result<(), FetchError> {
        match fetch(address, from, if_range, cancel, sink) {
            Err(FetchError::Network(_)) if cancel.load(Ordering::Acquire) => Err(FetchError::Cancelled),
            other => other,
        }
    }
}

fn fetch(address: &str, from: u64, if_range: Option<&str>, cancel: &AtomicBool, sink: &mut dyn Sink) -> Result<(), FetchError> {
    let agent = wide(USER_AGENT);
    let mut session = unsafe { WinHttpOpen(agent.as_ptr(), ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0) };
    if session.is_null() {
        // Before Windows 8.1 there is no automatic proxy type.
        session = unsafe { WinHttpOpen(agent.as_ptr(), ACCESS_TYPE_DEFAULT_PROXY, std::ptr::null(), std::ptr::null(), 0) };
    }
    if session.is_null() {
        return Err(last_error());
    }
    let session = Owned(session);
    checked(unsafe { WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS) })?;
    let mut address = check_address(address).ok_or(FetchError::Insecure)?;
    for hop in 0..=MAX_REDIRECTS {
        if cancel.load(Ordering::Acquire) {
            return Err(FetchError::Cancelled);
        }
        match request(&session, &address, from, if_range, cancel, sink)? {
            Step::Done => return Ok(()),
            // One more than allowed is refused whatever its target, as on macOS.
            Step::Redirect(_) if hop == MAX_REDIRECTS => return Err(FetchError::Redirects),
            Step::Redirect(location) => {
                address = resolve(&address, &location).as_deref().and_then(check_address).ok_or(FetchError::Insecure)?;
            }
        }
    }
    Err(FetchError::Redirects)
}

enum Step {
    Done,
    Redirect(String),
}

fn set_u32(handle: Handle, option: u32, value: u32) -> Result<(), FetchError> {
    checked(unsafe { WinHttpSetOption(handle, option, (&value as *const u32).cast(), 4) })
}

fn request(session: &Owned, address: &Address, from: u64, if_range: Option<&str>, cancel: &AtomicBool, sink: &mut dyn Sink) -> Result<Step, FetchError> {
    let host = wide(&address.host);
    let connect = Owned(unsafe { WinHttpConnect(session.0, host.as_ptr(), address.port, 0) });
    if connect.0.is_null() {
        return Err(last_error());
    }
    let (verb, path) = (wide("GET"), wide(&address.path));
    let flags = if address.secure { FLAG_SECURE } else { 0 };
    // Closed by this function on every way out, and by nothing else.
    let request = Owned(unsafe { WinHttpOpenRequest(connect.0, verb.as_ptr(), path.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), flags) });
    if request.0.is_null() {
        return Err(last_error());
    }
    let handle = request.0;
    if cancel.load(Ordering::Acquire) {
        return Err(FetchError::Cancelled);
    }
    set_u32(handle, OPTION_DISABLE_FEATURE, DISABLE_COOKIES | DISABLE_REDIRECTS | DISABLE_AUTHENTICATION)?;
    set_u32(handle, OPTION_AUTOLOGON_POLICY, AUTOLOGON_NEVER)?;
    let mut headers = String::from("Accept-Encoding: identity\r\n");
    if from > 0 {
        headers.push_str(&format!("Range: bytes={from}-\r\n"));
        if let Some(value) = if_range {
            headers.push_str(&format!("If-Range: {value}\r\n"));
        }
    }
    let headers = wide(&headers);
    checked(unsafe { WinHttpAddRequestHeaders(handle, headers.as_ptr(), u32::MAX, ADDREQ_FLAG_ADD | ADDREQ_FLAG_REPLACE) })?;
    checked(unsafe { WinHttpSendRequest(handle, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) })?;
    checked(unsafe { WinHttpReceiveResponse(handle, std::ptr::null_mut()) })?;
    let mut status: u32 = 0;
    let mut size = 4u32;
    checked(unsafe { WinHttpQueryHeaders(handle, QUERY_STATUS_CODE | QUERY_FLAG_NUMBER, std::ptr::null(), (&mut status as *mut u32).cast(), &mut size, std::ptr::null_mut()) })?;
    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        if let Some(location) = header(handle, QUERY_LOCATION, None, MAX_LOCATION) {
            return Ok(Step::Redirect(location));
        }
        // A redirect without a location: the sink refuses its status.
    }
    let head = Head {
        status: u16::try_from(status).unwrap_or(0),
        length: header(handle, QUERY_CONTENT_LENGTH, None, 32).and_then(|text| text.trim().parse::<u64>().ok()),
        range: header(handle, QUERY_CUSTOM, Some("Content-Range"), MAX_HEADER).as_deref().and_then(content_range),
        validator: validator(header(handle, QUERY_CUSTOM, Some("ETag"), MAX_HEADER).as_deref(), header(handle, QUERY_CUSTOM, Some("Last-Modified"), MAX_HEADER).as_deref()),
    };
    if !sink.head(&head) {
        return Err(FetchError::Stopped);
    }
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(FetchError::Cancelled);
        }
        let mut read = 0u32;
        checked(unsafe { WinHttpReadData(handle, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read) })?;
        if read == 0 {
            return Ok(Step::Done);
        }
        if !sink.body(&buf[..read as usize]) {
            return Err(FetchError::Stopped);
        }
    }
}

/// A response header as text, at most `max` characters; `None` when absent or longer.
fn header(request: Handle, level: u32, name: Option<&str>, max: usize) -> Option<String> {
    let name = name.map(wide);
    let name_ptr = name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr());
    let mut buf = vec![0u16; max + 1];
    let mut size = (buf.len() * 2) as u32;
    let ok = unsafe { WinHttpQueryHeaders(request, level, name_ptr, buf.as_mut_ptr().cast(), &mut size, std::ptr::null_mut()) };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).min(buf.len())]))
}
