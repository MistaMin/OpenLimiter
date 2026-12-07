//! The one small trait the download backends implement, and the rules they share: which addresses,
//! how a redirect's location resolves, how many redirects, and what a response's head says.

// Without a backend (Linux) only the address rules are used.
#![cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]

use std::sync::atomic::AtomicBool;

/// The request's only identifying header: a generic agent, no version, no identifier.
pub(crate) const USER_AGENT: &str = "OpenLimiter";
/// Redirects followed at most, by both backends (each counts them itself).
pub(crate) const MAX_REDIRECTS: usize = 5;
/// Longest address accepted.
const MAX_ADDRESS: usize = 2048;
/// Longest header value read (a `Content-Range`, an `ETag`, a `Last-Modified`).
pub(crate) const MAX_HEADER: usize = 256;

/// What a response's head says, as far as the installer needs it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Head {
    pub status: u16,
    /// `Content-Length`.
    pub length: Option<u64>,
    /// `Content-Range` (a 206), whole.
    pub range: Option<ContentRange>,
    /// What identifies this version of the file: a strong `ETag`, else `Last-Modified` ([`validator`]).
    pub validator: Option<String>,
}

/// `Content-Range: bytes <first>-<last>/<total>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ContentRange {
    pub first: u64,
    pub last: u64,
    /// `None` for `*` (unknown).
    pub total: Option<u64>,
}

/// Where a backend delivers the response. Called on the backend's own thread, in order: `head`
/// once, then `body` for each piece. `false` from either stops the fetch ([`FetchError::Stopped`]).
pub(crate) trait Sink: Send {
    fn head(&mut self, head: &Head) -> bool;
    fn body(&mut self, bytes: &[u8]) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FetchError {
    /// The connection failed or broke, with the system's code.
    Network(i64),
    /// `cancel` was raised.
    Cancelled,
    /// A redirect to an address [`check_address`] refuses.
    Insecure,
    /// More than [`MAX_REDIRECTS`] redirects.
    Redirects,
    /// The sink said stop.
    Stopped,
}

/// One GET of `address` from byte `from` (a `Range` request when `from > 0`, with `If-Range:
/// <if_range>` when given), with [`USER_AGENT`], no cookies, no cache, no compression, no
/// credentials. Watches `cancel` while it runs and returns soon after it is raised.
pub(crate) trait Fetch: Send + Sync {
    fn get(&self, address: &str, from: u64, if_range: Option<&str>, cancel: &AtomicBool, sink: &mut dyn Sink) -> Result<(), FetchError>;
}

/// This system's backend: NSURLSession on macOS, WinHTTP on Windows, none elsewhere.
pub(crate) fn system_backend() -> Option<std::sync::Arc<dyn Fetch>> {
    #[cfg(target_os = "macos")]
    return Some(std::sync::Arc::new(crate::macos::UrlSession));
    #[cfg(windows)]
    return Some(std::sync::Arc::new(crate::windows::WinHttp));
    #[allow(unreachable_code)]
    None
}

/// An address split for a backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Address {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    /// Starts with `/`; query included.
    pub path: String,
}

/// Accepts `https://host[:port]/path`; plain `http` only to 127.0.0.1, and only in this crate's
/// test build. No user info, no fragment, no spaces or control characters.
pub(crate) fn check_address(address: &str) -> Option<Address> {
    if address.len() > MAX_ADDRESS || !address.bytes().all(|b| b.is_ascii_graphic()) || address.contains('#') {
        return None;
    }
    let (secure, rest) = if let Some(rest) = address.strip_prefix("https://") {
        (true, rest)
    } else {
        (false, address.strip_prefix("http://")?)
    };
    let (authority, path) = match rest.find(['/', '?']) {
        Some(at) if rest.as_bytes()[at] == b'/' => (&rest[..at], rest[at..].to_string()),
        Some(at) => (&rest[..at], format!("/{}", &rest[at..])),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok().filter(|&p| p != 0)?),
        None => (authority, if secure { 443 } else { 80 }),
    };
    let host_ok = !host.is_empty() && host.len() <= 253 && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    if !host_ok || host.starts_with('-') || host.starts_with('.') {
        return None;
    }
    if !secure && !(cfg!(test) && host == "127.0.0.1") {
        return None;
    }
    Some(Address { secure, host: host.to_ascii_lowercase(), port, path })
}

/// The host of an address, for the page's "Could not reach <host>"; the address itself when it
/// has none.
pub fn address_host(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split(['/', ':', '?']).next().unwrap_or(rest).to_string()
}

/// A `Content-Range: bytes <first>-<last>/<total or *>` header, whole; `None` when malformed.
pub(crate) fn content_range(header: &str) -> Option<ContentRange> {
    let spec = header.trim().strip_prefix("bytes")?.trim_start();
    let (span, total) = spec.split_once('/')?;
    let (first, last) = span.split_once('-')?;
    let (first, last) = (first.trim().parse::<u64>().ok()?, last.trim().parse::<u64>().ok()?);
    let total = match total.trim() {
        "*" => None,
        total => Some(total.parse::<u64>().ok()?),
    };
    (first <= last && total.is_none_or(|t| last < t)).then_some(ContentRange { first, last, total })
}

/// What a resume may send as `If-Range`: a strong `ETag` (not `W/`), else `Last-Modified`. Only
/// printable ASCII and at most [`MAX_HEADER`] bytes: it goes back into a request header.
pub(crate) fn validator(etag: Option<&str>, last_modified: Option<&str>) -> Option<String> {
    let fit = |value: &str| {
        let value = value.trim();
        (!value.is_empty() && value.len() <= MAX_HEADER && value.bytes().all(|b| (0x20..0x7f).contains(&b))).then(|| value.to_string())
    };
    etag.filter(|e| !e.trim_start().starts_with("W/")).and_then(fit).or_else(|| last_modified.and_then(fit))
}

/// Resolves a redirect's `Location` against the address it came from: absolute, scheme-relative
/// (`//host/path`), a path (`/path`), a query (`?q`, the same file) or relative to the base's
/// folder (`name`). The result is
/// checked with [`check_address`] by the caller. (macOS: Foundation resolves it the same way.)
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn resolve(base: &Address, location: &str) -> Option<String> {
    let location = location.trim();
    if location.is_empty() {
        return None;
    }
    if location.contains("://") {
        return Some(location.to_string());
    }
    let scheme = if base.secure { "https" } else { "http" };
    if let Some(rest) = location.strip_prefix("//") {
        return Some(format!("{scheme}://{rest}"));
    }
    let origin = format!("{scheme}://{}:{}", base.host, base.port);
    if location.starts_with('/') {
        return Some(format!("{origin}{location}"));
    }
    let path = base.path.split('?').next().unwrap_or("/");
    if location.starts_with('?') {
        return Some(format!("{origin}{path}{location}"));
    }
    let folder = &path[..path.rfind('/').map_or(0, |at| at + 1)];
    let folder = if folder.is_empty() { "/" } else { folder };
    Some(format!("{origin}{folder}{location}"))
}
