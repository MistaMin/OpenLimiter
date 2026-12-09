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

#[test]
fn a_seek_restarts_the_lent_page_match_count() {
    let home = scratch("seek-proof");
    let (_, left, right, identifier) = analysed(&home, 71);
    let mut m = StemMaster::default();
    m.set_place(Place { home: Some(home.clone()), identifier: Some(identifier), ..Place::default() });
    let mut m = start(m, RATE);
    level(&mut m, VOCALS, -12.0);
    m.reset();
    let at = 3 * PAGE + 513;
    let (a, _) = play(&mut m, &left[at..at + 128], &right[at..at + 128], at as i64);
    assert_ne!(a[63], left[at + 63]);
    let (a, b) = play(&mut m, &left[at..at + 64], &right[at..at + 64], at as i64);
    assert_eq!(a[..63], left[at..at + 63]);
    assert_eq!(b[..63], right[at..at + 63]);
    assert_ne!(a[63], left[at + 63]);
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn model_change_during_worker_startup_cannot_reuse_old_stems() {
    let home = scratch("model-start");
    let (_, left, right, _) = analysed(&home, 73);
    for i in 0..4096 {
        std::fs::write(home.join(format!("untouched-{i}")), []).unwrap();
    }
    let mut m = StemMaster::with_tools(vec![]);
    m.set_place(Place { home: Some(home.clone()), identifier: Some([9; 12]), ..Place::default() });
    let mut m = start(m, RATE);
    m.set_model(&model().with_file_name("toy3.onnx"));
    play(&mut m, &left[..2 * PAGE], &right[..2 * PAGE], 0);
    let start = Instant::now();
    loop {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        let v = view(&m);
        assert_eq!(v[VIEW_RESTORED_S], 0.0);
        if v[VIEW_ERROR] != 0.0 {
            assert_eq!(v[VIEW_ERROR], ERROR_STEM_NAMES as f32);
            assert_eq!(m.analyses(), 1);
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(2));
    }
    drop(m);
    let _ = std::fs::remove_dir_all(&home);
}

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
/// was prepared, and plays sample for sample what the object before it played, with the
/// identifier the session gives it. Without one it has no list (host round finding A7-F).
#[test]
fn a_new_object_has_its_stems_before_its_first_block_and_analyses_nothing() {
    let home = scratch("render");
    let (reference, l, r, identifier) = analysed(&home, 41);
    let all = (PAGES * PAGE) as f32 / RATE;
    let mut renders = Vec::new();
    let mut stranger = StemMaster::default();
    stranger.set_place(Place { home: Some(home.clone()), ..Place::default() });
    assert_eq!(view(&start(stranger, RATE))[VIEW_RESTORED_S], 0.0, "an object without an identifier takes no list");
    for _ in 0..2 {
        let mut next = StemMaster::default();
        next.set_place(Place { home: Some(home.clone()), identifier: Some(identifier), ..Place::default() });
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
            "a new object: prepared in {:.0} ms with {all:.1} s of stems; in its first block of {BLOCK} samples the stems are heard from sample {heard:?} and are {:.0} % in use at its end; analyses {}",
            prepared.as_secs_f64() * 1000.0,
            in_use * 100.0,
            next.analyses()
        );
        assert_eq!(next.analyses(), 0, "nothing is analysed again");
        assert!(heard.is_some_and(|at| at < BLOCK) && in_use == 1.0, "the stems are in use in the first block");
        // From the second block on, sample for sample what the object that analysed played. (In
        // the first, a page from disk is let in after 64 samples that are its audio to the bit.)
        assert!(x[BLOCK..] == reference[BLOCK..], "the new object plays what the one before it played");
        renders.push(x);
    }
    assert!(renders[0] == renders[1], "and two new objects play the same from their first sample: two renders null");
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
    // In real time (offline the pages are found by how they begin, before they play), a little
    // slower than the worker takes the capture in.
    other.set_offline(false);
    for (k, (x, y)) in l.chunks(BLOCK).zip(r.chunks(BLOCK)).enumerate() {
        other.set_transport(true, (k * BLOCK) as i64);
        other.process(&mut x.to_vec(), &mut y.to_vec());
        std::thread::sleep(Duration::from_millis(1));
    }
    other.set_offline(true);
    wait_ready(&mut other, RATE, PAGES);
    let v = view(&other);
    assert_eq!(other.analyses(), 0, "found, not analysed");
    assert!((v[VIEW_RESTORED_S] - (PAGES * PAGE) as f32 / RATE).abs() < 1e-3, "{v:?}");
    // Review finding 10: what played before they were found played without them, and is told.
    assert!((v[VIEW_MISSED_S] - (PAGES * PAGE) as f32 / RATE).abs() < 1e-3, "played without the stems on disk: {v:?}");
    level(&mut other, VOCALS, -12.0);
    other.reset();
    let out = play(&mut other, &l, &r, 0).0;
    assert!(out == reference, "the same stems, sample for sample: {}", other.render_waits());
    let _ = std::fs::remove_dir_all(&home);
}

/// Other audio where the list's stems belong: they are not heard at all (the output is the
/// input), and the new audio is analysed.
#[test]
fn stems_of_other_audio_are_not_heard_and_the_new_audio_is_analysed() {
    let home = scratch("other");
    let (_, _, _, identifier) = analysed(&home, 43);
    let mut next = StemMaster::default();
    next.set_place(Place { home: Some(home.clone()), identifier: Some(identifier), ..Place::default() });
    let mut next = start(next, RATE);
    assert!(view(&next)[VIEW_RESTORED_S] > 0.0, "its list was read");
    level(&mut next, VOCALS, -12.0);
    let (l, r) = music(PAGES * PAGE, 44);
    // Four pages of the other audio: those are analysed again; the rest of the list is the
    // instance's own, for the rest of its timeline, and stays.
    let few = 4 * PAGE;
    let out = play(&mut next, &l[..few], &r[..few], 0);
    assert!(out.0 == l[..few] && out.1 == r[..few], "stems that are not what plays stay out");
    let begun = Instant::now();
    while next.analyses() == 0 {
        assert!(begun.elapsed() < Duration::from_secs(30), "the new audio is analysed");
        next.set_transport(false, 0);
        next.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(Duration::from_millis(2));
    }
    wait_ready(&mut next, RATE, PAGES);
    let out = play(&mut next, &l, &r, 0);
    assert!(out.0[few..] == l[few..], "and nothing of the other list is left behind it");
    wait_ready(&mut next, RATE, PAGES);
    next.reset();
    assert!(play(&mut next, &l, &r, 0).0 != l, "and then its own stems are in use");
    let _ = std::fs::remove_dir_all(&home);
}

/// A page that was damaged on disk is not taken, its file is left as it is (the store removes
/// nothing it has not recognised as its own, whole), and it costs an analysis and nothing else.
#[test]
fn a_damaged_page_costs_an_analysis_and_nothing_else() {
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
    assert!(restored < (PAGES * PAGE) as f32 / RATE, "the damaged pages are not taken: {restored} s");
    assert_eq!(files(&home, ".stems").len(), stems.len(), "and their files are left alone");
    play(&mut next, &l, &r, 0);
    wait_ready(&mut next, RATE, PAGES);
    assert!(next.analyses() >= 1);
    level(&mut next, VOCALS, -12.0);
    next.reset();
    // Analysed again: the same stems but for where the engine's runs began this time.
    let apart = db(&play(&mut next, &l, &r, 0).0, &reference);
    println!("after damage on disk the pages are analysed again: {apart:.1} dB from what the first object played");
    assert!(apart < -40.0, "{apart:.1} dB");
}

/// Rule 3, as the review reproduced it: after a stretch that is the audio the stems were made
/// from, the next block is other audio (here digital silence, and then other music from the
/// middle of a block). Not one frame of the stems is heard over it: the output is the input.
/// (Observed: 220 frames in a row, up to 0.093, with the vocals 12 dB down.)
#[test]
fn stems_from_disk_are_not_heard_over_other_audio_not_for_one_frame() {
    {
        let known = true;
        let home = scratch("edit-known");
        let (_, l, r, identifier) = analysed(&home, 46);
        let mut next = StemMaster::default();
        next.set_place(Place { home: Some(home.clone()), identifier: known.then_some(identifier), ..Place::default() });
        let mut next = start(next, RATE);
        assert!(view(&next)[VIEW_RESTORED_S] > 0.0);
        level(&mut next, VOCALS, -12.0);
        next.reset();
        let cut = 2 * PAGE;
        play(&mut next, &l[..cut], &r[..cut], 0);
        assert_eq!(view(&next)[VIEW_ACTIVE], 1.0, "the stems are in use over their own audio");
        // The next block is digital silence.
        let silence = [0.0; BLOCK];
        let (out_l, out_r) = play(&mut next, &silence, &silence, cut as i64);
        let ringing = out_l.iter().zip(&out_r).filter(|(a, b)| **a != 0.0 || **b != 0.0).count();
        assert_eq!(ringing, 0, "with its identifier: {known}: {ringing} frames of the stems over silence");
        // Their own audio again, and then other music from sample 100 of a block on.
        let at = cut + BLOCK;
        play(&mut next, &l[at..at + 8 * BLOCK], &r[at..at + 8 * BLOCK], at as i64);
        assert!(view(&next)[VIEW_ACTIVE] > 0.0, "back in use over their own audio");
        let (other_l, other_r) = music(PAGES * PAGE, 47);
        let from = at + 8 * BLOCK;
        let (mut x, mut y) = (l[from..from + BLOCK].to_vec(), r[from..from + BLOCK].to_vec());
        x[100..].copy_from_slice(&other_l[100..BLOCK]);
        y[100..].copy_from_slice(&other_r[100..BLOCK]);
        let (out_l, out_r) = play(&mut next, &x, &y, from as i64);
        assert!(out_l[100..] == x[100..] && out_r[100..] == y[100..], "with its identifier: {known}: from the first sample of other audio the output is the input");
        assert!(out_l[..100] != x[..100], "and up to it the stems were in use");
        // One sample that happens to be the same lets nothing in: other music with a sample of the old in it.
        let from = from + BLOCK;
        let (mut x, mut y) = (other_l[from..from + BLOCK].to_vec(), other_r[from..from + BLOCK].to_vec());
        (x[200], y[200]) = (l[from + 200], r[from + 200]);
        let (out_l, out_r) = play(&mut next, &x, &y, from as i64);
        assert!(out_l == x && out_r == y, "a single sample that is the same proves nothing");
        let _ = std::fs::remove_dir_all(&home);
    }
}

/// A page from disk is trusted once its audio was captured whole and is what it was made from.
/// Until then its stems are in only where the audio is the same to the bit: a chain that adds a
/// little noise has them from its second pass, not its first.
#[test]
fn a_page_from_disk_is_trusted_once_its_audio_was_captured() {
    let home = scratch("trust");
    let (_, l, r, identifier) = analysed(&home, 48);
    let mut next = StemMaster::default();
    next.set_place(Place { home: Some(home.clone()), identifier: Some(identifier), ..Place::default() });
    let mut next = start(next, RATE);
    level(&mut next, VOCALS, -12.0);
    next.reset();
    // The same music with a little of something else in it: 80 dB under it.
    let (n, _) = music(PAGES * PAGE, 49);
    let noisy = |x: &[f32]| x.iter().zip(&n).map(|(x, n)| x + 1e-4 * n).collect::<Vec<f32>>();
    let (nl, nr) = (noisy(&l), noisy(&r));
    let first = play(&mut next, &nl, &nr, 0);
    assert!(first.0 == nl && first.1 == nr, "not the audio to the bit: the stems stay out");
    wait_ready(&mut next, RATE, PAGES);
    assert_eq!(next.analyses(), 0, "the worker finds the audio to be what the pages were made from, near enough: nothing is analysed");
    next.reset();
    let second = play(&mut next, &nl, &nr, 0);
    assert!(second.0 != nl && view(&next)[VIEW_ACTIVE] == 1.0, "trusted: in use, by the guard every page has");
    let _ = std::fs::remove_dir_all(&home);
}

/// Another model: nothing that the model before made is taken, by its list or by content.
/// (Observed: after a change to a three-stem model, 0.743 s were restored under the first
/// model's name, with no analysis and no error.)
#[test]
fn another_model_takes_nothing_of_the_one_before() {
    let home = scratch("model-change");
    let (_, l, r, _) = analysed(&home, 50);
    let mut next = StemMaster::default();
    next.set_place(Place { home: Some(home.clone()), identifier: Some([4; 12]), ..Place::default() });
    let mut next = start(next, RATE);
    assert_eq!(view(&next)[VIEW_RESTORED_S], 0.0);
    next.set_model(&model().with_file_name("toy3.onnx"));
    play(&mut next, &l, &r, 0);
    let begun = Instant::now();
    while view(&next)[VIEW_ERROR] == ERROR_NONE as f32 && next.analyses() == 0 {
        assert!(begun.elapsed() < Duration::from_secs(20), "the other model was not tried: {:?}", view(&next));
        next.set_transport(false, 0);
        next.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let v = view(&next);
    println!("after a change of model: restored {} s, analyses {}, error {}", v[VIEW_RESTORED_S], next.analyses(), v[VIEW_ERROR]);
    assert_eq!(v[VIEW_RESTORED_S], 0.0, "nothing of the model before");
    let _ = std::fs::remove_dir_all(&home);
}

/// A holding place that cannot be written: the analysis is used from memory as before, and the
/// view says that it is not kept. (Observed: nothing said so.)
#[test]
fn stems_that_could_not_be_kept_are_told() {
    let home = scratch("failed-write");
    std::fs::write(&home, b"an ordinary file where the folder should be").unwrap();
    let mut first = StemMaster::default();
    first.set_place(Place { home: Some(home.clone()), ..Place::default() });
    let (mut first, l, r) = ready_with(first, 8, 51);
    level(&mut first, VOCALS, -12.0);
    first.reset();
    assert!(play(&mut first, &l, &r, 0).0 != l, "the stems are in use");
    let v = view(&first);
    assert_eq!((v[VIEW_ERROR], v[VIEW_KEPT]), (ERROR_NONE as f32, KEPT_FAILED as f32));
    let _ = std::fs::remove_file(&home);
}

/// Host round finding D4: a model that cannot be opened (missing, unreadable) or is damaged is
/// known at once: the page has a state of its own, the input passes unchanged, and an offline
/// render does not wait for pages that cannot come (it waited 5 s for every block).
#[test]
fn a_model_that_cannot_be_used_renders_offline_at_full_speed_and_says_so() {
    let home = scratch("bad-model");
    std::fs::create_dir_all(&home).unwrap();
    let damaged = home.join("damaged.onnx");
    std::fs::write(&damaged, vec![7u8; 4096]).unwrap();
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut models = vec![home.join("missing.onnx"), damaged];
    // A file nobody may read: by its mode, on Unix.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let unreadable = home.join("unreadable.onnx");
        std::fs::write(&unreadable, b"a model nobody may read").unwrap();
        std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o000)).unwrap();
        models.push(unreadable);
    }
    let (left, right) = music(2 * PAGE, 75);
    for model in models {
        let mut m = StemMaster::default();
        m.set_place(Place { home: Some(home.clone()), ..Place::default() });
        m.set_model(&model);
        m.prepare(RATE, BLOCK);
        m.set_offline(true);
        level(&mut m, VOCALS, -12.0);
        m.reset();
        let begun = Instant::now();
        let (l, r) = play(&mut m, &left, &right, 0);
        let took = begun.elapsed();
        assert!(took < Duration::from_secs(4), "{model:?}: two pages offline took {took:?}");
        assert!(l == left && r == right, "{model:?}: the input passes unchanged");
        let begun = Instant::now();
        loop {
            m.set_transport(false, 0);
            m.process(&mut [0.0; 16], &mut [0.0; 16]);
            let v = view(&m);
            if v[VIEW_STATE] == STATE_ERROR as f32 && v[VIEW_ERROR] == ERROR_MODEL_UNUSABLE as f32 {
                break;
            }
            assert!(begun.elapsed() < Duration::from_secs(30), "{model:?}: the page says the model cannot be used: {v:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// Host round finding A7-F (REAPER builds a new plugin object for every render): two instances on
/// two songs each restore their own stems in their new objects, whichever song was analysed last.
#[test]
fn two_instances_on_two_songs_each_restore_their_own_stems_in_new_objects() {
    let home = scratch("two-songs");
    let (out_a, la, ra, a) = analysed(&home, 81);
    let (out_b, lb, rb, b) = analysed(&home, 82);
    assert_ne!(a, b);
    for (name, reference, l, r, identifier) in [("A", &out_a, &la, &ra, a), ("B", &out_b, &lb, &rb, b), ("A again", &out_a, &la, &ra, a)] {
        let mut next = StemMaster::default();
        next.set_place(Place { home: Some(home.clone()), identifier: Some(identifier), ..Place::default() });
        let mut next = start(next, RATE);
        level(&mut next, VOCALS, -12.0);
        next.reset();
        let out = play(&mut next, l, r, 0).0;
        assert_eq!(next.analyses(), 0, "{name}: nothing is analysed again");
        assert!(out[BLOCK..] == reference[BLOCK..], "{name}: its own stems, sample for sample: {}", next.render_waits());
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// Host round finding A7-F, second case: one instance, song A analysed, then song D at the same
/// place, then A put back: a new object renders A with A's stems, analysing nothing again.
#[test]
fn a_song_put_back_renders_with_its_stems_in_a_new_object() {
    let home = scratch("put-back");
    let (out_a, la, ra, id) = analysed(&home, 83);
    let mut d = StemMaster::default();
    d.set_place(Place { home: Some(home.clone()), identifier: Some(id), ..Place::default() });
    let (d, _, _) = ready_with(d, PAGES, 84);
    drop(d);
    let mut back = StemMaster::default();
    back.set_place(Place { home: Some(home.clone()), identifier: Some(id), ..Place::default() });
    let mut back = start(back, RATE);
    level(&mut back, VOCALS, -12.0);
    back.reset();
    let out = play(&mut back, &la, &ra, 0).0;
    assert_eq!(back.analyses(), 0, "nothing is analysed again");
    assert!(out[BLOCK..] == out_a[BLOCK..], "A's stems, sample for sample: {}", back.render_waits());
    let _ = std::fs::remove_dir_all(&home);
}

/// An instance whose song's versions were analysed one after another at the same place: `others`
/// more after the first. Returns what the first played (vocals 12 dB down), its audio, and the
/// instance's identifier.
fn versions(home: &Path, seed: u64, others: u64) -> (Vec<f32>, Vec<f32>, Vec<f32>, [u8; 12]) {
    let (out, left, right, identifier) = analysed(home, seed);
    for other in 1..=others {
        let mut version = StemMaster::default();
        version.set_place(Place { home: Some(home.to_path_buf()), identifier: Some(identifier), ..Place::default() });
        drop(ready_with(version, PAGES, seed + other));
    }
    (out, left, right, identifier)
}

/// A new object of the instance, offline, vocals 12 dB down.
fn put_back(home: &Path, identifier: [u8; 12]) -> StemMaster {
    let mut back = StemMaster::default();
    back.set_place(Place { home: Some(home.to_path_buf()), identifier: Some(identifier), ..Place::default() });
    let mut back = start(back, RATE);
    level(&mut back, VOCALS, -12.0);
    back.reset();
    back
}

/// Host round finding A7-F, as the owner chose to fix it: one instance, other versions of a song
/// analysed at the same place after the first (one, two, three); the first put back renders
/// offline with its own stems in the first render of a new object, its pages found by how they
/// begin. (Before: the instance's list named the last version's pages; it rendered without stems.)
#[test]
fn a_version_put_back_renders_with_its_stems_in_the_first_render() {
    for others in 1..=3u64 {
        let home = scratch(&format!("versions-{others}"));
        let (reference, l, r, identifier) = versions(&home, 90 + 10 * others, others);
        let mut back = put_back(&home, identifier);
        let out = play(&mut back, &l, &r, 0).0;
        assert_eq!(back.analyses(), 0, "{others} other versions: nothing is analysed again");
        assert!(out[BLOCK..] == reference[BLOCK..], "{others} other versions: the first one's stems, in the first render: {}", back.render_waits());
        assert_eq!(view(&back)[VIEW_MISSED_S], 0.0, "{others} other versions: nothing played without its stems");
        let _ = std::fs::remove_dir_all(&home);
    }
}

/// A page that must be looked up and starts in the last frames of a block (fewer than 16) is
/// asked for with the next block: its frames until then pass without stems, then the proof's run
/// of 64 frames; from the next block on, its stems are in.
#[test]
fn a_page_that_starts_at_the_end_of_a_block_is_looked_up_with_the_next() {
    let home = scratch("versions-edge");
    let (reference, l, r, identifier) = versions(&home, 140, 1);
    let mut back = put_back(&home, identifier);
    // The render starts 6 frames before page 3: its first block of 16 ends 10 frames into the page.
    let (from, to) = (3 * PAGE - 6, 8 * PAGE);
    let (out, _) = play_blocks(&mut back, &l[from..to], &r[from..to], from as i64, &[16, BLOCK]);
    assert!(out[..16] == l[from..from + 16], "until the next block, the input");
    assert!(out[16 + BLOCK..] == reference[from + 16 + BLOCK..to], "from the block after the proof's run, the stems: {}", back.render_waits());
    let _ = std::fs::remove_dir_all(&home);
}

/// The look-up by how a page begins is for offline renders only: in real time nothing is asked and
/// nothing waits; a version put back plays without stems until they are found by their content.
#[test]
fn in_real_time_nothing_is_looked_up_by_how_it_begins() {
    let home = scratch("versions-live");
    let (_, l, r, identifier) = versions(&home, 150, 1);
    let mut back = put_back(&home, identifier);
    back.set_offline(false);
    let few = 2 * PAGE;
    let begun = Instant::now();
    let out = play(&mut back, &l[..few], &r[..few], 0);
    assert!(begun.elapsed() < Duration::from_secs(2), "nothing waits");
    assert!(out.0 == l[..few] && out.1 == r[..few], "the other version's stems stay out, and none are looked up");
    let _ = std::fs::remove_dir_all(&home);
}

/// Another instance on the same audio, in an offline render: the stems on disk are found by how
/// each page begins before it plays, and it plays them from its first render, analysing nothing.
#[test]
fn another_instance_offline_has_the_stems_before_they_play() {
    let home = scratch("content-offline");
    let (reference, l, r, _) = analysed(&home, 160);
    let mut other = StemMaster::default();
    other.set_place(Place { home: Some(home.clone()), identifier: Some([8; 12]), ..Place::default() });
    let mut other = start(other, RATE);
    level(&mut other, VOCALS, -12.0);
    other.reset();
    let out = play(&mut other, &l, &r, 0).0;
    assert_eq!(other.analyses(), 0);
    assert!(out[BLOCK..] == reference[BLOCK..], "its stems, from the first render: {}", other.render_waits());
    assert_eq!(view(&other)[VIEW_MISSED_S], 0.0);
    let _ = std::fs::remove_dir_all(&home);
}

/// Second look, item 7: the owner's put-back in a host that renders with the object that
/// analysed: A analysed and rendered, then D at the same place, then A again in that same object,
/// offline: A's stems from the first block of that render.
#[test]
fn a_version_put_back_renders_with_its_stems_in_the_same_object() {
    let home = scratch("same-object");
    let mut m = StemMaster::default();
    m.set_place(Place { home: Some(home.clone()), ..Place::default() });
    let mut m = start(m, RATE);
    level(&mut m, VOCALS, -12.0);
    let (la, ra) = music(PAGES * PAGE, 101);
    play(&mut m, &la, &ra, 0);
    wait_ready(&mut m, RATE, PAGES);
    m.reset();
    let out_a = play(&mut m, &la, &ra, 0).0;
    let (ld, rd) = music(PAGES * PAGE, 102);
    play(&mut m, &ld, &rd, 0);
    wait_ready(&mut m, RATE, PAGES);
    m.reset();
    let analyses = m.analyses();
    let out = play(&mut m, &la, &ra, 0).0;
    assert!(out[BLOCK..] == out_a[BLOCK..], "A's stems, sample for sample: {}", m.render_waits());
    assert_eq!(m.analyses(), analyses, "nothing analysed for it");
    let _ = std::fs::remove_dir_all(&home);
}

/// Second look, the waits: an offline render waits for the worker within one bound in all (here
/// the worker does not answer for 20 s, as on a disk that hangs, while every page is asked for),
/// and the object's end does not wait for it without a limit.
#[test]
fn a_render_waits_within_one_bound_and_its_end_does_not_wait_without_one() {
    let home = scratch("bounded-waits");
    std::fs::create_dir_all(&home).unwrap();
    let mut m = StemMaster::default();
    m.set_place(Place { home: Some(home.clone()), ..Place::default() });
    let mut m = start(m, RATE);
    let (l, r) = music(8 * PAGE, 111);
    m.stall_worker(Duration::from_secs(20));
    let begun = Instant::now();
    let out = play(&mut m, &l, &r, 0);
    let took = begun.elapsed();
    assert!(took < Duration::from_secs(12), "eight pages asked for took {took:?}: {}", m.render_waits());
    assert!(out.0 == l && out.1 == r, "without stems the input passes unchanged");
    let begun = Instant::now();
    drop(m);
    let took = begun.elapsed();
    assert!(took < Duration::from_secs(3), "the end waited {took:?} for a worker that does not answer");
    let _ = std::fs::remove_dir_all(&home);
}

/// The lookup index of a large folder is filled in steps the render sees, also by a store the
/// worker opened itself (the model came after `prepare`): an offline render waits for it file by
/// file, however long the whole takes.
#[test]
fn an_offline_render_waits_for_a_long_index_of_a_store_the_worker_opened() {
    let home = scratch("content-offline-index");
    let (reference, l, r, _) = analysed(&home, 171);
    // Fourteen more songs, analysed elsewhere and copied in: new to the index, which takes them in
    // before it answers.
    let songs = scratch("content-offline-index-songs");
    for seed in 400..414 {
        let mut song = StemMaster::default();
        song.set_place(Place { home: Some(songs.clone()), ..Place::default() });
        drop(ready_with(song, PAGES, seed));
    }
    for file in files(&songs, ".stems") {
        std::fs::copy(&file, home.join(file.file_name().unwrap())).unwrap();
    }
    assert_eq!(files(&home, ".stems").len(), 15);
    let mut other = StemMaster::default();
    other.set_place(Place { home: Some(home.clone()), identifier: Some([10; 12]), ..Place::default() });
    other.prepare(RATE, BLOCK);
    other.set_offline(true);
    other.set_model(&model());
    level(&mut other, VOCALS, -12.0);
    other.reset();
    StemMaster::hold_index(&home, Duration::from_millis(500));
    let out = play(&mut other, &l, &r, 0).0;
    StemMaster::hold_index(&home, Duration::ZERO);
    println!("long index, the store the worker opened: {}", other.render_waits());
    assert!(out[BLOCK..] == reference[BLOCK..], "its stems, from the first render, after an index of fourteen more files: {}", other.render_waits());
    for dir in [home, songs] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Second look, item 2b, on disk: a page of another instance's, found by how it begins and lent
/// over this instance's own, is taken back because the audio there is not its audio; the
/// instance's own entry at that place stays in its list on disk. Read back by a new object of the
/// instance, which restores every page of its list before its first block.
#[test]
fn a_borrowed_page_taken_back_leaves_the_lists_entry_on_disk() {
    let home = scratch("spared");
    let (_, _, _, identifier) = analysed(&home, 131);
    let (_, mut l, mut r, _) = analysed(&home, 132);
    // The other instance's song, with page 2 its own for its first frames and other audio after.
    for side in [&mut l, &mut r] {
        side[2 * PAGE + 128..3 * PAGE].iter_mut().for_each(|x| *x *= 0.5);
    }
    let all = (PAGES * PAGE) as f32 / RATE;
    let mut x = put_back(&home, identifier);
    assert!((view(&x)[VIEW_RESTORED_S] - all).abs() < 1e-3, "{:?}", view(&x));
    let _ = play(&mut x, &l, &r, 0);
    drop(x);
    let again = put_back(&home, identifier);
    assert!((view(&again)[VIEW_RESTORED_S] - all).abs() < 1e-3, "the list on disk lost an entry: {:?}", view(&again));
    drop(again);
    let _ = std::fs::remove_dir_all(&home);
}

/// Waits until `hold_index` has held a file of `folder` since `before` was read (`index_held`,
/// read before the render that fills the index starts, so that a fill already begun is seen).
fn index_begun(folder: &Path, before: u64) {
    let begun = Instant::now();
    while StemMaster::index_held(folder) == before {
        assert!(begun.elapsed() < Duration::from_secs(60), "the index of {} was not begun in 60 s ({before} files held before)", folder.display());
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A new object of another instance at `home`, offline, vocals 12 dB down.
fn offline_object(home: &Path, identifier: [u8; 12]) -> StemMaster {
    let mut object = StemMaster::default();
    object.set_place(Place { home: Some(home.to_path_buf()), identifier: Some(identifier), ..Place::default() });
    let mut object = start(object, RATE);
    level(&mut object, VOCALS, -12.0);
    object.reset();
    object
}

/// Instances of one project share a folder, and a bounce just after the project opened finds
/// its index empty: while one instance takes the folder in, another's lookup waits for that
/// index, and its render counts the index's steps as its own. Both keep their stems.
#[test]
fn a_lookup_that_waits_for_its_folders_index_counts_that_indexs_steps() {
    let (folder, songs) = (scratch("index-shared"), scratch("index-shared-songs"));
    let (reference, l, r, _) = analysed(&folder, 192);
    for seed in 420..434 {
        let mut song = StemMaster::default();
        song.set_place(Place { home: Some(songs.clone()), ..Place::default() });
        drop(ready_with(song, PAGES, seed));
    }
    for file in files(&songs, ".stems") {
        std::fs::copy(&file, folder.join(file.file_name().unwrap())).unwrap();
    }
    let (mut a, mut b) = (offline_object(&folder, [13; 12]), offline_object(&folder, [14; 12]));
    StemMaster::hold_index(&folder, Duration::from_millis(500));
    let before = StemMaster::index_held(&folder);
    std::thread::scope(|threads| {
        let indexing = threads.spawn(|| (play(&mut a, &l, &r, 0).0, a.render_waits()));
        // Once the folder's index is being filled (fourteen files at 0.5 s each).
        index_begun(&folder, before);
        let out = play(&mut b, &l, &r, 0).0;
        println!("long index, the lookup that waits in the same folder: {}", b.render_waits());
        assert!(out[BLOCK..] == reference[BLOCK..], "the second instance's stems, while the first fills the folder's index: {}", b.render_waits());
        let (out, waits) = indexing.join().unwrap();
        println!("long index, the indexer of that folder: {waits}");
        assert!(out[BLOCK..] == reference[BLOCK..], "the first instance's stems: {waits}");
    });
    StemMaster::hold_index(&folder, Duration::ZERO);
    for dir in [folder, songs] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// One instance taking a large folder into the lookup index holds up no lookup of another
/// instance in another folder. (Seen when two tests ran at once: a render's first lookup waited
/// out its bound behind the index of another test's folder.)
#[test]
fn a_long_index_of_one_folder_holds_up_no_lookup_in_another() {
    let (big, songs, small) = (scratch("index-big"), scratch("index-big-songs"), scratch("index-small"));
    let (_, bl, br, _) = analysed(&big, 181);
    for seed in 440..454 {
        let mut song = StemMaster::default();
        song.set_place(Place { home: Some(songs.clone()), ..Place::default() });
        drop(ready_with(song, PAGES, seed));
    }
    for file in files(&songs, ".stems") {
        std::fs::copy(&file, big.join(file.file_name().unwrap())).unwrap();
    }
    let (reference, l, r, _) = analysed(&small, 191);
    let (mut a, mut b) = (offline_object(&big, [11; 12]), offline_object(&small, [12; 12]));
    StemMaster::hold_index(&big, Duration::from_millis(500));
    let before = StemMaster::index_held(&big);
    std::thread::scope(|threads| {
        let indexing = threads.spawn(|| play(&mut a, &bl, &br, 0));
        // Once the big folder's index is being filled (fourteen files at 0.5 s each).
        index_begun(&big, before);
        let out = play(&mut b, &l, &r, 0).0;
        println!("long index, a lookup in another folder: {}", b.render_waits());
        assert!(out[BLOCK..] == reference[BLOCK..], "the other folder's stems, while the big one is indexed: {}", b.render_waits());
        let _ = indexing.join();
    });
    StemMaster::hold_index(&big, Duration::ZERO);
    for dir in [big, songs, small] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The offline flake (another_instance_offline_has_the_stems_before_they_play failed once under
/// load): a busy machine is not a disk that hangs. A worker whose passes are slow but end (here
/// 0.9 s each, as on a starved machine) is waited for, and the render has every stem; only
/// a worker that ends no pass counts against the render's bound.
#[test]
fn an_offline_render_waits_for_a_slow_worker_that_is_not_hung() {
    let home = scratch("content-offline-slow");
    let (reference, l, r, _) = analysed(&home, 161);
    let mut other = StemMaster::default();
    other.set_place(Place { home: Some(home.clone()), identifier: Some([9; 12]), ..Place::default() });
    let mut other = start(other, RATE);
    level(&mut other, VOCALS, -12.0);
    other.reset();
    other.slow_worker(Duration::from_millis(900));
    let out = play(&mut other, &l, &r, 0).0;
    assert!(out[BLOCK..] == reference[BLOCK..], "its stems, from the first render, from a slow worker: {}", other.render_waits());
    assert_eq!(view(&other)[VIEW_MISSED_S], 0.0);
    let _ = std::fs::remove_dir_all(&home);
}
