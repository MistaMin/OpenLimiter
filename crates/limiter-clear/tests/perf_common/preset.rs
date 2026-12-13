//! The presets and the case list both perf tests use.
use super::*;
use limiter_clear as m;

pub type Unit = m::ClearLimiter;
pub const UNIT: &str = "limiter-clear";

/// The heavy mastering preset of the module baseline: input +12 dB, threshold -6 dB, knee 6 dB,
/// lift 50 %, true peak on.
pub fn heavy() -> Vec<(usize, f32)> {
    vec![(m::P_INPUT_GAIN, 12.0), (m::P_THRESHOLD, -6.0), (m::P_KNEE, 6.0), (m::P_LIFT, 50.0), (m::P_TRUE_PEAK, 1.0)]
}

pub fn suite() -> Suite {
    Suite {
        heavy: heavy(),
        lively: vec![(m::P_INPUT_GAIN, 8.0), (m::P_THRESHOLD, -3.0)],
        options: vec![
            ("attack-max", vec![(m::P_ATTACK, 1.038)]),
            ("attack-mid", vec![(m::P_ATTACK, 0.232)]),
            ("release-min", vec![(m::P_RELEASE, 0.0519)]),
            ("release-0.6", vec![(m::P_RELEASE, 0.617)]),
            ("release-87", vec![(m::P_RELEASE, 87.3)]),
            ("release-max", vec![(m::P_RELEASE, 1038.0)]),
            ("knee3", vec![(m::P_KNEE, 3.0)]),
            ("knee10", vec![(m::P_KNEE, 10.0)]),
            ("lift50", vec![(m::P_LIFT, 50.0)]),
            ("lift100", vec![(m::P_LIFT, 100.0)]),
            ("lift125", vec![(m::P_LIFT, 125.0)]),
            ("trim-6", vec![(m::P_OUTPUT_TRIM, -6.0)]),
            ("trim-18", vec![(m::P_OUTPUT_TRIM, -18.0)]),
            ("slow-off", vec![(m::P_SLOW_HOLD, 0.0)]),
            ("guard-off", vec![(m::P_PEAK_GUARD, 0.0)]),
            ("guard-off-lift100", vec![(m::P_PEAK_GUARD, 0.0), (m::P_LIFT, 100.0)]),
            ("guard-off-lift125", vec![(m::P_PEAK_GUARD, 0.0), (m::P_LIFT, 125.0)]),
            ("true-peak", vec![(m::P_TRUE_PEAK, 1.0)]),
            ("true-peak-knee-lift", vec![(m::P_TRUE_PEAK, 1.0), (m::P_KNEE, 6.0), (m::P_LIFT, 110.0)]),
            ("true-peak-slow-off", vec![(m::P_TRUE_PEAK, 1.0), (m::P_SLOW_HOLD, 0.0), (m::P_RELEASE, 301.0)]),
            ("input-18", vec![(m::P_INPUT_GAIN, -18.0)]),
            ("input18", vec![(m::P_INPUT_GAIN, 18.0)]),
            ("threshold-12", vec![(m::P_THRESHOLD, -12.0)]),
            ("threshold0", vec![(m::P_THRESHOLD, 0.0)]),
            ("unity-quiet", vec![(m::P_INPUT_GAIN, 0.0), (m::P_THRESHOLD, 0.0), (m::P_LIFT, 125.0)]),
        ],
        moves: vec![
            Ev::Set(m::P_INPUT_GAIN, 12.0),
            Ev::Set(m::P_KNEE, 6.0),
            Ev::Set(m::P_TRUE_PEAK, 1.0),
            Ev::Set(m::P_RELEASE, 0.2),
            Ev::Set(m::P_LIFT, 60.0),
            Ev::Set(m::P_THRESHOLD, -9.0),
            Ev::Set(m::P_SLOW_HOLD, 0.0),
            Ev::Set(m::P_OUTPUT_TRIM, -4.0),
            Ev::Set(m::P_ATTACK, 0.5),
            Ev::Reset,
            Ev::Set(m::P_PEAK_GUARD, 0.0),
            Ev::Set(m::P_LIFT, 125.0),
            Ev::Set(m::P_INPUT_GAIN, 0.0),
            Ev::Set(m::P_THRESHOLD, 0.0),
            Ev::Set(m::P_TRUE_PEAK, 0.0),
            Ev::Set(m::P_SLOW_HOLD, 1.0),
            Ev::Set(m::P_KNEE, 0.0),
            Ev::Set(m::P_INPUT_GAIN, 15.0),
            Ev::Set(m::P_RELEASE, 500.0),
            Ev::Set(m::P_PEAK_GUARD, 1.0),
            Ev::Set(m::P_LIFT, 0.0),
            Ev::Set(m::P_OUTPUT_TRIM, 0.0),
            Ev::Set(m::P_TRUE_PEAK, 1.0),
            Ev::Set(m::P_INPUT_GAIN, -6.0),
            Ev::Set(m::P_ATTACK, 0.0519),
            Ev::Set(m::P_THRESHOLD, -12.0),
        ],
    }
}

/// The rows of the speed table.
pub fn rows() -> Vec<Row<'static>> {
    vec![("idle", Vec::new(), 1.0), ("heavy", heavy(), 1.0), ("idle quiet", Vec::new(), 0.1), ("heavy quiet", heavy(), 0.1)]
}

/// Rows that add one stage at a time, for the cost of each stage by difference.
pub fn stages() -> Vec<Row<'static>> {
    let lively = vec![(m::P_INPUT_GAIN, 12.0), (m::P_THRESHOLD, -6.0)];
    vec![
        ("reducing (input 12, threshold -6)", lively.clone(), 1.0),
        ("reducing, slow hold off", with(&lively, &[(m::P_SLOW_HOLD, 0.0)]), 1.0),
        ("reducing + knee 6", with(&lively, &[(m::P_KNEE, 6.0)]), 1.0),
        ("reducing + knee 6 + lift 50", with(&lively, &[(m::P_KNEE, 6.0), (m::P_LIFT, 50.0)]), 1.0),
        ("reducing + true peak", with(&lively, &[(m::P_TRUE_PEAK, 1.0)]), 1.0),
        ("all of them (heavy)", heavy(), 1.0),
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
