//! The design's section f, without the network: a small HTTP server on 127.0.0.1 in the test and
//! a toy model. Unit tests (not `tests/`) so that this crate's test build is the only one that
//! accepts plain `http`, and only to 127.0.0.1 (`tests/release_rules.rs` checks a normal build).

// Without a backend (Linux) the server and its plans are not used.
#![cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code, unused_imports))]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::fetch::{content_range, resolve, validator, ContentRange};
use crate::install::Options;
use crate::*;

const ETAG: &str = "\"toy-1\"";

/// The toy model: 2 MiB of fixed pseudo-random bytes.
fn toy_bytes() -> Vec<u8> {
    let mut x = 0x2545_f491_4f6c_dd1du64;
    (0..2 << 20)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

fn model_of(name: &'static str, bytes: &[u8]) -> Model {
    let sha: &'static str = Box::leak(hex(&Sha256::digest(bytes)).into_boxed_str());
    Model { name, ending: "onnx", size: bytes.len() as u64, sha256: sha, maker: None }
}

/// A fresh folder for one test, under the test's own target folder (the Developer drive).
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("test-models").join(name);
    // A run stopped inside the read-only test leaves its folder read-only.
    #[cfg(unix)]
    let _ = std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o755));
    match std::fs::symlink_metadata(&dir) {
        Ok(meta) if meta.file_type().is_symlink() => std::fs::remove_file(&dir).unwrap(),
        Ok(_) => std::fs::remove_dir_all(&dir).unwrap(),
        Err(_) => {}
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What the server saw of one request.
#[derive(Clone, Debug, Default)]
struct Seen {
    path: String,
    range: Option<u64>,
    if_range: Option<String>,
    agent: Option<String>,
    cookie: bool,
    /// Every header name, lowercase.
    names: Vec<String>,
}

#[derive(Clone)]
struct Plan {
    body: Vec<u8>,
    ranges: bool,
    /// Close the first response's connection after this many body bytes, once the test raises
    /// `cut_now` (it waits until the installer holds some of them).
    cut_first_at: Option<usize>,
    cut_now: Arc<AtomicBool>,
    /// Pause after each 32 KiB piece.
    pause: Duration,
    status: u16,
    /// Send `Content-Length`.
    length: bool,
    /// A redirect: requests for this path get a 302 to that location.
    redirect: Option<(&'static str, String)>,
    /// Requests for `/r<n>` get a 302 to `r<n+1>` (relative), without end.
    chain: bool,
    /// The `ETag` sent; a range is served only when `If-Range` is absent or equal to it.
    etag: Option<String>,
    /// A 206's `Content-Range` from (first byte, total) instead of the right one.
    bad_range: Option<fn(usize, usize) -> String>,
    /// Read the request and answer nothing until the server is dropped.
    stall: bool,
    /// After the body, zeros without end (32 KiB every 10 ms) until the client hangs up.
    endless: bool,
}

impl Plan {
    fn serving(body: Vec<u8>) -> Self {
        Self {
            body,
            ranges: true,
            cut_first_at: None,
            cut_now: Arc::new(AtomicBool::new(true)),
            pause: Duration::ZERO,
            status: 200,
            length: true,
            redirect: None,
            chain: false,
            etag: Some(ETAG.into()),
            bad_range: None,
            stall: false,
            endless: false,
        }
    }
}

struct Server {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
    stop: Arc<AtomicBool>,
}

impl Server {
    fn start(plan: Plan) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let cut = Arc::new(AtomicBool::new(plan.cut_first_at.is_some()));
        let (seen2, stop2) = (seen.clone(), stop.clone());
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                if stop2.load(Ordering::Acquire) {
                    break;
                }
                let Ok(conn) = conn else { continue };
                let (plan, seen, cut, stop) = (plan.clone(), seen2.clone(), cut.clone(), stop2.clone());
                std::thread::spawn(move || serve(conn, &plan, &seen, &cut, &stop));
            }
        });
        Self { port, seen, stop }
    }

    fn address(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn serve(mut conn: TcpStream, plan: &Plan, seen: &Mutex<Vec<Seen>>, cut: &AtomicBool, stop: &AtomicBool) {
    let mut reader = BufReader::new(conn.try_clone().unwrap());
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    let mut request = Seen { path: first.split_whitespace().nth(1).unwrap_or("").to_string(), ..Seen::default() };
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':').unwrap_or((&line, ""));
        let value = value.trim().to_string();
        request.names.push(name.trim().to_ascii_lowercase());
        match name.to_ascii_lowercase().as_str() {
            "range" => request.range = value.strip_prefix("bytes=").and_then(|v| v.trim_end_matches('-').parse().ok()),
            "if-range" => request.if_range = Some(value),
            "user-agent" => request.agent = Some(value),
            "cookie" => request.cookie = true,
            _ => {}
        }
    }
    seen.lock().unwrap().push(request.clone());
    if plan.stall {
        let deadline = Instant::now() + Duration::from_secs(120);
        while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        return;
    }
    if plan.chain {
        if let Some(n) = request.path.strip_prefix("/r").and_then(|n| n.parse::<u32>().ok()) {
            let _ = write!(conn, "HTTP/1.1 302 Found\r\nLocation: r{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", n + 1);
            return;
        }
    }
    if let Some((from, to)) = &plan.redirect {
        if request.path == *from {
            let _ = write!(conn, "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return;
        }
    }
    if plan.status != 200 {
        let _ = write!(conn, "HTTP/1.1 {} Nope\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", plan.status);
        return;
    }
    let total = plan.body.len();
    let same = request.if_range.is_none() || request.if_range == plan.etag;
    let (status, start) = match request.range {
        Some(start) if plan.ranges && same && (start as usize) < total => ("206 Partial Content", start as usize),
        _ => ("200 OK", 0),
    };
    let mut head = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
    if plan.length {
        head.push_str(&format!("Content-Length: {}\r\n", total - start));
    }
    if let Some(etag) = &plan.etag {
        head.push_str(&format!("ETag: {etag}\r\n"));
    }
    if start > 0 {
        let range = plan.bad_range.map_or_else(|| format!("bytes {start}-{}/{total}", total - 1), |bad| bad(start, total));
        head.push_str(&format!("Content-Range: {range}\r\n"));
    }
    head.push_str("\r\n");
    if conn.write_all(head.as_bytes()).is_err() {
        return;
    }
    let cut_at = if cut.swap(false, Ordering::AcqRel) { plan.cut_first_at } else { None };
    let mut sent = 0usize;
    for piece in plan.body[start..].chunks(32 * 1024) {
        if let Some(at) = cut_at {
            if sent >= at {
                let deadline = Instant::now() + Duration::from_secs(60);
                while !plan.cut_now.load(Ordering::Acquire) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(1));
                }
                // The end of what was sent, then the close: the client holds exactly `at` bytes.
                let _ = conn.flush();
                let _ = conn.shutdown(std::net::Shutdown::Write);
                return;
            }
        }
        if conn.write_all(piece).is_err() {
            return;
        }
        sent += piece.len();
        if !plan.pause.is_zero() {
            std::thread::sleep(plan.pause);
        }
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    while plan.endless && Instant::now() < deadline && conn.write_all(&[0; 32 * 1024]).is_ok() {
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn options(dir: &Path, address: String) -> Options {
    Options { dir: Some(dir.to_path_buf()), address, backend: fetch::system_backend(), fault: None, slow: Duration::ZERO, fail_pin: false }
}

/// A new installer; its opening check may still run.
fn installer(model: Model, dir: &Path, address: String) -> Installer {
    Installer::with_options(model, options(dir, address))
}

/// A new installer whose opening check has ended.
fn opened(model: Model, dir: &Path, address: String) -> Installer {
    let mut installer = installer(model, dir, address);
    installer.wait();
    installer
}

fn accepted(model: Model, dir: &Path, address: String) -> Installer {
    let installer = opened(model, dir, address);
    installer.accept_terms().unwrap();
    installer
}

/// Waits until no thread runs; the state then.
fn settle(installer: &mut Installer) -> State {
    installer.wait();
    installer.state()
}

fn running(installer: &Installer) -> bool {
    *installer.shared.running.lock().unwrap()
}

/// The names in a folder, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// Files of the model in the folder (the terms file, the validator and the lock aside).
fn model_files(dir: &Path) -> Vec<String> {
    names(dir).into_iter().filter(|n| n.ends_with(".onnx") || n.ends_with(".th") || n.ends_with(".part") || n.contains(".tmp-")).collect()
}

fn wait_for(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !ready() {
        assert!(Instant::now() < deadline, "the state never came");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Drops the installer: the drop returns within about `DROP_WAIT` (never holding the UI thread),
/// and its thread, left to end on its own if it still ran, is gone within `bound`.
fn drop_and_check_gone(installer: Installer, bound: Duration) {
    let shared = installer.shared.clone();
    let start = Instant::now();
    drop(installer);
    let took = start.elapsed();
    assert!(took < DROP_WAIT + Duration::from_millis(400), "the drop took {took:?}");
    // The thread holds the other reference until it ends.
    while Arc::strong_count(&shared) > 1 {
        assert!(start.elapsed() < bound, "the thread still runs after {bound:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!*shared.running.lock().unwrap(), "a job still runs");
}

// ---- pure parts ----

#[test]
fn the_models_folder_per_system_and_its_override() {
    // Absolute on this system (Windows needs a drive).
    let abs = |p: &str| Some(PathBuf::from(if cfg!(windows) { format!("C:{p}") } else { p.to_string() }));
    assert_eq!(dir_from(abs("/dev/models"), abs("/home/u"), None, None), abs("/dev/models"));
    // A relative override would depend on the host's working folder: ignored.
    let fallback = dir_from(Some(PathBuf::from("rel")), abs("/home/u"), abs("/local"), None);
    if cfg!(target_os = "macos") {
        assert_eq!(fallback, abs("/home/u/Library/Application Support/OpenGrid/OpenLimiter/models"));
    } else if cfg!(windows) {
        assert_eq!(fallback, abs("/local/OpenGrid/OpenLimiter/models"));
    } else {
        assert_eq!(fallback, abs("/home/u/.local/share/OpenGrid/OpenLimiter/models"));
        assert_eq!(dir_from(None, abs("/home/u"), None, abs("/xdg")), abs("/xdg/OpenGrid/OpenLimiter/models"));
    }
}

/// The models expected are the ones the stems crate makes (`crates/stems/tools`), and Demucs as its
/// maker publishes it, when they are on disk (they are not in the repository).
#[test]
fn the_stem_models_expected_are_the_ones_the_stems_crate_makes() {
    for (model, file) in [(SPLEETER, "4stems.onnx"), (SCNET, "scnet/scnet.onnx"), (DEMUCS, "demucs/955717e8-8726e21a.th")] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../stems/build").join(file);
        if !path.is_file() {
            eprintln!("skipped: {} not found", path.display());
            continue;
        }
        assert!(load_file(&model, &path).is_ok(), "{} is not the model expected (its size or SHA-256)", path.display());
    }
}

#[test]
fn the_stem_models_are_named_by_their_hashes_and_have_their_addresses() {
    assert_eq!(MODELS.map(|model| model.file_name().unwrap()), ["stem-model-2c163067.onnx", "scnet-222701ea.onnx", "demucs-8726e21a.th"]);
    // OpenGrid's files are in one folder; what OpenGrid does not hand on comes from its maker.
    let addresses = MODELS.map(|model| model_address(&model));
    assert_eq!(addresses[0], format!("{MODELS_ADDRESS}/stem-model-2c163067.onnx"));
    assert_eq!(addresses[1], format!("{MODELS_ADDRESS}/scnet-222701ea.onnx"));
    assert_eq!(addresses[2], "https://dl.fbaipublicfiles.com/demucs/hybrid_transformer/955717e8-8726e21a.th");
    assert!(addresses.iter().all(|address| fetch::check_address(address).is_some_and(|a| a.secure)));
    // The page tells a picked file by its size before its installer checks the hash.
    const { assert!(SPLEETER.size != SCNET.size && SCNET.size != DEMUCS.size && DEMUCS.size != SPLEETER.size) };
    // Names that could leave the folder are refused.
    for name in ["../x", "a/b", "a\\b", "", "A"] {
        assert_eq!(Model { name, ..SPLEETER }.file_name(), None, "{name}");
    }
    for ending in ["/x", "", "..", "a/b"] {
        assert_eq!(Model { ending, ..SPLEETER }.file_name(), None, "{ending}");
    }
    assert_eq!(Model { sha256: "../../../../../../../../../../../../../../../../../../../../../../", ..SPLEETER }.file_name(), None);
    // Sizes the progress word cannot carry, and an empty model.
    assert_eq!(Model { size: 1 << 56, ..SPLEETER }.file_name(), None);
    assert_eq!(Model { size: 0, ..SPLEETER }.file_name(), None);
    assert!(Model { size: (1 << 56) - 1, ..SPLEETER }.file_name().is_some());
}

#[test]
fn addresses_https_only_plain_http_to_the_test_loopback() {
    let a = fetch::check_address("https://example.com/m/x.onnx").unwrap();
    assert_eq!((a.secure, a.host.as_str(), a.port, a.path.as_str()), (true, "example.com", 443, "/m/x.onnx"));
    assert_eq!(fetch::check_address("https://example.com:8443").unwrap().port, 8443);
    assert!(fetch::check_address("http://127.0.0.1:9/x").is_some(), "the test build allows the loopback");
    for bad in ["http://example.com/x", "http://localhost/x", "ftp://x/y", "https://u@x/y", "https://x/a b", "https://x/y#z", "https://:1/", "https://x:0/", "https://-x/", "file:///etc/passwd", ""] {
        assert!(fetch::check_address(bad).is_none(), "{bad}");
    }
    assert_eq!(address_host("https://models.example.org:8443/a"), "models.example.org");
}

#[test]
fn a_content_range_is_read_whole() {
    assert_eq!(content_range("bytes 1024-2047/2048"), Some(ContentRange { first: 1024, last: 2047, total: Some(2048) }));
    assert_eq!(content_range("bytes 0-9/*"), Some(ContentRange { first: 0, last: 9, total: None }));
    for bad in ["items 1-2/3", "bytes 5-4/10", "bytes 0-10/10", "bytes 1-2", "bytes x-2/3", "bytes 1-2/y", ""] {
        assert_eq!(content_range(bad), None, "{bad}");
    }
    assert_eq!(validator(Some("\"a\""), Some("Tue, 01 Dec 2026 10:00:00 GMT")).as_deref(), Some("\"a\""));
    assert_eq!(validator(Some("W/\"a\""), Some("Tue, 01 Dec 2026 10:00:00 GMT")).as_deref(), Some("Tue, 01 Dec 2026 10:00:00 GMT"));
    assert_eq!(validator(Some("W/\"a\""), None), None);
    assert_eq!(validator(Some("\"a\nb\""), None), None);
    assert_eq!(validator(Some(&"x".repeat(fetch::MAX_HEADER + 1)), None), None);
}

#[test]
fn redirect_locations_resolve_like_a_browser() {
    let base = fetch::check_address("https://a.example/m/x.onnx?v=1").unwrap();
    let cases = [
        ("https://b.example/y", "https://b.example/y"),
        ("//c.example/z", "https://c.example/z"),
        ("/root.onnx", "https://a.example:443/root.onnx"),
        ("next.onnx", "https://a.example:443/m/next.onnx"),
        ("r2", "https://a.example:443/m/r2"),
        ("?v=2", "https://a.example:443/m/x.onnx?v=2"),
    ];
    for (location, want) in cases {
        assert_eq!(resolve(&base, location).as_deref(), Some(want), "{location}");
    }
    assert_eq!(resolve(&base, " "), None);
    let top = fetch::check_address("https://a.example").unwrap();
    assert_eq!(resolve(&top, "x").as_deref(), Some("https://a.example:443/x"));
}

// ---- section f ----

#[cfg(any(target_os = "macos", windows))]
#[test]
fn f1_a_wrong_hash_fails_and_leaves_nothing() {
    let bytes = toy_bytes();
    let model = model_of("toy-a", &bytes);
    let mut other = bytes.clone();
    other[1000] ^= 1;
    let server = Server::start(Plan::serving(other));
    let dir = scratch("f1");
    let mut installer = accepted(model, &dir, server.address("/m.onnx"));
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Failed(Failure::NotTheModel));
    assert!(model_files(&dir).is_empty(), "{:?}", names(&dir));
    assert_eq!(installer.model_path(), None);
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn f1_a_response_longer_than_the_model_is_refused() {
    let bytes = toy_bytes();
    let model = model_of("toy-b", &bytes);
    let mut longer = bytes.clone();
    longer.extend_from_slice(&[0; 1000]);
    // With a length: refused before the body; without one (and a body without end): cut off at
    // the model's size.
    let plans = [(Plan::serving(longer), "f1-long-a"), (Plan { length: false, endless: true, ..Plan::serving(bytes) }, "f1-long-b")];
    for (plan, folder) in plans {
        let server = Server::start(plan);
        let dir = scratch(folder);
        let mut installer = accepted(model, &dir, server.address("/m.onnx"));
        installer.download().unwrap();
        assert!(installer.finish(Duration::from_secs(20)), "{folder}: the response was not cut off");
        assert_eq!(installer.state(), State::Failed(Failure::NotTheModel), "{folder}");
        assert!(model_files(&dir).is_empty(), "{:?}", names(&dir));
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_good_download_installs_the_model_with_one_plain_request() {
    let bytes = toy_bytes();
    let model = model_of("toy-c", &bytes);
    let server = Server::start(Plan::serving(bytes.clone()));
    let dir = scratch("good");
    let mut installer = accepted(model, &dir, server.address("/m.onnx"));
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    let path = installer.model_path().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(model_files(&dir), vec![model.file_name().unwrap()]);
    let seen = server.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!((seen[0].range, seen[0].agent.as_deref(), seen[0].cookie), (None, Some("OpenLimiter"), false));
    // Nothing but what HTTP needs: no identifier, no cookie, no credentials.
    let allowed = ["host", "user-agent", "accept", "accept-encoding", "accept-language", "connection", "range"];
    assert!(seen[0].names.iter().all(|n| allowed.contains(&n.as_str())), "{:?}", seen[0].names);
    assert_eq!(load_file(&model, &path), Ok(bytes.clone()));
    assert_eq!(load_in(&model, &dir), Ok(bytes));
    // No validator stays once the model is in place.
    assert!(!names(&dir).iter().any(|n| n.ends_with(".validator")), "{:?}", names(&dir));
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn f2_interrupted_at_half_then_resume_with_a_range() {
    let bytes = toy_bytes();
    let model = model_of("toy-d", &bytes);
    let half = bytes.len() / 2;
    let cut_now = Arc::new(AtomicBool::new(false));
    let server = Server::start(Plan { cut_first_at: Some(half), cut_now: cut_now.clone(), ..Plan::serving(bytes.clone()) });
    let dir = scratch("f2-ranges");
    let mut installer = accepted(model, &dir, server.address("/m.onnx"));
    installer.download().unwrap();
    // The cut comes once the installer holds some of the bytes.
    wait_for(|| matches!(installer.state(), State::Downloading { done, .. } if done > 0));
    cut_now.store(true, Ordering::Release);
    let State::Failed(Failure::Interrupted { done, total }) = settle(&mut installer) else { panic!("{:?}", installer.state()) };
    assert_eq!(total, model.size);
    assert!(done > 0 && done as usize <= half, "{done}");
    // A new installer (the page reopened) finds the partial file.
    let mut again = opened(model, &dir, server.address("/m.onnx"));
    assert_eq!(again.state(), State::Failed(Failure::Interrupted { done, total }));
    again.download().unwrap();
    assert_eq!(settle(&mut again), State::Installed);
    assert_eq!(std::fs::read(again.model_path().unwrap()).unwrap(), bytes);
    let seen = server.seen();
    assert_eq!(seen.iter().map(|s| s.range).collect::<Vec<_>>(), vec![None, Some(done)], "Resume asks for what is missing");
    assert_eq!(seen[1].if_range.as_deref(), Some(ETAG), "only if it is the same file");
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn f2_resume_from_the_start_when_the_server_has_no_ranges_and_the_bar_never_goes_back() {
    let bytes = toy_bytes();
    let model = model_of("toy-e", &bytes);
    let half = bytes.len() / 2;
    let cut_now = Arc::new(AtomicBool::new(false));
    let server = Server::start(Plan { cut_first_at: Some(half), cut_now: cut_now.clone(), ranges: false, pause: Duration::from_millis(2), ..Plan::serving(bytes.clone()) });
    let dir = scratch("f2-no-ranges");
    let mut installer = accepted(model, &dir, server.address("/m.onnx"));
    installer.download().unwrap();
    // The cut comes once the installer holds some of the bytes.
    wait_for(|| matches!(installer.state(), State::Downloading { done, .. } if done > 0));
    cut_now.store(true, Ordering::Release);
    let State::Failed(Failure::Interrupted { done, .. }) = settle(&mut installer) else { panic!("{:?}", installer.state()) };
    assert!(done > 0 && done as usize <= half, "{done}");
    let file_len = |suffix: &str| names(&dir).iter().find(|n| n.ends_with(suffix)).and_then(|n| std::fs::metadata(dir.join(n)).ok()).map(|m| m.len());
    assert!(file_len(".part.validator").is_some(), "the cut download keeps its validator");
    installer.download().unwrap();
    let (mut last, mut restarted) = (0, false);
    while running(&installer) {
        if let State::Downloading { done, .. } = installer.state() {
            assert!(done >= last, "the bar went back from {last} to {done}");
            last = done;
        }
        // While the whole file comes again, `.part` holds fewer bytes than the cut left: the old
        // validator is already gone.
        if file_len(".onnx.part").is_some_and(|len| len > 0 && len < done) {
            restarted = true;
            assert_eq!(file_len(".part.validator"), None, "new bytes beside the old validator");
        }
    }
    assert!(restarted, "the restart was not seen");
    assert_eq!(settle(&mut installer), State::Installed);
    assert_eq!(std::fs::read(installer.model_path().unwrap()).unwrap(), bytes);
    assert_eq!(server.seen().iter().map(|s| s.range).collect::<Vec<_>>(), vec![None, Some(done)], "a range asked, the whole file served");
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_partial_without_a_validator_starts_over() {
    let bytes = toy_bytes();
    let model = model_of("toy-e2", &bytes);
    let server = Server::start(Plan { etag: None, ..Plan::serving(bytes.clone()) });
    let dir = scratch("no-validator");
    // Half a file whose version the server never named.
    std::fs::write(dir.join(format!("{}.part", model.file_name().unwrap())), &bytes[..bytes.len() / 2]).unwrap();
    let mut installer = accepted(model, &dir, server.address("/m.onnx"));
    assert!(matches!(installer.state(), State::Failed(Failure::Interrupted { .. })));
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    assert_eq!(server.seen()[0].range, None, "no range without a validator");
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_partial_answer_that_does_not_fit_is_refused_before_a_byte_is_appended() {
    let bytes = toy_bytes();
    let model = model_of("toy-e3", &bytes);
    let bad: [fn(usize, usize) -> String; 4] = [
        |start, total| format!("bytes {}-{}/{total}", start + 1, total - 1),
        |start, total| format!("bytes {start}-{}/{total}", total - 2),
        |start, total| format!("bytes {start}-{}/{}", total - 1, total + 1),
        |start, total| format!("bytes {start}-{}/*", total - 1),
    ];
    for (n, bad_range) in bad.into_iter().enumerate() {
        let server = Server::start(Plan { bad_range: Some(bad_range), ..Plan::serving(bytes.clone()) });
        let dir = scratch(&format!("bad-range-{n}"));
        let part = dir.join(format!("{}.part", model.file_name().unwrap()));
        let half = &bytes[..bytes.len() / 2];
        std::fs::write(&part, half).unwrap();
        std::fs::write(dir.join(format!("{}.part.validator", model.file_name().unwrap())), ETAG).unwrap();
        let mut installer = accepted(model, &dir, server.address("/m.onnx"));
        installer.download().unwrap();
        assert_eq!(settle(&mut installer), State::Failed(Failure::Server { status: 206 }), "case {n}");
        assert_eq!(std::fs::read(&part).unwrap(), half, "case {n}: the partial file is as it was");
        assert_eq!(server.seen()[0].range, Some(half.len() as u64));
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn cancel_keeps_the_partial_file_for_resume() {
    let bytes = toy_bytes();
    let model = model_of("toy-f", &bytes);
    let server = Server::start(Plan { pause: Duration::from_millis(20), ..Plan::serving(bytes.clone()) });
    let dir = scratch("cancel");
    let mut installer = accepted(model, &dir, server.address("/m.onnx"));
    installer.download().unwrap();
    wait_for(|| matches!(installer.state(), State::Downloading { done, .. } if done > 0));
    installer.cancel();
    let State::Failed(Failure::Interrupted { done, .. }) = settle(&mut installer) else { panic!("{:?}", installer.state()) };
    assert!(done > 0 && done < model.size, "{done}");
    assert!(names(&dir).iter().any(|n| n.ends_with(".part")));
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    assert_eq!(std::fs::read(installer.model_path().unwrap()).unwrap(), bytes);
    assert!(server.seen()[1].range.is_some_and(|r| r > 0));
}

// ---- shutdown: the thread is gone when the drop returns ----

#[cfg(any(target_os = "macos", windows))]
#[test]
fn dropping_the_installer_during_a_download_ends_its_thread() {
    let bytes = toy_bytes();
    let model = model_of("toy-drop-a", &bytes);
    let server = Server::start(Plan { pause: Duration::from_millis(20), ..Plan::serving(bytes.clone()) });
    let dir = scratch("drop-download");
    let mut installer = accepted(model, &dir, server.address("/m.onnx"));
    installer.download().unwrap();
    wait_for(|| matches!(installer.state(), State::Downloading { done, .. } if done > 0));
    drop_and_check_gone(installer, Duration::from_secs(6));
    // The partial file stays for the next opening's Resume.
    assert!(opened(model, &dir, String::new()).state() != State::NoModel);
}

#[test]
fn an_install_never_starts_unless_the_binary_is_pinned() {
    let bytes = toy_bytes();
    let model = model_of("toy-unpinned", &bytes);
    let dir = scratch("unpinned");
    let picked = scratch("unpinned-picked").join("m.onnx");
    std::fs::write(&picked, &bytes).unwrap();
    let mut installer = Installer::with_options(model, Options { fail_pin: true, ..options(&dir, String::new()) });
    // No worker at the opening, nor for an install.
    assert_eq!(installer.state(), State::Failed(Failure::NotPinned));
    assert!(installer.thread.is_none() && !running(&installer));
    installer.install_from_file(&picked).unwrap();
    assert_eq!(installer.state(), State::Failed(Failure::NotPinned));
    assert!(installer.thread.is_none() && !running(&installer));
    assert!(model_files(&dir).is_empty(), "{:?}", names(&dir));
    assert_eq!(Arc::strong_count(&installer.shared), 1, "a thread holds the state");
}

// Windows: a stalled request ends when its receive timeout (30 s) ends the call it is in.
#[cfg(any(target_os = "macos", windows))]
#[test]
fn dropping_the_installer_during_a_stalled_request_ends_its_thread() {
    let bytes = toy_bytes();
    let model = model_of("toy-drop-b", &bytes);
    let server = Server::start(Plan { stall: true, ..Plan::serving(bytes.clone()) });
    let dir = scratch("drop-stalled");
    let mut installer = accepted(model, &dir, server.address("/m.onnx"));
    installer.download().unwrap();
    wait_for(|| !server.seen().is_empty());
    std::thread::sleep(Duration::from_millis(200));
    drop_and_check_gone(installer, Duration::from_secs(if cfg!(windows) { 40 } else { 6 }));
}

#[test]
fn dropping_the_installer_during_its_check_ends_its_thread() {
    let bytes = toy_bytes();
    let model = model_of("toy-drop-c", &bytes);
    let dir = scratch("drop-check");
    std::fs::write(dir.join(model.file_name().unwrap()), &bytes).unwrap();
    // A slow disk: the opening check takes 2 s a piece.
    let slow = Options { slow: Duration::from_secs(2), ..options(&dir, String::new()) };
    let installer = Installer::with_options(model, slow);
    wait_for(|| installer.state() == State::Checking);
    std::thread::sleep(Duration::from_millis(100));
    drop_and_check_gone(installer, Duration::from_secs(3));
}

#[test]
fn dropping_the_installer_during_install_from_file_ends_its_thread() {
    let bytes = toy_bytes();
    let model = model_of("toy-drop-d", &bytes);
    let dir = scratch("drop-import");
    let picked = scratch("drop-import-picked").join("m.onnx");
    std::fs::write(&picked, &bytes).unwrap();
    let mut installer = Installer::with_options(model, Options { slow: Duration::from_secs(2), ..options(&dir, String::new()) });
    installer.wait();
    installer.install_from_file(&picked).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    drop_and_check_gone(installer, Duration::from_secs(3));
    // A cancelled import leaves no staging file behind and the picked file as it was.
    assert!(model_files(&dir).is_empty(), "{:?}", names(&dir));
    assert_eq!(std::fs::read(&picked).unwrap(), bytes);
}

#[test]
fn the_binary_is_pinned_once_an_install_starts() {
    let dir = scratch("pin");
    let _installer = opened(model_of("toy-pin", &toy_bytes()), &dir, String::new());
    assert!(pin::pinned(), "the opening check pins this binary");
}

// ---- one installer on the machine ----

#[cfg(any(target_os = "macos", windows))]
#[test]
fn f3_two_installers_make_one_request_and_one_file() {
    let bytes = toy_bytes();
    let model = model_of("toy-g", &bytes);
    let server = Server::start(Plan { pause: Duration::from_millis(10), ..Plan::serving(bytes.clone()) });
    let dir = scratch("f3");
    let mut first = accepted(model, &dir, server.address("/m.onnx"));
    first.download().unwrap();
    wait_for(|| matches!(first.state(), State::Downloading { done, .. } if done > 0));
    // A second instance (another host or format) opened now: it sees the install, requests nothing.
    let mut second = installer(model, &dir, server.address("/m.onnx"));
    wait_for(|| matches!(second.state(), State::OtherInstalling { done, .. } if done > 0));
    // A click on Download there changes nothing either: it follows the first.
    assert_eq!(second.download(), Err(Refused::Busy));
    assert_eq!(settle(&mut first), State::Installed);
    assert_eq!(settle(&mut second), State::Installed);
    assert_eq!(server.seen().len(), 1, "one request on the machine");
    assert_eq!(model_files(&dir), vec![model.file_name().unwrap()]);
    assert_eq!(second.model_path(), first.model_path());
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn f3_a_download_clicked_while_another_installs_waits_for_it() {
    let bytes = toy_bytes();
    let model = model_of("toy-h", &bytes);
    let server = Server::start(Plan { pause: Duration::from_millis(10), ..Plan::serving(bytes.clone()) });
    let dir = scratch("f3-click");
    // Both made before either starts: the second's click finds the lock taken.
    let mut first = accepted(model, &dir, server.address("/m.onnx"));
    let mut second = opened(model, &dir, server.address("/m.onnx"));
    first.download().unwrap();
    wait_for(|| matches!(first.state(), State::Downloading { done, .. } if done > 0));
    second.download().unwrap();
    wait_for(|| matches!(second.state(), State::OtherInstalling { .. }) || second.state() == State::Installed);
    assert_eq!(settle(&mut first), State::Installed);
    assert_eq!(settle(&mut second), State::Installed);
    assert_eq!(server.seen().len(), 1);
    assert_eq!(model_files(&dir), vec![model.file_name().unwrap()]);
}

// ---- install from file ----

#[test]
fn f4_install_from_file_of_a_non_model_is_refused_and_copies_nothing() {
    let bytes = toy_bytes();
    let model = model_of("toy-i", &bytes);
    let dir = scratch("f4");
    let picked = scratch("f4-picked");
    let shorter = picked.join("short.onnx");
    std::fs::write(&shorter, &bytes[..1000]).unwrap();
    let mut same_size = bytes.clone();
    same_size[5] ^= 0x40;
    let replaced = picked.join("replaced.onnx");
    std::fs::write(&replaced, &same_size).unwrap();
    let mut installer = opened(model, &dir, String::new());
    for path in [&shorter, &replaced] {
        installer.install_from_file(path).unwrap();
        assert_eq!(settle(&mut installer), State::Failed(Failure::NotTheModel), "{path:?}");
        assert!(model_files(&dir).is_empty(), "{:?}", names(&dir));
        assert!(path.exists(), "a refused picked file is left where it was");
    }
    let good = picked.join("good.onnx");
    std::fs::write(&good, &bytes).unwrap();
    installer.install_from_file(&good).unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    assert_eq!(model_files(&dir), vec![model.file_name().unwrap()]);
    assert_eq!(std::fs::read(&good).unwrap(), bytes, "the picked file is copied, not moved");
}

#[test]
fn install_from_file_has_its_own_staging_file_and_never_touches_a_partial_download() {
    let bytes = toy_bytes();
    let model = model_of("toy-i2", &bytes);
    let dir = scratch("two-staging");
    let part = dir.join(format!("{}.part", model.file_name().unwrap()));
    let half = bytes[..bytes.len() / 2].to_vec();
    std::fs::write(&part, &half).unwrap();
    let mut installer = opened(model, &dir, String::new());
    assert!(matches!(installer.state(), State::Failed(Failure::Interrupted { .. })));
    // A wrong file of the right size, and the partial download itself, picked.
    let picked = scratch("two-staging-picked").join("wrong.onnx");
    let mut wrong = bytes.clone();
    wrong[7] ^= 1;
    std::fs::write(&picked, &wrong).unwrap();
    for path in [&picked, &part] {
        installer.install_from_file(path).unwrap();
        assert_eq!(settle(&mut installer), State::Failed(Failure::NotTheModel), "{path:?}");
        assert_eq!(std::fs::read(&part).unwrap(), half, "the partial download is as it was");
    }
    assert!(!names(&dir).iter().any(|n| n.contains(".tmp-")), "{:?}", names(&dir));
    // The model, picked: installed, and the partial download is of no use any more.
    let good = picked.with_file_name("good.onnx");
    std::fs::write(&good, &bytes).unwrap();
    installer.install_from_file(&good).unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    assert_eq!(model_files(&dir), vec![model.file_name().unwrap()]);
}

/// Unix: the name is checked against the open file before `renameat` (Windows renames the handle
/// itself, so there is no name to check).
#[cfg(unix)]
#[test]
fn a_name_replaced_before_the_rename_is_refused() {
    let path = scratch("swap");
    let dir = crate::dir::Dir::open(&path, true).unwrap();
    let file = dir.file("a", crate::dir::Mode::CreateNew).unwrap();
    std::fs::write(path.join("other"), b"x").unwrap();
    std::fs::rename(path.join("other"), path.join("a")).unwrap();
    assert!(dir.rename(&file, "a", "b").is_err());
    assert!(!path.join("b").exists(), "the replacing file was renamed");
    assert_eq!(std::fs::read(path.join("a")).unwrap(), b"x");
}

#[test]
fn a_whole_partial_download_picked_is_installed_and_never_deleted() {
    let bytes = toy_bytes();
    let model = model_of("toy-i3", &bytes);
    let dir = scratch("picked-part");
    let part = dir.join(format!("{}.part", model.file_name().unwrap()));
    std::fs::write(&part, &bytes).unwrap();
    let mut installer = opened(model, &dir, String::new());
    installer.install_from_file(&part).unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    assert_eq!(std::fs::read(installer.model_path().unwrap()).unwrap(), bytes);
    assert_eq!(std::fs::read(&part).unwrap(), bytes, "the picked file is still there, whole");
}

#[cfg(unix)]
#[test]
fn a_picked_pipe_never_blocks() {
    let bytes = toy_bytes();
    let model = model_of("toy-fifo", &bytes);
    let dir = scratch("fifo");
    let fifo = scratch("fifo-picked").join("m.onnx");
    let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let mut installer = opened(model, &dir, String::new());
    installer.install_from_file(&fifo).unwrap();
    assert!(installer.finish(Duration::from_secs(5)), "the install blocked on a pipe");
    assert_eq!(installer.state(), State::Failed(Failure::NotTheModel));
    // The loader refuses it too, at once.
    let start = Instant::now();
    assert_eq!(load_file(&model, &fifo), Err(LoadError::Damaged));
    assert!(start.elapsed() < Duration::from_secs(2));
}

// ---- loading ----

#[test]
fn f4_a_damaged_installed_file_is_caught_at_opening_and_at_load() {
    let bytes = toy_bytes();
    let model = model_of("toy-j", &bytes);
    let dir = scratch("f4-damaged");
    let path = dir.join(model.file_name().unwrap());
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(load_file(&model, &path), Ok(bytes.clone()));
    assert_eq!(opened(model, &dir, String::new()).state(), State::Installed);
    // Same size, one bit changed: the opening checks the hash, not the size.
    let mut damaged = bytes.clone();
    damaged[bytes.len() - 1] ^= 1;
    std::fs::write(&path, &damaged).unwrap();
    assert_eq!(load_file(&model, &path), Err(LoadError::Damaged));
    assert_eq!(load_in(&model, &dir), Err(LoadError::Damaged));
    assert_eq!(opened(model, &dir, String::new()).state(), State::Failed(Failure::Damaged));
    std::fs::write(&path, &bytes[1..]).unwrap();
    assert_eq!(load_file(&model, &path), Err(LoadError::Damaged));
    std::fs::remove_file(&path).unwrap();
    assert_eq!(load_in(&model, &dir), Err(LoadError::NotInstalled));
}

#[cfg(unix)]
#[test]
fn a_link_is_never_the_model_nor_the_folder() {
    let bytes = toy_bytes();
    let model = model_of("toy-k", &bytes);
    let dir = scratch("link");
    let elsewhere = scratch("link-target").join("real.onnx");
    std::fs::write(&elsewhere, &bytes).unwrap();
    let path = dir.join(model.file_name().unwrap());
    // A symbolic link at the model's name.
    std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
    assert_eq!(load_file(&model, &path), Err(LoadError::Damaged));
    assert_eq!(load_in(&model, &dir), Err(LoadError::Damaged));
    assert_eq!(opened(model, &dir, String::new()).state(), State::Failed(Failure::Damaged));
    // A hard link: a second name for a file elsewhere.
    std::fs::remove_file(&path).unwrap();
    std::fs::hard_link(&elsewhere, &path).unwrap();
    assert_eq!(load_in(&model, &dir), Err(LoadError::Damaged));
    std::fs::remove_file(&path).unwrap();
    // The models folder itself a link: refused, nothing written through it.
    let real = scratch("link-real-folder");
    let linked = scratch("link-folder");
    std::fs::remove_dir(&linked).unwrap();
    std::os::unix::fs::symlink(&real, &linked).unwrap();
    let picked = scratch("link-picked").join("m.onnx");
    std::fs::write(&picked, &bytes).unwrap();
    let mut installer = opened(model, &linked, String::new());
    assert!(installer.accept_terms().is_err());
    installer.install_from_file(&picked).unwrap();
    assert!(matches!(settle(&mut installer), State::Failed(_)), "{:?}", installer.state());
    assert!(names(&real).is_empty(), "{:?}", names(&real));
}

/// A symbolic link to a file; `false` where this account may not make one (Windows without the
/// privilege).
fn file_link(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link).is_ok();
    #[cfg(windows)]
    return match std::os::windows::fs::symlink_file(target, link) {
        Ok(()) => true,
        Err(e) => {
            // CI runs with the privilege: there, a test without its link fails.
            assert!(std::env::var_os("CI").is_none(), "no symbolic link made on CI: {e}");
            println!("no symbolic link made ({e}): skipped");
            false
        }
    };
}

/// Unix: a symbolic link. Windows: a reparse point (a symbolic link), opened as itself and refused.
#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_link_at_the_partial_file_is_not_written_through() {
    let bytes = toy_bytes();
    let model = model_of("toy-k2", &bytes);
    let dir = scratch("link-part");
    let elsewhere = scratch("link-part-target").join("real.onnx");
    std::fs::write(&elsewhere, &bytes[..bytes.len() / 2]).unwrap();
    let part = dir.join(format!("{}.part", model.file_name().unwrap()));
    if !file_link(&elsewhere, &part) {
        return;
    }
    let server = Server::start(Plan::serving(bytes.clone()));
    let mut installer = accepted(model, &dir, server.address("/m.onnx"));
    installer.download().unwrap();
    assert!(matches!(settle(&mut installer), State::Failed(_)));
    assert_eq!(std::fs::read(&elsewhere).unwrap(), &bytes[..bytes.len() / 2], "the link's target is untouched");
    assert_eq!(server.seen().len(), 0, "refused before any request");
}

#[cfg(unix)]
#[test]
fn the_folder_and_its_files_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let bytes = toy_bytes();
    let model = model_of("toy-private", &bytes);
    let dir = scratch("private");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let picked = scratch("private-picked").join("m.onnx");
    std::fs::write(&picked, &bytes).unwrap();
    // An existing file the installer writes (the lock) left open to others is made private.
    let lock = dir.join(install::Names::of(&model).unwrap().lock);
    std::fs::write(&lock, b"").unwrap();
    std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o644)).unwrap();
    let mut installer = accepted(model, &dir, String::new());
    installer.install_from_file(&picked).unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    let mode = |p: &Path| std::fs::symlink_metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700);
    for name in names(&dir) {
        assert_eq!(mode(&dir.join(&name)), 0o600, "{name}");
    }
    // A new folder is made private from the start.
    let fresh = scratch("private-new").join("a").join("models");
    let installer = opened(model, &fresh, String::new());
    installer.accept_terms().unwrap();
    assert_eq!(mode(&fresh), 0o700);
}

// ---- terms ----

#[test]
fn ticks_at_once_each_write_the_terms_whole_and_leave_no_temporary() {
    let bytes = toy_bytes();
    let model = model_of("toy-terms", &bytes);
    let dir = scratch("terms");
    let a = opened(model, &dir, String::new());
    let b = opened(model, &dir, String::new());
    std::thread::scope(|scope| {
        for installer in [&a, &b] {
            scope.spawn(move || {
                for _ in 0..50 {
                    installer.accept_terms().unwrap();
                }
            });
        }
    });
    assert!(!names(&dir).iter().any(|n| n.contains(".tmp-")), "{:?}", names(&dir));
    assert!(opened(model, &dir, String::new()).terms_accepted());
}

#[test]
fn temporaries_left_by_a_crash_are_removed_at_opening() {
    let bytes = toy_bytes();
    let model = model_of("toy-stale", &bytes);
    let stem = format!("{}-{}", model.name, &model.sha256[..8]);
    let dir = scratch("stale");
    let old = dir.join(format!("{stem}.tmp-small-1-0-0"));
    let young = dir.join(format!("{stem}.tmp-import-1-1-0"));
    let other = dir.join("someone-elses.tmp-small-1-0-0");
    for path in [&old, &young, &other] {
        std::fs::write(path, b"x").unwrap();
    }
    let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    for path in [&old, &other] {
        std::fs::File::options().write(true).open(path).unwrap().set_modified(hour_ago).unwrap();
    }
    let _installer = opened(model, &dir, String::new());
    assert!(!old.exists(), "a stale temporary of this model is removed");
    assert!(young.exists(), "a young one may be another installer's, being written");
    assert!(other.exists(), "another model's is not this installer's");
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn f5_a_full_disk_leaves_nothing_behind() {
    let bytes = toy_bytes();
    let model = model_of("toy-l", &bytes);
    let server = Server::start(Plan::serving(bytes.clone()));
    let dir = scratch("f5-full");
    let mut installer = Installer::with_options(model, Options { fault: Some((100_000, enospc())), ..options(&dir, server.address("/m.onnx")) });
    installer.wait();
    installer.accept_terms().unwrap();
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Failed(Failure::DiskFull));
    assert!(model_files(&dir).is_empty(), "{:?}", names(&dir));
}

fn enospc() -> i32 {
    if cfg!(windows) {
        112 // ERROR_DISK_FULL
    } else {
        28
    }
}

#[cfg(unix)]
#[cfg(any(target_os = "macos", windows))]
#[test]
fn f5_a_sandbox_refusal_has_its_own_state() {
    let bytes = toy_bytes();
    let model = model_of("toy-m", &bytes);
    let server = Server::start(Plan::serving(bytes.clone()));
    let dir = scratch("f5-sandbox");
    let mut installer = Installer::with_options(model, Options { fault: Some((0, libc::EPERM)), ..options(&dir, server.address("/m.onnx")) });
    installer.wait();
    installer.accept_terms().unwrap();
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Failed(Failure::Sandbox));
    assert!(model_files(&dir).is_empty(), "{:?}", names(&dir));
}

#[cfg(unix)]
#[cfg(any(target_os = "macos", windows))]
#[test]
fn f5_a_read_only_folder_refuses_the_download_and_uses_a_picked_file_in_place() {
    use std::os::unix::fs::PermissionsExt;
    let bytes = toy_bytes();
    let model = model_of("toy-n", &bytes);
    let server = Server::start(Plan::serving(bytes.clone()));
    let dir = scratch("f5-read-only");
    let mut installer = accepted(model, &dir, server.address("/m.onnx"));
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    struct Writable(PathBuf);
    impl Drop for Writable {
        fn drop(&mut self) {
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
        }
    }
    let _restore = Writable(dir.clone());
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Failed(Failure::NoPermission));
    assert!(model_files(&dir).is_empty(), "{:?}", names(&dir));
    assert_eq!(server.seen().len(), 0, "nothing requested when nothing can be written");
    let picked = scratch("f5-picked").join("model.onnx");
    std::fs::write(&picked, &bytes).unwrap();
    installer.install_from_file(&picked).unwrap();
    assert_eq!(settle(&mut installer), State::InPlace);
    assert_eq!(installer.model_path(), Some(std::fs::canonicalize(&picked).unwrap()));
    assert_eq!(load_file(&model, &installer.model_path().unwrap()), Ok(bytes));
    assert!(model_files(&dir).is_empty());
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn f6_no_request_before_the_tick_and_the_click() {
    let bytes = toy_bytes();
    let model = model_of("toy-o", &bytes);
    let server = Server::start(Plan::serving(bytes.clone()));
    let dir = scratch("f6");
    let mut installer = opened(model, &dir, server.address("/m.onnx"));
    assert_eq!(installer.state(), State::NoModel);
    assert!(!installer.terms_accepted());
    assert_eq!(installer.download(), Err(Refused::TermsNotAccepted));
    installer.accept_terms().unwrap();
    assert!(installer.terms_accepted());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(server.seen().len(), 0, "nothing before the click");
    assert_eq!(installer.state(), State::NoModel);
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    assert_eq!(server.seen().len(), 1);
    // A model with a new hash asks for its terms again.
    let mut newer_bytes = bytes.clone();
    newer_bytes[0] ^= 1;
    let newer = opened(model_of("toy-o", &newer_bytes), &dir, server.address("/m.onnx"));
    assert!(!newer.terms_accepted());
    // Even one whose name and first 8 hex digits are the same (the terms file's name): the file
    // holds the whole hash.
    let twin_hash: &'static str = Box::leak(format!("{}{}", &model.sha256[..8], "0".repeat(56)).into_boxed_str());
    let twin = opened(Model { sha256: twin_hash, ..model }, &dir, server.address("/m.onnx"));
    assert!(!twin.terms_accepted());
}

#[test]
fn every_state_survives_its_word() {
    let total = SPLEETER.size;
    let states = [
        State::NoModel,
        State::Downloading { done: total - 1, total },
        State::OtherInstalling { done: 12_345, total },
        State::Checking,
        State::Installed,
        State::InPlace,
        State::Failed(Failure::NoNetwork),
        State::Failed(Failure::Server { status: 503 }),
        State::Failed(Failure::Insecure),
        State::Failed(Failure::Redirects),
        State::Failed(Failure::NotTheModel),
        State::Failed(Failure::DiskFull),
        State::Failed(Failure::NoPermission),
        State::Failed(Failure::Sandbox),
        State::Failed(Failure::Interrupted { done: total / 2, total }),
        State::Failed(Failure::Damaged),
        State::Failed(Failure::Other { code: -1 }),
        State::Failed(Failure::Other { code: 1_000_000 }),
    ];
    for state in states {
        assert_eq!(decode(encode(state), total), state);
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn redirects_are_followed_only_to_allowed_addresses() {
    let bytes = toy_bytes();
    let model = model_of("toy-p", &bytes);
    let local = Server::start(Plan::serving(bytes.clone()));
    let to_http = Server::start(Plan { redirect: Some(("/m.onnx", "http://example.invalid/m.onnx".into())), ..Plan::serving(bytes.clone()) });
    let dir = scratch("redirect-refused");
    let mut installer = accepted(model, &dir, to_http.address("/m.onnx"));
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Failed(Failure::Insecure));
    assert!(model_files(&dir).iter().all(|n| n.ends_with(".part")));
    let to_local = Server::start(Plan { redirect: Some(("/m.onnx", local.address("/real.onnx"))), ..Plan::serving(Vec::new()) });
    let dir = scratch("redirect-followed");
    let mut installer = accepted(model, &dir, to_local.address("/m.onnx"));
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    assert_eq!(local.seen().len(), 1);
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_relative_redirect_is_followed_and_too_many_are_refused_alike_on_both_systems() {
    let bytes = toy_bytes();
    let model = model_of("toy-p2", &bytes);
    // `m.onnx` to `real.onnx` beside it.
    let server = Server::start(Plan { redirect: Some(("/d/m.onnx", "real.onnx".into())), ..Plan::serving(bytes.clone()) });
    let dir = scratch("redirect-relative");
    let mut installer = accepted(model, &dir, server.address("/d/m.onnx"));
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    assert_eq!(server.seen().iter().map(|s| s.path.clone()).collect::<Vec<_>>(), vec!["/d/m.onnx", "/d/real.onnx"]);
    // A chain without end: five redirects followed, the sixth refused.
    let chain = Server::start(Plan { chain: true, ..Plan::serving(bytes.clone()) });
    let dir = scratch("redirect-chain");
    let mut installer = accepted(model, &dir, chain.address("/r0"));
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Failed(Failure::Redirects));
    assert_eq!(chain.seen().len(), fetch::MAX_REDIRECTS + 1);
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_server_error_and_no_server_have_their_own_states() {
    let bytes = toy_bytes();
    let model = model_of("toy-q", &bytes);
    let missing = Server::start(Plan { status: 404, ..Plan::serving(Vec::new()) });
    let dir = scratch("server-404");
    let mut installer = accepted(model, &dir, missing.address("/m.onnx"));
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Failed(Failure::Server { status: 404 }));
    // A port nobody listens on.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let dir = scratch("no-server");
    let mut installer = accepted(model, &dir, format!("http://127.0.0.1:{port}/m.onnx"));
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Failed(Failure::NoNetwork));
}

#[test]
fn a_plain_http_address_to_another_host_is_refused() {
    // The rule the test build relaxes for 127.0.0.1 only; `tests/release_rules.rs` checks a
    // normal build refuses the loopback too.
    let dir = scratch("bad-address");
    let mut installer = accepted(SPLEETER, &dir, "http://example.com/m.onnx".into());
    assert_eq!(installer.download(), Err(Refused::BadAddress));
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn the_state_is_read_without_waiting_while_a_download_runs() {
    let bytes = toy_bytes();
    let model = model_of("toy-r", &bytes);
    let server = Server::start(Plan { pause: Duration::from_millis(5), ..Plan::serving(bytes.clone()) });
    let dir = scratch("poll");
    let mut installer = accepted(model, &dir, server.address("/m.onnx"));
    installer.download().unwrap();
    let polls = AtomicUsize::new(0);
    let mut last = 0;
    while running(&installer) {
        if let State::Downloading { done, total } = installer.state() {
            assert!(done >= last && done <= total);
            last = done;
        }
        polls.fetch_add(1, Ordering::Relaxed);
    }
    assert_eq!(settle(&mut installer), State::Installed);
    assert!(polls.load(Ordering::Relaxed) > 0);
}

#[cfg(not(any(target_os = "macos", windows)))]
#[test]
fn without_a_backend_only_install_from_file() {
    let bytes = toy_bytes();
    let model = model_of("toy-s", &bytes);
    let dir = scratch("no-backend");
    let mut installer = accepted(model, &dir, "https://example.com/m.onnx".into());
    assert_eq!(installer.download(), Err(Refused::NoBackend));
    let picked = scratch("no-backend-picked").join("m.onnx");
    std::fs::write(&picked, &bytes).unwrap();
    installer.install_from_file(&picked).unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
}

/// Two models are fetched at once, each with its own lock, files and terms. The one installed last
/// is in use; the user can switch back; one whose file is gone is not in use; and without a note
/// (Spleeter, installed before there was a choice) the first installed one is.
#[cfg(any(target_os = "macos", windows))]
#[test]
fn two_models_install_side_by_side_and_one_is_in_use() {
    let bytes = toy_bytes();
    let (a, b) = (model_of("toy-a", &bytes), Model { ending: "th", ..model_of("toy-b", &bytes[1..]) });
    let dir = scratch("side-by-side");
    let used = || in_use_in(&[b, a], &dir);
    assert_eq!(used(), None);
    let stalled = Server::start(Plan { stall: true, ..Plan::serving(bytes.clone()) });
    let mut first = accepted(a, &dir, stalled.address("/a.onnx"));
    first.download().unwrap();
    wait_for(|| stalled.seen().len() == 1);
    let server = Server::start(Plan::serving(bytes[1..].to_vec()));
    let mut second = opened(b, &dir, server.address("/b.th"));
    assert_eq!(second.state(), State::NoModel, "the other model's download is not this one's");
    assert!(!second.terms_accepted(), "each model has its own terms");
    second.accept_terms().unwrap();
    second.download().unwrap();
    assert_eq!(settle(&mut second), State::Installed);
    assert!(running(&first), "the first still waits for its server");
    assert_eq!(used(), Some(b));
    drop(stalled);
    settle(&mut first);

    let picked = scratch("side-by-side-picked").join("a.onnx");
    std::fs::write(&picked, &bytes).unwrap();
    first.install_from_file(&picked).unwrap();
    assert_eq!(settle(&mut first), State::Installed);
    assert_eq!(used(), Some(a), "installed last");
    second.use_model().unwrap();
    assert_eq!(used(), Some(b), "switched back, with nothing fetched");
    std::fs::remove_file(second.model_path().unwrap()).unwrap();
    assert_eq!(used(), Some(a), "a model that is gone is not in use");
    std::fs::write(dir.join(b.file_name().unwrap()), &bytes[1..]).unwrap();
    for note in [None, Some("not a hash")] {
        let _ = std::fs::remove_file(dir.join(install::IN_USE));
        if let Some(text) = note {
            std::fs::write(dir.join(install::IN_USE), text).unwrap();
        }
        assert_eq!(used(), Some(b), "{note:?}: the first of the list that is installed");
    }
}

/// Every failure, for a model with its own ending as its maker publishes it: no network, another
/// file from the server, a full disk, Cancel and Resume, a damaged file, and another file picked.
#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_makers_own_file_fails_and_recovers_like_the_others() {
    let bytes = toy_bytes();
    let model = Model { ending: "th", ..model_of("toy-th", &bytes) };
    let dir = scratch("makers-own");
    let mut wrong = bytes.clone();
    wrong[bytes.len() / 2] ^= 1;
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut installer = accepted(model, &dir, format!("http://127.0.0.1:{port}/m.th"));
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Failed(Failure::NoNetwork));

    let server = Server::start(Plan::serving(wrong.clone()));
    let mut installer = opened(model, &dir, server.address("/m.th"));
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Failed(Failure::NotTheModel));
    assert!(model_files(&dir).is_empty(), "{:?}", names(&dir));

    let server = Server::start(Plan { pause: Duration::from_millis(5), ..Plan::serving(bytes.clone()) });
    let mut installer = Installer::with_options(model, Options { fault: Some((100_000, enospc())), ..options(&dir, server.address("/m.th")) });
    installer.wait();
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Failed(Failure::DiskFull));
    assert!(model_files(&dir).is_empty(), "{:?}", names(&dir));

    let mut installer = opened(model, &dir, server.address("/m.th"));
    installer.download().unwrap();
    wait_for(|| matches!(installer.state(), State::Downloading { done, .. } if done > 0));
    installer.cancel();
    assert!(matches!(settle(&mut installer), State::Failed(Failure::Interrupted { done, .. }) if done > 0));
    assert_eq!(model_files(&dir), [format!("{}.part", model.file_name().unwrap())]);
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    assert!(server.seen().last().unwrap().range.is_some(), "resumed, not started over");
    assert_eq!(load_in(&model, &dir).as_ref(), Ok(&bytes));

    std::fs::write(installer.model_path().unwrap(), &wrong).unwrap();
    assert_eq!(load_in(&model, &dir), Err(LoadError::Damaged));
    let mut installer = opened(model, &dir, server.address("/m.th"));
    assert_eq!(installer.state(), State::Failed(Failure::Damaged));
    let picked = scratch("makers-own-picked").join("m.th");
    std::fs::write(&picked, &wrong).unwrap();
    installer.install_from_file(&picked).unwrap();
    assert_eq!(settle(&mut installer), State::Failed(Failure::NotTheModel));
    assert_eq!(std::fs::read(&picked).unwrap(), wrong, "the picked file is left as it was");
}

/// A real model through Install from file and the load check, timed. Ignored: it needs the file of
/// one of the models, named by MODEL_INSTALL_REAL_FILE.
#[test]
#[ignore]
fn the_real_model_installs_from_file_and_checks_at_load() {
    let Some(source) = std::env::var_os("MODEL_INSTALL_REAL_FILE").map(PathBuf::from) else { panic!("set MODEL_INSTALL_REAL_FILE") };
    let size = std::fs::metadata(&source).unwrap().len();
    let model = MODELS.into_iter().find(|model| model.size == size).expect("the file has the size of one of the models");
    let dir = scratch("real");
    let mut installer = opened(model, &dir, String::new());
    let start = Instant::now();
    installer.install_from_file(&source).unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    let installed = start.elapsed();
    let start = Instant::now();
    assert_eq!(load_in(&model, &dir).map(|bytes| bytes.len() as u64), Ok(model.size));
    println!("{}: install from file {installed:?}, load check {:?}", model.name, start.elapsed());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Demucs from its maker's server, as the user's click fetches it. Ignored: 84 MB over the network.
#[cfg(any(target_os = "macos", windows))]
#[test]
#[ignore]
fn demucs_comes_from_its_makers_server() {
    let dir = scratch("makers-server");
    let mut installer = accepted(DEMUCS, &dir, model_address(&DEMUCS));
    let start = Instant::now();
    installer.download().unwrap();
    assert_eq!(settle(&mut installer), State::Installed);
    println!("downloaded and checked in {:?}", start.elapsed());
    assert_eq!(in_use_in(&MODELS, &dir), Some(DEMUCS));
    assert!(load_in(&DEMUCS, &dir).is_ok());
    std::fs::remove_dir_all(&dir).unwrap();
}
