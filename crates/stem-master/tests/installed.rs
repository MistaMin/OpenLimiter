//! The installed stem model (`set_checked_model`): found where the install crate puts it, once it
//! is there, and loaded only from bytes checked by size and SHA-256. One test, in steps, since the
//! models folder (`OPENLIMITER_MODEL_DIR`) and the file picked for the session belong to the process.

mod common;
use common::*;
use olm_api::Module;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use stem_master::*;

const PAGES: usize = 4;

/// The toy model as an installed model named `name`: its size and SHA-256.
fn toy(name: &'static str) -> (model_install::Model, Vec<u8>) {
    let bytes = std::fs::read(model()).unwrap();
    let sha: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    (model_install::Model { name, size: bytes.len() as u64, sha256: Box::leak(sha.into_boxed_str()) }, bytes)
}

fn put(dir: &Path, model: &model_install::Model, bytes: &[u8]) -> PathBuf {
    let path = dir.join(model.file_name().unwrap());
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Plays `PAGES` pages, then waits for the view's error to be `error` (0: stems ready).
fn until(m: &mut StemMaster, error: u32) {
    let (l, r) = music(PAGES * PAGE, 5);
    play(m, &l, &r, 0);
    let begun = Instant::now();
    loop {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        let v = view(m);
        let done = if error == ERROR_NONE { v[VIEW_STATE] == STATE_READY as f32 } else { v[VIEW_ERROR] == error as f32 };
        if done {
            return;
        }
        assert!(begun.elapsed() < Duration::from_secs(30), "view {v:?}, want error {error}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn checked(model: model_install::Model) -> StemMaster {
    let mut m = StemMaster::default();
    m.set_checked_model(model);
    m.prepare(RATE, BLOCK);
    m.set_offline(true);
    m
}

#[test]
fn the_installed_model_is_found_when_it_comes_and_loaded_only_when_it_checks() {
    let dir = std::env::temp_dir().join(format!("stem-master-installed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var(model_install::DIR_ENV, &dir);

    // Not installed: the module says so; installed while it runs (by this or another instance),
    // it is used without a new object.
    let (model, bytes) = toy("toy-model");
    let mut m = checked(model);
    until(&mut m, ERROR_NO_MODEL);
    put(&dir, &model, &bytes);
    until(&mut m, ERROR_NONE);
    assert!(m.analyses() >= 1);
    drop(m);

    // A file of the right size and name that is not the model is never loaded.
    let (damaged, _) = toy("damaged-model");
    let mut wrong = bytes.clone();
    wrong[bytes.len() / 2] ^= 1;
    put(&dir, &damaged, &wrong);
    let mut m = checked(damaged);
    until(&mut m, ERROR_MODEL_UNUSABLE);
    drop(m);

    // The installer's InPlace: a picked file used where it is, for this session, checked too.
    let (picked, _) = toy("picked-model");
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let path = put(&elsewhere, &picked, &bytes);
    let mut m = checked(picked);
    until(&mut m, ERROR_NO_MODEL);
    use_model_in_place(path);
    until(&mut m, ERROR_NONE);
    drop(m);

    let _ = std::fs::remove_dir_all(&dir);
}
