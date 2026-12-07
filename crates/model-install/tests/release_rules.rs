//! What a normal build of this crate (not its own test build) does: plain `http` is refused, even
//! to 127.0.0.1. The only test in this file: it sets this test process's environment.

use std::path::Path;
use std::time::{Duration, Instant};

use model_install::{Installer, Refused, ADDRESS_ENV, DIR_ENV, STEM_MODEL};

#[test]
fn a_normal_build_refuses_plain_http_even_to_the_loopback() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("test-models").join("release-rules");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var(DIR_ENV, &dir);
    std::env::set_var(ADDRESS_ENV, "http://127.0.0.1:9/m.onnx");
    let mut installer = Installer::new(STEM_MODEL);
    installer.accept_terms().unwrap();
    // The opening check runs first; until it ends a click is Busy.
    let deadline = Instant::now() + Duration::from_secs(60);
    let result = loop {
        match installer.download() {
            Err(Refused::Busy) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            other => break other,
        }
    };
    assert_eq!(result, Err(Refused::BadAddress));
}
