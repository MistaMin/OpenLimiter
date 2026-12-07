//! The `Module` contract: parameters, latency, block-size independence, no allocation on the
//! audio thread, reset, other sample rates, and what the module reports to the editor.
mod common;
use common::*;
use olm_api::{Kind, Module};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use stem_master::*;

thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
}

struct Counting;

/// Counts allocations and frees of the thread that armed the counter; the worker thread may allocate.
fn note_allocation() {
    let _ = ALLOCATIONS.try_with(|count| {
        if let Some(value) = count.get() {
            count.set(Some(value + 1));
        }
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note_allocation();
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn parameter_table_is_sound() {
    let m = StemMaster::default();
    let p = m.params();
    println!("{} parameters", p.len());
    for (i, d) in p.iter().enumerate() {
        assert!(d.min < d.max && d.default >= d.min && d.default <= d.max, "{}", d.id);
        assert!(d.id.chars().next().unwrap().is_ascii_lowercase() && d.id.chars().all(|c| c.is_ascii_alphanumeric()), "{}", d.id);
        assert!(p.iter().skip(i + 1).all(|o| o.id != d.id), "duplicate id {}", d.id);
        assert_eq!(m.param(i), d.default);
        if d.log {
            assert!(d.min > 0.0);
        }
    }
    // Level, solo and mute per stem come first, in stem order; then each tool with its On switch, off.
    let ids: Vec<&str> = p.iter().take(2 * STEM_PARAMS).map(|d| d.id).collect();
    assert_eq!(ids, ["vocalsLevel", "vocalsSolo", "vocalsMute", "drumsLevel", "drumsSolo", "drumsMute"]);
    assert_eq!((p[stem_param(OTHER, P_LEVEL)].id, p[stem_param(OTHER, P_LEVEL)].kind), ("otherLevel", Kind::Db));
    let on: Vec<&str> = (0..tool_count(&m)).map(|tool| p[m.tool_on(tool).unwrap()]).inspect(|d| assert!(d.kind == Kind::Toggle && d.default == 0.0)).map(|d| d.id).collect();
    assert_eq!(on, ["voxCompOn", "voxSoneOn", "drumSoneOn", "drumRestoreOn", "mbandOn", "drumPunchOn", "drumClipOn", "bassOverOn", "drumOverOn", "voxOverOn", "suppOn", "deqOn", "peqOn", "voxVerbOn"]);
    // Only the multiband can move; its stem follows its switch and starts on the drums. The
    // parameters before it keep their places: it is appended.
    assert_eq!((m.tool_on(4), m.tool_stem(4), m.tool_stem(0)), (Some(120), Some(121), None));
    let stem = p[121];
    assert!(stem.id == "mbandStem" && stem.default == DRUMS as f32 && matches!(stem.kind, Kind::Choice(labels) if labels == ["Vocals", "Drums", "Bass", "Other"]));
    assert_eq!((p[122].id, p[122].name), ("mbandInput", "MB Input Gain"));
    assert!(p.iter().any(|d| d.id == "mbandB1CompOn") && p.iter().any(|d| d.id == "mbandLimitOn"));
    // The five first tools carry every parameter of their own behind the switch (and the stem),
    // unchanged but for the prefixes: 712 parameters, where they were before the later tools came.
    let first_tools: [(&str, &str, &[olm_api::ParamDesc]); 5] = [
        ("voxComp", "VComp", comp_dual::CompDual::default().params()),
        ("voxSone", "VSone", comp_sone::DualSone::default().params()),
        ("drumSone", "DSone", comp_sone::DualSone::default().params()),
        ("drumRestore", "DRest", dyn_decompress::Decompressor::default().params()),
        ("mband", "MB", multiband::Multiband::default().params()),
    ];
    let mut at = STEMS * STEM_PARAMS;
    for (tool, (id, name, own)) in first_tools.into_iter().enumerate() {
        assert_eq!(m.tool_on(tool), Some(at), "{id}");
        at += 1 + usize::from(m.tool_stem(tool).is_some());
        for (d, o) in p[at..].iter().zip(own) {
            assert_eq!((d.min, d.max, d.default, d.kind, d.log, d.steps), (o.min, o.max, o.default, o.kind, o.log, o.steps));
            let camel: String = o.id.split('.').flat_map(|part| part.chars().take(1).map(|c| c.to_ascii_uppercase()).chain(part.chars().skip(1))).collect();
            assert_eq!((d.id.to_string(), d.name.to_string()), (format!("{id}{camel}"), format!("{name} {}", o.name)));
        }
        at += own.len();
    }
    assert_eq!((at, m.tool_on(5)), (122 + multiband::PARAM_COUNT, Some(712)));
    // Every parameter keeps its index for good: the list of ids in `tests/fixtures/parameters.txt`
    // only ever grows at its end (`cargo run --release --example budget ids` writes the list).
    let fixture = include_str!("fixtures/parameters.txt");
    let ids: Vec<&str> = p.iter().map(|d| d.id).collect();
    assert_eq!(fixture.lines().collect::<Vec<_>>(), ids, "a parameter moved, or the list was not written again after adding some");
    // Punch & Energy carries all its parameters; the clipper leaves 35 of its 77 out.
    let own = shaper::Shaper::default().params();
    assert_eq!(m.tool_on(6), Some(712 + 1 + own.len()));
    let clipper_ends = 712 + 1 + own.len() + 1 + (clip_bands::ClipBands::default().params().len() - 35);
    assert_eq!(m.tool_on(7), Some(clipper_ends));
    for id in ["drumClipInput", "drumClipOutput", "drumClipZeroLatency", "drumClipBlend", "drumClipSingleDrive", "drumClipSingleCeiling", "drumClipCurveDraw", "drumClipCurve16", "drumClipB1Solo", "drumClipB6Mute"] {
        assert!(!ids.contains(&id), "{id} is not offered on a stem");
    }
    for id in ["drumClipBandCount", "drumClipXover5", "drumClipAlgorithm", "drumClipAllDrive", "drumClipOutCeiling", "drumClipB6Bypass", "drumClipOversampling", "drumPunchCurve", "drumPunchTransient"] {
        assert!(ids.contains(&id), "{id} is missing");
    }
    // The stem clipper starts with its output ceiling off; the tool's own default is on.
    let ceiling = p.iter().find(|d| d.id == "drumClipOutCeilingOn").unwrap();
    assert_eq!((ceiling.default, clip_bands::ClipBands::default().params()[clip_bands::P_OUT_CEILING_ON].default), (0.0, 1.0));
    // And it offers oversampling up to 8x, so that it need not hold what 64x takes.
    let oversampling = p.iter().find(|d| d.id == "drumClipOversampling").unwrap();
    assert!(matches!(oversampling.kind, Kind::Choice(labels) if labels == ["1x", "4x", "8x"]) && (oversampling.max, oversampling.steps, oversampling.default) == (2.0, 3, 0.0));
    // Three Overtone Generators with all their parameters. They start gentle: the defaults are the
    // tool's own but for the source band of each and the amounts on the vocals.
    let own = harmonics::Harmonics::default().params();
    let overtones_end = clipper_ends + 3 * (1 + own.len());
    let gentle = [("bassOverSrcHigh", 500.0), ("drumOverSrcHigh", 500.0), ("voxOverSrcLow", 800.0), ("voxOverSrcHigh", 4000.0), ("voxOverH2", -36.0), ("voxOverH3", -46.0)];
    for (tool, prefix) in [(7, "bassOver"), (8, "drumOver"), (9, "voxOver")] {
        for (d, o) in p[m.tool_on(tool).unwrap() + 1..].iter().zip(own) {
            assert!(d.id.starts_with(prefix) && d.id[prefix.len()..].eq_ignore_ascii_case(o.id), "{} against {}", d.id, o.id);
            let default = gentle.iter().find(|(id, _)| *id == d.id).map_or(o.default, |(_, value)| *value);
            assert_eq!((d.min, d.max, d.default, d.kind), (o.min, o.max, default, o.kind), "{}", d.id);
        }
    }
    // The three first tools with a key input got their Ext Key choice after all of that: the
    // plugin's sidechain, which is what a module of the chain has, or one of the stems.
    assert_eq!([0, 3, 4].map(|tool| m.tool_key(tool)), [0, 1, 2].map(|k| Some(overtones_end + k)));
    assert!([1, 2, 5, 6, 7, 8, 9, 12, 13].iter().all(|tool| m.tool_key(*tool).is_none()), "tools without a key input have none");
    for (k, id, name) in [(0, "voxCompExtKey", "VComp Ext Key"), (1, "drumRestoreExtKey", "DRest Ext Key"), (2, "mbandExtKey", "MB Ext Key")] {
        let d = p[overtones_end + k];
        assert!((d.id, d.name, d.default) == (id, name, 0.0) && matches!(d.kind, Kind::Choice(labels) if labels == ["Sidechain", "Vocals", "Drums", "Bass", "Other"]));
    }
    // Then the Suppressor (vocals or the rest, never the drums), the DynEQ and the PrecisionEQ, one
    // each, on the stem its choice names, a keyed one with its Ext Key in its own block.
    let keys_end = overtones_end + 3;
    let suppressor = reso_suppress::ResonanceSuppressor::default().params().len();
    let (dyn_eq, precision_eq) = (8 * 34 + 2, 8 * 10 + 6);
    assert_eq!((m.tool_on(10), m.tool_stem(10), m.tool_key(10)), (Some(keys_end), Some(keys_end + 1), Some(keys_end + 2)));
    let deq = keys_end + 3 + suppressor;
    assert_eq!((m.tool_on(11), m.tool_stem(11), m.tool_key(11)), (Some(deq), Some(deq + 1), Some(deq + 2)));
    let peq = deq + 3 + dyn_eq;
    assert_eq!((m.tool_on(12), m.tool_stem(12), m.tool_key(12)), (Some(peq), Some(peq + 1), None));
    // The Suppressor's Unmask came when the table already ended with the PrecisionEQ: it is last.
    let unmask = peq + 2 + precision_eq;
    assert!((p[unmask].id, p[unmask].name, p[unmask].kind, p[unmask].default) == ("suppUnmask", "Supp Unmask", Kind::Toggle, 0.0));
    // Last, the reverb send of the vocals: its switch and six settings, gentle as they come.
    assert_eq!((m.tool_on(13), m.tool_stem(13)), (Some(unmask + 1), None));
    let send: Vec<(&str, &str, f32, f32, f32)> = p[unmask + 1..].iter().map(|d| (d.id, d.name, d.min, d.max, d.default)).collect();
    assert_eq!(
        send,
        [
            ("voxVerbOn", "VVerb On", 0.0, 1.0, 0.0),
            ("voxVerbSend", "VVerb Send", -60.0, 0.0, -18.0),
            ("voxVerbPreDelay", "VVerb Pre-Delay", 0.0, 200.0, 40.0),
            ("voxVerbType", "VVerb Type", 0.0, 4.0, 0.0),
            ("voxVerbTime", "VVerb Time", 200.0, 6000.0, 1400.0),
            ("voxVerbDamping", "VVerb HF Damping", 500.0, 20_000.0, 6000.0),
            ("voxVerbWidth", "VVerb Width", 0.0, 200.0, 100.0),
        ]
    );
    assert!(matches!(p[unmask + 4].kind, Kind::Choice(labels) if labels == ["Plate", "Chamber", "Hall", "Room", "Ambience"]));
    let stems = |index: usize| match p[index].kind {
        Kind::Choice(labels) => (labels.to_vec(), labels[p[index].default as usize]),
        _ => panic!("{} is not a choice", p[index].id),
    };
    assert_eq!(stems(keys_end + 1), (vec!["Vocals", "Other"], "Vocals"));
    assert_eq!(stems(deq + 1), (vec!["Vocals", "Drums", "Bass", "Other"], "Bass"));
    assert_eq!(stems(peq + 1), (vec!["Vocals", "Drums", "Bass", "Other"], "Vocals"));
    assert_eq!((p[keys_end + 2].id, p[deq + 2].id, p[peq + 2].id), ("suppExtKey", "deqExtKey", "peqB1On"));
    // The two EQs carry 8 of their 32 bands, the DynEQ whole, the PrecisionEQ what its linear-phase
    // mode uses: the mode itself is held there and not offered.
    for id in ["deqB9On", "deqB32RelSource", "peqB9On", "peqProcessingMode", "peqB1Split", "peqB1SplitTail", "peqSplitSource", "peqMixCrossover", "peqDigitalPlus", "peqUltraPrecision", "peqOversample2x", "peqInputGain", "peqStereoWidth", "peqSideGain", "peqOutputPan", "peqDrive", "peqPolarity", "peqBypass"] {
        assert!(!ids.contains(&id), "{id} is not offered on a stem");
    }
    for id in ["suppDepth", "suppSidechain", "suppFocus4Q", "deqB1On", "deqB8RelSource", "deqB1Source", "deqLookaheadOn", "deqLookaheadMs", "peqB8Phase", "peqB1Placement", "peqLinearPhaseQuality", "peqWindowShape", "peqWindowParameter", "peqOutputGain", "peqGainScale", "peqAutoGain"] {
        assert!(ids.contains(&id), "{id} is missing");
    }
    // In a host the names start with the plugin's prefix for this module ("Stems") and are cut at
    // 31 characters by Pro Tools: they must still differ.
    let mut seen = std::collections::BTreeSet::new();
    for d in p {
        let cut: String = format!("Stems {}", d.name).chars().take(31).collect();
        assert!(seen.insert(cut), "{:?} is not unique in 31 characters", d.name);
    }
}

#[test]
fn set_param_clamps_and_ignores_unknown() {
    let mut m = StemMaster::default();
    let vocals = stem_param(VOCALS, P_LEVEL);
    m.set_param(vocals, 99.0);
    assert_eq!(m.param(vocals), 12.0);
    m.set_param(vocals, f32::NAN);
    assert_eq!(m.param(vocals), 12.0);
    m.set_param(vocals, -300.0);
    assert_eq!(m.param(vocals), -24.0);
    m.set_param(stem_param(BASS, P_SOLO), 0.7);
    assert_eq!(m.param(stem_param(BASS, P_SOLO)), 1.0);
    let count = m.params().len();
    m.set_param(count, 1.0);
    m.set_param(usize::MAX, 1.0);
    assert_eq!(m.param(count), 0.0);
    // A tool's parameter is clamped to the tool's range and reaches the tool.
    let threshold = m.params().iter().position(|d| d.id == "voxSoneThreshold").unwrap();
    m.set_param(threshold, -999.0);
    assert_eq!(m.param(threshold), m.params()[threshold].min);
    // Parameters survive prepare and reset.
    m.prepare(96_000.0, 64);
    m.reset();
    assert_eq!((m.param(vocals), m.param(threshold), m.param(stem_param(BASS, P_SOLO))), (-24.0, m.params()[threshold].min, 1.0));
}

/// A default the table shows is the value the tool has: a module left alone and one whose every
/// parameter was set to the default the table names sound the same, with every tool on.
#[test]
fn the_defaults_in_the_table_are_the_values_in_the_tools() {
    let render = |explicit: bool| {
        let (mut m, l, r) = ready(24, 16);
        if explicit {
            for index in 0..m.params().len() {
                m.set_param(index, m.params()[index].default);
            }
        }
        (0..tool_count(&m)).for_each(|tool| switch(&mut m, tool, true));
        // The PrecisionEQ designs its linear-phase filter on a thread of its own and comes in when
        // that is done, whenever that is. Once it is in, a pass from a cleared state is the same
        // every time: the pass is played until it has come out the same three times in a row.
        let (mut last, mut same) = ((Vec::new(), Vec::new()), 0);
        for _ in 0..60 {
            m.reset();
            let out = play(&mut m, &l, &r, 0);
            same = if out == last { same + 1 } else { 0 };
            last = out;
            if same == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(same, 2, "the tools did not settle");
        last
    };
    let (left_alone, set) = (render(false), render(true));
    assert!(left_alone.0.iter().any(|v| *v != 0.0));
    assert!(left_alone == set, "a tool does not start with the default its parameter shows");
}

/// The latency is the longest chain of switched-on tools, playing or stopped, and an impulse
/// comes out exactly that much later. It follows a tool's own look-ahead setting.
#[test]
fn latency_is_the_longest_tool_chain() {
    let tools = vec![(OTHER, DelayTool::boxed(300)), (OTHER, DelayTool::boxed(41)), (VOCALS, DelayTool::boxed(340))];
    let mut m = StemMaster::with_tools(tools);
    m.prepare(RATE, BLOCK);
    assert_eq!(m.latency(), 0);
    (0..3).for_each(|tool| switch(&mut m, tool, true));
    assert_eq!(m.latency(), 341);
    for playing in [false, true] {
        m.reset();
        let mut l = vec![0.0f32; 2048];
        l[100] = 0.5;
        let mut r = l.clone();
        m.set_transport(playing, 0);
        m.process(&mut l, &mut r);
        let at = (0..l.len()).max_by(|a, b| l[*a].abs().partial_cmp(&l[*b].abs()).unwrap()).unwrap();
        assert_eq!((at, l[at], r[at]), (100 + m.latency(), 0.5, 0.5));
    }
    switch(&mut m, 0, false);
    assert_eq!(m.latency(), 340);
    switch(&mut m, 2, false);
    assert_eq!(m.latency(), 41);

    // The real compressor on the vocals: the module's latency is the tool's own, before and after
    // its look-ahead moves, and without look-ahead in zero-latency mode.
    let mut m = StemMaster::default();
    m.prepare(48_000.0, BLOCK);
    let mut alone = comp_dual::CompDual::default();
    alone.prepare(48_000.0, BLOCK);
    switch(&mut m, 0, true);
    assert_eq!((m.latency(), alone.latency()), (87, 87));
    let lookahead = m.params().iter().position(|d| d.id == "voxCompLookahead").unwrap();
    let own = alone.params().iter().position(|d| d.id == "lookahead").unwrap();
    m.set_param(lookahead, 10.0);
    alone.set_param(own, 10.0);
    m.process(&mut [0.0; 64], &mut [0.0; 64]);
    alone.process(&mut [0.0; 64], &mut [0.0; 64]);
    assert!(m.latency() == alone.latency() && m.latency() > 87 + 400, "{} against {}", m.latency(), alone.latency());
    m.set_zero_latency(true);
    alone.set_zero_latency(true);
    m.process(&mut [0.0; 64], &mut [0.0; 64]);
    alone.process(&mut [0.0; 64], &mut [0.0; 64]);
    assert_eq!(m.latency(), alone.latency());
}

#[test]
fn block_size_does_not_change_the_result() {
    let (mut m, l, r) = ready_with(StemMaster::with_tools(vec![(VOCALS, GainTool::boxed(0.5)), (DRUMS, DelayTool::boxed(77))]), 24, 11);
    switch(&mut m, 0, true);
    switch(&mut m, 1, true);
    level(&mut m, BASS, 3.0);
    m.reset();
    let one = play_blocks(&mut m, &l, &r, 0, &[512]);
    m.reset();
    // Blocks longer than `max_block` are split inside.
    let two = play_blocks(&mut m, &l, &r, 0, &[1, 7, 64, 3, 500, 512, 33, 4096, 5000]);
    assert!(one.0 == two.0 && one.1 == two.1);
    assert!(db(&one.0[77..], &l[..l.len() - 77]) > -40.0, "the stems were in use");
    // Empty and unequal slices do not panic.
    m.process(&mut [], &mut []);
    let (mut a, mut b) = ([0.1f32; 8], [0.1f32; 5]);
    m.process(&mut a, &mut b);
}

#[test]
fn reset_clears_state_and_default_is_usable_without_prepare() {
    let (l, r) = music(4 * PAGE, 12);
    let mut m = StemMaster::default(); // no prepare call
    let out = play(&mut m, &l, &r, 0);
    assert!(out.0 == l && out.1 == r);
    assert_eq!(view(&m), [0.0; VIEW_LEN]);

    let (mut m, l, r) = ready(8, 12);
    (0..4).for_each(|tool| switch(&mut m, tool, true));
    level(&mut m, VOCALS, -12.0);
    m.reset();
    let first = play(&mut m, &l, &r, 0);
    m.reset();
    let second = play(&mut m, &l, &r, 0);
    assert!(first == second && first.0.iter().all(|v| v.is_finite()));
    // Reset leaves silence behind: nothing of the last pass is in the delays.
    m.reset();
    let silent = play(&mut m, &vec![0.0; PAGE], &vec![0.0; PAGE], 30 * PAGE as i64);
    assert!(silent.0.iter().chain(&silent.1).all(|v| *v == 0.0));
}

/// Everything the host calls on the audio thread, through a whole life of the module: capture,
/// taking finished pages from the worker, playback with stems, parameter changes, reset.
#[test]
fn no_allocation_on_the_audio_thread() {
    let mut m = module(RATE);
    let tools = tool_count(&m);
    (0..tools).for_each(|tool| switch(&mut m, tool, true));
    let (l, r) = music(24 * PAGE, 13);
    let (mut a, mut b) = (l.clone(), r.clone());
    let mut seen = [0.0; VIEW_LEN];
    let side = vec![0.25f32; BLOCK];
    let pass = |m: &mut StemMaster, a: &mut [f32], b: &mut [f32], seen: &mut [f32; VIEW_LEN]| {
        for (k, (x, y)) in a.chunks_mut(BLOCK).zip(b.chunks_mut(BLOCK)).enumerate() {
            m.set_transport(true, (k * BLOCK) as i64);
            // Every other block with the plugin's sidechain.
            if k % 2 == 0 {
                m.process(x, y);
            } else {
                m.process_keyed(x, y, &side[..x.len()], &side[..y.len()]);
            }
            let _ = (m.latency(), m.meters(), m.view(seen));
        }
    };
    ALLOCATIONS.with(|count| count.set(Some(0)));
    pass(&mut m, &mut a, &mut b, &mut seen);
    // Stopped: the analysis runs on the worker, and its pages arrive here.
    let start = std::time::Instant::now();
    while !(seen[VIEW_STATE] == STATE_READY as f32 && seen[VIEW_READY_S] > 0.0) && start.elapsed().as_secs() < 30 {
        m.set_transport(false, 0);
        m.process(&mut a[..16], &mut b[..16]);
        m.view(&mut seen);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    a.copy_from_slice(&l);
    b.copy_from_slice(&r);
    pass(&mut m, &mut a, &mut b, &mut seen);
    let active = seen[VIEW_ACTIVE];
    for index in 0..m.params().len() {
        let d = m.params()[index];
        m.set_param(index, d.max);
        m.set_param(index, d.min);
        m.set_param(index, d.default);
    }
    (0..tools).for_each(|tool| switch(&mut m, tool, true));
    m.set_param(m.tool_stem(4).unwrap(), BASS as f32);
    // One tool keyed by a stem, the others by the sidechain.
    m.set_param(m.tool_key(3).unwrap(), 1.0);
    m.set_param(stem_param(DRUMS, P_SOLO), 1.0);
    m.set_param(stem_param(BASS, P_MUTE), 1.0);
    m.set_param(stem_param(OTHER, P_LEVEL), -7.0);
    m.set_offline(false);
    m.set_zero_latency(true);
    m.reset();
    // A changed input makes the worker take pages back.
    a.fill(0.3);
    b.fill(-0.2);
    pass(&mut m, &mut a, &mut b, &mut seen);
    for _ in 0..50 {
        m.set_transport(false, 0);
        m.process(&mut a[..16], &mut b[..16]);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let in_audio_path = ALLOCATIONS.with(|count| count.replace(None));
    assert_eq!(in_audio_path, Some(0));
    assert_eq!(active, 1.0, "stems arrived and were in use during the watched playback");
    // The counter does see this thread allocate.
    ALLOCATIONS.with(|count| count.set(Some(0)));
    let probe = Box::new([0u8; 64]);
    assert!(ALLOCATIONS.with(|count| count.replace(None)) > Some(0) && probe.len() == 64);
}

/// Stems belong to a sample rate: the same rate again keeps them, a new rate drops them, and the
/// module works at the new rate from an empty timeline.
#[test]
fn sample_rate_changes() {
    let (mut m, l, r) = ready(12, 14);
    m.prepare(RATE, 128);
    m.set_offline(true);
    assert_eq!(view(&m)[VIEW_READY_S], (12 * PAGE) as f32 / RATE);
    level(&mut m, VOCALS, -6.0);
    m.reset();
    let (out, _) = play_blocks(&mut m, &l, &r, 0, &[128]);
    assert!(db(&out, &l) > -40.0, "the stems survived a prepare at the same rate");

    for rate in [96_000.0, 22_050.0] {
        m.prepare(rate, BLOCK);
        m.set_offline(true);
        assert_eq!(view(&m)[VIEW_READY_S], 0.0);
        let (out_l, out_r) = play(&mut m, &l, &r, 0);
        assert!(out_l == l && out_r == r, "{rate} Hz: nothing is covered yet, the input passes");
        wait_ready(&mut m, rate, 12);
        m.reset();
        let (out_l, _) = play(&mut m, &l, &r, 0);
        assert!(db(&out_l, &l) > -40.0, "{rate} Hz: stems in use");
        level(&mut m, VOCALS, 0.0);
        m.reset();
        let (out_l, out_r) = play(&mut m, &l, &r, 0);
        println!("{rate} Hz untouched: {:.1} dB", db(&out_l, &l).max(db(&out_r, &r)));
        assert!(db(&out_l, &l) < -120.0 && db(&out_r, &r) < -120.0);
        level(&mut m, VOCALS, -6.0);
    }
}

/// What the editor reads: off, empty, captured, analysing, ready, and the error cases.
#[test]
fn view_reports_state_and_errors() {
    let (l, r) = music(8 * PAGE, 15);
    let wait_for = |m: &mut StemMaster, state: u32| {
        let start = std::time::Instant::now();
        while view(m)[VIEW_STATE] != state as f32 {
            assert!(start.elapsed().as_secs() < 30, "waiting for state {state}: {:?}", view(m));
            m.set_transport(false, 0);
            m.process(&mut [0.0; 16], &mut [0.0; 16]);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    // Prepared, nothing played: empty. With no model: captured, then an error that names the cause.
    let mut m = StemMaster::default();
    assert_eq!(view(&m)[VIEW_STATE], 0.0);
    m.prepare(RATE, BLOCK);
    m.set_offline(true);
    wait_for(&mut m, STATE_EMPTY);
    play(&mut m, &l, &r, 0);
    wait_for(&mut m, STATE_ERROR);
    assert_eq!(view(&m)[VIEW_ERROR], ERROR_NO_MODEL as f32);
    assert_eq!(view(&m)[VIEW_CAPTURED_S], (8 * PAGE) as f32 / RATE);
    // A file that is no model, then a model without the four stems, then the right one.
    m.set_model(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"));
    wait_for(&mut m, STATE_ANALYSING);
    wait_for(&mut m, STATE_ERROR);
    assert_eq!(view(&m)[VIEW_ERROR], ERROR_ENGINE as f32);
    m.set_model(&model().with_file_name("toy3.onnx"));
    wait_for(&mut m, STATE_ANALYSING);
    wait_for(&mut m, STATE_ERROR);
    assert_eq!(view(&m)[VIEW_ERROR], ERROR_STEM_NAMES as f32);
    m.set_model(&model());
    wait_ready(&mut m, RATE, 8);
    assert_eq!((view(&m)[VIEW_ERROR], view(&m)[VIEW_PROGRESS]), (ERROR_NONE as f32, 1.0));
    // A stopped host: the stems stay, but they are not used.
    level(&mut m, VOCALS, -6.0);
    m.reset();
    let (mut x, mut y) = (l.clone(), r.clone());
    m.set_transport(false, 0);
    m.process(&mut x, &mut y);
    assert!(x == l && y == r);
    assert_eq!(view(&m)[VIEW_ACTIVE], 0.0);
}

/// A host is told the latency a parameter brings when the parameter is written. For every tool,
/// while the module runs: switched on, each of its parameters written to both ends, all of them
/// at their highest and at their lowest, and switched off again, `latency()` moves only in the
/// block of a write or in a block that starts within 50 ms after one (what the conformance kit
/// allows a plugin that fades before it switches), and never later: after each of the larger
/// steps the module plays on for two seconds.
///
/// With tools made on demand a switch's latency is told when the worker has made the tool: not
/// within 50 ms of audio (those are played here before the worker can have made it, and then it
/// is given the time to arrive), but within `LATENCY_SETTLE_WALL_MS` on the clock, which is
/// what the plugin's conformance run allows. A tool that takes longer fails here, by name.
///
/// What a tool does on its own with one of its parameters is the tool's: the ones that tell
/// their latency later than that are listed here by name, so that the list can only shrink.
///
/// Then the same for every parameter that moves the latency, with the blocks a host test is
/// hardest with (`late_in_the_hardest_blocks`).
#[test]
fn the_latency_moves_only_with_a_write() {
    const RATE: f32 = 48_000.0;
    /// Parameters after whose write the tool itself tells a new latency more than 50 ms later:
    /// the Multiband's Zero Latency switch (64 to 75 ms: it runs its new path in before it tells).
    /// The same module does the same in the chain.
    const LATE_BY_THE_TOOL: [&str; 1] = ["mbandZeroLatency"];
    // On the clock that switch is in time as well: with the allowance nothing is late.
    let late_by_the_tool: &[&str] = if TOOLS_ON_DEMAND { &[] } else { &LATE_BY_THE_TOOL };
    /// The same in the hardest blocks. The Multiband's Zero Latency keeps its old figure when
    /// the tool is cleared and tells the new one when its new path has run in; the clipper
    /// tells a new figure at the start of the block after its fade, which is a block late when
    /// that block is a large one. Both modules do the same in the chain.
    const LATE_IN_THE_HARDEST_BLOCKS: [&str; 4] = [
        "mbandZeroLatency written while its tool is off",
        "mbandZeroLatency written right after the switch",
        "drumClipAa written while its tool runs",
        "drumClipOversampling written while its tool runs",
    ];
    let window = (0.050 * RATE) as usize;
    // With tools made on demand, also as long on the clock as the plugin's conformance run allows.
    let on_the_clock = std::time::Duration::from_secs_f64(if TOOLS_ON_DEMAND { LATENCY_SETTLE_WALL_MS * 1e-3 } else { 0.0 });
    let two_seconds = 2 * RATE as usize / BLOCK;
    struct Run {
        frames: usize,
        written: usize,
        written_at: std::time::Instant,
        latency: usize,
        blocks_since: usize,
        late: Vec<String>,
    }
    let play = |m: &mut StemMaster, run: &mut Run, blocks: usize, what: &str| -> bool {
        let mut moved = false;
        for _ in 0..blocks {
            let started = std::time::Instant::now();
            m.set_transport(true, run.frames as i64);
            m.process(&mut [0.0; BLOCK], &mut [0.0; BLOCK]);
            let now = m.latency();
            if now != run.latency {
                if run.frames > run.written + window && started.duration_since(run.written_at) > on_the_clock {
                    run.late.push(format!("{what}: from {} to {now}, {:.0} ms of audio and {:.0} ms on the clock after the write", run.latency, (run.frames - run.written) as f32 / RATE * 1000.0, started.duration_since(run.written_at).as_secs_f64() * 1e3));
                }
                (run.latency, moved) = (now, true);
            }
            run.frames += BLOCK;
            run.blocks_since += 1;
            // Tools on demand: once the 50 ms are played, the worker gets the time to deliver.
            if TOOLS_ON_DEMAND && run.blocks_since > window / BLOCK + 1 {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        moved
    };
    let write = |m: &mut StemMaster, run: &mut Run, index: usize, value: f32| {
        m.set_param(index, value);
        (run.written, run.written_at, run.blocks_since) = (run.frames, std::time::Instant::now(), 0);
        // A move that is known at the write counts as the write's.
        run.latency = m.latency();
    };
    let (mut late, mut hardest) = (Vec::new(), Vec::new());
    for tool in 0..tool_count(&StemMaster::default()) {
        let mut m = StemMaster::default();
        m.prepare(RATE, BLOCK);
        let on = m.tool_on(tool).unwrap();
        let name = m.params()[on].id.trim_end_matches("On").to_string();
        let own: Vec<usize> = (0..m.params().len()).filter(|index| *index != on && m.params()[*index].id.starts_with(&name)).collect();
        let mut run = Run { frames: 0, written: 0, written_at: std::time::Instant::now(), latency: m.latency(), blocks_since: 0, late: Vec::new() };
        play(&mut m, &mut run, 8, &name);
        write(&mut m, &mut run, on, 1.0);
        play(&mut m, &mut run, two_seconds, &format!("{name}On"));
        let with_tool = run.latency;
        // Each parameter alone, to both ends and back: a tenth of a second after each write, two
        // seconds after the last.
        let mut movers = Vec::new();
        for index in &own {
            let d = m.params()[*index];
            let before = run.latency;
            let mut moves = false;
            for value in [d.max, d.min, d.default] {
                write(&mut m, &mut run, *index, value);
                moves |= run.latency != before;
                moves |= play(&mut m, &mut run, 10, d.id);
            }
            if moves {
                movers.push(d.id);
                play(&mut m, &mut run, two_seconds, d.id);
            }
        }
        // All of them together, at their highest and at their lowest.
        for end in 0..3 {
            for index in &own {
                let d = m.params()[*index];
                write(&mut m, &mut run, *index, [d.max, d.min, d.default][end]);
            }
            play(&mut m, &mut run, two_seconds, &format!("{name} with every parameter at its {}", ["highest", "lowest", "default"][end]));
        }
        assert_eq!(run.latency, with_tool, "{name}: back at its defaults");
        write(&mut m, &mut run, on, 0.0);
        play(&mut m, &mut run, two_seconds, &format!("{name}On"));
        assert_eq!(run.latency, 0, "{name}: off, it adds no latency");
        println!("{name}: latency {with_tool} when on; moved by {movers:?}");
        late.append(&mut run.late);
        // With tools made on demand a switch is told on the clock, not in blocks.
        if !TOOLS_ON_DEMAND {
            hardest.append(&mut late_in_the_hardest_blocks(tool, &movers));
        }
    }
    late.iter().for_each(|line| println!("LATE {line}"));
    // The switches and the stems of the tools are the module's own: never late.
    assert!(!late.iter().any(|line| line.contains("On:") || line.contains("Stem:")), "a switch or a stem moved the latency late");
    let mut names: Vec<&str> = late.iter().map(|line| line.split(':').next().unwrap_or("")).collect();
    names.dedup();
    assert_eq!(names, late_by_the_tool, "parameters after which the latency moved later than 50 ms after the write");
    hardest.iter().for_each(|line| println!("LATE IN THE HARDEST BLOCKS {line}"));
    let expected: &[&str] = if TOOLS_ON_DEMAND { &[] } else { &LATE_IN_THE_HARDEST_BLOCKS };
    assert_eq!(hardest, expected, "parameters after which the latency moved a block late in the hardest blocks");
}

/// Where a host test is hardest on that promise: one sample right after a write, then the
/// largest blocks the module was prepared for. A move of the latency is the write's in the block
/// of the write and in the next, which starts where that one ends; a block later it is 85 ms
/// after the write. For each parameter of a tool that moves the latency (`movers`), to both
/// ends: written while the tool is off and the tool then switched on; written right after the
/// switch, before the tool is in its chain; and written while the tool runs. Returns what moved
/// a block late.
///
/// A tool takes up a setting of its own while it runs and tells the latency of it then. One
/// that was off therefore told it only when it was back in its chain, which is a block after
/// the switch at the earliest (the clipper's oversampling: 4096 samples after it). Now a tool
/// that is switched on and in no chain yet is cleared at the write, and tells the latency of
/// its settings there.
fn late_in_the_hardest_blocks(tool: usize, movers: &[&str]) -> Vec<String> {
    const LARGEST: usize = 4096;
    /// Half a second: a tool has come into its chain or left it.
    const SETTLE: [usize; 6] = [LARGEST; 6];
    fn play(m: &mut StemMaster, frames: &mut usize, sizes: &[usize]) -> Vec<usize> {
        let told = |size: &usize| {
            m.set_transport(true, *frames as i64);
            m.process(&mut vec![0.0; *size], &mut vec![0.0; *size]);
            *frames += size;
            m.latency()
        };
        sizes.iter().map(told).collect()
    }
    /// The writes, one sample, three of the largest blocks: did the latency move after the first two?
    fn late(m: &mut StemMaster, frames: &mut usize, writes: &[(usize, f32)]) -> bool {
        writes.iter().for_each(|(index, value)| m.set_param(*index, *value));
        let told = play(m, frames, &[1, LARGEST, LARGEST, LARGEST]);
        told[1..].windows(2).any(|pair| pair[0] != pair[1])
    }
    let mut m = StemMaster::default();
    m.prepare(48_000.0, LARGEST);
    let on = m.tool_on(tool).unwrap();
    let (mut frames, mut found) = (0, Vec::new());
    for id in movers {
        let index = m.params().iter().position(|d| d.id == *id).unwrap();
        let d = m.params()[index];
        let mut orders = [false; 3];
        for (value, other) in [(d.max, d.min), (d.min, d.max)] {
            m.set_param(on, 0.0);
            play(&mut m, &mut frames, &SETTLE);
            m.set_param(index, value);
            play(&mut m, &mut frames, &[LARGEST]);
            orders[0] |= late(&mut m, &mut frames, &[(on, 1.0)]);
            play(&mut m, &mut frames, &SETTLE);
            orders[2] |= late(&mut m, &mut frames, &[(index, other)]);
            m.set_param(on, 0.0);
            play(&mut m, &mut frames, &SETTLE);
            orders[1] |= late(&mut m, &mut frames, &[(on, 1.0), (index, value)]);
        }
        m.set_param(index, d.default);
        play(&mut m, &mut frames, &SETTLE);
        let names = ["written while its tool is off", "written right after the switch", "written while its tool runs"];
        found.extend(names.iter().zip(orders).filter(|(_, late)| *late).map(|(order, _)| format!("{id} {order}")));
    }
    found
}
