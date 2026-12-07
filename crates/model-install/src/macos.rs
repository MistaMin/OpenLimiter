//! The macOS backend: NSURLSession through the Objective-C runtime, by plain FFI (no crate).
//!
//! One ephemeral session per request (no cache, no cookies, no credentials stored) with a delegate
//! of a class of this binary. A delegate, not a completion block, because only a delegate can
//! refuse a redirect to a plain-`http` address before Foundation follows it, and count redirects.
//!
//! Who owns what:
//! - The [`Context`] is reference counted. The delegate holds one reference from its creation until
//!   the session reports it is invalid (`URLSession:didBecomeInvalidWithError:`, the last call a
//!   session makes), the fetching thread the other. Nothing the thread owns is reachable from a
//!   callback: callbacks only queue the head and the body's pieces in the context, and the thread
//!   hands them to the [`Sink`] itself.
//! - The session is retained by the thread and invalidated and released before `get` returns.
//! - The class is registered once per process, in this binary, which is pinned in memory before
//!   any install starts (`pin.rs`): its methods stay mapped while the process lives.

use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::fetch::{check_address, content_range, validator, Fetch, FetchError, Head, Sink, MAX_REDIRECTS, USER_AGENT};

type Id = *mut c_void;
type Sel = *const c_void;

/// Objective-C's `BOOL`: C `bool` on arm64, `signed char` on x86_64.
#[cfg(target_arch = "aarch64")]
type ObjcBool = bool;
#[cfg(not(target_arch = "aarch64"))]
type ObjcBool = i8;

fn yes(value: ObjcBool) -> bool {
    #[cfg(target_arch = "aarch64")]
    return value;
    #[cfg(not(target_arch = "aarch64"))]
    return value != 0;
}

#[cfg(target_arch = "aarch64")]
const NO: ObjcBool = false;
#[cfg(not(target_arch = "aarch64"))]
const NO: ObjcBool = 0;

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn objc_disposeClassPair(class: Id);
    fn class_addMethod(class: Id, name: Sel, imp: *const c_void, types: *const c_char) -> ObjcBool;
    fn class_addIvar(class: Id, name: *const c_char, size: usize, alignment: u8, types: *const c_char) -> ObjcBool;
    fn class_getInstanceVariable(class: Id, name: *const c_char) -> *mut c_void;
    fn ivar_getOffset(ivar: *mut c_void) -> isize;
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "Foundation", kind = "framework")]
extern "C" {}

/// `NSURLSessionResponseAllow`.
const RESPONSE_ALLOW: isize = 1;
/// `NSURLErrorCancelled`.
const ERROR_CANCELLED: isize = -999;
/// `NSHTTPCookieAcceptPolicyNever`.
const COOKIES_NEVER: usize = 1;
/// `NSURLRequestReloadIgnoringLocalCacheData`.
const NO_CACHE: usize = 1;
/// A callback stops taking body pieces while this many bytes wait for the thread.
const QUEUE_CAP: usize = 8 << 20;
/// How long the thread waits for the task's end after cancelling it.
const CANCEL_WAIT: Duration = Duration::from_secs(5);
/// How often the thread looks at `cancel` and the queue.
const POLL: Duration = Duration::from_millis(50);

fn sel(name: &CStr) -> Sel {
    unsafe { sel_registerName(name.as_ptr()) }
}

fn class(name: &CStr) -> Id {
    unsafe { objc_getClass(name.as_ptr()) }
}

/// `objc_msgSend` as a function of the exact signature.
macro_rules! send {
    ($obj:expr, $sel:expr => $ret:ty) => {{
        #[allow(unused_unsafe)]
        let f: unsafe extern "C" fn(Id, Sel) -> $ret = unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
        #[allow(unused_unsafe)]
        let result = unsafe { f($obj, sel($sel)) };
        result
    }};
    ($obj:expr, $sel:expr, $($arg:expr => $ty:ty),+ => $ret:ty) => {{
        #[allow(unused_unsafe)]
        let f: unsafe extern "C" fn(Id, Sel, $($ty),+) -> $ret = unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
        #[allow(unused_unsafe)]
        let result = unsafe { f($obj, sel($sel), $($arg),+) };
        result
    }};
}

fn ns_string(text: &str) -> Id {
    let Ok(text) = CString::new(text) else { return std::ptr::null_mut() };
    send!(class(c"NSString"), c"stringWithUTF8String:", text.as_ptr() => *const c_char => Id)
}

fn rust_string(ns: Id) -> Option<String> {
    if ns.is_null() {
        return None;
    }
    let utf8 = send!(ns, c"UTF8String" => *const c_char);
    (!utf8.is_null()).then(|| unsafe { CStr::from_ptr(utf8) }.to_string_lossy().into_owned())
}

/// Runs `body` inside an autorelease pool.
fn pooled<T>(body: impl FnOnce() -> T) -> T {
    let pool = unsafe { objc_autoreleasePoolPush() };
    let result = body();
    unsafe { objc_autoreleasePoolPop(pool) };
    result
}

/// Calls an Objective-C block with one argument (the block's `invoke` is at byte 16 on 64-bit).
unsafe fn call_block<A>(block: Id, arg: A) {
    if block.is_null() {
        return;
    }
    let invoke = unsafe { *(block as *const *const c_void).add(2) };
    let invoke: unsafe extern "C" fn(Id, A) = unsafe { std::mem::transmute(invoke) };
    unsafe { invoke(block, arg) }
}

enum Event {
    Head(Head),
    Body(Vec<u8>),
}

#[derive(Default)]
struct Queue {
    events: VecDeque<Event>,
    bytes: usize,
    /// The task's end, as the system reported it.
    done: Option<Result<(), FetchError>>,
}

/// What the delegate shares with the fetching thread. Plain data only.
#[derive(Default)]
struct Context {
    queue: Mutex<Queue>,
    changed: Condvar,
    /// The thread has stopped taking events: callbacks drop what comes and never wait.
    stopped: AtomicBool,
    /// Why a redirect was refused: 0 none, 1 [`FetchError::Insecure`], 2 [`FetchError::Redirects`].
    refused: AtomicU8,
    redirects: AtomicUsize,
}

impl Context {
    fn push(&self, event: Event) {
        let Ok(mut queue) = self.queue.lock() else { return };
        if let Event::Body(bytes) = &event {
            queue.bytes += bytes.len();
        }
        queue.events.push_back(event);
        self.changed.notify_all();
    }

    fn end(&self, result: Result<(), FetchError>) {
        if let Ok(mut queue) = self.queue.lock() {
            queue.done.get_or_insert(result);
            self.changed.notify_all();
        }
    }
}

/// The delegate class and its context slot's offset.
struct Class {
    class: Id,
    offset: isize,
}
unsafe impl Send for Class {}
unsafe impl Sync for Class {}

/// The delegate class, registered once per process in this binary. Its name carries an address of
/// this binary, so two OpenGrid binaries in one host process never share a class. `None` when the
/// runtime refused any part of it (the class is then disposed of, never registered half-made).
fn delegate_class() -> Option<&'static Class> {
    static CLASS: OnceLock<Option<Class>> = OnceLock::new();
    CLASS
        .get_or_init(|| unsafe {
            let name = CString::new(format!("OpenGridModelFetch_{:x}", &CLASS as *const _ as usize)).ok()?;
            let class = objc_allocateClassPair(class(c"NSObject"), name.as_ptr(), 0);
            if class.is_null() {
                return None;
            }
            let methods: [(&CStr, *const c_void, &CStr); 5] = [
                (c"URLSession:dataTask:didReceiveResponse:completionHandler:", did_receive_response as *const c_void, c"v@:@@@@?"),
                (c"URLSession:dataTask:didReceiveData:", did_receive_data as *const c_void, c"v@:@@@"),
                (c"URLSession:task:didCompleteWithError:", did_complete as *const c_void, c"v@:@@@"),
                (c"URLSession:task:willPerformHTTPRedirection:newRequest:completionHandler:", will_redirect as *const c_void, c"v@:@@@@@?"),
                (c"URLSession:didBecomeInvalidWithError:", did_become_invalid as *const c_void, c"v@:@@"),
            ];
            let mut made = yes(class_addIvar(class, c"ctx".as_ptr(), 8, 3, c"^v".as_ptr()));
            for (name, imp, types) in methods {
                made = made && yes(class_addMethod(class, sel(name), imp, types.as_ptr()));
            }
            if !made {
                objc_disposeClassPair(class);
                return None;
            }
            objc_registerClassPair(class);
            let ivar = class_getInstanceVariable(class, c"ctx".as_ptr());
            if ivar.is_null() {
                return None;
            }
            Some(Class { class, offset: ivar_getOffset(ivar) })
        })
        .as_ref()
}

unsafe fn slot(delegate: Id) -> Option<*mut *const Context> {
    let class = delegate_class()?;
    Some(unsafe { (delegate as *mut u8).offset(class.offset) as *mut *const Context })
}

/// The delegate's context, borrowed for one callback. Valid: the delegate's reference is given up
/// only in [`did_become_invalid`], after every other callback.
unsafe fn context<'a>(delegate: Id) -> Option<&'a Context> {
    unsafe { slot(delegate).and_then(|slot| (*slot).as_ref()) }
}

/// Takes the delegate's reference back (once).
unsafe fn take_context(delegate: Id) -> Option<Arc<Context>> {
    let slot = unsafe { slot(delegate)? };
    let ctx = unsafe { std::ptr::replace(slot, std::ptr::null()) };
    (!ctx.is_null()).then(|| unsafe { Arc::from_raw(ctx) })
}

fn header(response: Id, name: &str) -> Option<String> {
    rust_string(send!(response, c"valueForHTTPHeaderField:", ns_string(name) => Id => Id))
}

extern "C" fn did_receive_response(this: Id, _: Sel, _session: Id, _task: Id, response: Id, handler: Id) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { context(this) }) else { return };
        let http = yes(send!(response, c"isKindOfClass:", class(c"NSHTTPURLResponse") => Id => ObjcBool));
        let head = if http {
            let length = send!(response, c"expectedContentLength" => i64);
            Head {
                status: u16::try_from(send!(response, c"statusCode" => isize)).unwrap_or(0),
                length: u64::try_from(length).ok(),
                range: header(response, "Content-Range").as_deref().and_then(content_range),
                validator: validator(header(response, "ETag").as_deref(), header(response, "Last-Modified").as_deref()),
            }
        } else {
            Head::default()
        };
        ctx.push(Event::Head(head));
    }));
    // The thread decides on the head; until then the body queues (bounded).
    unsafe { call_block(handler, RESPONSE_ALLOW) };
}

extern "C" fn did_receive_data(this: Id, _: Sel, _session: Id, _task: Id, data: Id) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { context(this) }) else { return };
        let length = send!(data, c"length" => usize);
        let bytes = send!(data, c"bytes" => *const u8);
        if bytes.is_null() || length == 0 {
            return;
        }
        let piece = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
        // Waits (on the session's queue, never the thread's) while the thread is behind.
        let Ok(mut queue) = ctx.queue.lock() else { return };
        while queue.bytes >= QUEUE_CAP && !ctx.stopped.load(Ordering::Acquire) {
            queue = match ctx.changed.wait_timeout(queue, POLL) {
                Ok((queue, _)) => queue,
                Err(_) => return,
            };
        }
        if ctx.stopped.load(Ordering::Acquire) {
            return;
        }
        queue.bytes += piece.len();
        queue.events.push_back(Event::Body(piece));
        ctx.changed.notify_all();
    }));
}

extern "C" fn did_complete(this: Id, _: Sel, _session: Id, _task: Id, error: Id) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { context(this) }) else { return };
        let result = match ctx.refused.load(Ordering::Acquire) {
            1 => Err(FetchError::Insecure),
            2 => Err(FetchError::Redirects),
            _ if error.is_null() => Ok(()),
            _ => match send!(error, c"code" => isize) {
                ERROR_CANCELLED => Err(FetchError::Cancelled),
                code => Err(FetchError::Network(code as i64)),
            },
        };
        ctx.end(result);
    }));
}

extern "C" fn will_redirect(this: Id, _: Sel, _session: Id, task: Id, _response: Id, request: Id, handler: Id) {
    let follow = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { context(this) }) else { return false };
        let url = send!(request, c"URL" => Id);
        let address = if url.is_null() { None } else { rust_string(send!(url, c"absoluteString" => Id)) };
        let refused = if ctx.redirects.fetch_add(1, Ordering::AcqRel) + 1 > MAX_REDIRECTS {
            2
        } else if address.as_deref().and_then(check_address).is_none() {
            1
        } else {
            0
        };
        if refused != 0 {
            ctx.refused.store(refused, Ordering::Release);
        }
        refused == 0
    }))
    .unwrap_or(false);
    unsafe { call_block(handler, if follow { request } else { std::ptr::null_mut() }) };
    if !follow {
        send!(task, c"cancel" => ());
    }
}

extern "C" fn did_become_invalid(this: Id, _: Sel, _session: Id, _error: Id) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(unsafe { take_context(this) })));
}

/// The NSURLSession backend.
pub(crate) struct UrlSession;

impl Fetch for UrlSession {
    fn get(&self, address: &str, from: u64, if_range: Option<&str>, cancel: &AtomicBool, sink: &mut dyn Sink) -> Result<(), FetchError> {
        if check_address(address).is_none() {
            return Err(FetchError::Insecure);
        }
        let ctx = Arc::new(Context::default());
        let Some((session, task)) = pooled(|| start(address, from, if_range, &ctx)) else {
            return Err(FetchError::Network(-1));
        };
        let result = drain(&ctx, task, cancel, sink);
        // Callbacks from here on drop what comes and never wait.
        ctx.stopped.store(true, Ordering::Release);
        ctx.changed.notify_all();
        pooled(|| {
            send!(task, c"cancel" => ());
            send!(session, c"invalidateAndCancel" => ());
            send!(task, c"release" => ());
            send!(session, c"release" => ());
        });
        result
    }
}

/// Makes the session and starts the task; `None` when the system refused. On success the session
/// and the task are retained (the caller releases them) and the delegate holds one reference to
/// `ctx` until the session is invalid.
fn start(address: &str, from: u64, if_range: Option<&str>, ctx: &Arc<Context>) -> Option<(Id, Id)> {
    let config = send!(class(c"NSURLSessionConfiguration"), c"ephemeralSessionConfiguration" => Id);
    if config.is_null() {
        return None;
    }
    send!(config, c"setTimeoutIntervalForRequest:", 30.0f64 => f64 => ());
    send!(config, c"setTimeoutIntervalForResource:", 6.0f64 * 3600.0 => f64 => ());
    send!(config, c"setHTTPShouldSetCookies:", NO => ObjcBool => ());
    send!(config, c"setHTTPCookieAcceptPolicy:", COOKIES_NEVER => usize => ());
    send!(config, c"setHTTPCookieStorage:", std::ptr::null_mut() => Id => ());
    send!(config, c"setURLCache:", std::ptr::null_mut() => Id => ());
    send!(config, c"setRequestCachePolicy:", NO_CACHE => usize => ());
    send!(config, c"setURLCredentialStorage:", std::ptr::null_mut() => Id => ());
    let class_of = delegate_class()?;
    let delegate = send!(send!(class_of.class, c"alloc" => Id), c"init" => Id);
    if delegate.is_null() {
        return None;
    }
    unsafe { *slot(delegate)? = Arc::into_raw(ctx.clone()) };
    let session = send!(
        class(c"NSURLSession"),
        c"sessionWithConfiguration:delegate:delegateQueue:",
        config => Id,
        delegate => Id,
        std::ptr::null_mut() => Id
        => Id
    );
    if session.is_null() {
        // No session will ever report invalid: take the delegate's reference back.
        drop(unsafe { take_context(delegate) });
        send!(delegate, c"release" => ());
        return None;
    }
    // The session holds the delegate until it is invalid.
    send!(delegate, c"release" => ());
    send!(session, c"retain" => Id);
    let task = request(session, address, from, if_range);
    if task.is_null() {
        send!(session, c"invalidateAndCancel" => ());
        send!(session, c"release" => ());
        return None;
    }
    send!(task, c"retain" => Id);
    send!(task, c"resume" => ());
    Some((session, task))
}

/// The request's data task (not retained); null when refused.
fn request(session: Id, address: &str, from: u64, if_range: Option<&str>) -> Id {
    let url = send!(class(c"NSURL"), c"URLWithString:", ns_string(address) => Id => Id);
    if url.is_null() {
        return std::ptr::null_mut();
    }
    let request = send!(class(c"NSMutableURLRequest"), c"requestWithURL:", url => Id => Id);
    if request.is_null() {
        return std::ptr::null_mut();
    }
    let header = |value: &str, name: &str| {
        send!(request, c"setValue:forHTTPHeaderField:", ns_string(value) => Id, ns_string(name) => Id => ());
    };
    header(USER_AGENT, "User-Agent");
    header("identity", "Accept-Encoding");
    if from > 0 {
        header(&format!("bytes={from}-"), "Range");
        if let Some(value) = if_range {
            header(value, "If-Range");
        }
    }
    send!(session, c"dataTaskWithRequest:", request => Id => Id)
}

/// Hands the queued head and body to the sink on this thread until the task ends; cancels the task
/// when `cancel` is raised or the sink says stop, and then waits at most [`CANCEL_WAIT`] for its end.
fn drain(ctx: &Context, task: Id, cancel: &AtomicBool, sink: &mut dyn Sink) -> Result<(), FetchError> {
    let mut stopped = false;
    let mut cancelled_at: Option<Instant> = None;
    loop {
        let (events, done) = {
            let Ok(mut queue) = ctx.queue.lock() else { return Err(FetchError::Network(-1)) };
            if queue.events.is_empty() && queue.done.is_none() {
                queue = match ctx.changed.wait_timeout(queue, POLL) {
                    Ok((queue, _)) => queue,
                    Err(_) => return Err(FetchError::Network(-1)),
                };
            }
            queue.bytes = 0;
            let events: Vec<Event> = queue.events.drain(..).collect();
            ctx.changed.notify_all();
            (events, queue.done)
        };
        for event in events {
            if stopped {
                break;
            }
            // A refused redirect ends with the redirect's own response: not the sink's to judge.
            match ctx.refused.load(Ordering::Acquire) {
                1 => return Err(FetchError::Insecure),
                2 => return Err(FetchError::Redirects),
                _ => {}
            }
            let more = match &event {
                Event::Head(head) => sink.head(head),
                Event::Body(bytes) => sink.body(bytes),
            };
            if !more {
                stopped = true;
                ctx.stopped.store(true, Ordering::Release);
                pooled(|| send!(task, c"cancel" => ()));
            }
        }
        if stopped {
            return Err(FetchError::Stopped);
        }
        if let Some(result) = done {
            return result;
        }
        if cancelled_at.is_none() && cancel.load(Ordering::Acquire) {
            cancelled_at = Some(Instant::now());
            ctx.stopped.store(true, Ordering::Release);
            pooled(|| send!(task, c"cancel" => ()));
        }
        if cancelled_at.is_some_and(|at| at.elapsed() > CANCEL_WAIT) {
            return Err(FetchError::Cancelled);
        }
    }
}
