//! The timeline: the null with untouched tools, equal latency, coverage gaps, jumps and loops,
//! a changed input, and NaN in the input.
mod common;
use common::*;
use olm_api::Module;
use stem_master::*;

/// Every tool off, every level at 0 dB: the output is the input, with the stems really in the signal path.
#[test]
fn untouched_setting_nulls_with_the_input() {
    let (mut m, l, r) = ready(24, 1);
    assert_eq!(m.latency(), 0);
    let (out_l, out_r) = play(&mut m, &l, &r, 0);
    assert_eq!(view(&m)[VIEW_ACTIVE], 1.0, "the stems were in use");
    let different = out_l.iter().zip(&l).chain(out_r.iter().zip(&r)).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
    println!("untouched: {:.1} dB, {different} of {} samples not bit-identical", db(&out_l, &l).max(db(&out_r, &r)), 2 * l.len());
    assert!(db(&out_l, &l) < -120.0 && db(&out_r, &r) < -120.0);
    // While the stems are fully in (after the 5 ms fade-in) the cancellation is exact.
    let steady = 1024;
    assert!(out_l[steady..] == l[steady..] && out_r[steady..] == r[steady..]);
}

/// Tools with different latencies: every path is padded to the longest, `latency()` reports it,
/// and the output is still the input, that much later.
#[test]
fn stem_paths_have_equal_latency() {
    let tools = vec![(VOCALS, DelayTool::boxed(100)), (VOCALS, DelayTool::boxed(23)), (DRUMS, DelayTool::boxed(37)), (BASS, DelayTool::boxed(0)), (BASS, GainTool::boxed(0.5))];
    let (mut m, l, r) = ready_with(StemMaster::with_tools(tools), 24, 2);
    // Tools that are off add no latency; `latency()` follows every switch.
    assert_eq!(m.latency(), 0);
    for (tool, want) in [(2, 37), (0, 100), (3, 100), (1, 123)] {
        switch(&mut m, tool, true);
        assert_eq!(m.latency(), want);
    }
    m.reset();
    let (out_l, out_r) = play(&mut m, &l, &r, 0);
    assert_eq!(view(&m)[VIEW_ACTIVE], 1.0);
    let lat = m.latency();
    let n = l.len() - lat;
    println!("delayed tools: {:.1} dB against the input {lat} samples later", db(&out_l[lat..], &l[..n]).max(db(&out_r[lat..], &r[..n])));
    assert!(out_l[..lat].iter().all(|v| *v == 0.0));
    assert!(db(&out_l[lat..], &l[..n]) < -120.0 && db(&out_r[lat..], &r[..n]) < -120.0);
    // A tool that changes a stem is heard, so the null above is not a bypass.
    switch(&mut m, 4, true);
    m.reset();
    let (out_l, _) = play(&mut m, &l, &r, 0);
    assert!(db(&out_l[lat..], &l[..n]) > -40.0);
}

/// Two captured regions with a hole between them: in the hole the output is the input, bit for
/// bit, and on both sides the stems are in use.
#[test]
fn uncovered_timeline_gives_the_input() {
    let mut m = module(RATE);
    let (l, r) = music(30 * PAGE, 3);
    let (a, hole, b) = (0..10 * PAGE, 10 * PAGE..14 * PAGE, 14 * PAGE..30 * PAGE);
    play(&mut m, &l[a.clone()], &r[a.clone()], a.start as i64);
    play(&mut m, &l[b.clone()], &r[b.clone()], b.start as i64);
    wait_ready(&mut m, RATE, 26);
    level(&mut m, VOCALS, -6.0);
    m.reset();
    let (out_l, out_r) = play(&mut m, &l, &r, 0);
    assert!(out_l[hole.clone()] == l[hole.clone()] && out_r[hole.clone()] == r[hole.clone()]);
    for covered in [a, b] {
        let level = db(&out_l[covered.clone()], &l[covered]);
        assert!(level > -40.0, "stems in use where the timeline is covered: {level:.1} dB");
    }
    // Before position 0 and far past the table nothing is covered either.
    m.reset();
    for start in [-(3 * PAGE as i64), i64::MAX - 100, 1 << 40] {
        let (out_l, _) = play(&mut m, &l[..2 * PAGE], &r[..2 * PAGE], start);
        assert!(out_l[..] == l[..2 * PAGE], "position {start}");
    }
    // A stopped host gets its input back as well.
    m.set_transport(false, 0);
    let (mut x, mut y) = (l[..PAGE].to_vec(), r[..PAGE].to_vec());
    m.process(&mut x, &mut y);
    assert!(x[..] == l[..PAGE] && y[..] == r[..PAGE]);
}

/// The host jumps and loops: every block gets the stems of its own timeline position.
#[test]
fn jumps_and_loops_follow_the_timeline() {
    let (mut m, l, r) = ready(24, 4);
    level(&mut m, DRUMS, 6.0);
    m.reset();
    let (want_l, want_r) = play(&mut m, &l, &r, 0);
    assert!(db(&want_l, &l) > -40.0);
    m.reset();
    // Forward, a jump back, a loop of three blocks played three times, a jump far ahead.
    let mut starts: Vec<usize> = (0..8).map(|k| k * BLOCK).collect();
    starts.extend([2 * BLOCK, 3 * BLOCK]);
    for _ in 0..3 {
        starts.extend([40 * BLOCK + 7, 41 * BLOCK + 7, 42 * BLOCK + 7]);
    }
    starts.extend((150..160).map(|k| k * BLOCK + 300));
    for (k, start) in starts.into_iter().enumerate() {
        let (mut x, mut y) = (l[start..start + BLOCK].to_vec(), r[start..start + BLOCK].to_vec());
        m.set_transport(true, start as i64);
        m.process(&mut x, &mut y);
        // The first blocks hold the 5 ms fade-in of the stems, which the straight pass had at position 0.
        if k >= 2 {
            assert!(x[..] == want_l[start..start + BLOCK] && y[..] == want_r[start..start + BLOCK], "block {k} at {start}");
        }
    }
}

/// The input is no longer what was captured: the stems are dropped there and the output is the
/// new input. They come back where the input is the captured one again.
#[test]
fn changed_input_gives_the_input() {
    let (mut m, l, r) = ready(40, 5);
    level(&mut m, VOCALS, -6.0);
    m.reset();
    let (other_l, other_r) = music(40 * PAGE, 6);
    let changed = 10 * PAGE..20 * PAGE;
    let (mut in_l, mut in_r) = (l.clone(), r.clone());
    in_l[changed.clone()].copy_from_slice(&other_l[changed.clone()]);
    in_r[changed.clone()].copy_from_slice(&other_r[changed.clone()]);
    let (out_l, out_r) = play(&mut m, &in_l, &in_r, 0);
    // 10 ms for the comparison to see it and the stems to fade out.
    let settled = changed.start + (0.010 * RATE) as usize..changed.end;
    assert!(out_l[settled.clone()] == in_l[settled.clone()] && out_r[settled.clone()] == in_r[settled]);
    assert!(db(&out_l[..changed.start], &l[..changed.start]) > -40.0, "stems in use before the change");
    let back = changed.end + (0.5 * RATE) as usize..40 * PAGE;
    assert!(db(&out_l[back.clone()], &l[back]) > -40.0, "stems in use again after the change");
    // A level change of 0.1 dB is a changed input too.
    m.reset();
    let quieter: Vec<f32> = l.iter().map(|v| v * 0.9886).collect();
    let (out_l, _) = play(&mut m, &quieter, &r, 0);
    let settled = (0.010 * RATE) as usize..10 * PAGE;
    assert!(out_l[settled.clone()] == quieter[settled]);
}

/// NaN and infinity in the input pass through while they last and leave nothing behind.
#[test]
fn nan_in_the_input_does_not_stay() {
    let (mut m, l, r) = ready_with(StemMaster::with_tools(vec![(DRUMS, DelayTool::boxed(64))]), 24, 7);
    level(&mut m, VOCALS, -6.0);
    switch(&mut m, 0, true);
    m.reset();
    let lat = m.latency();
    let (want_l, want_r) = play(&mut m, &l, &r, 0);
    m.reset();
    let burst = 6 * PAGE..6 * PAGE + 200;
    let (mut in_l, mut in_r) = (l.clone(), r.clone());
    in_l[burst.clone()].fill(f32::NAN);
    in_r[burst.start..burst.start + 50].fill(f32::INFINITY);
    in_r[burst.start + 50..burst.end].fill(f32::NEG_INFINITY);
    let (out_l, out_r) = play(&mut m, &in_l, &in_r, 0);
    let after = burst.end + lat;
    assert!(out_l[after..].iter().chain(&out_r[after..]).all(|v| v.is_finite()));
    assert!(out_l[..burst.start] == want_l[..burst.start]);
    // The page with the burst is no longer the captured input, so the worker takes its stems back,
    // during this pass or after it. From the next page on the output is the processed one again.
    let next = 7 * PAGE + lat;
    assert!(out_l[next..] == want_l[next..] && out_r[next..] == want_r[next..]);
    // The page with the burst is no longer captured; a clean pass captures it again.
    let mut drain = || {
        m.set_transport(false, 0);
        m.process(&mut [0.0; 16], &mut [0.0; 16]);
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    (0..10).for_each(|_| drain());
    assert!((view(&m)[VIEW_CAPTURED_S] - (23 * PAGE) as f32 / RATE).abs() < 1e-3);
    play(&mut m, &l, &r, 0);
    wait_ready(&mut m, RATE, 24);
}

/// The song handed over whole (as an ARA host does): no capture pass, the same store, the same
/// safety when the input is something else.
#[test]
fn a_supplied_song_needs_no_capture_pass() {
    let mut m = StemMaster::default();
    let (l, r) = music(30 * PAGE, 8);
    let region = 6 * PAGE..30 * PAGE;
    assert!(!m.supply(0, &l, &r), "not prepared yet");
    m.set_model(&model());
    m.prepare(RATE, BLOCK);
    assert!(m.supply(region.start as u64, &l[region.clone()], &r[region.clone()]));
    wait_ready(&mut m, RATE, 24);
    m.reset();
    let (out_l, out_r) = play(&mut m, &l, &r, 0);
    assert_eq!(view(&m)[VIEW_ACTIVE], 1.0);
    assert!(db(&out_l, &l) < -120.0 && db(&out_r, &r) < -120.0);
    level(&mut m, VOCALS, -6.0);
    m.reset();
    let (out_l, _) = play(&mut m, &l, &r, 0);
    assert!(out_l[..region.start] == l[..region.start], "before the region nothing is covered");
    assert!(db(&out_l[region.clone()], &l[region.clone()]) > -40.0, "stems in use in the region");
    // The module's input is not the supplied audio (another module in front, a moved region):
    // the output is the input.
    m.reset();
    let (other_l, other_r) = music(30 * PAGE, 9);
    let (out_l, out_r) = play(&mut m, &other_l, &other_r, 0);
    let settled = region.start + (0.010 * RATE) as usize;
    assert!(out_l[settled..] == other_l[settled..] && out_r[settled..] == other_r[settled..]);
}

/// Level, mute and solo act on the stems. Solo also silences the residual, so soloing each stem
/// in turn gives four signals that add up to the input, and nothing where the timeline is empty.
#[test]
fn level_mute_and_solo() {
    let (mut m, l, r) = ready(24, 10);
    let render = |m: &mut StemMaster, set: &[(usize, f32)]| {
        for stem in 0..STEMS {
            for which in [P_LEVEL, P_SOLO, P_MUTE] {
                m.set_param(stem_param(stem, which), 0.0);
            }
        }
        set.iter().for_each(|&(index, value)| m.set_param(index, value));
        m.reset();
        play(m, &l, &r, 0).0
    };
    // The 5 ms in which the stems fade in are left out.
    let from = 1024;
    let solos: Vec<Vec<f32>> = (0..STEMS).map(|stem| render(&mut m, &[(stem_param(stem, P_SOLO), 1.0)])).collect();
    let sum: Vec<f32> = (0..l.len()).map(|i| solos.iter().map(|s| s[i]).sum()).collect();
    println!("the four solos add up to the input within {:.1} dB", db(&sum[from..], &l[from..]));
    assert!(db(&sum[from..], &l[from..]) < -120.0);
    assert!(solos.iter().all(|s| db(&s[from..], &l[from..]) > -40.0), "every stem carries signal");
    // Two solos together are the sum of the two.
    let both = render(&mut m, &[(stem_param(VOCALS, P_SOLO), 1.0), (stem_param(BASS, P_SOLO), 1.0)]);
    let want: Vec<f32> = solos[VOCALS].iter().zip(&solos[BASS]).map(|(a, b)| a + b).collect();
    assert!(db(&both[from..], &want[from..]) < -120.0);
    // Mute takes the stem out of the master: the input minus the solo.
    let muted = render(&mut m, &[(stem_param(DRUMS, P_MUTE), 1.0)]);
    let want: Vec<f32> = l.iter().zip(&solos[DRUMS]).map(|(x, s)| x - s).collect();
    assert!(db(&muted[from..], &want[from..]) < -120.0);
    // A muted stem stays silent when it is soloed too.
    let silent = render(&mut m, &[(stem_param(DRUMS, P_MUTE), 1.0), (stem_param(DRUMS, P_SOLO), 1.0)]);
    assert!(silent[from..].iter().all(|v| v.abs() < 1e-6));
    // Level: +6 dB on a stem adds the stem once more (10^(6/20) - 1 = 0.995).
    let louder = render(&mut m, &[(stem_param(OTHER, P_LEVEL), 6.0)]);
    let want: Vec<f32> = l.iter().zip(&solos[OTHER]).map(|(x, s)| x + (10f32.powf(0.3) - 1.0) * s).collect();
    assert!(db(&louder[from..], &want[from..]) < -100.0);
    // Where the timeline has no stems a solo is silence, and a mute changes nothing.
    m.set_param(stem_param(VOCALS, P_SOLO), 1.0);
    m.reset();
    let (out, _) = play(&mut m, &l[..4 * PAGE], &r[..4 * PAGE], 100 * PAGE as i64);
    assert!(out.iter().all(|v| *v == 0.0));
    m.set_param(stem_param(VOCALS, P_SOLO), 0.0);
    m.set_param(stem_param(VOCALS, P_MUTE), 1.0);
    m.reset();
    let (out, _) = play(&mut m, &l[..4 * PAGE], &r[..4 * PAGE], 100 * PAGE as i64);
    assert!(out[..] == l[..4 * PAGE]);
}

/// The real tools switched on: the stems are processed, the residual is still added back and is
/// as late as the longest chain, so where the timeline has no stems the output is the input,
/// `latency()` samples later.
#[test]
fn the_fixed_tools_keep_the_residual_aligned() {
    let (mut m, l, r) = ready(24, 11);
    let tools = [0, 1, 2, 3];
    tools.iter().for_each(|&tool| switch(&mut m, tool, true));
    let lat = m.latency();
    assert!(lat > 0, "the tools have look-ahead");
    m.reset();
    let (out_l, out_r) = play(&mut m, &l, &r, 0);
    assert!(out_l.iter().chain(&out_r).all(|v| v.is_finite()));
    let n = l.len() - lat;
    println!("fixed tools on: latency {lat}, output {:.1} dB from the delayed input", db(&out_l[lat..], &l[..n]));
    assert!(db(&out_l[lat..], &l[..n]) > -60.0, "the tools change the stems");
    // An empty stretch of timeline: stems are zero, the tools run on silence.
    m.reset();
    let (out_l, out_r) = play(&mut m, &l, &r, 200 * PAGE as i64);
    assert!(out_l[lat..] == l[..n] && out_r[lat..] == r[..n]);
    assert!(out_l[..lat].iter().all(|v| *v == 0.0));
    // All off again: no latency, and the exact null is back.
    tools.iter().for_each(|&tool| switch(&mut m, tool, false));
    assert_eq!(m.latency(), 0);
    m.reset();
    let (out_l, out_r) = play(&mut m, &l, &r, 0);
    assert!(out_l[1024..] == l[1024..] && out_r[1024..] == r[1024..]);
}

/// Every section of a multiband off, and its limiter: what is left is its crossover.
fn sections_off(m: &mut StemMaster, prefix: &str) {
    for index in 0..m.params().len() {
        let d = m.params()[index];
        if d.id.starts_with(prefix) && d.id.ends_with("On") && d.id != format!("{prefix}On") {
            m.set_param(index, 0.0);
        }
    }
}

/// The multiband on a stem with all its sections off: with the linear-phase crossover the stem
/// comes back as it went in, so the output is the input, `latency()` later. The same multiband
/// with its Linkwitz-Riley crossover turns the stem's phase, and the sum no longer cancels.
#[test]
fn the_multiband_on_a_stem_nulls_with_its_sections_off() {
    let null = |mut m: StemMaster, tool: usize, prefix: &str| {
        sections_off(&mut m, prefix);
        let (mut m, l, r) = ready_with(m, 40, 12);
        switch(&mut m, tool, true);
        m.reset();
        let lat = m.latency();
        let (out_l, out_r) = play(&mut m, &l, &r, 0);
        assert_eq!(view(&m)[VIEW_ACTIVE], 1.0);
        let n = l.len() - lat;
        (lat, db(&out_l[lat..], &l[..n]).max(db(&out_r[lat..], &r[..n])))
    };
    let (lat, linear) = null(StemMaster::default(), 4, "mband");
    let (lat_lr, minimum) = null(StemMaster::with_tools(vec![(DRUMS, Box::new(multiband::Multiband::default()))]), 0, "tool0");
    println!("multiband on the drums, sections off: linear phase {linear:.1} dB (latency {lat}), Linkwitz-Riley {minimum:.1} dB (latency {lat_lr})");
    assert!(linear < -120.0, "{linear:.1} dB");
    assert!(minimum > -40.0, "the minimum-phase crossover cannot null: {minimum:.1} dB");
}

/// The multiband moves from the drums to the vocals while the host plays: the two stems are
/// heard unprocessed, in step, while it moves and runs in, and fade back into their chains. With
/// its sections off the output is the delayed input all the way through, so there is no click
/// and nothing is out of line; a hard move would repeat or drop a latency's worth of a stem.
#[test]
fn the_multiband_moves_between_stems_without_a_click() {
    let mut m = StemMaster::default();
    sections_off(&mut m, "mband");
    let (mut m, l, r) = ready_with(m, 60, 13);
    switch(&mut m, 4, true);
    let stem = m.tool_stem(4).unwrap();
    m.reset();
    let lat = m.latency();
    let (mut out_l, mut out_r) = (l.clone(), r.clone());
    let mut active = Vec::new();
    for (k, (x, y)) in out_l.chunks_mut(BLOCK).zip(out_r.chunks_mut(BLOCK)).enumerate() {
        // Moved twice in a row, then back: only the last request counts.
        match k {
            100 => m.set_param(stem, BASS as f32),
            101 => m.set_param(stem, VOCALS as f32),
            300 => m.set_param(stem, DRUMS as f32),
            _ => {}
        }
        m.set_transport(true, (k * BLOCK) as i64);
        m.process(x, y);
        active.push(view(&m)[VIEW_ACTIVE]);
    }
    assert_eq!(m.latency(), lat, "the same latency on either stem");
    let n = l.len() - lat;
    let level = db(&out_l[lat..], &l[..n]).max(db(&out_r[lat..], &r[..n]));
    println!("moved twice while playing: output against the delayed input {level:.1} dB");
    assert!(level < -120.0);
    // The stems it touches were out of their chains from the block of the write, each time,
    // until the multiband had run in on its new stem: its latency (3009 samples), 50 ms and a
    // block, twelve blocks in all. The first move, redirected after a block, started again.
    let back = |from: usize| from + active[from..].iter().position(|a| *a == 1.0).unwrap();
    println!("  the stems it touches are unprocessed from block 100 to block {} and from block 300 to block {}", back(100), back(300));
    assert!(active[99] == 1.0 && active[100..114].iter().all(|a| *a == 0.0) && back(100) <= 116, "{:?}", &active[95..125]);
    assert!(active[299] == 1.0 && active[300..313].iter().all(|a| *a == 0.0) && back(300) <= 315 && *active.last().unwrap() == 1.0, "{:?}", &active[298..320]);
    // And the multiband does work on the stem it is on: a band gain on it is heard only there.
    let gain = m.params().iter().position(|d| d.id == "mbandB1Gain").unwrap();
    m.set_param(gain, -12.0);
    let solo = |m: &mut StemMaster, on: usize| {
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(s == on))));
        m.reset();
        play(m, &l, &r, 0).0
    };
    let (drums, vocals) = (solo(&mut m, DRUMS), solo(&mut m, VOCALS));
    m.set_param(gain, 0.0);
    let (drums_flat, vocals_flat) = (solo(&mut m, DRUMS), solo(&mut m, VOCALS));
    let from = 4 * lat;
    assert!(db(&drums[from..], &drums_flat[from..]) > -40.0, "the multiband is on the drums again");
    assert!(db(&vocals[from..], &vocals_flat[from..]) < -120.0, "and not on the vocals");
}

/// Punch & Energy and the clipper belong to the drums. Driven hard they change the drum stem and
/// no other: the vocals, the bass and the rest come out as they went in. Switched on and left
/// alone each is a delay and nothing else, the clipper with any number of bands, because it
/// splits them with the linear-phase crossover and starts with its output ceiling off.
#[test]
fn punch_and_the_clipper_work_on_the_drums_only() {
    let (mut m, l, r) = ready(60, 14);
    let (punch, clip) = (5, 6);
    let set = |m: &mut StemMaster, id: &str, value: f32| {
        let index = m.params().iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
        m.set_param(index, value);
    };
    let solo = |m: &mut StemMaster, on: Option<usize>| {
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(Some(s) == on))));
        m.reset();
        play(m, &l, &r, 0).0
    };
    let plain: Vec<Vec<f32>> = (0..STEMS).map(|stem| solo(&mut m, Some(stem))).collect();
    let (mut shaper, mut clipper) = (shaper::Shaper::default(), clip_bands::ClipBands::default());
    clipper.set_linear_phase(true);
    shaper.prepare(RATE, BLOCK);
    clipper.prepare(RATE, BLOCK);

    // On and untouched, one tool at a time: the output is the input, the tool's latency later, so
    // the other stems and the residual are as late as the tool. The clipper tells its latency
    // once a switch is through, so each case is played once to settle and then measured.
    let from = 16 * 1024;
    let untouched = |m: &mut StemMaster, name: &str, tools: [bool; 2], bands: usize, ceiling: f32| {
        switch(m, punch, tools[0]);
        switch(m, clip, tools[1]);
        set(m, "drumClipBandCount", (bands - 1) as f32);
        set(m, "drumClipOutCeilingOn", ceiling);
        solo(m, None);
        let (out, lat) = (solo(m, None), m.latency());
        let level = db(&out[from..], &l[from - lat..l.len() - lat]);
        println!("{name}, untouched: latency {lat}, {level:.1} dB from the delayed input");
        (level, lat)
    };
    assert!(untouched(&mut m, "Punch & Energy alone", [true, false], 4, 0.0).0 < -120.0);
    for bands in 1..=6 {
        let (level, lat) = untouched(&mut m, &format!("the clipper alone, {bands} band(s)"), [false, true], bands, 0.0);
        assert!(level < -120.0, "{bands} bands: {level:.1} dB");
        assert_eq!(lat, clipper.latency(), "the clippers' latency and the crossover's");
    }
    untouched(&mut m, "the clipper alone, 1 band, output ceiling on", [false, true], 1, 1.0);
    let (level, lat) = untouched(&mut m, "both, as they come", [true, true], 4, 0.0);
    assert!(level < -120.0);
    assert_eq!(lat, shaper.latency() + clipper.latency());
    assert!(shaper.latency() > 0 && clipper.latency() > 2000);

    // A new band count or slope on the clipper while the host plays: the output stays the delayed
    // input all the way through, so nothing clicks and nothing moves in time.
    m.reset();
    let (mut out_l, mut out_r) = (l.clone(), r.clone());
    for (k, (x, y)) in out_l.chunks_mut(BLOCK).zip(out_r.chunks_mut(BLOCK)).enumerate() {
        match k {
            100 => set(&mut m, "drumClipBandCount", 1.0),
            200 => set(&mut m, "drumClipXoverSlope", 2.0),
            201 => set(&mut m, "drumClipBandCount", 5.0),
            330 => set(&mut m, "drumClipXoverSlope", 1.0),
            400 => set(&mut m, "drumClipBandCount", 3.0),
            _ => {}
        }
        m.set_transport(true, (k * BLOCK) as i64);
        m.process(x, y);
        assert_eq!(m.latency(), lat, "block {k}");
    }
    let level = db(&out_l[from..], &l[from - lat..l.len() - lat]).max(db(&out_r[from..], &r[from - lat..r.len() - lat]));
    let step = (from..out_l.len()).map(|i| (out_l[i] - l[i - lat]).abs()).fold(0.0f32, f32::max);
    println!("clipper band count and slope changed five times while playing: {level:.1} dB from the delayed input, largest error of a sample {step:.1e}");
    assert!(level < -120.0 && step < 1e-5, "{level:.1} dB, {step:e}");

    // Driven hard.
    set(&mut m, "drumPunchCurve", 3.0);
    set(&mut m, "drumPunchDrive", 12.0);
    set(&mut m, "drumClipAllDrive", 24.0);
    for stem in 0..STEMS {
        let driven = solo(&mut m, Some(stem));
        assert_eq!(m.latency(), lat);
        let change = db(&driven[from..], &plain[stem][from - lat..l.len() - lat]);
        println!("{}, tools driven: {change:.1} dB from the stem without the tools", STEM_NAMES[stem]);
        assert!(driven.iter().all(|v| v.is_finite()));
        if stem == DRUMS {
            assert!(change > -30.0, "the drums are clipped: {change:.1} dB");
        } else {
            assert!(change < -120.0, "{} went through a drum tool: {change:.1} dB", STEM_NAMES[stem]);
        }
    }

    // Off again: no latency, and the exact null is back.
    switch(&mut m, punch, false);
    switch(&mut m, clip, false);
    assert_eq!(m.latency(), 0);
    let out = solo(&mut m, None);
    assert!(out[1024..] == l[1024..]);
}

/// An Overtone Generator each for bass, drums and vocals. Each works on its own stem only, starts
/// gentle and is one sample late. On the drums it runs before Punch & Energy and the clipper.
#[test]
fn the_overtone_generators_are_gentle_and_stay_on_their_stems() {
    let (mut m, l, r) = ready(40, 15);
    let tools = [(7, BASS, "bassOver"), (8, DRUMS, "drumOver"), (9, VOCALS, "voxOver")];
    let set = |m: &mut StemMaster, id: &str, value: f32| {
        let index = m.params().iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
        m.set_param(index, value);
    };
    let solo = |m: &mut StemMaster, on: Option<usize>| {
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(Some(s) == on))));
        m.reset();
        play(m, &l, &r, 0).0
    };
    let plain: Vec<Vec<f32>> = (0..STEMS).map(|stem| solo(&mut m, Some(stem))).collect();
    let from = 8 * 1024;

    // All three on, as they come: one sample of latency (their anti-aliasing needs no oversampling),
    // and what they add is small.
    tools.iter().for_each(|(tool, ..)| switch(&mut m, *tool, true));
    let lat = m.latency();
    assert_eq!(lat, 1);
    let out = solo(&mut m, None);
    let gentle = db(&out[from..], &l[from - lat..l.len() - lat]);
    println!("three Overtone Generators on, as they come: latency {lat}, {gentle:.1} dB from the delayed input");
    assert!(gentle < -40.0 && gentle > -120.0, "{gentle:.1} dB");
    for (stem, name) in STEM_NAMES.iter().enumerate() {
        let with = solo(&mut m, Some(stem));
        println!("  {name}: {:.1} dB from the stem without it", db(&with[from..], &plain[stem][from - lat..l.len() - lat]));
    }

    // One at a time, driven: its own stem changes and no other.
    for (tool, own, id) in tools {
        tools.iter().for_each(|(other, ..)| switch(&mut m, *other, other == &tool));
        set(&mut m, &format!("{id}Drive"), 18.0);
        for stem in 0..STEMS {
            let driven = solo(&mut m, Some(stem));
            let change = db(&driven[from..], &plain[stem][from - 1..l.len() - 1]);
            assert!(driven.iter().all(|v| v.is_finite()));
            if stem == own {
                println!("  {id} with 18 dB of drive: {change:.1} dB from the stem without it");
            }
            assert!(if stem == own { change > -90.0 } else { change < -120.0 }, "{id} driven, {}: {change:.1} dB", STEM_NAMES[stem]);
        }
        set(&mut m, &format!("{id}Drive"), 0.0);
    }

    // The order each chain runs in, whatever the order of the parameters: the corrective tools
    // (Suppressor, DynEQ, PrecisionEQ, where their stem choice has them), dynamics, overtones,
    // Punch & Energy, and the clipper last, so that it has the last word on the drum stem's peaks.
    let names = |m: &StemMaster, stem: usize| -> Vec<&str> { m.chain(stem).into_iter().map(|tool| m.params()[m.tool_on(tool).unwrap()].id.trim_end_matches("On")).collect() };
    assert_eq!(names(&m, DRUMS), ["drumSone", "drumRestore", "mband", "drumOver", "drumPunch", "drumClip"]);
    assert_eq!(names(&m, VOCALS), ["supp", "peq", "voxComp", "voxSone", "voxOver"]);
    assert_eq!((names(&m, BASS), names(&m, OTHER).len()), (vec!["deq", "bassOver"], 0));
}

/// Checks a run in which the latency moved: every sample is the input, later by the latency the
/// module reported for its block, or, within one block of a change of that latency, lies between
/// the input at the latency before and at the latency after. So the reported latency moves in
/// the block in which the audio does. Returns how many samples were such a mixture and the
/// largest error of the others.
fn null_through_latency_changes(out: &[f32], input: &[f32], latencies: &[usize]) -> (usize, f32) {
    let delayed = |late: usize, i: usize| if i >= late { input[i - late] } else { 0.0 };
    let (mut worst, mut mixed, mut before, mut since) = (0.0f32, 0, 0, usize::MAX);
    for (k, block) in out.chunks(BLOCK).enumerate() {
        if k > 0 && latencies[k] != latencies[k - 1] {
            (before, since) = (latencies[k - 1], 0);
        }
        for (j, out) in block.iter().enumerate() {
            let i = k * BLOCK + j;
            let (a, b) = (delayed(before, i), delayed(latencies[k], i));
            let crossing = since < BLOCK;
            let off = if crossing && *out >= a.min(b) - 1e-6 && *out <= a.max(b) + 1e-6 { 0.0 } else { (out - b).abs() };
            mixed += usize::from(crossing && (out - b).abs() > 1e-6);
            assert!(off <= 1e-5, "sample {i} (block {k}): {out}, the input at latency {} is {b}, at {before} {a}", latencies[k]);
            worst = worst.max(off);
            since = since.saturating_add(1);
        }
    }
    (mixed, worst)
}

/// A tool comes into its chain, and leaves it, while the host plays. The module's latency moves
/// in the block in which the switch is written, once, and nothing steps: every path crosses over
/// from its old delay to its new one in 5 ms, and the stem the tool is on is heard unprocessed
/// and in step while its chain changes. So with tools that only delay, the output is the input
/// at the old latency, then for 5 ms a mixture of the input at the old and at the new latency,
/// then the input at the new one.
#[test]
fn a_tool_comes_and_goes_without_a_step() {
    let tools = vec![(VOCALS, DelayTool::boxed(700)), (DRUMS, DelayTool::boxed(300)), (DRUMS, DelayTool::boxed(1000))];
    let (mut m, l, r) = ready_with(StemMaster::with_tools(tools), 80, 17);
    let (mut out_l, mut out_r) = (l.clone(), r.clone());
    let (mut latencies, mut active) = (Vec::new(), Vec::new());
    // On: drums 300 (latency 300), vocals 700 (700), drums 1000 (1300). Off: vocals (1300 still),
    // drums 1000 (300), drums 300 (0). Each while the one before is long through.
    let script = [(60, 1, 1.0), (140, 0, 1.0), (220, 2, 1.0), (300, 0, 0.0), (380, 2, 0.0), (460, 1, 0.0)];
    for (k, (x, y)) in out_l.chunks_mut(BLOCK).zip(out_r.chunks_mut(BLOCK)).enumerate() {
        if let Some((_, tool, on)) = script.iter().find(|(block, ..)| *block == k) {
            m.set_param(m.tool_on(*tool).unwrap(), *on);
        }
        m.set_transport(true, (k * BLOCK) as i64);
        m.process(x, y);
        latencies.push(m.latency());
        active.push(view(&m)[VIEW_ACTIVE]);
    }
    assert_eq!(view(&m)[VIEW_ACTIVE], 1.0);
    // The latency moved once per switch, to the longest chain of the tools that are on, and in
    // the block in which the switch was written.
    let mut steps = latencies.clone();
    steps.dedup();
    assert_eq!(steps, [0, 300, 700, 1300, 300, 0], "the vocals' tool leaving changes nothing: the drums are longer");
    let told: Vec<usize> = script.iter().map(|(block, ..)| latencies[*block]).collect();
    assert_eq!(told, [300, 700, 1300, 1300, 300, 0], "each in the block of its write");
    // The stem of the tool was out of its chain from that block on, and back once the chain had
    // run in: the latency, 50 ms and a block.
    for (block, ..) in script {
        let back = block + active[block..].iter().position(|a| *a == 1.0).unwrap();
        assert!(active[block - 1] == 1.0 && active[block] == 0.0 && back - block <= 10, "switch at block {block}: back at block {back}");
    }
    let (mixed, worst) = null_through_latency_changes(&out_l, &l, &latencies);
    println!("six tools switched while playing, five changes of latency: {mixed} samples are a mixture of two latencies ({:.1} ms a change), all others the delayed input; largest error {worst:.1e}", mixed as f32 / 5.0 / RATE * 1000.0);
    assert!(worst <= 1e-6 && mixed > 0 && mixed <= 5 * 256, "{mixed} mixed samples");
}

/// A tool changes its own latency while it runs, the two ways the real tools do it: telling the
/// new latency at the write, before its audio has it, or telling it at its own switch, inside
/// `process`. Either way its stem is heard unprocessed and in step while the tool is busy with
/// itself, and when the stem is back in its chain the two tools after it, one keyed by the drum
/// stem and one by the plugin's sidechain, get their keys at the sample the stem has there.
#[test]
fn a_tool_that_changes_its_latency_is_not_heard_meanwhile() {
    for early in [true, false] {
        let tools: Vec<(usize, Box<dyn Module>)> = vec![(BASS, Shifter::boxed(early, 180)), (BASS, Box::new(Ducker(10.0))), (BASS, Box::new(Ducker(10.0)))];
        let mut m = start(StemMaster::with_tools(tools), RATE);
        // Music with a kick every 3000 samples, and a sidechain with a burst every 4100.
        let (mut l, mut r) = music(100 * PAGE, 27);
        let mut side = vec![0.0f32; l.len()];
        for at in (2000..l.len() - 100).step_by(3000) {
            for j in 0..60 {
                let kick = 0.9 * (std::f32::consts::TAU * j as f32 / 60.0).sin();
                (l[at + j], r[at + j]) = (l[at + j] + kick, r[at + j] + kick);
            }
        }
        (1000..side.len() - 100).step_by(4100).for_each(|at| side[at..at + 90].fill(1.0));
        play(&mut m, &l, &r, 0);
        wait_ready(&mut m, RATE, 100);
        let solo = |m: &mut StemMaster, stem: usize| {
            (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(s == stem))));
            m.reset();
            play(m, &l, &r, 0)
        };
        let (drums, bass) = (solo(&mut m, DRUMS), solo(&mut m, BASS));
        let threshold = 0.6 * drums.0.iter().chain(&drums.1).fold(0.0f32, |a, v| a.max(v.abs()));
        (0..3).for_each(|tool| switch(&mut m, tool, true));
        let id = |m: &StemMaster, id: &str| m.params().iter().position(|d| d.id == id).unwrap();
        m.set_param(id(&m, "tool0Delay"), 180.0);
        m.set_param(id(&m, "tool1Threshold"), threshold);
        m.set_param(m.tool_key(1).unwrap(), 2.0);
        m.set_param(id(&m, "tool2Threshold"), 0.5);
        m.set_param(m.tool_key(2).unwrap(), 0.0);
        m.reset();
        // The delay moves up, down, and up again while the stem is still out.
        let script = [(60, 1000.0), (220, 60.0), (380, 2000.0), (384, 700.0)];
        let (mut out_l, mut out_r) = (l.clone(), r.clone());
        let (mut latencies, mut active) = (Vec::new(), Vec::new());
        for (k, (x, y)) in out_l.chunks_mut(BLOCK).zip(out_r.chunks_mut(BLOCK)).enumerate() {
            if let Some((_, delay)) = script.iter().find(|(block, _)| *block == k) {
                m.set_param(id(&m, "tool0Delay"), *delay);
            }
            let at = k * BLOCK;
            m.set_transport(true, at as i64);
            m.process_keyed(x, y, &side[at..at + x.len()], &side[at..at + x.len()]);
            latencies.push(m.latency());
            active.push(view(&m)[VIEW_ACTIVE]);
        }
        // What the stem is at a sample of the output, through its tools and without them.
        let pair = |late: usize, i: usize| -> ([f32; 2], [f32; 2]) {
            let Some(at) = i.checked_sub(late) else { return ([0.0; 2], [0.0; 2]) };
            let kick = drums.0[at].abs().max(drums.1[at].abs()) > threshold;
            let gain = if kick { 0.5 } else { 1.0 } * if side[at] > 0.5 { 0.5 } else { 1.0 };
            ([bass.0[at] * gain, bass.1[at] * gain], [bass.0[at], bass.1[at]])
        };
        let (mut ducked, mut unprocessed, mut worst) = (0, 0, 0.0f32);
        for (k, (x, y)) in out_l.chunks(BLOCK).zip(out_r.chunks(BLOCK)).enumerate().skip(8) {
            // Within three blocks of a write the tool fades out and every path crosses over from
            // the latency before the write to the new one.
            let busy = script.iter().rev().find(|(block, _)| (*block..*block + 3).contains(&k)).map(|(block, _)| latencies[block - 1]);
            let steady = active[k] == 1.0 && active[k - 1] == 1.0;
            for j in 0..x.len() {
                let i = k * BLOCK + j;
                let (through, plain) = pair(latencies[k], i);
                let (before, before_plain) = pair(busy.unwrap_or(latencies[k]), i);
                for (c, out) in [x[j], y[j]].into_iter().enumerate() {
                    let allowed: &[f32] = match (busy.is_some(), steady) {
                        (true, _) => &[0.0, through[c], plain[c], before[c], before_plain[c]],
                        (false, true) => &[through[c]],
                        (false, false) => &[through[c], plain[c]],
                    };
                    let (low, high) = allowed.iter().fold((f32::MAX, f32::MIN), |(low, high), v| (low.min(*v), high.max(*v)));
                    let off = (low - out).max(out - high).max(0.0);
                    assert!(off <= 1e-6, "early {early}, sample {i} (block {k}, active {}): {out} is not within {allowed:?}", active[k]);
                    worst = worst.max(off);
                }
                ducked += usize::from(busy.is_none() && steady && through[0] != plain[0]);
                unprocessed += usize::from(busy.is_none() && active[k] == 0.0);
            }
        }
        // When the latency was told: at the write, or at the tool's own switch a block later.
        let told: Vec<(usize, usize)> = latencies.windows(2).enumerate().filter(|(_, pair)| pair[0] != pair[1]).map(|(k, pair)| (k + 1, pair[1])).collect();
        let back: Vec<usize> = active.windows(2).enumerate().filter(|(_, pair)| pair[0] < 1.0 && pair[1] == 1.0).map(|(k, _)| k + 1).collect();
        println!("a delay that tells its latency {}: told (block, latency) {told:?}; back in its chain at blocks {back:?}; {unprocessed} samples unprocessed and in step, {ducked} ducked at the right sample, largest error {worst:.1e}", if early { "at the write" } else { "at its own switch" });
        let late = usize::from(!early);
        assert_eq!(told, [(60 + late, 1000), (220 + late, 60), (380 + late, 2000), (384 + late, 700)]);
        assert!(back.len() == 3 && ducked > 1000 && unprocessed > 5000 && *active.last().unwrap() == 1.0);
    }
}

/// The same with the tools themselves, each left so that it does nothing to its stem, and the
/// setting of each that moves its latency written while the host plays: the PrecisionEQ's
/// quality and the DynEQ's look-ahead (told at the write, the audio follows after the tool's own
/// fade and, for the PrecisionEQ, its wait for a filter), the clipper's oversampling and the
/// multiband's look-ahead and Zero Latency (told at the tool's own switch). Outside the moment
/// in which the tool fades and every path crosses over, the output is the input, later by the
/// latency told for the block, all the way: nothing is missing while the tool is busy with
/// itself. Inside it, what is off is never more than the one stem.
#[test]
fn the_tools_change_their_own_latency_without_a_hole() {
    let (mut m, l, r) = ready(125, 28);
    m.set_offline(false);
    let id = |m: &StemMaster, id: &str| m.params().iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
    // A tool on its stem, what else is set, the setting that is written, how near the tool comes
    // to its input when it is left alone (the clipper's filters at 8x are 5e-3 off), the block
    // size, and the time a block is given (the PrecisionEQ's filter is designed on a thread: a
    // host gives it 11 ms a block).
    struct Case {
        name: &'static str,
        tool: usize,
        stem: usize,
        settings: &'static [(&'static str, f32)],
        moving: &'static str,
        tolerance: f32,
        block: usize,
        pause: u64,
    }
    let case = |name, tool, stem, moving, tolerance| Case { name, tool, stem, settings: &[], moving, tolerance, block: BLOCK, pause: 0 };
    let cases = [
        Case { pause: 2, ..case("PrecisionEQ, Linear Phase Quality", 12, VOCALS, "peqLinearPhaseQuality", 1e-6) },
        case("DynEQ, Global Lookahead", 11, BASS, "deqLookaheadOn", 1e-6),
        case("Clipper, Oversampling", 6, DRUMS, "drumClipOversampling", 1e-2),
        Case { block: 64, ..case("Clipper, Oversampling, in blocks of 64", 6, DRUMS, "drumClipOversampling", 1e-2) },
        Case { settings: &[("mbandB1CompOn", 1.0), ("mbandB1CompThreshold", 0.0)], ..case("Multiband, a compressor's Look-Ahead", 4, DRUMS, "mbandB1CompLookahead", 1e-6) },
        case("Multiband, Zero Latency", 4, DRUMS, "mbandZeroLatency", 1e-6),
    ];
    sections_off(&mut m, "mband");
    for Case { name, tool, stem, settings, moving, tolerance, block, pause } in cases {
        // How large the stem is: what can be off while its tool fades.
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(s == stem))));
        m.reset();
        let alone = play(&mut m, &l, &r, 0);
        let peak = alone.0.iter().chain(&alone.1).fold(0.0f32, |a, v| a.max(v.abs()));
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), 0.0));
        settings.iter().for_each(|(pid, value)| m.set_param(id(&m, pid), *value));
        switch(&mut m, tool, true);
        let (index, d) = (id(&m, moving), m.params()[id(&m, moving)]);
        m.set_param(index, d.default);
        m.reset();
        // Written at these samples, to its highest, its lowest and back.
        let script = [(40 * BLOCK, d.max), (360 * BLOCK, d.min), (680 * BLOCK, d.default)];
        let (mut out_l, mut out_r) = (l.clone(), r.clone());
        let (mut latencies, mut active) = (Vec::new(), Vec::new());
        for (k, (x, y)) in out_l.chunks_mut(block).zip(out_r.chunks_mut(block)).enumerate() {
            if let Some((_, value)) = script.iter().find(|(at, _)| *at == k * block) {
                m.set_param(index, *value);
            }
            m.set_transport(true, (k * block) as i64);
            m.process(x, y);
            latencies.push(m.latency());
            active.push(view(&m)[VIEW_ACTIVE]);
            std::thread::sleep(std::time::Duration::from_millis(pause));
        }
        let moves: Vec<usize> = (1..latencies.len()).filter(|k| latencies[*k] != latencies[*k - 1]).collect();
        // From a write until two blocks (20 ms with small blocks) after the latency has moved
        // for it, the tool fades and every path crosses over from the latency before the write.
        let after = (2 * block).max((0.020 * RATE) as usize);
        let windows: Vec<(usize, usize, usize)> = script.iter().map(|(at, _)| {
            let last = moves.iter().copied().filter(|k| (*at..*at + 40 * BLOCK).contains(&(k * block))).max().map_or(*at, |k| k * block);
            (*at, last + after, latencies[at / block - 1])
        }).collect();
        let (mut worst, mut worst_busy) = (0.0f32, 0.0f32);
        for i in 8 * BLOCK..latencies.len() * block {
            let k = i / block;
            let busy = windows.iter().find(|(from, to, _)| (*from..*to).contains(&i)).map(|(.., before)| *before);
            for (out, input) in [(&out_l, &l), (&out_r, &r)] {
                let delayed = |late: usize| if i >= late { input[i - late] } else { 0.0 };
                let (now, old) = (delayed(latencies[k]), delayed(busy.unwrap_or(latencies[k])));
                let off = (now.min(old) - out[i]).max(out[i] - now.max(old)).max(0.0);
                if busy.is_some() {
                    worst_busy = worst_busy.max(off);
                } else {
                    assert!(off <= tolerance, "{name}: sample {i} (block {k}, latency {}, active {}): {} is not the delayed input {now}", latencies[k], active[k], out[i]);
                    worst = worst.max(off);
                }
            }
        }
        let ms = |samples: usize| samples as f32 / RATE * 1000.0;
        let told: Vec<(f32, usize)> = moves.iter().map(|k| (ms(k * block), latencies[*k])).collect();
        let back: Vec<f32> = active.windows(2).enumerate().skip(8 * BLOCK / block).filter(|(_, pair)| pair[0] < 1.0 && pair[1] == 1.0).map(|(k, _)| ms((k + 1) * block)).collect();
        let busy: Vec<f32> = windows.iter().map(|(from, to, _)| ms(to - from)).collect();
        println!("{name}, written at {:.0?} ms: told (ms, latency) {told:.0?}; its stem back in its chain at {back:.0?} ms; outside {busy:.0?} ms after each write the output is the delayed input (largest error {worst:.1e}), inside off by at most {:.2} of the stem's peak", script.map(|(at, _)| ms(at)), worst_busy / peak);
        assert!(!told.is_empty() && worst_busy <= peak && *active.last().unwrap() == 1.0 && busy.iter().all(|time| *time <= 150.0), "{name}");
        m.set_param(index, d.default);
        switch(&mut m, tool, false);
    }
}

/// The review's own probe: the PrecisionEQ on the vocals with a second, keyed tool behind it (the
/// compressor, following the drum stem), and the EQ's quality changed while the host plays.
/// Before, the EQ told 8192 samples while its audio still had 2048, and the vocals and the key
/// were out of step with everything else. Now: while the EQ changes, the vocals are the
/// unprocessed stem at the new latency, and when they are back in their chain they are what a
/// run with that quality from the start gives.
#[test]
fn a_keyed_tool_behind_the_precision_eq_stays_in_step_through_a_change_of_quality() {
    let (mut m, l, r) = ready(125, 29);
    m.set_offline(false);
    let id = |m: &StemMaster, id: &str| m.params().iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
    (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(s == VOCALS))));
    m.reset();
    let plain = play(&mut m, &l, &r, 0).0;
    switch(&mut m, 12, true);
    switch(&mut m, 0, true);
    for (pid, value) in [("voxCompKeySource", 1.0), ("voxCompExtKey", 2.0), ("voxCompThreshold1", -40.0), ("voxCompRatio1", 8.0)] {
        m.set_param(id(&m, pid), value);
    }
    let quality = id(&m, "peqLinearPhaseQuality");
    // In real time: the EQ's filter thread needs the clock.
    let run = |m: &mut StemMaster, script: &[(usize, f32)]| {
        m.reset();
        let (mut out_l, mut out_r) = (l.clone(), r.clone());
        let (mut latencies, mut active) = (Vec::new(), Vec::new());
        for (k, (x, y)) in out_l.chunks_mut(BLOCK).zip(out_r.chunks_mut(BLOCK)).enumerate() {
            if let Some((_, value)) = script.iter().find(|(block, _)| *block == k) {
                m.set_param(quality, *value);
            }
            m.set_transport(true, (k * BLOCK) as i64);
            m.process(x, y);
            latencies.push(m.latency());
            active.push(view(m)[VIEW_ACTIVE]);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        (out_l, latencies, active)
    };
    let (medium, maximum) = (m.params()[quality].default, m.params()[quality].max);
    m.set_param(quality, maximum);
    let (reference, ..) = run(&mut m, &[]);
    m.set_param(quality, medium);
    let (out, latencies, active) = run(&mut m, &[(40, maximum)]);
    let back = 41 + active[41..].iter().position(|a| *a == 1.0).expect("the vocals came back into their chain");
    let late = latencies[40];
    assert_eq!((latencies[39], late, *latencies.last().unwrap()), (m.latency() - (8192 - 2048), m.latency(), m.latency()), "told in the block of the write");
    // While the EQ is busy with itself: the unprocessed vocals, at the latency that was told.
    let unprocessed = db(&out[42 * BLOCK..(back - 1) * BLOCK], &plain[42 * BLOCK - late..(back - 1) * BLOCK - late]);
    // Back in the chain, and the compressor's time constants given half a second: the run that
    // had this quality from the start.
    let from = (back + 44) * BLOCK;
    let combined = db(&out[from..], &reference[from..]);
    let pressed = db(&reference[from..], &plain[from - late..l.len() - late]);
    println!("PrecisionEQ quality Medium to Maximum at block 40 with the compressor behind it, keyed by the drum stem: latency {} to {late} in that block; the vocals are the unprocessed stem until block {back} ({unprocessed:.1} dB from it), then the same as a run with Maximum from the start: {combined:.1} dB (the compressor itself moves the vocals by {pressed:.1} dB)", latencies[39]);
    assert!(unprocessed < -120.0 && combined < -60.0 && pressed > -30.0, "{unprocessed:.1} dB, {combined:.1} dB, {pressed:.1} dB");
}

/// A host with pre-roll: the first block starts 16 samples before the timeline does. Its samples
/// from position 0 on are captured like any others, so the first page gets its stems, and on the
/// next pass they are looked up.
#[test]
fn a_block_that_starts_before_the_timeline_is_captured_from_position_0() {
    let mut m = module(RATE);
    let (l, r) = music(8 * PAGE + 64, 34);
    play_blocks(&mut m, &l, &r, -16, &[64]);
    wait_ready(&mut m, RATE, 8);
    m.reset();
    let (out_l, out_r) = play_blocks(&mut m, &l, &r, -16, &[64]);
    assert_eq!(view(&m)[VIEW_ACTIVE], 1.0);
    assert!(out_l[PAGE..] == l[PAGE..] && out_r[PAGE..] == r[PAGE..]);
}

/// Stems that the gate does not let in are no key either. A probe that puts its key in the place
/// of its left channel sits on the bass, keyed by the drum stem. The song is captured, and then
/// other music is played over the same positions: the stems are not the input's any more, the
/// output is the input, and nothing of the old drum stem comes through the probe.
#[test]
fn stems_that_are_not_let_in_are_no_key_either() {
    let tools: Vec<(usize, Box<dyn Module>)> = vec![(BASS, Box::new(KeyProbe))];
    let (mut m, l, r) = ready_with(StemMaster::with_tools(tools), 24, 35);
    switch(&mut m, 0, true);
    m.set_param(m.tool_key(0).unwrap(), 2.0);
    let (probed, _) = play(&mut m, &l, &r, 0);
    assert!(db(&probed[4 * PAGE..], &l[4 * PAGE..]) > -40.0, "the probe does put the drum stem where the bass was");
    let (other_l, other_r) = music(l.len(), 36);
    m.reset();
    let (out_l, out_r) = play(&mut m, &other_l, &other_r, 0);
    assert!(out_l == other_l && out_r == other_r, "the old drum stem came through the probe");
}

/// A tool that does something is faded in and out: its stem is the unprocessed stem until the
/// tool has run in, then goes over to the tool's in 5 ms, and back in 5 ms from the block in
/// which it is switched off. In between every sample lies between the two.
#[test]
fn a_tool_fades_into_its_stem_and_out_of_it() {
    let (mut m, l, r) = ready_with(StemMaster::with_tools(vec![(BASS, GainTool::boxed(0.5))]), 40, 30);
    switch(&mut m, 0, true);
    let with = play(&mut m, &l, &r, 0);
    switch(&mut m, 0, false);
    let (mut out_l, mut out_r) = (l.clone(), r.clone());
    let mut active = Vec::new();
    for (k, (x, y)) in out_l.chunks_mut(BLOCK).zip(out_r.chunks_mut(BLOCK)).enumerate() {
        match k {
            60 => m.set_param(m.tool_on(0).unwrap(), 1.0),
            200 => m.set_param(m.tool_on(0).unwrap(), 0.0),
            _ => {}
        }
        m.set_transport(true, (k * BLOCK) as i64);
        m.process(x, y);
        active.push(view(&m)[VIEW_ACTIVE]);
    }
    let back = 60 + active[60..].iter().position(|a| *a == 1.0).unwrap();
    let mut between = 0;
    for (i, out) in out_l.iter().enumerate().skip(8 * BLOCK) {
        let k = i / BLOCK;
        let (low, high) = (l[i].min(with.0[i]), l[i].max(with.0[i]));
        assert!(*out >= low - 1e-6 && *out <= high + 1e-6, "sample {i} (block {k}): {out} is not between {low} and {high}");
        // Unprocessed until it is back, the tool's from the block after, unprocessed again
        // from the block after the one in which it was switched off.
        let want = if (back + 1..200).contains(&k) { with.0[i] } else { l[i] };
        if k == back || k == 200 {
            between += usize::from((out - l[i]).abs() > 1e-6 && (out - with.0[i]).abs() > 1e-6);
        } else {
            assert!((out - want).abs() <= 1e-6, "sample {i} (block {k}): {out}, not {want}");
        }
    }
    println!("a gain on the bass, switched on at block 60: heard from block {back}, after {between} samples between the two for the way in and the way out");
    assert!(back - 60 <= 7 && between > 300 && between <= 2 * 221, "{between} samples between");
}

/// Two switches that each move the latency, 64 samples apart, on and off again: the second
/// waits for the crossfade of the first, so the output never steps. The music is a sine, on
/// which a step from one latency to another would show as a jump.
#[test]
fn two_changes_of_latency_in_a_row_do_not_step() {
    const SMALL: usize = 64;
    let tools = vec![(DRUMS, DelayTool::boxed(300)), (VOCALS, DelayTool::boxed(1000))];
    let mut m = start(StemMaster::with_tools(tools), RATE);
    let sine: Vec<f32> = (0..60 * PAGE).map(|i| 0.5 * (std::f32::consts::TAU * 100.0 * i as f32 / RATE).sin()).collect();
    play(&mut m, &sine, &sine, 0);
    wait_ready(&mut m, RATE, 60);
    m.reset();
    let script = [(400, 0, 1.0), (401, 1, 1.0), (1400, 1, 0.0), (1401, 0, 0.0)];
    let (mut out_l, mut out_r) = (sine.clone(), sine.clone());
    let mut latencies = Vec::new();
    for (k, (x, y)) in out_l.chunks_mut(SMALL).zip(out_r.chunks_mut(SMALL)).enumerate() {
        if let Some((_, tool, on)) = script.iter().find(|(block, ..)| *block == k) {
            m.set_param(m.tool_on(*tool).unwrap(), *on);
        }
        m.set_transport(true, (k * SMALL) as i64);
        m.process(x, y);
        latencies.push(m.latency());
    }
    // The steepest the sine itself is, and what a crossfade of 5 ms between two of its times adds.
    let steepest = 0.5 * std::f32::consts::TAU * 100.0 / RATE + 2.0 * 0.5 / (0.005 * RATE);
    let jump = out_l.windows(2).skip(8 * SMALL).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0f32, f32::max);
    println!("two switches 64 samples apart, on and off: latency {:?}; the largest step from one sample to the next is {jump:.4} (the sine and a crossfade allow {steepest:.4})", [latencies[399], latencies[400], latencies[401], latencies[1400], latencies[1401]]);
    assert_eq!([latencies[399], latencies[400], latencies[401], latencies[1400], latencies[1401]], [0, 300, 1000, 300, 0]);
    assert!(jump <= steepest * 1.01, "a step of {jump}");
    // And at rest the output is the input, as late as the latency says.
    for k in [300, 1000, latencies.len() - 1] {
        let i = k * SMALL;
        assert!((out_l[i] - if i >= latencies[k] { sine[i - latencies[k]] } else { 0.0 }).abs() <= 1e-6, "block {k}");
    }
}

/// With tools made on demand (`TOOLS_ON_DEMAND`): a tool of the module itself is made only when
/// it is switched on. The worker makes it, the audio thread takes it in, its latency is told
/// from then on (which is why the constant is off), and its stem comes back into its chain with
/// it. A module with every tool off holds none. `prepare` makes the tools that are on at once,
/// and drops the others.
#[test]
fn a_tool_exists_only_once_it_is_switched_on() {
    if !TOOLS_ON_DEMAND {
        println!("not run: it describes tools made on demand, and `stem_master::TOOLS_ON_DEMAND` is off");
        return;
    }
    let (mut m, l, r) = ready(160, 18);
    let made = |m: &StemMaster| (0..tool_count(m)).filter(|tool| m.tool_state(*tool).0).count();
    assert_eq!(made(&m), 0, "nothing is made while everything is off");
    // The clipper on the drums, switched on and off again while the host plays in real time, so
    // the audio thread does not wait for the worker.
    m.set_offline(false);
    let clip = 6;
    let (mut out_l, mut out_r) = (l.clone(), r.clone());
    let (mut seen, mut latencies) = (Vec::new(), Vec::new());
    for (k, (x, y)) in out_l.chunks_mut(BLOCK).zip(out_r.chunks_mut(BLOCK)).enumerate() {
        match k {
            40 => m.set_param(m.tool_on(clip).unwrap(), 1.0),
            240 => m.set_param(m.tool_on(clip).unwrap(), 0.0),
            _ => {}
        }
        m.set_transport(true, (k * BLOCK) as i64);
        m.process(x, y);
        seen.push((m.tool_state(clip), view(&m)[VIEW_ACTIVE]));
        latencies.push(m.latency());
        // The worker needs wall-clock time; a host gives it 11 ms a block.
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let arrived = seen.iter().position(|(state, _)| state.0).expect("the tool was made");
    let live = seen.iter().position(|(state, _)| state.1).expect("the tool came into its chain");
    let left = live + seen[live..].iter().position(|(state, _)| !state.1).expect("the tool left its chain");
    let lat = latencies[live];
    println!("clipper switched on at block 40: made at block {arrived}, in its chain at block {live}, latency {lat}; switched off at block 240: out of its chain at block {left}");
    assert!(arrived >= 40 && live > arrived && left > 240 && lat > 2000);
    // The latency moved twice: in the block in which the tool was there, and in the block in
    // which it was switched off.
    assert!(latencies[..arrived].iter().all(|late| *late == 0) && latencies[arrived..240].iter().all(|late| *late == lat) && latencies[240..].iter().all(|late| *late == 0));
    assert!(seen[arrived - 1].1 == 1.0 && seen[live - 1].1 == 0.0 && seen[200].1 == 1.0 && seen[left - 1].1 == 0.0 && seen.last().unwrap().1 == 1.0, "the drums were out of their chain while it changed, and only then");
    assert_eq!((made(&m), m.tool_state(clip)), (1, (true, false)), "it stays made");
    // The clipper clips nothing here, so the output is the input all the way: at latency 0, at
    // the clipper's latency while it is in, at 0 again, with a short mixture at each change.
    let (mixed, worst) = null_through_latency_changes(&out_l, &l, &latencies);
    let (mixed_r, worst_r) = null_through_latency_changes(&out_r, &r, &latencies);
    println!("  through both changes: {mixed} samples a mixture of two latencies, all others the delayed input; largest error {:.1e}", worst.max(worst_r));
    assert!(worst.max(worst_r) <= 1e-5 && mixed > 0 && mixed <= 2 * 256 && mixed_r <= 2 * 256);

    // It stays made until the next `prepare`, which drops it. A tool that is on at `prepare` is
    // made there and then.
    m.set_param(m.tool_on(7).unwrap(), 1.0);
    m.prepare(RATE, BLOCK);
    assert_eq!((m.tool_state(clip), m.tool_state(7), made(&m)), ((false, false), (true, true), 1));
    assert_eq!(m.latency(), 1);
}

/// An offline render does not depend on how fast the worker is: the block in which a tool is
/// switched on waits for it.
#[test]
fn an_offline_render_waits_for_a_tool() {
    if !TOOLS_ON_DEMAND {
        println!("not run: it describes tools made on demand, and `stem_master::TOOLS_ON_DEMAND` is off");
        return;
    }
    let (mut m, l, r) = ready(40, 19);
    assert!(!m.tool_state(6).0);
    m.set_param(m.tool_on(6).unwrap(), 1.0);
    m.set_transport(true, 0);
    let (mut x, mut y) = (l[..BLOCK].to_vec(), r[..BLOCK].to_vec());
    m.process(&mut x, &mut y);
    assert_eq!(m.tool_state(6), (true, true), "made within the block, and in at once: nothing was playing yet");
    assert!(m.latency() > 2000);
}

/// A pass that makes several tools at once takes longer than a worker that hangs is given, more
/// than once in a render: the render still waits for each of them, made one after the other.
#[test]
fn an_offline_render_waits_for_tools_that_are_slow_to_make() {
    if !TOOLS_ON_DEMAND {
        println!("not run: it describes tools made on demand, and `stem_master::TOOLS_ON_DEMAND` is off");
        return;
    }
    let (mut m, l, r) = ready(40, 19);
    m.slow_make(std::time::Duration::from_millis(800));
    m.set_transport(true, 0);
    for (round, tools) in [[0, 1, 2, 3, 4], [5, 6, 7, 8, 9]].iter().enumerate() {
        assert!(tools.iter().all(|tool| !m.tool_state(*tool).0));
        for tool in tools {
            m.set_param(m.tool_on(*tool).unwrap(), 1.0);
        }
        let at = round * BLOCK;
        let (mut x, mut y) = (l[at..at + BLOCK].to_vec(), r[at..at + BLOCK].to_vec());
        m.process(&mut x, &mut y);
        for tool in tools {
            assert!(m.tool_state(*tool).0, "round {round}: tool {tool} was not made within its block");
        }
    }
}

/// A tool's external key is the plugin's sidechain or any of the four stems, and it reaches the
/// tool in step with the stem the tool works on: as late as the tools before it make that stem.
/// A probe that puts its key in the place of its left channel sits on the bass behind a delay.
#[test]
fn a_key_reaches_a_tool_in_step_with_its_stem() {
    let tools: Vec<(usize, Box<dyn Module>)> = vec![(BASS, DelayTool::boxed(250)), (BASS, Box::new(KeyProbe)), (VOCALS, DelayTool::boxed(700))];
    let (mut m, l, r) = ready_with(StemMaster::with_tools(tools), 40, 20);
    let (side_l, side_r) = music(l.len(), 99);
    let solo = |m: &mut StemMaster, stem: usize, side: bool| {
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(s == stem))));
        m.reset();
        if side { play_keyed(m, &l, &r, (&side_l, &side_r), 0) } else { play(m, &l, &r, 0) }
    };
    let plain: Vec<(Vec<f32>, Vec<f32>)> = (0..STEMS).map(|stem| solo(&mut m, stem, false)).collect();
    let key = m.tool_key(1).expect("a test tool has a key choice");
    assert_eq!((m.params()[key].id, m.params()[key].default), ("tool1ExtKey", 0.0));
    let from = 4096;
    switch(&mut m, 0, true);
    switch(&mut m, 1, true);
    // First with the bass the latest stem (its pad is 0), then with the vocals later still, so
    // the bass and its key go through 450 samples of padding after the probe.
    for late in [250, 700] {
        switch(&mut m, 2, late == 700);
        assert_eq!(m.latency(), late);
        // Each stem as the key: the bass's left channel is that stem's, exactly as late as the bass.
        for (choice, stem) in [(1.0, VOCALS), (2.0, DRUMS), (3.0, BASS), (4.0, OTHER)] {
            m.set_param(key, choice);
            let (out_l, out_r) = solo(&mut m, BASS, false);
            assert!(out_l[from..] == plain[stem].0[from - late..l.len() - late], "key {}: not that stem, or not in step", STEM_NAMES[stem]);
            assert!(out_r[from..] == plain[BASS].1[from - late..l.len() - late]);
        }
        // The plugin's sidechain: the same, with the key the host gives.
        m.set_param(key, 0.0);
        let (out_l, out_r) = solo(&mut m, BASS, true);
        assert!(out_l[from..] == side_l[from - late..l.len() - late], "the sidechain is not in step");
        assert!(out_r[from..] == plain[BASS].1[from - late..l.len() - late]);
        // Without a sidechain the tool is on its own: it is not given a key.
        let (out_l, _) = solo(&mut m, BASS, false);
        assert!(out_l[from..] == plain[BASS].0[from - late..l.len() - late]);
    }
    // A stem key is the stem as it was separated: a level or a tool on that stem does not move it.
    m.set_param(key, 2.0);
    level(&mut m, DRUMS, -12.0);
    let (out_l, _) = solo(&mut m, BASS, false);
    assert!(out_l[from..] == plain[DRUMS].0[from - 700..l.len() - 700]);
}

/// A kick in the drum stem ducks the bass stem at the right sample: a tool on the bass, behind
/// another tool with latency, halves the bass at exactly the samples at which the drum stem is
/// loud, and nowhere else.
#[test]
fn a_kick_in_the_drum_stem_ducks_the_bass_stem_at_the_right_sample() {
    let tools: Vec<(usize, Box<dyn Module>)> = vec![(BASS, DelayTool::boxed(180)), (BASS, Box::new(Ducker(10.0)))];
    let mut m = start(StemMaster::with_tools(tools), RATE);
    // Music with a kick every 3000 samples: 60 loud samples. Each stem of the toy model is a
    // scaled copy of the mix, so the drum stem has the kicks.
    let (mut l, mut r) = music(40 * PAGE, 21);
    for at in (2000..l.len() - 100).step_by(3000) {
        for j in 0..60 {
            let kick = 0.9 * (std::f32::consts::TAU * j as f32 / 60.0).sin();
            (l[at + j], r[at + j]) = (l[at + j] + kick, r[at + j] + kick);
        }
    }
    play(&mut m, &l, &r, 0);
    wait_ready(&mut m, RATE, 40);
    let solo = |m: &mut StemMaster, stem: usize| {
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(s == stem))));
        m.reset();
        play(m, &l, &r, 0)
    };
    let (drums, bass) = (solo(&mut m, DRUMS), solo(&mut m, BASS));
    // Between the level of the music and that of the kicks in the drum stem.
    let loudest = drums.0.iter().chain(&drums.1).fold(0.0f32, |a, v| a.max(v.abs()));
    let threshold = 0.6 * loudest;
    switch(&mut m, 0, true);
    switch(&mut m, 1, true);
    m.set_param(m.params().iter().position(|d| d.id == "tool1Threshold").unwrap(), threshold);
    m.set_param(m.tool_key(1).unwrap(), 2.0);
    let (out_l, out_r) = solo(&mut m, BASS);
    let late = m.latency();
    assert_eq!(late, 180);
    let (mut ducked, mut wrong) = (0, 0);
    for i in 4096..l.len() {
        let at = i - late;
        let kick = drums.0[at].abs().max(drums.1[at].abs()) > threshold;
        let gain = if kick { 0.5 } else { 1.0 };
        ducked += usize::from(kick);
        wrong += usize::from(out_l[i] != bass.0[at] * gain || out_r[i] != bass.1[at] * gain);
    }
    println!("the bass keyed by the drums: {ducked} samples ducked in {} kicks, {wrong} samples not as the drum stem says", (l.len() - 4096) / 3000);
    assert!(wrong == 0 && ducked > 100 && ducked < l.len() / 20, "{ducked} ducked, {wrong} wrong");
    // Keyed by the plugin's sidechain with none there, nothing ducks.
    m.set_param(m.tool_key(1).unwrap(), 0.0);
    let (out_l, _) = solo(&mut m, BASS);
    assert!(out_l[4096..] == bass.0[4096 - late..l.len() - late]);
}

/// The same through a real tool: the compressor on the vocals, its Key Source on External,
/// reduces the vocals when the key it was given is loud. With the plugin's sidechain as its key
/// that is where the sidechain is loud; with the drum stem as its key it is all along.
#[test]
fn a_real_compressor_follows_the_key_it_is_given() {
    let (mut m, l, r) = ready(60, 22);
    let set = |m: &mut StemMaster, id: &str, value: f32| {
        let index = m.params().iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
        m.set_param(index, value);
    };
    // A sidechain that is silent in the first half and loud in the second.
    let half = l.len() / 2;
    let side: Vec<f32> = (0..l.len()).map(|i| if i < half { 0.0 } else { 0.5 * (i as f32 * 0.05).sin() }).collect();
    let vocals = |m: &mut StemMaster, sidechain: bool| {
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(s == VOCALS))));
        m.reset();
        if sidechain { play_keyed(m, &l, &r, (&side, &side), 0).0 } else { play(m, &l, &r, 0).0 }
    };
    let plain = vocals(&mut m, false);
    switch(&mut m, 0, true);
    for (id, value) in [("voxCompKeySource", 1.0), ("voxCompThreshold1", -40.0), ("voxCompRatio1", 8.0)] {
        set(&mut m, id, value);
    }
    let late = m.latency();
    let rms = |x: &[f32]| (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
    // The level of the vocals against the vocals without the tool, in the two halves (the first
    // 8192 samples of each left out: the fade-in, and the compressor coming in).
    let halves = |out: &[f32]| [8192..half, half + 8192..l.len()].map(|part| 20.0 * (rms(&out[part.clone()]) / rms(&plain[part.start - late..part.end - late])).log10());
    let by_sidechain = halves(&vocals(&mut m, true));
    set(&mut m, "voxCompExtKey", 2.0);
    let by_drums = halves(&vocals(&mut m, true));
    set(&mut m, "voxCompExtKey", 0.0);
    let alone = halves(&vocals(&mut m, false));
    println!("vocals compressed by an external key, level in the first and second half: sidechain (silent, then loud) {by_sidechain:.1?} dB, the drum stem {by_drums:.1?} dB, no sidechain given {alone:.1?} dB");
    assert!(by_sidechain[0] > -0.5 && by_sidechain[1] < -3.0, "{by_sidechain:?}");
    assert!(by_drums[0] < -3.0 && by_drums[1] < -3.0 && (by_drums[0] - by_drums[1]).abs() < 1.0, "{by_drums:?}");
    // Without a sidechain from the host the compressor goes by its own stem, as the other keyed
    // tools go by their own detector: it compresses, in both halves alike. (Until 5 December it
    // was run without a key then, heard silence on External and left the vocals alone; that was
    // decided to be wrong for a tool on a stem. The chain's own compressor still does it.)
    assert!(alone[0] < -3.0 && alone[1] < -3.0 && (alone[0] - alone[1]).abs() < 1.0, "{alone:?}");
}

/// The Suppressor, the DynEQ and the linear-phase PrecisionEQ, one of each. Switched on and left
/// alone each returns its stem, as late as its latency, with the other stems and the residual as
/// late. Each works on the stem its choice names and on no other.
#[test]
fn the_suppressor_and_the_two_eqs_work_on_the_stem_they_are_given() {
    let (mut m, l, r) = ready(60, 23);
    let (supp, deq, peq) = (10, 11, 12);
    let set = |m: &mut StemMaster, id: &str, value: f32| {
        let index = m.params().iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
        m.set_param(index, value);
    };
    let solo = |m: &mut StemMaster, on: Option<usize>| {
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(Some(s) == on))));
        m.reset();
        play(m, &l, &r, 0).0
    };
    let plain: Vec<Vec<f32>> = (0..STEMS).map(|stem| solo(&mut m, Some(stem))).collect();
    let from = 32 * 1024;
    let mut all = 0;
    for (name, tool, want) in [("Suppressor (depth 0)", supp, 2047), ("DynEQ (flat)", deq, 0), ("PrecisionEQ (linear phase, flat)", peq, 2048)] {
        switch(&mut m, tool, true);
        solo(&mut m, None);
        let (out, lat) = (solo(&mut m, None), m.latency());
        let level = db(&out[from..], &l[from - lat..l.len() - lat]);
        println!("{name} on, untouched: latency {lat}, {level:.1} dB from the delayed input");
        assert_eq!(lat, want, "{name}");
        assert!(level < -100.0, "{name}: {level:.1} dB");
        switch(&mut m, tool, false);
        all += lat;
    }
    // All three, the two that can on the vocals: their latencies add up there, and the rest is as late.
    set(&mut m, "deqStem", VOCALS as f32);
    [supp, deq, peq].iter().for_each(|tool| switch(&mut m, *tool, true));
    solo(&mut m, None);
    let (out, lat) = (solo(&mut m, None), m.latency());
    println!("all three on the vocals, untouched: latency {lat}, {:.1} dB from the delayed input", db(&out[from..], &l[from - lat..l.len() - lat]));
    assert_eq!(lat, all);
    assert!(db(&out[from..], &l[from - lat..l.len() - lat]) < -100.0);
    assert_eq!(m.chain(VOCALS).iter().take(3).copied().collect::<Vec<_>>(), [supp, deq, peq], "they run first, in this order");

    // A cut in the PrecisionEQ, a cut in the DynEQ, depth in the Suppressor: heard on the stem each
    // is on, and on no other. Then each on another stem.
    for (id, value) in [("peqB3Gain", -12.0), ("deqB2Gain", -12.0), ("suppDepth", 100.0)] {
        set(&mut m, id, value);
    }
    let changed = |m: &mut StemMaster, late: usize| -> Vec<bool> { (0..STEMS).map(|stem| db(&solo(m, Some(stem))[from..], &plain[stem][from - late..l.len() - late]) > -60.0).collect() };
    solo(&mut m, None);
    assert_eq!(changed(&mut m, lat), [true, false, false, false], "all three are on the vocals");
    set(&mut m, "suppStem", 1.0);
    set(&mut m, "deqStem", BASS as f32);
    set(&mut m, "peqStem", DRUMS as f32);
    solo(&mut m, None);
    let lat = m.latency();
    assert_eq!(changed(&mut m, lat), [false, true, true, true], "the Suppressor on the rest, the DynEQ on the bass, the PrecisionEQ on the drums");
}

/// The DynEQ on the bass keyed by another signal: a band on its External detector cuts when the
/// key is loud. With the plugin's sidechain as the key that is where the sidechain is loud; with
/// the drum stem as the key it is all along.
#[test]
fn the_dyn_eq_on_the_bass_is_keyed_by_the_sidechain_or_the_drums() {
    let (mut m, l, r) = ready(60, 24);
    let set = |m: &mut StemMaster, id: &str, value: f32| {
        let index = m.params().iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
        m.set_param(index, value);
    };
    let half = l.len() / 2;
    let side: Vec<f32> = (0..l.len()).map(|i| if i < half { 0.0 } else { 0.5 * (i as f32 * 0.03).sin() }).collect();
    let bass = |m: &mut StemMaster, sidechain: bool| {
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(s == BASS))));
        m.reset();
        if sidechain { play_keyed(m, &l, &r, (&side, &side), 0).0 } else { play(m, &l, &r, 0).0 }
    };
    let plain = bass(&mut m, false);
    switch(&mut m, 11, true);
    // Band 1 at the 220 Hz of the test signal, dynamic, down by up to 18 dB when its External
    // detector is over -50 dB.
    for (id, value) in [("deqB1Freq", 220.0), ("deqB1Dyn", 1.0), ("deqB1Source", 5.0), ("deqB1Thresh", -50.0), ("deqB1Range", -18.0)] {
        set(&mut m, id, value);
    }
    let rms = |x: &[f32]| (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
    let halves = |out: &[f32]| [8192..half, half + 8192..l.len()].map(|part| 20.0 * (rms(&out[part.clone()]) / rms(&plain[part])).log10());
    let by_sidechain = halves(&bass(&mut m, true));
    set(&mut m, "deqExtKey", 2.0);
    let by_drums = halves(&bass(&mut m, true));
    println!("bass with a keyed DynEQ band, level in the first and second half: sidechain (silent, then loud) {by_sidechain:.1?} dB, the drum stem {by_drums:.1?} dB");
    assert!(by_sidechain[0] > -0.3 && by_sidechain[1] < -1.5, "{by_sidechain:?}");
    assert!(by_drums[0] < -1.5 && (by_drums[0] - by_drums[1]).abs() < 0.5, "{by_drums:?}");
}

/// The PrecisionEQ designs its linear-phase filter on a thread of its own and is silent until it
/// has it. On a stem that would be a hole in the stem, so the tool is run on silence when it is
/// made, and its stem is heard unprocessed until it has run in: switched on while the host
/// plays, flat, the output is the input all the way, at latency 0 and then at the EQ's, with
/// only the short mixture where the latency moves, which is in the block of the write.
#[test]
fn the_precision_eq_arrives_ready() {
    // In real time, and as fast as the test runs, which is what an offline render is to the
    // EQ's filter thread: nothing here depends on when that thread delivers.
    for pause in [2, 0] {
        let (mut m, l, r) = ready(120, 25);
        m.set_offline(pause == 0);
        let (mut out_l, mut out_r) = (l.clone(), r.clone());
        let mut latencies = Vec::new();
        for (k, (x, y)) in out_l.chunks_mut(BLOCK).zip(out_r.chunks_mut(BLOCK)).enumerate() {
            if k == 40 {
                m.set_param(m.tool_on(12).unwrap(), 1.0);
            }
            m.set_transport(true, (k * BLOCK) as i64);
            m.process(x, y);
            latencies.push(m.latency());
            std::thread::sleep(std::time::Duration::from_millis(pause));
        }
        let live = latencies.iter().position(|late| *late > 0).expect("the PrecisionEQ's latency was told");
        println!("PrecisionEQ switched on at block 40, {} ms a block: latency {} from block {live}", pause, latencies[live]);
        assert_eq!((latencies[live], *latencies.last().unwrap()), (2048, 2048));
        assert!(TOOLS_ON_DEMAND || live == 40, "told in the block of the write");
        assert_eq!(view(&m)[VIEW_ACTIVE], 1.0, "and it is in its chain");
        let (mixed, worst) = null_through_latency_changes(&out_l, &l, &latencies);
        let (_, worst_r) = null_through_latency_changes(&out_r, &r, &latencies);
        println!("  {mixed} samples a mixture of two latencies, all others the delayed input; largest error {:.1e}", worst.max(worst_r));
        assert!(mixed > 0 && mixed <= 256);
    }
}

/// The stem-aware Suppressor: with Unmask on, the stem it is on is ducked bin by bin where its
/// key has energy, and nowhere else; the key is the plugin's sidechain or another stem; a silent
/// key cuts nothing; its own stem as its key is refused. Its latency is what it was.
#[test]
fn the_suppressor_unmasks_its_stem_where_the_key_is() {
    let (mut m, l, r) = ready(100, 26);
    let supp = 10;
    let set = |m: &mut StemMaster, id: &str, value: f32| {
        let index = m.params().iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
        m.set_param(index, value);
    };
    // A key of eight partials, 20 of the suppressor's bins apart (44 100 / 2048 Hz each), loud.
    let bin = f64::from(RATE) / 2048.0;
    let partials: Vec<f64> = (1..=8).map(|k| 20.0 * bin * f64::from(k)).collect();
    let between: Vec<f64> = (1..=8).map(|k| 20.0 * bin * (f64::from(k) + 0.5)).collect();
    let key: Vec<f32> = (0..l.len()).map(|i| partials.iter().map(|f| 0.1 * (std::f64::consts::TAU * f * i as f64 / f64::from(RATE)).sin() as f32).sum()).collect();
    let silence = vec![0.0f32; l.len()];
    let other = |m: &mut StemMaster, side: Option<&[f32]>| {
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(s == OTHER))));
        m.reset();
        match side {
            Some(side) => play_keyed(m, &l, &r, (side, side), 0).0,
            None => play(m, &l, &r, 0).0,
        }
    };
    let plain = other(&mut m, None);
    // The Suppressor on the rest of the band, listening to its key, as deep as it goes and sharp.
    for (id, value) in [("suppStem", 1.0), ("suppSidechain", 1.0), ("suppDepth", 100.0), ("suppSharpness", 100.0), ("suppUnmask", 1.0)] {
        set(&mut m, id, value);
    }
    switch(&mut m, supp, true);
    // The Floor at -80 dB, where it was when this test was written. The tool starts at -60 dB
    // now, and there the vocal stem's noise between the partials no longer reaches the floor.
    set(&mut m, "suppFloor", -80.0);
    let late = m.latency();
    assert_eq!(late, 2047, "the Suppressor's latency, as without Unmask");
    let (from, to) = (l.len() / 2, l.len() - 4096);
    let change = |out: &[f32], freqs: &[f64]| -> Vec<f64> { freqs.iter().map(|f| level_at(out, *f, from + late, to + late) - level_at(&plain, *f, from, to)).collect() };
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;

    // Keyed by the plugin's sidechain: cut at the key's partials, untouched between them.
    let out = other(&mut m, Some(&key));
    let (at_key, off_key) = (change(&out, &partials), change(&out, &between));
    println!("the rest unmasked by a key of eight partials: at the partials {at_key:.1?} dB (mean {:.1}), between them {off_key:.2?} dB (mean {:.2})", mean(&at_key), mean(&off_key));
    assert!(at_key.iter().all(|c| *c < -9.0) && off_key.iter().all(|c| c.abs() < 0.3));
    // Unmask works on its own: with the Sidechain switch off it does the same, bit for bit.
    set(&mut m, "suppSidechain", 0.0);
    assert!(other(&mut m, Some(&key)) == out, "Unmask with the Sidechain switch off is not Unmask with it on");
    // The switch keeps its meaning for the Suppressor without Unmask: off, the key is not used.
    set(&mut m, "suppUnmask", 0.0);
    let unkeyed = other(&mut m, Some(&key));
    assert!(unkeyed == other(&mut m, None) && unkeyed != out, "without Unmask the Sidechain switch does not decide whether the key is used");
    set(&mut m, "suppSidechain", 1.0);
    assert!(other(&mut m, Some(&key)) != unkeyed, "the Sidechain switch, on again, does not bring the key back");
    set(&mut m, "suppUnmask", 1.0);
    // A silent key: nothing is cut, the stem comes back as it went in.
    let out = other(&mut m, Some(&silence));
    let quiet = db(&out[from + late..to + late], &plain[from..to]);
    // Depth 0 with the loud key: the same.
    set(&mut m, "suppDepth", 0.0);
    let idle = db(&other(&mut m, Some(&key))[from + late..to + late], &plain[from..to]);
    println!("  a silent key: {quiet:.1} dB from the stem; depth 0 with the loud key: {idle:.1} dB");
    assert!(quiet < -100.0 && idle < -100.0);
    set(&mut m, "suppDepth", 100.0);

    // Keyed by another stem: the vocals, which in the toy model sound wherever the rest does, so
    // the rest is ducked throughout, its noise as well as its tones.
    set(&mut m, "suppExtKey", 1.0);
    let out = other(&mut m, None);
    let ducked = change(&out, &between);
    println!("  keyed by the vocal stem: {ducked:.1?} dB where the sidechain key left it alone");
    assert!(ducked.iter().all(|c| *c < -6.0), "{ducked:?}");

    // Its own stem as its key is refused: the Suppressor is then given no key, and does what it
    // does with no sidechain from the host, in both modes.
    for unmask in [1.0, 0.0] {
        set(&mut m, "suppUnmask", unmask);
        set(&mut m, "suppExtKey", 4.0);
        let by_itself = other(&mut m, None);
        set(&mut m, "suppExtKey", 0.0);
        let no_key = other(&mut m, None);
        assert!(by_itself == no_key, "the Suppressor took its own stem as its key (Unmask {unmask})");
    }
}

/// The reverb of the vocals is a send. The vocals themselves do not pass through it: with the
/// send at the bottom of its range, or switched off, the output is the input. What it adds is
/// the reverb of the vocals alone, after their level, behind them by the pre-delay, without
/// latency; and it ends.
#[test]
fn the_vocal_reverb_is_a_send() {
    let verb = 13;
    let set = |m: &mut StemMaster, id: &str, value: f32| {
        let index = m.params().iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
        m.set_param(index, value);
    };
    let (mut m, l, r) = ready(120, 27);
    let play_solo = |m: &mut StemMaster, on: Option<usize>| {
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(Some(s) == on))));
        m.reset();
        play(m, &l, &r, 0)
    };
    let dry = play_solo(&mut m, None);
    let plain: Vec<Vec<f32>> = (0..STEMS).map(|stem| play_solo(&mut m, Some(stem)).0).collect();
    let rms = |x: &[f32]| (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
    let peak = |x: &[f32]| x.iter().fold(0.0f32, |a, v| a.max(v.abs()));
    let from = 8192;

    // On, as it comes: no latency, and what is added is 18 dB and more under the vocals.
    switch(&mut m, verb, true);
    assert_eq!(m.latency(), 0);
    let wet = play_solo(&mut m, None);
    assert!(wet.0.iter().chain(&wet.1).all(|v| v.is_finite()));
    let back: Vec<f32> = wet.0.iter().zip(&dry.0).map(|(w, d)| w - d).collect();
    let level = 20.0 * (rms(&back[from..]) / rms(&plain[VOCALS][from..])).log10();
    println!("the reverb as it comes: its return is {level:.1} dB under the vocals");
    assert!(level < -12.0 && level > -60.0, "{level:.1} dB");
    // It is the vocals' reverb and nobody else's: another stem alone is as it was, and the
    // vocals alone bring it with them.
    assert!(play_solo(&mut m, Some(DRUMS)).0 == plain[DRUMS] && play_solo(&mut m, Some(BASS)).0 == plain[BASS]);
    let with_vocals: Vec<f32> = play_solo(&mut m, Some(VOCALS)).0.iter().zip(&plain[VOCALS]).map(|(w, d)| w - d).collect();
    assert!(db(&with_vocals[from..], &back[from..]) < -100.0, "the vocals alone carry the same return");

    // The send at the bottom of its range: nothing goes in, and the output is the input, bit for bit.
    set(&mut m, "voxVerbSend", -60.0);
    let off = play_solo(&mut m, None);
    assert!(off.0[1024..] == dry.0[1024..] && off.1[1024..] == dry.1[1024..], "the send at its bottom is not silent");
    set(&mut m, "voxVerbSend", -18.0);

    // The tail. The send follows the vocals' level, so muted vocals send nothing: the vocals are
    // muted while the music plays on, and what the reverb still gives is heard out. The same run
    // without the reverb is taken off.
    let muted_at = 100;
    let run = |m: &mut StemMaster| {
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), 0.0));
        m.set_param(stem_param(VOCALS, P_MUTE), 0.0);
        m.reset();
        let mut out = l.clone();
        let mut right = r.clone();
        for (k, (x, y)) in out.chunks_mut(BLOCK).zip(right.chunks_mut(BLOCK)).enumerate() {
            if k == muted_at {
                m.set_param(stem_param(VOCALS, P_MUTE), 1.0);
            }
            m.set_transport(true, (k * BLOCK) as i64);
            m.process(x, y);
        }
        m.set_param(stem_param(VOCALS, P_MUTE), 0.0);
        out
    };
    let with = run(&mut m);
    switch(&mut m, verb, false);
    let without = run(&mut m);
    switch(&mut m, verb, true);
    let tail: Vec<f32> = with.iter().zip(&without).map(|(w, d)| w - d).collect();
    let (at, second) = (muted_at * BLOCK, RATE as usize);
    let sounding = rms(&tail[from..at]);
    let after = |s: f32| 20.0 * (rms(&tail[at + (s * RATE) as usize..][..second / 4]) / sounding + 1e-30).log10();
    let last = peak(&tail[at + 8 * second..]);
    println!("  its tail once the vocals are muted, against its level before: {:.0} dB after 0.25 s, {:.0} dB after 1 s, {:.0} dB after 2 s, {:.0} dB after 3 s, {:.0} dB after 4 s; from 8 s on its peak is {last:.1e}", after(0.25), after(1.0), after(2.0), after(3.0), after(4.0));
    assert!(after(0.25) > -30.0 && after(1.0) < -40.0 && after(2.0) < -80.0 && after(3.0) < -120.0 && last < 1e-12, "the tail");

    // The pre-delay: a single click in the vocals, and the first of its reverb comes that much later.
    for ms in [40.0f32, 120.0] {
        set(&mut m, "voxVerbPreDelay", ms);
        let mut click = start(StemMaster::default(), RATE);
        (0..click.params().len()).for_each(|index| click.set_param(index, m.param(index)));
        let (mut cl, mut cr) = (vec![0.0f32; 24 * PAGE], vec![0.0f32; 24 * PAGE]);
        (cl[20_000], cr[20_000]) = (0.5, 0.5);
        play(&mut click, &cl, &cr, 0);
        wait_ready(&mut click, RATE, 24);
        switch(&mut click, verb, true);
        let out = play(&mut click, &cl, &cr, 0).0;
        let first = (20_001..out.len()).find(|i| out[*i].abs() > 1e-6).expect("a return");
        println!("  pre-delay {ms} ms: the first of the return comes {:.1} ms after the click", (first - 20_000) as f32 / RATE * 1000.0);
        assert!(((first - 20_000) as f32 / RATE * 1000.0 - ms).abs() < 3.0);
    }
    set(&mut m, "voxVerbPreDelay", 40.0);

    // Switched off while it rings: the return fades out in 5 ms and then the output is the dry
    // one, bit for bit. Switched on again a moment later it starts from silence: for the 40 ms of
    // its pre-delay nothing comes, where a tail that was kept would be heard at once.
    m.reset();
    let (mut out_l, mut out_r) = (l.clone(), r.clone());
    for (k, (x, y)) in out_l.chunks_mut(BLOCK).zip(out_r.chunks_mut(BLOCK)).enumerate() {
        match k {
            200 => m.set_param(m.tool_on(verb).unwrap(), 0.0),
            220 => m.set_param(m.tool_on(verb).unwrap(), 1.0),
            _ => {}
        }
        m.set_transport(true, (k * BLOCK) as i64);
        m.process(x, y);
        assert_eq!(m.latency(), 0);
    }
    let differs = |blocks: std::ops::Range<usize>| peak(&(blocks.start * BLOCK..blocks.end * BLOCK).map(|i| out_l[i] - dry.0[i]).collect::<Vec<_>>());
    println!("  switched off at block 200 and on at block 220: the return's peak before {:.1e}, in the block of the switch {:.1e}, afterwards {:.1e}, in the first 40 ms after it is on again {:.1e}, later {:.1e}", differs(190..200), differs(200..201), differs(201..220), differs(220..223), differs(230..260));
    assert!(differs(190..200) > 1e-3 && differs(201..220) == 0.0 && differs(220..223) < 1e-6 && differs(230..260) > 1e-3);
}

/// Ext Key = Sidechain while the plugin has no sidechain: every tool that can be keyed goes by
/// its own detector, as with its key source at Internal. Four of the five did so already (their
/// modules fall back when they are given no key). The compressor takes its key as given: it
/// heard silence and did nothing, and is now handed its own stem. The view says whether the
/// sidechain is there, for the page ("No sidechain: Internal").
#[test]
fn without_a_sidechain_every_keyed_tool_goes_by_its_own_detector() {
    /// A tool, its stem, settings under which it works hard, and its key source set to External.
    struct Case {
        tool: usize,
        stem: usize,
        settings: Vec<(String, f32)>,
        external: Vec<(String, f32)>,
    }
    let all = |ids: &[&str], value: f32| ids.iter().map(|id| (id.to_string(), value)).collect::<Vec<_>>();
    let bands = |name: &str, value: f32| (1..=4).map(|band| (format!("mbandB{band}{name}"), value)).collect::<Vec<_>>();
    let cases = [
        Case { tool: 0, stem: VOCALS, settings: [all(&["voxCompThreshold1", "voxCompThreshold2"], -60.0), all(&["voxCompRatio1", "voxCompRatio2"], 20.0)].concat(), external: all(&["voxCompKeySource"], 1.0) },
        Case { tool: 3, stem: DRUMS, settings: [all(&["drumRestoreThreshold"], -40.0), all(&["drumRestoreRatio"], 0.25), all(&["drumRestoreRange"], 24.0)].concat(), external: all(&["drumRestoreKeySource"], 1.0) },
        Case { tool: 4, stem: DRUMS, settings: [bands("CompOn", 1.0), bands("CompThreshold", -60.0), bands("CompRatio", 20.0)].concat(), external: bands("CompKeySource", 1.0) },
        Case { tool: 10, stem: VOCALS, settings: all(&["suppDepth"], 100.0), external: all(&["suppSidechain"], 1.0) },
        Case { tool: 11, stem: BASS, settings: vec![("deqB1Freq".into(), 220.0), ("deqB1Dyn".into(), 1.0), ("deqB1Thresh".into(), -50.0), ("deqB1Range".into(), -18.0)], external: all(&["deqB1Source"], 5.0) },
    ];
    for case in cases {
        let (mut m, l, r) = ready(60, 31);
        let index = |m: &StemMaster, id: &str| m.params().iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
        let set = |m: &mut StemMaster, id: &str, value: f32| {
            let at = index(m, id);
            let d = m.params()[at];
            m.set_param(at, value.clamp(d.min, d.max));
        };
        let name = m.params()[m.tool_on(case.tool).unwrap()].id.trim_end_matches("On").to_string();
        (0..STEMS).for_each(|s| m.set_param(stem_param(s, P_SOLO), f32::from(u8::from(s == case.stem))));
        let render = |m: &mut StemMaster| {
            m.reset();
            play(m, &l, &r, 0).0
        };
        let off = render(&mut m);
        switch(&mut m, case.tool, true);
        case.settings.iter().for_each(|(id, value)| set(&mut m, id, *value));
        let internal = render(&mut m);
        case.external.iter().for_each(|(id, value)| set(&mut m, id, *value));
        let external = render(&mut m);
        assert_eq!(view(&m)[VIEW_SIDECHAIN], 0.0, "{name}: no sidechain");
        // From a quarter of a second on: what a tool still holds from the pass before is gone.
        // The tool's own work is read against its stem without it, later by the tool's latency.
        let (late, from) = (m.latency(), (0.25 * RATE) as usize + m.latency());
        let (acts, apart) = (db(&internal[from..], &off[from - late..off.len() - late]), db(&external[from..], &internal[from..]));
        println!("{name}: by its own detector it moves its stem by {acts:.1} dB; with its key from a sidechain that is not there it is {apart:.1} dB from that");
        assert!(acts > -40.0, "{name} does too little to tell: {acts:.1} dB");
        assert!(apart < -100.0, "{name}: External without a sidechain is not its own detector: {apart:.1} dB");
        // With a sidechain the view says so.
        let silence = vec![0.0f32; l.len()];
        play_keyed(&mut m, &l, &r, (&silence, &silence), 0);
        assert_eq!(view(&m)[VIEW_SIDECHAIN], 1.0, "{name}: a sidechain");
    }
}

/// The Suppressor on a stem starts with its Floor at -60 dB; the module itself, as the chain has
/// it, keeps -80 dB.
#[test]
fn the_suppressor_on_a_stem_starts_with_its_floor_at_minus_60() {
    let m = StemMaster::default();
    let floor = m.params().iter().find(|d| d.id == "suppFloor").expect("the Suppressor's Floor");
    let own = reso_suppress::ResonanceSuppressor::default();
    let chain = own.params().iter().find(|d| d.id == "floor").expect("the module's Floor");
    assert_eq!((floor.default, chain.default), (-60.0, -80.0));
}
