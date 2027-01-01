//! The installed stem models (`set_checked_models`): the one in use is found where the install crate
//! puts it, once it is there, and loaded only from bytes checked by size and SHA-256; taking another
//! one leaves the stems there are. One test, in steps, since the models folder
//! (`OPENLIMITER_MODEL_DIR`) and the file picked for the session belong to the process.

mod common;
use common::*;
use olm_api::Module;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use stem_master::*;

const PAGES: usize = 4;

/// A toy of `crates/stems` as an installed model named `name`: its size and SHA-256. In
/// `toy_demucs` the vocals are 0.41 of the mix, in `toy_scnet` 0.4.
fn toy(name: &'static str, file: &str) -> (model_install::Model, Vec<u8>) {
    let bytes = std::fs::read(model().with_file_name(file)).unwrap();
    let sha: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    (model_install::Model { name, ending: "onnx", size: bytes.len() as u64, sha256: Box::leak(sha.into_boxed_str()), maker: None }, bytes)
}

fn put(dir: &Path, model: &model_install::Model, bytes: &[u8]) -> PathBuf {
    let path = dir.join(model.file_name().unwrap());
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Blocks without the transport until `done`.
fn wait(m: &mut StemMaster, what: &str, done: impl Fn(&StemMaster, &[f32; VIEW_LEN]) -> bool) {
    let begun = Instant::now();
    loop {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        let v = view(m);
        if done(m, &v) {
            return;
        }
        assert!(begun.elapsed() < Duration::from_secs(30), "view {v:?}, want {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Plays `PAGES` pages, then waits for the view's error to be `error` (0: stems ready).
fn until(m: &mut StemMaster, error: u32) {
    let (l, r) = music(PAGES * PAGE, 5);
    play(m, &l, &r, 0);
    wait(m, &format!("error {error}"), |_, v| if error == ERROR_NONE { v[VIEW_STATE] == STATE_READY as f32 } else { v[VIEW_ERROR] == error as f32 });
}

fn placed(models: &[model_install::Model], place: Place) -> StemMaster {
    let mut m = StemMaster::default();
    m.set_checked_models(models.to_vec().leak());
    m.set_place(place);
    m.prepare(RATE, BLOCK);
    m.set_offline(true);
    m
}

fn checked(model: model_install::Model) -> StemMaster {
    placed(&[model], Place::default())
}

/// What the song sounds like with the vocals 12 dB down, which shows whose stems are in use.
fn heard(m: &mut StemMaster, left: &[f32], right: &[f32]) -> Vec<f32> {
    level(m, VOCALS, -12.0);
    m.reset();
    let out = play(m, left, right, 0).0;
    level(m, VOCALS, 0.0);
    m.reset();
    out
}

#[test]
fn the_installed_model_is_found_when_it_comes_and_loaded_only_when_it_checks() {
    let dir = std::env::temp_dir().join(format!("stem-master-installed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var(model_install::DIR_ENV, &dir);

    // Not installed: the module says so; installed while it runs (by this or another instance),
    // it is used without a new object.
    let (model, bytes) = toy("toy-model", "toy_demucs.onnx");
    let mut m = checked(model);
    until(&mut m, ERROR_NO_MODEL);
    assert_eq!(m.storage().model(), None);
    put(&dir, &model, &bytes);
    until(&mut m, ERROR_NONE);
    assert!(m.analyses() >= 1);
    assert_eq!(m.storage().model(), Some(0));
    // Deleted while it runs: none is in use, which the page asks without a block played.
    std::fs::remove_file(dir.join(model.file_name().unwrap())).unwrap();
    let begun = Instant::now();
    while m.storage().model().is_some() {
        assert!(begun.elapsed() < Duration::from_secs(30), "the deleted model is still named");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(m);

    // A file of the right size and name that is not the model is never loaded. Installed again, it
    // makes the stems of what was captured, with nothing played again.
    let (damaged, _) = toy("damaged-model", "toy_demucs.onnx");
    let mut wrong = bytes.clone();
    wrong[bytes.len() / 2] ^= 1;
    let path = put(&dir, &damaged, &wrong);
    let first = std::fs::metadata(&path).unwrap().modified().unwrap();
    let mut m = checked(damaged);
    until(&mut m, ERROR_MODEL_UNUSABLE);
    put(&dir, &damaged, &bytes);
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(first + Duration::from_secs(2)).unwrap();
    wait(&mut m, "the stems, once the file is repaired", |_, v| v[VIEW_STATE] == STATE_READY as f32);
    drop(m);

    // The installer's InPlace: a picked file used where it is, for this session, checked too.
    let (picked, _) = toy("picked-model", "toy_demucs.onnx");
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let path = put(&elsewhere, &picked, &bytes);
    let mut m = checked(picked);
    until(&mut m, ERROR_NO_MODEL);
    use_model_in_place(Some((picked, path)));
    until(&mut m, ERROR_NONE);
    assert_eq!(m.storage().model(), Some(0));
    use_model_in_place(None);
    drop(m);

    another_model_leaves_the_stems_there_are(&dir.join("two"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two models side by side: what the first one made is heard as before, to the bit, with the second
/// in use, in this object and in a new one, and with the first one's file gone; what has no stems yet,
/// and after Remove stems all of it, is the second one's.
fn another_model_leaves_the_stems_there_are(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    std::env::set_var(model_install::DIR_ENV, dir);
    let ((a, a_bytes), (b, b_bytes)) = (toy("toy-a", "toy_demucs.onnx"), toy("toy-b", "toy_scnet.onnx"));
    let home = dir.join("stems");
    let place = |identifier| Place { home: Some(home.clone()), identifier, ..Place::default() };
    let first_of_b = put(dir, &b, &b_bytes);
    std::fs::rename(&first_of_b, dir.join("later")).unwrap();
    let file_of_a = put(dir, &a, &a_bytes);
    let (l, r) = music(2 * PAGES * PAGE, 5);
    let old = PAGES * PAGE;

    // Only the first is there, and nothing says which is in use, as after an update of the plugin.
    let mut m = placed(&[b, a], place(None));
    play(&mut m, &l[..old], &r[..old], 0);
    wait_ready(&mut m, RATE, PAGES);
    assert_eq!(m.storage().model(), Some(1));
    let (by_a, analyses) = (heard(&mut m, &l[..old], &r[..old]), m.analyses());

    // The second comes and is taken into use while the first analyses the other half.
    m.slow_load(Duration::from_secs(3));
    play(&mut m, &l[old..], &r[old..], old as i64);
    wait(&mut m, "the first model's analysis", |m, _| m.analyses() == analyses + 1);
    m.slow_load(Duration::ZERO);
    std::fs::rename(dir.join("later"), &first_of_b).unwrap();
    wait(&mut m, "the second model in use", |m, _| m.storage().model() == Some(0));
    wait_ready(&mut m, RATE, 2 * PAGES);
    assert_eq!(m.analyses(), analyses + 2, "what the first was at is the second's, and nothing else is analysed");
    let both = heard(&mut m, &l, &r);
    assert!(both[..old] == by_a, "the first model's stems are as they were");
    let power = |x: &dyn Fn(usize) -> f32, from: usize| (from..from + PAGE).map(|i| f64::from(x(i)).powi(2)).sum::<f64>();
    let vocals = |from: usize| (power(&|i| both[i] - l[i], from) / power(&|i| l[i], from)).sqrt() / (1.0 - 10f64.powf(-12.0 / 20.0));
    let (first, second) = (vocals(PAGE), vocals(old + PAGE));
    assert!((first - 0.41).abs() < 1e-3 && (second - 0.4).abs() < 1e-3, "each half by its own model: {first} {second}");
    let identifier = m.place().identifier;
    drop(m);

    // A new object of the instance, then one on a computer without the first model.
    for gone in [false, true] {
        if gone {
            std::fs::remove_file(&file_of_a).unwrap();
        }
        let mut next = placed(&[b, a], place(identifier));
        wait_ready(&mut next, RATE, 2 * PAGES);
        // In its first block a page from disk is let in only after 64 samples that are its audio.
        assert!(heard(&mut next, &l, &r)[BLOCK..] == both[BLOCK..], "the same stems, first model gone: {gone}");
        assert_eq!((next.analyses(), view(&next)[VIEW_ERROR], next.storage().model()), (0, ERROR_NONE as f32, Some(0)), "first model gone: {gone}");
    }

    // The stems removed from disk: a new object has the whole song from the model in use.
    std::fs::remove_dir_all(&home).unwrap();
    let mut next = placed(&[b, a], place(identifier));
    play(&mut next, &l, &r, 0);
    wait_ready(&mut next, RATE, 2 * PAGES);
    let by_b = heard(&mut next, &l, &r);
    assert!(by_b[..old] != by_a && next.analyses() == 1);
}
