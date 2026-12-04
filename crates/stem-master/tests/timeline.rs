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

/// The multiband moves from the drums to the vocals while the host plays: the stems fade out,
/// the paths run empty, it moves, the stems fade back in. With its sections off the output is the
/// delayed input all the way through, so there is no click and nothing is out of line; a hard
/// move would repeat or drop a latency's worth of a stem.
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
    // The stems did go out and come back, each time.
    assert!(active[95] == 1.0 && active[108] == 0.0 && active[200] == 1.0 && active[308] == 0.0 && *active.last().unwrap() == 1.0);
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

    // The order each chain runs in, whatever the order of the parameters: dynamics, overtones,
    // Punch & Energy, and the clipper last, so that it has the last word on the drum stem's peaks.
    let names = |m: &StemMaster, stem: usize| -> Vec<&str> { m.chain(stem).into_iter().map(|tool| m.params()[m.tool_on(tool).unwrap()].id.trim_end_matches("On")).collect() };
    assert_eq!(names(&m, DRUMS), ["drumSone", "drumRestore", "mband", "drumOver", "drumPunch", "drumClip"]);
    assert_eq!(names(&m, VOCALS), ["voxComp", "voxSone", "voxOver"]);
    assert_eq!((names(&m, BASS), names(&m, OTHER).len()), (vec!["bassOver"], 0));
}
