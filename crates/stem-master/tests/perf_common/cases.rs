//! The digest cases, and the rows of the speed table.
use super::*;

pub const RATES: [f32; 3] = [44_100.0, 48_000.0, 96_000.0];
pub const BLOCKS: [usize; 4] = [1, 64, 512, 4096];

/// Every tool's switch, in the order of the parameter table.
pub const TOOLS: [&str; 14] = ["voxCompOn", "voxSoneOn", "drumSoneOn", "drumRestoreOn", "mbandOn", "drumPunchOn", "drumClipOn", "bassOverOn", "drumOverOn", "voxOverOn", "suppOn", "deqOn", "peqOn", "voxVerbOn"];

/// One tool on, with settings that make it work on the stems.
pub fn tool(on: &'static str) -> Vec<(&'static str, f32)> {
    let mut v = vec![(on, 1.0)];
    v.extend_from_slice(match on {
        "voxCompOn" => &[("voxCompThreshold1", -30.0), ("voxCompThreshold2", -30.0)][..],
        "voxSoneOn" => &[("voxSoneThreshold", -30.0)],
        "drumSoneOn" => &[("drumSoneThreshold", -30.0)],
        "drumRestoreOn" => &[("drumRestoreThreshold", -30.0)],
        "mbandOn" => &[("mbandB1CompOn", 1.0), ("mbandB1CompThreshold", -30.0), ("mbandLimitOn", 1.0), ("mbandLimitThreshold", -12.0)],
        "drumPunchOn" => &[("drumPunchDrive", 12.0), ("drumPunchUpward", 1.0)],
        "drumClipOn" => &[("drumClipAllDrive", 12.0)],
        "bassOverOn" => &[("bassOverDrive", 12.0)],
        "drumOverOn" => &[("drumOverDrive", 12.0)],
        "voxOverOn" => &[("voxOverDrive", 12.0)],
        "suppOn" => &[("suppDepth", 100.0)],
        "deqOn" => &[("deqB1On", 1.0), ("deqB1Gain", 6.0), ("deqB1Freq", 200.0)],
        "peqOn" => &[("peqB1On", 1.0), ("peqB1Gain", 6.0), ("peqB1Freq", 300.0)],
        _ => &[],
    });
    v
}

/// Every tool but the linear-phase EQ: it takes its kernels from a thread of its own, and in a
/// stem chain with other tools a kernel came at a time the run does not fix (two outcomes in
/// five runs of the reference build). It has digest cases of its own, alone and on every stem.
pub fn all_tools() -> Vec<(&'static str, f32)> {
    TOOLS.iter().filter(|on| **on != "peqOn").flat_map(|on| tool(on)).collect()
}

/// Every tool, for the speed table.
pub fn every_tool() -> Vec<(&'static str, f32)> {
    TOOLS.iter().flat_map(|on| tool(on)).collect()
}

/// A few tools, one or two per stem: what a session might have on.
pub fn typical() -> Vec<(&'static str, f32)> {
    ["voxCompOn", "drumSoneOn", "bassOverOn", "deqOn"].iter().flat_map(|on| tool(on)).collect()
}

fn join(parts: &[&[(&'static str, f32)]]) -> Vec<(&'static str, f32)> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    // no tools, silent and analysed stems, every rate, block size and a ragged run
    for (sn, stems) in [("none", Stems::None), ("stems", Stems::Analysed)] {
        for rate in RATES {
            for b in BLOCKS {
                out.push(case(&format!("idle-{sn}-{rate}-b{b}"), rate, Calls::Fixed(b), stems, &[]));
            }
            out.push(case(&format!("idle-{sn}-{rate}-ragged"), rate, Calls::Ragged, stems, &[]));
        }
        // the ends of the range, and rates `prepare` must clamp or reject
        for rate in [22_050.0, 384_000.0, 8_000.0, 1.0e6, f32::NAN] {
            out.push(case(&format!("rate-{sn}-{rate}"), rate, Calls::Fixed(512), stems, &[]));
        }
        // calls longer than the prepared block
        let mut c = case(&format!("split-{sn}"), 48_000.0, Calls::Ragged, stems, &typical());
        c.max_block = 256;
        out.push(c);
    }
    // each tool alone on its stem
    for (k, on) in TOOLS.iter().enumerate() {
        let calls = if k % 5 == 4 { Calls::Ragged } else { Calls::Fixed(BLOCKS[1 + k % 3]) };
        out.push(case(&format!("tool-{on}"), RATES[k % 3], calls, Stems::Analysed, &tool(on)));
    }
    // every tool, and a typical set, with stems and without
    for (sn, stems) in [("none", Stems::None), ("stems", Stems::Analysed)] {
        for (pn, preset) in [("all", all_tools()), ("typical", typical())] {
            for (config, rate, calls) in [("48k-64", 48_000.0, Calls::Fixed(64)), ("48k-512", 48_000.0, Calls::Fixed(512)), ("96k-512", 96_000.0, Calls::Fixed(512)), ("ragged", 44_100.0, Calls::Ragged)] {
                out.push(case(&format!("{pn}-{sn}-{config}"), rate, calls, stems, &preset));
            }
        }
    }
    // routing: the tools that move, on every stem they offer
    for (tool_on, param, choices) in [("mbandOn", "mbandStem", 4), ("suppOn", "suppStem", 2), ("deqOn", "deqStem", 4), ("peqOn", "peqStem", 4)] {
        for choice in 0..choices {
            let sets = join(&[&tool(tool_on), &[(param, choice as f32)], &tool("drumSoneOn")]);
            out.push(case(&format!("route-{param}-{choice}"), RATES[choice % 3], Calls::Fixed(BLOCKS[1 + choice % 3]), Stems::Analysed, &sets));
        }
    }
    // keys: the plugin's sidechain (a program and a hostile key), each stem, and no sidechain
    for (k, (tool_on, key, source)) in [("voxCompOn", "voxCompExtKey", "voxCompKeySource"), ("drumRestoreOn", "drumRestoreExtKey", "drumRestoreKeySource"), ("mbandOn", "mbandExtKey", "mbandB1CompKeySource"), ("suppOn", "suppExtKey", "suppSidechain"), ("deqOn", "deqExtKey", "deqB1On")].into_iter().enumerate() {
        for choice in 0..5 {
            let sets = join(&[&tool(tool_on), &[(key, choice as f32), (source, 1.0)]]);
            let mut c = case(&format!("key-{key}-{choice}"), RATES[(k + choice) % 3], Calls::Fixed(BLOCKS[1 + (k + choice) % 3]), Stems::Analysed, &sets);
            c.key = Some(false);
            out.push(c);
        }
        let sets = join(&[&tool(tool_on), &[(key, 0.0), (source, 1.0)]]);
        let mut c = case(&format!("key-{key}-hostile"), 48_000.0, Calls::Fixed(64), Stems::Analysed, &sets);
        c.key = Some(true);
        out.push(c);
        out.push(case(&format!("key-{key}-no-sidechain"), 48_000.0, Calls::Fixed(512), Stems::Analysed, &sets));
        let mut c = case(&format!("key-{key}-hostile-none"), 96_000.0, Calls::Ragged, Stems::None, &sets);
        c.key = Some(true);
        out.push(c);
    }
    let mut c = case("key-all-hostile", 48_000.0, Calls::Fixed(512), Stems::Analysed, &all_tools());
    c.key = Some(true);
    out.push(c);
    // automation: switches (crossfades of chains and latency), moves, levels, solo and mute,
    // the send, latency changes of a tool, resets, seeks, stops, zero latency, `prepare` again
    let moves: Vec<(&str, Vec<(&'static str, f32)>, Vec<(f64, Ev)>)> = vec![
        ("auto-tool-on-off", vec![], vec![(0.03, Ev::Set("voxCompOn", 1.0)), (0.15, Ev::Set("voxCompOn", 0.0))]),
        ("auto-latency-tool", tool("drumSoneOn"), vec![(0.02, Ev::Set("mbandOn", 1.0)), (0.12, Ev::Set("mbandOn", 0.0)), (0.2, Ev::Set("mbandOn", 1.0))]),
        ("auto-move", tool("mbandOn"), vec![(0.04, Ev::Set("mbandStem", 2.0)), (0.07, Ev::Set("mbandStem", 0.0)), (0.18, Ev::Set("mbandStem", 3.0))]),
        ("auto-move-deq", join(&[&tool("deqOn"), &tool("bassOverOn")]), vec![(0.05, Ev::Set("deqStem", 1.0)), (0.15, Ev::Set("deqStem", 2.0))]),
        ("auto-levels", typical(), vec![(0.03, Ev::Set("vocalsLevel", -12.0)), (0.06, Ev::Set("vocalsLevel", 6.0)), (0.09, Ev::Set("drumsSolo", 1.0)), (0.14, Ev::Set("drumsSolo", 0.0)), (0.17, Ev::Set("bassMute", 1.0)), (0.2, Ev::Set("bassMute", 0.0)), (0.21, Ev::Set("otherLevel", f32::NAN))]),
        ("auto-solo-two", vec![], vec![(0.02, Ev::Set("vocalsSolo", 1.0)), (0.05, Ev::Set("bassSolo", 1.0)), (0.12, Ev::Set("vocalsMute", 1.0)), (0.2, Ev::Set("vocalsSolo", 0.0))]),
        ("auto-send", vec![], vec![(0.03, Ev::Set("voxVerbOn", 1.0)), (0.12, Ev::Set("voxVerbOn", 0.0)), (0.2, Ev::Set("voxVerbOn", 1.0))]),
        ("auto-clip-latency", tool("drumClipOn"), vec![(0.05, Ev::Set("drumClipOversampling", 0.0)), (0.15, Ev::Set("drumClipOversampling", 2.0))]),
        ("auto-reset", join(&[&tool("voxCompOn"), &tool("bassOverOn"), &tool("deqOn")]), vec![(0.07, Ev::Reset), (0.13, Ev::Set("drumPunchOn", 1.0)), (0.16, Ev::Reset)]),
        ("auto-seek", typical(), vec![(0.06, Ev::Seek(PAGE as i64 * 2 + 77)), (0.12, Ev::Seek(5)), (0.2, Ev::Seek(-300))]),
        ("auto-stop", typical(), vec![(0.06, Ev::Stop(12)), (0.15, Ev::Stop(3))]),
        ("auto-zero-latency", join(&[&tool("mbandOn"), &tool("drumClipOn")]), vec![(0.05, Ev::ZeroLatency(true)), (0.15, Ev::ZeroLatency(false))]),
        ("auto-prepare", typical(), vec![(0.08, Ev::Prepare(96_000.0, 512)), (0.16, Ev::Prepare(96_000.0, 64))]),
        ("auto-everything", all_tools(), vec![(0.03, Ev::Set("mbandStem", 1.0)), (0.05, Ev::Set("vocalsLevel", -6.0)), (0.08, Ev::Set("drumClipOn", 0.0)), (0.12, Ev::Set("voxVerbOn", 0.0)), (0.16, Ev::Set("drumsMute", 1.0)), (0.19, Ev::Set("drumClipOn", 1.0))]),
    ];
    for (k, (name, sets, events)) in moves.into_iter().enumerate() {
        let calls = if k % 4 == 3 { Calls::Ragged } else { Calls::Fixed(BLOCKS[1 + k % 3]) };
        let mut c = case(name, RATES[k % 3], calls, Stems::Analysed, &sets);
        c.events = events;
        out.push(c);
    }
    let mut c = case("auto-preroll", 48_000.0, Calls::Fixed(512), Stems::Analysed, &typical());
    c.start = -3000;
    out.push(c);
    let mut c = case("auto-realtime-idle", 48_000.0, Calls::Fixed(512), Stems::Analysed, &[]);
    c.offline = false;
    out.push(c);
    // hostile input on the main input
    for (sn, stems) in [("none", Stems::None), ("stems", Stems::Analysed)] {
        for (pn, preset) in [("idle", Vec::new()), ("all", all_tools())] {
            for (k, sig) in [Sig::NotFinite, Sig::Huge, Sig::Subnormal, Sig::Silence, Sig::Other].into_iter().enumerate() {
                let calls = if k == 4 { Calls::Ragged } else { Calls::Fixed(BLOCKS[1 + k % 3]) };
                let mut c = case(&format!("hostile-{sn}-{pn}-{sig:?}"), RATES[k % 3], calls, stems, &preset);
                c.sig = sig;
                out.push(c);
            }
        }
    }
    // lent pages: read back from disk, in use only where the audio is theirs to the bit
    for (k, (name, sig, events)) in [("lent", Sig::Program, vec![]), ("lent-other", Sig::Other, vec![]), ("lent-seek", Sig::Program, vec![(0.07, Ev::Seek(PAGE as i64 + 3)), (0.15, Ev::Seek(40))]), ("lent-hostile", Sig::NotFinite, vec![])].into_iter().enumerate() {
        let mut c = case(name, 48_000.0, if k == 3 { Calls::Ragged } else { Calls::Fixed(BLOCKS[1 + k % 3]) }, Stems::Lent, &typical());
        c.sig = sig;
        c.events = events;
        out.push(c);
    }
    // a stem rests, something changes meanwhile, and it is read again
    let mut c = case("rest-latency", 48_000.0, Calls::Fixed(512), Stems::Analysed, &[]);
    c.secs = 0.6;
    c.events = vec![(0.1, Ev::Seek(-1_000_000)), (0.2, Ev::Set("drumClipOn", 1.0)), (0.35, Ev::Seek(0))];
    out.push(c);
    let mut c = case("rest-chain", 48_000.0, Calls::Fixed(64), Stems::Analysed, &tool("bassOverOn"));
    c.secs = 0.8;
    c.events = vec![(0.1, Ev::Seek(-1_000_000)), (0.2, Ev::Set("bassOverOn", 0.0)), (0.5, Ev::Seek(0)), (0.6, Ev::Set("bassOverOn", 1.0))];
    out.push(c);
    out.extend(hostile_stem_cases());
    out
}

/// Two tools that can give a NaN, on two stems, keyed by a clean sidechain.
fn two_nans(supp_stem: f32) -> Vec<(&'static str, f32)> {
    join(&[&tool("suppOn"), &tool("drumRestoreOn"), &[("suppStem", supp_stem), ("suppExtKey", 0.0), ("suppSidechain", 1.0), ("drumRestoreExtKey", 0.0), ("drumRestoreKeySource", 1.0)]])
}

/// Stems the model made of hostile audio (huge, subnormal), two NaN sources at once, and
/// flush-to-zero.
fn hostile_stem_cases() -> Vec<Case> {
    let mut out = Vec::new();
    for (k, song) in [Sig::Loud, Sig::Huge, Sig::Tiny].into_iter().enumerate() {
        for (pn, preset) in [("idle", Vec::new()), ("all", all_tools())] {
            let calls = if k == 2 { Calls::Ragged } else { Calls::Fixed(BLOCKS[1 + k % 2]) };
            let mut c = case(&format!("stems-{song:?}-{pn}"), RATES[k], calls, Stems::Analysed, &preset);
            c.song = song;
            out.push(c);
        }
    }
    for (k, (song, supp_stem, calls)) in [(Sig::Loud, 0.0, Calls::Fixed(512)), (Sig::Loud, 1.0, Calls::Fixed(64)), (Sig::Huge, 0.0, Calls::Ragged), (Sig::Loud, 1.0, Calls::Ragged)].into_iter().enumerate() {
        let mut c = case(&format!("twonan-{song:?}-{supp_stem}-{k}"), 48_000.0, calls, Stems::Analysed, &two_nans(supp_stem));
        c.song = song;
        c.key = Some(false);
        c.secs = 0.5;
        out.push(c);
    }
    // the same with the send, with a chain that changes its latency (the delay lines cross
    // over), and with a level move
    let mut c = case("twonan-send", 48_000.0, Calls::Fixed(64), Stems::Analysed, &join(&[&two_nans(0.0), &tool("voxVerbOn")]));
    c.song = Sig::Loud;
    c.key = Some(false);
    c.secs = 0.5;
    c.events = vec![(0.2, Ev::Set("voxVerbOn", 0.0)), (0.3, Ev::Set("voxVerbOn", 1.0))];
    out.push(c);
    let mut c = case("twonan-latency", 48_000.0, Calls::Ragged, Stems::Analysed, &two_nans(1.0));
    c.song = Sig::Loud;
    c.key = Some(false);
    c.secs = 0.5;
    c.events = vec![(0.1, Ev::Set("mbandOn", 1.0)), (0.2, Ev::Set("drumClipOn", 1.0)), (0.3, Ev::Set("mbandOn", 0.0)), (0.4, Ev::Set("vocalsLevel", -6.0))];
    out.push(c);
    // flush-to-zero
    for (k, (name, song, sig, preset)) in [("ftz-typical", Sig::Program, Sig::Program, typical()), ("ftz-subnormal", Sig::Program, Sig::Subnormal, all_tools()), ("ftz-tiny-stems", Sig::Tiny, Sig::Program, all_tools()), ("ftz-twonan", Sig::Loud, Sig::Program, two_nans(0.0))].into_iter().enumerate() {
        let stems = if sig == Sig::Subnormal { Stems::None } else { Stems::Analysed };
        let mut c = case(name, RATES[k % 3], Calls::Fixed(BLOCKS[1 + k % 3]), stems, &preset);
        (c.song, c.sig, c.ftz) = (song, sig, true);
        if name == "ftz-twonan" {
            c.key = Some(false);
        }
        out.push(c);
    }
    out
}

/// The rows of the speed table: name, stems, parameter writes.
pub fn rows() -> Vec<(&'static str, Stems, Vec<(&'static str, f32)>)> {
    vec![
        ("idle", Stems::None, Vec::new()),
        ("idle-stems", Stems::Analysed, Vec::new()),
        ("typical", Stems::Analysed, typical()),
        ("all", Stems::Analysed, every_tool()),
        ("all-silent", Stems::None, every_tool()),
    ]
}
