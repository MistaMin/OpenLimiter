//! Stems on disk: a new object for an instance that was analysed starts with its stems in place,
//! another instance on the same audio finds them by their content, and neither a damaged file
//! nor other audio at the same place does more harm than an analysis.
mod common;
use common::*;
use olm_api::Module;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use stem_master::*;

const PAGES: usize = 40;

/// An empty folder of the test's own to keep stems in.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("stem-master-disk-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn files(dir: &Path, ending: &str) -> Vec<PathBuf> {
    let read = std::fs::read_dir(dir).map(|read| read.flatten().map(|entry| entry.path()).collect::<Vec<_>>()).unwrap_or_default();
    read.into_iter().filter(|path| path.to_string_lossy().ends_with(ending)).collect()
}

/// An object that has analysed `PAGES` pages of music and written its list: what it played with
/// the vocals 12 dB down, the music, and its identifier.
fn analysed(home: &Path, seed: u64) -> (Vec<f32>, Vec<f32>, Vec<f32>, [u8; 12]) {
    let mut first = StemMaster::default();
    first.set_place(Place { home: Some(home.to_path_buf()), ..Place::default() });
    let (mut first, l, r) = ready_with(first, PAGES, seed);
    assert!(first.analyses() >= 1 && view(&first)[VIEW_RESTORED_S] == 0.0, "the first object analyses");
    level(&mut first, VOCALS, -12.0);
    first.reset();
    let out = play(&mut first, &l, &r, 0).0;
    let identifier = first.place().identifier.expect("a prepared object has an identifier");
    // The worker writes the list between its other work.
    let begun = Instant::now();
    while files(home, ".list").is_empty() {
        assert!(begun.elapsed() < Duration::from_secs(10), "no list was written");
        std::thread::sleep(Duration::from_millis(5));
    }
    (out, l, r, identifier)
}

/// What a host does for a render: the plugin object goes, a new one is built, prepared, and run
/// offline from its first block. The new object has its stems before that block, read while it
/// was prepared, and plays sample for sample what the object before it played: with the
/// identifier the session will give it, and without one, through the list used last.
#[test]
fn a_new_object_has_its_stems_before_its_first_block_and_analyses_nothing() {
    let home = scratch("render");
    let (reference, l, r, identifier) = analysed(&home, 41);
    let all = (PAGES * PAGE) as f32 / RATE;
    for known in [true, false] {
        let mut next = StemMaster::default();
        next.set_place(Place { home: Some(home.clone()), identifier: known.then_some(identifier), ..Place::default() });
        let begun = Instant::now();
        let mut next = start(next, RATE);
        let prepared = begun.elapsed();
        let v = view(&next);
        assert!((v[VIEW_READY_S] - all).abs() < 1e-3 && (v[VIEW_RESTORED_S] - all).abs() < 1e-3, "before any block: {v:?}");
        level(&mut next, VOCALS, -12.0);
        next.reset();
        // The first block alone, then the rest.
        let (mut x, mut y) = (l.clone(), r.clone());
        next.set_transport(true, 0);
        next.process(&mut x[..BLOCK], &mut y[..BLOCK]);
        let (in_use, heard) = (view(&next)[VIEW_ACTIVE], x[..BLOCK].iter().zip(&l).position(|(out, input)| out != input));
        for (k, (a, b)) in x.chunks_mut(BLOCK).zip(y.chunks_mut(BLOCK)).enumerate().skip(1) {
            next.set_transport(true, (k * BLOCK) as i64);
            next.process(a, b);
        }
        println!(
            "a new object {}: prepared in {:.0} ms with {all:.1} s of stems; in its first block of {BLOCK} samples the stems are heard from sample {heard:?} and are {:.0} % in use at its end; analyses {}",
            if known { "with its identifier" } else { "without one (the list used last)" },
            prepared.as_secs_f64() * 1000.0,
            in_use * 100.0,
            next.analyses()
        );
        assert_eq!(next.analyses(), 0, "nothing is analysed again");
        assert!(heard.is_some_and(|at| at < BLOCK) && in_use == 1.0, "the stems are in use in the first block");
        assert!(x == reference, "the new object plays what the one before it played, sample for sample");
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// Another instance, with an identifier of its own, on the same audio: its worker finds the
/// stems on disk by their content when it has captured the audio, and analyses nothing.
#[test]
fn another_instance_on_the_same_audio_finds_the_stems_by_their_content() {
    let home = scratch("content");
    let (reference, l, r, _) = analysed(&home, 42);
    let mut other = StemMaster::default();
    other.set_place(Place { home: Some(home.clone()), identifier: Some([7; 12]), ..Place::default() });
    let mut other = start(other, RATE);
    assert_eq!(view(&other)[VIEW_RESTORED_S], 0.0, "it has no list of its own");
    play(&mut other, &l, &r, 0);
    wait_ready(&mut other, RATE, PAGES);
    let v = view(&other);
    assert_eq!(other.analyses(), 0, "found, not analysed");
    assert!((v[VIEW_RESTORED_S] - (PAGES * PAGE) as f32 / RATE).abs() < 1e-3, "{v:?}");
    level(&mut other, VOCALS, -12.0);
    other.reset();
    assert!(play(&mut other, &l, &r, 0).0 == reference, "the same stems, sample for sample");
    let _ = std::fs::remove_dir_all(&home);
}

/// Other audio where the list's stems belong: they are not heard at all (the output is the
/// input), and the new audio is analysed.
#[test]
fn stems_of_other_audio_are_not_heard_and_the_new_audio_is_analysed() {
    let home = scratch("other");
    analysed(&home, 43);
    let mut next = StemMaster::default();
    next.set_place(Place { home: Some(home.clone()), ..Place::default() });
    let mut next = start(next, RATE);
    assert!(view(&next)[VIEW_RESTORED_S] > 0.0, "the list used last was taken");
    level(&mut next, VOCALS, -12.0);
    let (l, r) = music(PAGES * PAGE, 44);
    // Four pages of the other audio are enough: the whole list goes, not only what was played over.
    let few = 4 * PAGE;
    let out = play(&mut next, &l[..few], &r[..few], 0);
    assert!(out.0 == l[..few] && out.1 == r[..few], "stems that are not what plays stay out");
    wait_ready(&mut next, RATE, 4);
    assert!(next.analyses() >= 1, "the new audio is analysed");
    let out = play(&mut next, &l, &r, 0);
    assert!(out.0[few..] == l[few..], "and nothing of the other list is left behind it");
    wait_ready(&mut next, RATE, PAGES);
    next.reset();
    assert!(play(&mut next, &l, &r, 0).0 != l, "and then its own stems are in use");
    let _ = std::fs::remove_dir_all(&home);
}

/// A stem file that was damaged on disk costs an analysis of its pages and nothing else.
#[test]
fn a_damaged_stem_file_costs_an_analysis_and_nothing_else() {
    let home = scratch("damaged");
    let (reference, l, r, identifier) = analysed(&home, 45);
    let stems = files(&home, ".stems");
    assert!(!stems.is_empty());
    for path in &stems {
        let mut bytes = std::fs::read(path).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0x40;
        std::fs::write(path, &bytes).unwrap();
    }
    let mut next = StemMaster::default();
    next.set_place(Place { home: Some(home.clone()), identifier: Some(identifier), ..Place::default() });
    let mut next = start(next, RATE);
    let restored = view(&next)[VIEW_RESTORED_S];
    assert_eq!(restored, 0.0, "nothing of a damaged file is taken");
    assert!(files(&home, ".stems").is_empty(), "and the damaged files are gone");
    play(&mut next, &l, &r, 0);
    wait_ready(&mut next, RATE, PAGES);
    assert!(next.analyses() >= 1);
    level(&mut next, VOCALS, -12.0);
    next.reset();
    // Analysed again: the same stems but for where the engine's runs began this time.
    let apart = db(&play(&mut next, &l, &r, 0).0, &reference);
    println!("after a damaged file the pages are analysed again: {apart:.1} dB from what the first object played");
    assert!(apart < -40.0, "{apart:.1} dB");
    assert!(!files(&home, ".stems").is_empty(), "and kept again");
    let _ = std::fs::remove_dir_all(&home);
}
