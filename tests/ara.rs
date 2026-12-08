//! Stem Mastering fed through ARA, in process: the document is driven through
//! `openplugin::core::ara::entry` (what the format entries call), and the plugin's input is what
//! the format entry plays for a playback renderer (`Renderer::render` in the SDK's
//! `native/ara/ara_glue.cpp`): the regions, silence elsewhere.
//!
//! The model is `OPENLIMITER_STEM_MODEL` when it is set (the real one, for numbers), else the toy
//! graph of `crates/stems` (four scaled copies of the mix), so this runs in seconds. Run with
//! `--nocapture` to see the measurements.

// The helpers take lists of sample ranges; a list of one is meant.
#![allow(clippy::single_range_in_vec_init)]

use openlimiter::{OpenLimiter, LAYOUT};
use openplugin::core::ara::entry::{self, Host, RegionFields, SourceFields};
use openplugin::core::ara::{sample_at, DocumentKey, Role, SourceKey};
use openplugin::prelude::*;
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};
use stem_master::{Answer, Door, Record, STATE_READY};

const RATE: f64 = 48_000.0;
const BLOCK: usize = 512;
const FRAMES: usize = 10 * 48_000;
const STEMS: [&str; 4] = ["vocals", "drums", "bass", "other"];

fn model() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("OPENLIMITER_STEM_MODEL").is_none() {
            std::env::set_var("OPENLIMITER_STEM_MODEL", Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/stems/tests/fixtures/toy_demucs.onnx"));
        }
    });
}

/// The host's audio files, and every read of them.
struct Files {
    audio: Mutex<Vec<(u64, Vec<Vec<f32>>)>>,
    reads: Mutex<Vec<u64>>,
}

impl Host for Files {
    fn read(&self, source: SourceKey, start: u64, out: &mut [&mut [f32]]) -> bool {
        let audio = self.audio.lock().unwrap();
        let Some((_, data)) = audio.iter().find(|(key, _)| *key == source.0) else { return false };
        self.reads.lock().unwrap().push(source.0);
        for (channel, out) in data.iter().zip(out.iter_mut()) {
            let n = out.len();
            out.copy_from_slice(&channel[start as usize..start as usize + n]);
        }
        true
    }
    fn data_changed(&self) {}
}

/// Noise plus tones, different per channel and seed.
fn music(seconds: f64, seed: u64, channels: usize) -> Vec<Vec<f32>> {
    let n = (seconds * RATE) as usize;
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut noise = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f32 / (1u64 << 24) as f32 - 0.5
    };
    let tone = |i: usize, hz: f64| (std::f64::consts::TAU * hz * i as f64 / RATE).sin() as f32;
    (0..channels).map(|c| (0..n).map(|i| 0.2 * noise() + 0.3 * tone(i, 110.0 * (seed + c as u64 + 1) as f64) + 0.1 * tone(i, 2_900.0 + 700.0 * c as f64)).collect()).collect()
}

/// A region: key, source key, song start, start in the source, length (seconds).
#[derive(Clone, Copy)]
struct Clip(u64, u64, f64, f64, f64);

fn fields(Clip(key, source, song, from, length): Clip) -> RegionFields {
    RegionFields { key, source, sequence: 1, start_in_song: song, duration_in_song: length, start_in_source: from, duration_in_source: length, ..Default::default() }
}

/// What the format entry plays into a stereo instance: the regions added up, a source of
/// another width as the mean of its channels, silence elsewhere.
fn timeline(files: &Files, clips: &[Clip]) -> [Vec<f32>; 2] {
    let audio = files.audio.lock().unwrap();
    let mut out = [vec![0.0f32; FRAMES], vec![0.0f32; FRAMES]];
    for &Clip(_, source, song, from, length) in clips {
        let data = &audio.iter().find(|(key, _)| *key == source).unwrap().1;
        let (song, src) = (sample_at(song, RATE)..sample_at(song + length, RATE), sample_at(from, RATE)..sample_at(from + length, RATE));
        let offset = src.start - song.start;
        let (first, last) = (src.start.max(0), src.end.min(data[0].len() as i64));
        for t in song.start.max(first - offset).max(0)..song.end.min(last - offset).min(FRAMES as i64) {
            let s = (t + offset) as usize;
            let t = t as usize;
            if data.len() == 2 {
                out[0][t] += data[0][s];
                out[1][t] += data[1][s];
            } else {
                let mono = data.iter().fold(0.0f32, |sum, channel| sum + channel[s]) / data.len() as f32;
                out[0][t] += mono;
                out[1][t] += mono;
            }
        }
    }
    out
}

/// The song samples of a clip, out to whole pages of the module (as the feed hands it over).
fn pages(Clip(_, _, song, _, length): Clip) -> Range<usize> {
    let page = Door::PAGE as i64;
    let (a, b) = (sample_at(song, RATE), sample_at(song + length, RATE));
    (a / page * page) as usize..((b + page - 1) / page * page) as usize
}

fn samples(Clip(_, _, song, _, length): Clip) -> Range<usize> {
    sample_at(song, RATE) as usize..sample_at(song + length, RATE) as usize
}

fn index(plugin: &OpenLimiter, id: &str) -> usize {
    plugin.info().params.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no parameter {id}"))
}

fn set(plugin: &mut OpenLimiter, id: &str, value: f32) {
    let i = index(plugin, id);
    assert!(plugin.set_param_index(i, value), "{id}");
}

fn slot(key: &str) -> &'static openlimiter::SlotInfo {
    LAYOUT.slots.iter().find(|s| s.key == key).unwrap()
}

/// A prepared plugin with only Stem Mastering switched on.
fn instance() -> OpenLimiter {
    model();
    let mut plugin = OpenLimiter::default();
    plugin.prepare(RATE as f32, BLOCK, 2);
    plugin.set_offline(true);
    for s in LAYOUT.slots.iter() {
        assert!(plugin.set_param_index(s.on, if s.key == "stems" { 1.0 } else { 0.0 }));
    }
    plugin
}

/// Plays `span` of `input`; the output.
fn play(plugin: &mut OpenLimiter, input: &[Vec<f32>; 2], span: Range<usize>) -> [Vec<f32>; 2] {
    let mut out = [Vec::with_capacity(span.len()), Vec::with_capacity(span.len())];
    let mut t = span.start;
    while t < span.end {
        let n = BLOCK.min(span.end - t);
        let (mut l, mut r) = (input[0][t..t + n].to_vec(), input[1][t..t + n].to_vec());
        let mut transport = Transport::default();
        transport.playing = true;
        transport.sample_pos = t as i64;
        plugin.set_transport(&transport);
        plugin.process(&mut [&mut l, &mut r], n);
        out[0].extend_from_slice(&l);
        out[1].extend_from_slice(&r);
        t += n;
    }
    out
}

/// `spans` of the song (silence elsewhere), played twice: once to take in the stems and every
/// change, then, when the module has analysed whatever that pass recorded anew, again: measured.
fn listen(plugin: &mut OpenLimiter, input: &[Vec<f32>; 2], spans: &[Range<usize>]) -> [Vec<f32>; 2] {
    let pass = |plugin: &mut OpenLimiter| {
        let mut out = [vec![0.0f32; FRAMES], vec![0.0f32; FRAMES]];
        for span in spans {
            let [l, r] = play(plugin, input, span.clone());
            out[0][span.clone()].copy_from_slice(&l);
            out[1][span.clone()].copy_from_slice(&r);
        }
        out
    };
    pass(plugin);
    settle(plugin, None);
    pass(plugin)
}

/// The whole song, measured as [`listen`] does.
fn song(plugin: &mut OpenLimiter, input: &[Vec<f32>; 2]) -> [Vec<f32>; 2] {
    listen(plugin, input, &[0..FRAMES])
}

fn solo_in(plugin: &mut OpenLimiter, stem: &str, input: &[Vec<f32>; 2], spans: &[Range<usize>]) -> [Vec<f32>; 2] {
    set(plugin, &format!("stems.{stem}Solo"), 1.0);
    let out = listen(plugin, input, spans);
    set(plugin, &format!("stems.{stem}Solo"), 0.0);
    out
}

fn solo(plugin: &mut OpenLimiter, stem: &str, input: &[Vec<f32>; 2]) -> [Vec<f32>; 2] {
    solo_in(plugin, stem, input, &[0..FRAMES])
}

fn db(x: f32) -> f32 {
    if x > 0.0 { 20.0 * x.log10() } else { -999.0 }
}

/// The largest difference in dBFS over `span`, both channels; `b` later by `lag` samples.
fn diff(a: &[Vec<f32>; 2], b: &[Vec<f32>; 2], span: Range<usize>, lag: usize) -> f32 {
    let worst = (0..2).flat_map(|c| span.clone().map(move |t| (c, t))).map(|(c, t)| (a[c][t] - b[c].get(t + lag).copied().unwrap_or(0.0)).abs()).fold(0.0f32, f32::max);
    db(worst)
}

fn peak(a: &[Vec<f32>; 2], span: Range<usize>) -> f32 {
    db((0..2).flat_map(|c| a[c][span.clone()].iter().copied()).fold(0.0f32, |m, x| m.max(x.abs())))
}

/// Waits until the feed has handed over more than `before` stretches (if given) and the module's
/// state has been "ready" for 1 s on end (a stretch that changed the timeline shows "captured"
/// for at least 300 ms before its analysis). No block is processed meanwhile.
fn settle(plugin: &OpenLimiter, before: Option<u64>) -> Duration {
    let start = Instant::now();
    let deadline = start + Duration::from_secs(300);
    while before.is_some_and(|b| plugin.ara_handed() <= b) {
        assert!(Instant::now() < deadline, "the feed handed nothing over");
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut since = Instant::now();
    loop {
        if plugin.stems_state() != Some(STATE_READY) {
            since = Instant::now();
        }
        if since.elapsed() >= Duration::from_millis(1000) {
            return since - start;
        }
        assert!(Instant::now() < deadline, "never ready (state {:?})", plugin.stems_state());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Stems are in use over `spans`: the vocal stem is heard there, and a level of -6 dB on it
/// changes the output by exactly that much of it. In `silent` (nothing plays there now) the
/// output is silence; with the level changed it stays so once the module has seen that its input
/// is not what it analysed there (its gate takes up to 15 ms). Returns the level check, the null
/// against the input and the loudest output with the level changed in `silent`, from 20 ms in to
/// a page before its end (a clip starting there has stems of its own just before its first
/// sample, as any onset after silence has, captured or handed over).
fn stems_follow(plugin: &mut OpenLimiter, input: &[Vec<f32>; 2], spans: &[Range<usize>], silent: &[Range<usize>]) -> (f32, f32, f32) {
    let vocals = solo(plugin, "vocals", input);
    let dry = song(plugin, input);
    set(plugin, "stems.vocalsLevel", -6.0);
    let less = song(plugin, input);
    set(plugin, "stems.vocalsLevel", 0.0);
    let g = 10f32.powf(-6.0 / 20.0) - 1.0;
    let mut worst = 0.0f32;
    for span in spans {
        // The gate opens over 5 ms after the stretch starts; measured from 10 ms in.
        let inner = span.start + 480..span.end;
        assert!(peak(&vocals, inner.clone()) > -40.0, "no vocal stem in {span:?}");
        for c in 0..2 {
            for t in inner.clone() {
                worst = worst.max((less[c][t] - dry[c][t] - g * vocals[c][t]).abs());
            }
        }
    }
    let mut quiet = -999.0f32;
    for span in silent {
        assert_eq!(peak(&dry, span.clone()), -999.0, "sound where nothing plays: {span:?}");
        quiet = quiet.max(peak(&less, span.start + 960..span.end.saturating_sub(Door::PAGE).max(span.start + 960)));
    }
    (db(worst), diff(&dry, input, 0..FRAMES, 0), quiet)
}

#[test]
fn stem_mastering_gets_its_stems_from_ara_without_a_playback_pass() {
    // Two sources: a stereo take and a mono one. R1 starts half a second into its source.
    let (a, b) = (music(8.0, 1, 2), music(5.0, 2, 1));
    let files = Arc::new(Files { audio: Mutex::new(vec![(1, a.clone()), (2, b.clone())]), reads: Mutex::new(Vec::new()) });
    let doc = DocumentKey(0x01A0_0001);
    entry::open(doc, Some(files.clone()));
    entry::editing(doc, true);
    let source = |key: u64, id: &str, data: &Vec<Vec<f32>>| SourceFields { key, persistent_id: id.into(), sample_rate: RATE, sample_count: data[0].len() as u64, channels: data.len() as u32, ..Default::default() };
    entry::source_set(doc, source(1, "take-a", &a));
    entry::source_set(doc, source(2, "take-b", &b));
    let mut r1 = Clip(11, 1, 1.0, 0.5, 3.0);
    let mut r2 = Clip(12, 2, 6.0, 0.0, 2.5);
    entry::region_set(doc, fields(r1));
    entry::region_set(doc, fields(r2));
    entry::editing(doc, false);
    entry::source_samples(doc, 1, true);
    entry::source_samples(doc, 2, true);
    let link = entry::link_new();
    entry::link_bind(link, doc, 7, 7);
    entry::link_assign(link, Role::PlaybackRenderer, &[11, 12], &[]);

    // 1. Bound, with no block processed: the stems are made from the regions.
    let mut ara = instance();
    ara.set_ara(entry::link(link).unwrap());
    let waited = settle(&ara, Some(0));
    println!("ARA: stems ready {:.2} s after the binding, no block processed ({} stretches handed over)", waited.as_secs_f64(), ara.ara_handed());
    // The first pass ever plays the clips' pages only (anything more is recorded and, joining
    // the clips' pages, makes the module analyse the clips again with it: see step 2).
    let input = timeline(&files, &[r1, r2]);
    let clips = [pages(r1), pages(r2)];
    set(&mut ara, "stems.vocalsSolo", 1.0);
    let first = play(&mut ara, &input, clips[0].clone());
    set(&mut ara, "stems.vocalsSolo", 0.0);
    let within = samples(r1).start + 480 - clips[0].start..samples(r1).end - clips[0].start;
    let first = [first[0][within.clone()].to_vec(), first[1][within.clone()].to_vec()];
    println!("ARA: first pass ever, vocals soloed: {:.1} dBFS peak in R1 from 10 ms in", peak(&first, 0..within.len()));
    assert!(peak(&first, 0..within.len()) > -40.0, "the very first pass has the stems");

    // 2. The capture path over the same audio: a second instance plays the same pages once.
    let mut capture = instance();
    for clip in &clips {
        play(&mut capture, &input, clip.clone());
    }
    settle(&capture, None);
    for stem in STEMS {
        let (x, y) = (solo_in(&mut ara, stem, &input, &clips), solo_in(&mut capture, stem, &input, &clips));
        let d = diff(&x, &y, 0..FRAMES, 0);
        println!("ARA vs capture: {stem:6} stem peak {:.1} dBFS, difference {d:.1} dBFS", peak(&x, 0..FRAMES));
        assert!(d < -120.0, "{stem}: {d} dBFS");
    }

    // 3. Nothing touched: the output is the input (no tool is on, so no delay).
    let dry = song(&mut ara, &input);
    let null = diff(&dry, &input, 0..FRAMES, 0);
    println!("ARA: untouched output against the input: {null:.1} dBFS, latency {}", ara.latency());
    assert!(null < -120.0);

    // 4. A tool on one stem. A level of -6 dB on the vocals changes the output by exactly that.
    let (level, _, _) = stems_follow(&mut ara, &input, &[samples(r1), samples(r2)], &[]);
    println!("ARA: vocals at -6 dB: output minus dry against 0.5 x the vocal stem: {level:.1} dBFS");
    assert!(level < -120.0);
    // The vocal compressor with its output at -12 dB: the other stems stay exactly as they were,
    // later by the tool's latency.
    let alone: Vec<[Vec<f32>; 2]> = STEMS.iter().map(|stem| solo(&mut ara, stem, &input)).collect();
    set(&mut ara, "stems.voxCompOutputGain", -12.0);
    set(&mut ara, "stems.voxCompOn", 1.0);
    let deadline = Instant::now() + Duration::from_secs(30);
    while ara.latency() == 0 {
        assert!(Instant::now() < deadline, "the vocal compressor never came in");
        play(&mut ara, &input, 0..BLOCK);
        std::thread::sleep(Duration::from_millis(10));
    }
    let lag = ara.latency();
    let with: Vec<[Vec<f32>; 2]> = STEMS.iter().map(|stem| solo(&mut ara, stem, &input)).collect();
    let whole = song(&mut ara, &input);
    let span = 0..FRAMES - lag;
    for (i, stem) in STEMS.iter().enumerate() {
        let d = diff(&alone[i], &with[i], span.clone(), lag);
        println!("ARA: vocal compressor on (latency {lag}): {stem:6} stem changed by {d:.1} dBFS");
        if i == 0 {
            assert!(d > -40.0, "the tool is heard on its stem");
        } else {
            assert!(d < -120.0, "{stem} changed: {d}");
        }
    }
    let worst = (0..2)
        .flat_map(|c| span.clone().map(move |t| (c, t)))
        .map(|(c, t)| ((whole[c][t + lag] - dry[c][t]) - (with[0][c][t + lag] - alone[0][c][t])).abs())
        .fold(0.0f32, f32::max);
    println!("ARA: output change against the vocal stem's change: {:.1} dBFS", db(worst));
    assert!(db(worst) < -120.0);
    set(&mut ara, "stems.voxCompOn", 0.0);
    set(&mut ara, "stems.voxCompOutputGain", 0.0);
    let deadline = Instant::now() + Duration::from_secs(30);
    while ara.latency() != 0 {
        assert!(Instant::now() < deadline, "the vocal compressor never left");
        play(&mut ara, &input, 0..BLOCK);
        std::thread::sleep(Duration::from_millis(10));
    }

    // 5. Edits, each followed with nothing played.
    let edit = |change: &dyn Fn()| {
        entry::editing(doc, true);
        change();
        entry::editing(doc, false);
    };
    // Moved by 0.75 s.
    let before = ara.ara_handed();
    let old = samples(r1);
    r1.2 = 1.75;
    edit(&|| entry::region_set(doc, fields(r1)));
    let waited = settle(&ara, Some(before));
    let input = timeline(&files, &[r1, r2]);
    let (level, null, quiet) = stems_follow(&mut ara, &input, &[samples(r1), samples(r2)], &[old.start..samples(r1).start]);
    println!("ARA: R1 moved 0.75 s later: ready {:.2} s later; level check {level:.1} dBFS, null {null:.1} dBFS, where it was {quiet:.1} dBFS", waited.as_secs_f64());
    assert!(level < -120.0 && null < -120.0 && quiet < -60.0);
    // Trimmed: R2 ends a second earlier.
    let before = ara.ara_handed();
    let old = samples(r2);
    r2.4 = 1.5;
    edit(&|| entry::region_set(doc, fields(r2)));
    let waited = settle(&ara, Some(before));
    let input = timeline(&files, &[r1, r2]);
    let (level, null, quiet) = stems_follow(&mut ara, &input, &[samples(r1), samples(r2)], &[samples(r2).end..old.end]);
    println!("ARA: R2 trimmed by 1 s: ready {:.2} s later; level check {level:.1} dBFS, null {null:.1} dBFS, where it was cut {quiet:.1} dBFS", waited.as_secs_f64());
    assert!(level < -120.0 && null < -120.0 && quiet < -60.0);
    // Split: R1 becomes two regions that play the same audio. Nothing is analysed again.
    let vocals = solo(&mut ara, "vocals", &input);
    let before = ara.ara_handed();
    let (head, tail) = (Clip(11, 1, r1.2, r1.3, 1.2), Clip(13, 1, r1.2 + 1.2, r1.3 + 1.2, r1.4 - 1.2));
    edit(&|| {
        entry::region_set(doc, fields(head));
        entry::region_set(doc, fields(tail));
    });
    entry::link_assign(link, Role::PlaybackRenderer, &[11, 12, 13], &[]);
    settle(&ara, Some(before));
    let split = timeline(&files, &[head, tail, r2]);
    let same = diff(&split, &input, 0..FRAMES, 0);
    let d = diff(&solo(&mut ara, "vocals", &split), &vocals, 0..FRAMES, 0);
    println!("ARA: R1 split in two: the input differs by {same:.1} dBFS, the vocal stem by {d:.1} dBFS");
    assert!(same < -120.0 && d < -120.0);
    // Removed: R2 is gone. What is there is silence, with no stem.
    edit(&|| entry::region_remove(doc, 12));
    entry::link_assign(link, Role::PlaybackRenderer, &[11, 13], &[]);
    let input = timeline(&files, &[head, tail]);
    let (level, null, quiet) = stems_follow(&mut ara, &input, &[samples(r1)], &[samples(r2)]);
    println!("ARA: R2 removed: level check {level:.1} dBFS, null {null:.1} dBFS, where it was {quiet:.1} dBFS");
    assert!(level < -120.0 && null < -120.0 && quiet < -60.0);
    // The take changed: other audio in the same source, read again once.
    let before = ara.ara_handed();
    files.audio.lock().unwrap()[0].1 = music(8.0, 3, 2);
    entry::source_samples(doc, 1, true);
    let waited = settle(&ara, Some(before));
    let input = timeline(&files, &[head, tail]);
    let (level, null, _) = stems_follow(&mut ara, &input, &[samples(r1)], &[samples(r2)]);
    let d = diff(&solo(&mut ara, "vocals", &input), &vocals, 0..FRAMES, 0);
    println!("ARA: take A changed: ready {:.2} s later; level check {level:.1} dBFS, null {null:.1} dBFS; vocal stem moved by {d:.1} dBFS", waited.as_secs_f64());
    assert!(level < -120.0 && null < -120.0 && d > -40.0);
    let reads = files.reads.lock().unwrap().clone();
    let count = |key: u64| reads.iter().filter(|k| **k == key).count();
    println!("ARA: source reads: take A {} (two contents), take B {}", count(1), count(2));
    assert_eq!((count(1), count(2)), (2, 1), "each source is read once per content");

    // 6. Only while Stem Mastering is first: the limiter in front of it stops the feed.
    let (limiter, stems) = (slot(""), slot("stems"));
    assert!(ara.set_param_index(limiter.on, 1.0) && ara.set_param_index(limiter.position, 1.0) && ara.set_param_index(stems.position, 21.0));
    std::thread::sleep(Duration::from_millis(300));
    let before = ara.ara_handed();
    let moved = Clip(11, 1, r1.2 + 0.5, r1.3, 1.2);
    edit(&|| entry::region_set(doc, fields(moved)));
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(ara.ara_handed(), before, "nothing is handed over while a module runs in front");
    // Moved in front of the limiter: handed over at once, nothing played.
    assert!(ara.set_param_index(stems.position, 1.0) && ara.set_param_index(limiter.position, 2.0));
    let waited = settle(&ara, Some(before));
    println!("ARA: behind the limiter nothing was handed over; moved in front: ready {:.2} s later", waited.as_secs_f64());
    assert!(ara.set_param_index(limiter.on, 0.0));
    let input = timeline(&files, &[moved, tail]);
    let (level, null, _) = stems_follow(&mut ara, &input, &[samples(moved), samples(tail)], &[]);
    println!("ARA: in front again, R1's head moved over its tail (they overlap and add up): level check {level:.1} dBFS, null {null:.1} dBFS");
    assert!(level < -120.0 && null < -120.0);

    drop(ara);
    entry::close(doc);
}

/// The host parameters the REAPER check sets, one per line: `name index normalized`. Run with
/// `--ignored --nocapture`.
#[test]
#[ignore]
fn reaper_parameters() {
    let plugin = OpenLimiter::default();
    let info = plugin.info();
    let line = |name: &str, index: usize, plain: f32| println!("REAPER {name} {index} {}", info.params[index].to_normalized(plain));
    for s in LAYOUT.slots.iter() {
        line(&format!("on.{}", if s.key.is_empty() { "classic" } else { s.key }), s.on, if s.key == "stems" { 1.0 } else { 0.0 });
    }
    line("stems.position", slot("stems").position, 1.0);
    for stem in STEMS {
        line(&format!("solo.{stem}.on"), index(&plugin, &format!("stems.{stem}Solo")), 1.0);
        line(&format!("solo.{stem}.off"), index(&plugin, &format!("stems.{stem}Solo")), 0.0);
    }
    line("level.vocals.-6", index(&plugin, "stems.vocalsLevel"), -6.0);
    line("level.vocals.0", index(&plugin, "stems.vocalsLevel"), 0.0);
    line("comp.on", index(&plugin, "stems.voxCompOn"), 1.0);
    line("comp.off", index(&plugin, "stems.voxCompOn"), 0.0);
    line("comp.gain.-12", index(&plugin, "stems.voxCompOutputGain"), -12.0);
    line("comp.gain.0", index(&plugin, "stems.voxCompOutputGain"), 0.0);
    println!("REAPER count {} {}", info.params.len(), 0);
}

/// Stem Mastering's record lives in the document's archive when the instance is bound to ARA:
/// the whole record in the data of each source the instance plays (the document's data is every
/// instance's, and holds nothing of one). A
/// session saved and opened again (the archive stored, then restored into a new document) gives
/// a new instance the same place, and a restore into a document an instance is already bound to
/// reaches its module as a load.
#[test]
fn stem_mastering_keeps_its_place_in_the_ara_archive() {
    let a = music(2.0, 5, 2);
    let files = Arc::new(Files { audio: Mutex::new(vec![(1, a.clone())]), reads: Mutex::new(Vec::new()) });
    // The samples stay unreadable: nothing is analysed, the place alone is under test.
    let document = |doc: DocumentKey, region: u64| {
        entry::open(doc, Some(files.clone()));
        entry::editing(doc, true);
        entry::source_set(doc, SourceFields { key: 1, persistent_id: "take-keep".into(), sample_rate: RATE, sample_count: a[0].len() as u64, channels: 2, ..Default::default() });
        entry::region_set(doc, fields(Clip(region, 1, 0.0, 0.0, 2.0)));
        entry::editing(doc, false);
        let link = entry::link_new();
        entry::link_bind(link, doc, 7, 7);
        entry::link_assign(link, Role::PlaybackRenderer, &[region], &[]);
        link
    };
    let folder = std::env::temp_dir().join(format!("ol-ara-place-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();

    let (first, link) = (DocumentKey(0x01A0_0011), document(DocumentKey(0x01A0_0011), 31));
    let mut ara = instance();
    ara.set_ara(entry::link(link).unwrap());
    let storage = ara.stems_storage().expect("Stem Mastering's storage");
    let identifier = storage.view().identifier.expect("an identifier once prepared");
    let doc = entry::link(link).unwrap().document().unwrap();
    assert_eq!(doc.data(), None, "nothing of one instance in the document's data, which every instance shares");
    assert_eq!(doc.source_data(SourceKey(1)).and_then(Record::decode), Some(Record { identifier: Some(identifier), ..Record::default() }), "the record in the source's data");
    storage.choose_folder(folder.clone());
    // With stems on disk the choice is a move: the record names the folder once it is done.
    let begun = std::time::Instant::now();
    while storage.view().answer != Answer::Folder {
        assert!(begun.elapsed() < std::time::Duration::from_secs(10), "the move ends");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let chosen = Record { answer: Answer::Folder, identifier: Some(identifier), folder: Some(folder.clone()) };
    assert_eq!(entry::link(link).unwrap().document().unwrap().source_data(SourceKey(1)).and_then(Record::decode), Some(chosen));
    let archive = entry::store(first, true, &[SourceKey(1)]).expect("the archive");
    drop(ara);
    entry::link_free(link);
    entry::close(first);

    // The session opened again: a new document restored from the archive, then bound.
    let restore = |doc: DocumentKey| {
        entry::editing(doc, true);
        assert!(entry::restore(doc, true, &archive, &mut |id| (id == "take-keep").then_some(SourceKey(1))));
        entry::editing(doc, false);
    };
    let (second, link) = (DocumentKey(0x01A0_0012), document(DocumentKey(0x01A0_0012), 32));
    restore(second);
    let mut ara = instance();
    ara.set_ara(entry::link(link).unwrap());
    let view = ara.stems_storage().unwrap().view();
    assert_eq!((view.answer, view.folder.as_deref(), view.identifier), (Answer::Folder, Some(folder.as_path()), Some(identifier)));
    drop(ara);
    entry::link_free(link);
    entry::close(second);

    // Bound first, restored after: the module hears it as a load and, having nothing of its
    // own yet, takes it.
    let (third, link) = (DocumentKey(0x01A0_0013), document(DocumentKey(0x01A0_0013), 33));
    let mut ara = instance();
    ara.set_ara(entry::link(link).unwrap());
    assert_ne!(ara.stems_storage().unwrap().view().identifier, Some(identifier));
    restore(third);
    let view = ara.stems_storage().unwrap().view();
    assert_eq!((view.answer, view.folder.as_deref(), view.identifier, view.loaded), (Answer::Folder, Some(folder.as_path()), Some(identifier), None));
    drop(ara);
    entry::link_free(link);
    entry::close(third);
    let _ = std::fs::remove_dir_all(&folder);
}

/// Review of the session storage, finding 9: a source that holds another instance's record is
/// never written over, and a write the host refuses (off its model thread) is shown on the page,
/// then done on the model thread at the next event.
#[test]
fn stem_mastering_names_only_its_own_sources_and_shows_a_refused_write() {
    let a = music(2.0, 5, 2);
    let files = Arc::new(Files { audio: Mutex::new(vec![(1, a.clone()), (2, a.clone())]), reads: Mutex::new(Vec::new()) });
    let doc = DocumentKey(0x01A0_0021);
    entry::open(doc, Some(files.clone()));
    entry::editing(doc, true);
    for (key, id) in [(1u64, "take-one"), (2, "take-two")] {
        entry::source_set(doc, SourceFields { key, persistent_id: id.into(), sample_rate: RATE, sample_count: a[0].len() as u64, channels: 2, ..Default::default() });
    }
    entry::region_set(doc, fields(Clip(41, 1, 0.0, 0.0, 2.0)));
    entry::region_set(doc, fields(Clip(42, 2, 2.0, 0.0, 2.0)));
    entry::editing(doc, false);
    // Another instance of the document named the second source.
    let other = entry::link_new();
    entry::link_bind(other, doc, 8, 8);
    let theirs = Record { answer: Answer::KeepHere, identifier: Some(*b"other one 12"), folder: None };
    assert!(entry::link(other).unwrap().set_source_data(SourceKey(2), theirs.encode().unwrap()));
    let link = entry::link_new();
    entry::link_bind(link, doc, 7, 7);
    entry::link_assign(link, Role::PlaybackRenderer, &[41, 42], &[]);
    let mut ara = instance();
    ara.set_ara(entry::link(link).unwrap());
    let storage = ara.stems_storage().expect("Stem Mastering's storage");
    let source = |key: u64| entry::link(link).unwrap().document().unwrap().source_data(SourceKey(key)).and_then(Record::decode);
    assert_eq!(source(2), Some(theirs.clone()), "another instance's source is not written over");
    let mine = storage.view().identifier;
    assert!(mine.is_some() && source(1).and_then(|record| record.identifier) == mine, "{:?} {mine:?}", source(1));
    // An answer from another thread: the host refuses the write there, and the page, asking from
    // that thread too, says so. (Asked from the model thread, the page writes it at once.)
    // The answer is a move (to the same place) the worker ends; its write, from the worker's thread, is refused too.
    let note = std::thread::scope(|threads| threads.spawn(|| {
        storage.keep_here();
        let begun = std::time::Instant::now();
        loop {
            let view = storage.view();
            if view.answer == Answer::KeepHere || begun.elapsed() > std::time::Duration::from_secs(10) {
                return view.note;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }).join().unwrap());
    assert!(note.as_deref().is_some_and(|note| note.contains("Not saved")), "{note:?}");
    assert_ne!(source(1).map(|record| record.answer), Some(Answer::KeepHere), "refused off the model thread");
    // The next event on the model thread writes it.
    entry::editing(doc, true);
    entry::editing(doc, false);
    assert_eq!(source(1).map(|record| record.answer), Some(Answer::KeepHere));
    let note = storage.view().note;
    assert!(!note.as_deref().is_some_and(|note| note.contains("Not saved")), "saved now: {note:?}");
    assert_eq!(source(2), Some(theirs));
    drop(ara);
    for each in [link, other] {
        entry::link_free(each);
    }
    entry::close(doc);
}
