//! The presets and the case list both perf tests use.
use super::*;
use limiter_modes as m;

pub type Unit = m::LimiterModes;
pub const UNIT: &str = "limiter-modes";

/// The heavy mastering preset of the module baseline: drive 12 dB, ceiling -1 dB, true peak on,
/// unity gain on, character 5.
pub fn heavy() -> Vec<(usize, f32)> {
    vec![(m::P_DRIVE, 12.0), (m::P_CEILING, -1.0), (m::P_TRUE_PEAK, 1.0), (m::P_UNITY_GAIN, 1.0), (m::P_CHARACTER, 5.0)]
}

/// The second variant of the baseline: the sixth style, otherwise the heavy preset.
pub fn slam() -> Vec<(usize, f32)> {
    with(&heavy(), &[(m::P_STYLE, 5.0)])
}

pub fn suite() -> Suite {
    let mut options: Vec<(&'static str, Vec<(usize, f32)>)> = vec![
        ("character0", vec![(m::P_CHARACTER, 0.0)]),
        ("character5", vec![(m::P_CHARACTER, 5.0)]),
        ("character10", vec![(m::P_CHARACTER, 10.0)]),
        ("link0", vec![(m::P_STEREO_LINK, 0.0)]),
        ("link35", vec![(m::P_STEREO_LINK, 35.0)]),
        ("link35-true-peak", vec![(m::P_STEREO_LINK, 35.0), (m::P_TRUE_PEAK, 1.0)]),
        ("true-peak", vec![(m::P_TRUE_PEAK, 1.0)]),
        ("unity", vec![(m::P_UNITY_GAIN, 1.0)]),
        ("unity-true-peak-link0", vec![(m::P_UNITY_GAIN, 1.0), (m::P_TRUE_PEAK, 1.0), (m::P_STEREO_LINK, 0.0)]),
        ("input-unlinked", vec![(m::P_INPUT_LINKED, 0.0), (m::P_INPUT_GAIN_LEFT, 3.0), (m::P_INPUT_GAIN_RIGHT, -4.0)]),
        ("input-gain", vec![(m::P_INPUT_GAIN, -7.5)]),
        ("input-mute", vec![(m::P_INPUT_GAIN, -144.0), (m::P_UNITY_GAIN, 1.0)]),
        ("input-mute-left", vec![(m::P_INPUT_LINKED, 0.0), (m::P_INPUT_GAIN_LEFT, -144.0)]),
        ("output-unlinked", vec![(m::P_OUTPUT_LINKED, 0.0), (m::P_OUTPUT_GAIN_LEFT, -3.0), (m::P_OUTPUT_GAIN_RIGHT, 2.0)]),
        ("output-gain", vec![(m::P_OUTPUT_GAIN, -20.0)]),
        ("output-up", vec![(m::P_OUTPUT_GAIN, 10.0), (m::P_UNITY_GAIN, 1.0)]),
        ("ceiling-20", vec![(m::P_CEILING, -20.0)]),
        ("ceiling0", vec![(m::P_CEILING, 0.0)]),
        ("drive0", vec![(m::P_DRIVE, 0.0)]),
        ("drive20", vec![(m::P_DRIVE, 20.0)]),
        ("learn", vec![(m::P_LEARN_LOUDNESS, -20.0)]),
    ];
    // every style, with the true-peak ceiling on every second one and three characters in turn
    const STYLES: [&str; 13] = ["style0", "style1", "style2", "style3", "style4", "style5", "style6", "style7", "style8", "style9", "style10", "style11", "style12"];
    const TP: [&str; 13] = ["style0-tp", "style1-tp", "style2-tp", "style3-tp", "style4-tp", "style5-tp", "style6-tp", "style7-tp", "style8-tp", "style9-tp", "style10-tp", "style11-tp", "style12-tp"];
    for k in 0..13 {
        let character = [2.0, 7.5, 0.5][k % 3];
        options.push((STYLES[k], vec![(m::P_STYLE, k as f32), (m::P_CHARACTER, character)]));
        options.push((TP[k], vec![(m::P_STYLE, k as f32), (m::P_CHARACTER, 9.0 - character), (m::P_TRUE_PEAK, 1.0), (m::P_UNITY_GAIN, (k % 2) as f32)]));
    }
    Suite {
        heavy: heavy(),
        lively: vec![(m::P_DRIVE, 9.0), (m::P_CEILING, -1.0)],
        options,
        moves: vec![
            Ev::Set(m::P_DRIVE, 14.0),
            Ev::Set(m::P_CHARACTER, 8.0),
            Ev::Set(m::P_TRUE_PEAK, 1.0),
            Ev::Set(m::P_STYLE, 5.0),
            Ev::Set(m::P_STEREO_LINK, 40.0),
            Ev::Set(m::P_UNITY_GAIN, 1.0),
            Ev::Set(m::P_INPUT_GAIN, -6.0),
            Ev::Set(m::P_STYLE, 11.0),
            Ev::Set(m::P_CEILING, -6.0),
            Ev::Reset,
            Ev::Set(m::P_INPUT_LINKED, 0.0),
            Ev::Set(m::P_INPUT_GAIN_LEFT, 4.0),
            Ev::Set(m::P_OUTPUT_GAIN, -3.0),
            Ev::Set(m::P_TRUE_PEAK, 0.0),
            Ev::Set(m::P_STYLE, 9.0),
            Ev::Set(m::P_CHARACTER, 0.0),
            Ev::Set(m::P_DRIVE, 0.0),
            Ev::Set(m::P_INPUT_LINKED, 1.0),
            Ev::Set(m::P_INPUT_GAIN, 0.0),
            Ev::Set(m::P_UNITY_GAIN, 0.0),
            Ev::Set(m::P_STEREO_LINK, 100.0),
            Ev::Set(m::P_STYLE, 2.0),
            Ev::Set(m::P_LEARN_LOUDNESS, -23.0),
            Ev::Set(m::P_OUTPUT_LINKED, 0.0),
            Ev::Set(m::P_OUTPUT_GAIN_RIGHT, -9.0),
            Ev::Set(m::P_TRUE_PEAK, 1.0),
            Ev::Set(m::P_STYLE, 0.0),
            Ev::Set(m::P_CEILING, 0.0),
        ],
    }
}

/// The rows of the speed table.
pub fn rows() -> Vec<Row<'static>> {
    vec![("idle", Vec::new(), 1.0), ("heavy", heavy(), 1.0), ("slam", slam(), 1.0), ("idle quiet", Vec::new(), 0.1), ("heavy quiet", heavy(), 0.1)]
}

/// Rows that add one stage at a time, for the cost of each stage by difference.
pub fn stages() -> Vec<Row<'static>> {
    let lively = vec![(m::P_DRIVE, 12.0), (m::P_CEILING, -1.0), (m::P_CHARACTER, 5.0)];
    vec![
        ("reducing (drive 12)", lively.clone(), 1.0),
        ("reducing, link 0", with(&lively, &[(m::P_STEREO_LINK, 0.0)]), 1.0),
        ("reducing + true peak", with(&lively, &[(m::P_TRUE_PEAK, 1.0)]), 1.0),
        ("reducing + unity", with(&lively, &[(m::P_UNITY_GAIN, 1.0)]), 1.0),
        ("reducing + true peak + unity (heavy)", heavy(), 1.0),
    ]
}

/// What a crate hands to `cases`: its presets and the parameter writes of the moving runs.
pub struct Suite {
    pub heavy: Vec<(usize, f32)>,
    /// A setting whose threshold lies between the body and the bursts of the programme signal,
    /// so the module goes in and out of reduction eight times a second.
    pub lively: Vec<(usize, f32)>,
    /// Every option, one set at a time on the lively setting.
    pub options: Vec<(&'static str, Vec<(usize, f32)>)>,
    /// Parameter writes and resets spread evenly over a run.
    pub moves: Vec<Ev>,
}

pub fn with(base: &[(usize, f32)], more: &[(usize, f32)]) -> Vec<(usize, f32)> {
    let mut s = base.to_vec();
    s.extend_from_slice(more);
    s
}

/// The case list: idle and heavy at 44.1, 48 and 96 kHz with every block size and a ragged
/// run, one run each at 22.05 and 384 kHz, every option, parameters moving while it plays,
/// and quiet, silent, subnormal, not-finite and settling input.
pub fn cases(s: &Suite) -> Vec<Case> {
    let mut out = Vec::new();
    let presets = [("idle", Vec::new()), ("heavy", s.heavy.clone()), ("lively", s.lively.clone())];
    for (pn, preset) in presets.iter().take(2) {
        for rate in RATES {
            for (k, b) in BLOCKS.into_iter().enumerate() {
                let sig = if k % 2 == 0 { Sig::Program } else { Sig::Hot };
                out.push(case(&format!("{pn}-{rate}-b{b}"), rate, Calls::Fixed(b), preset, sig));
            }
            out.push(case(&format!("{pn}-{rate}-ragged"), rate, Calls::Ragged, preset, Sig::Hot));
        }
    }
    for (k, (pn, preset)) in presets.iter().enumerate() {
        for (rate, calls) in [(22_050.0, Calls::Fixed(64)), (384_000.0, Calls::Ragged)] {
            let mut c = case(&format!("{pn}-{rate}"), rate, calls, preset, if k == 1 { Sig::Hot } else { Sig::Program });
            c.secs = if rate > 100_000.0 { 0.1 } else { 0.3 };
            out.push(c);
        }
    }
    for (k, (name, more)) in s.options.iter().enumerate() {
        let rate = RATES[k % 3];
        let calls = if k % 6 == 5 { Calls::Ragged } else { Calls::Fixed(BLOCKS[k % 5]) };
        out.push(case(name, rate, calls, &with(&s.lively, more), if k % 2 == 0 { Sig::Hot } else { Sig::Program }));
    }
    let runs = [(48_000.0, Calls::Fixed(64)), (96_000.0, Calls::Fixed(32)), (44_100.0, Calls::Fixed(4096)), (48_000.0, Calls::Ragged), (48_000.0, Calls::Fixed(1)), (96_000.0, Calls::Fixed(512))];
    for (k, (rate, calls)) in runs.into_iter().enumerate() {
        let base = if k % 3 == 2 { &s.heavy } else { &s.lively };
        let mut c = case(&format!("moves{k}"), rate, calls, base, if k % 2 == 0 { Sig::Hot } else { Sig::Program });
        c.secs = if matches!(calls, Calls::Fixed(4096)) { 2.0 } else { 0.5 };
        let n = s.moves.len() as f64 + 2.0;
        c.events = s.moves.iter().enumerate().map(|(j, e)| (c.secs * (j as f64 + 1.0) / n, *e)).collect();
        out.push(c);
    }
    for (k, sig) in [Sig::Quiet, Sig::Silence, Sig::Subnormal, Sig::NotFinite, Sig::Settle].into_iter().enumerate() {
        for (j, (pn, preset)) in presets.iter().enumerate() {
            let calls = if j == 2 { Calls::Ragged } else { Calls::Fixed(BLOCKS[(k + j) % 5]) };
            let mut c = case(&format!("{sig:?}-{pn}"), RATES[(k + j) % 3], calls, preset, sig);
            c.secs = if sig == Sig::Settle { 1.5 } else { 0.2 };
            out.push(c);
        }
    }
    out
}
