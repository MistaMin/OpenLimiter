//! The presets and the case list both perf tests use.
use super::*;
use limiter_wall as m;

pub type Unit = m::WallLimiter;
pub const UNIT: &str = "limiter-wall";

/// The heavy mastering preset of the module baseline: Leveller style, drive 12 dB, threshold
/// -6 dB, soft clip on (Continuous curve, -3 dB), strict true peak on.
pub fn heavy() -> Vec<(usize, f32)> {
    vec![
        (m::P_STYLE, 1.0),
        (m::P_DRIVE, 12.0),
        (m::P_THRESHOLD, -6.0),
        (m::P_SOFT_CLIP, 1.0),
        (m::P_SOFT_CLIP_CURVE, 1.0),
        (m::P_SOFT_CLIP_THRESHOLD, -3.0),
        (m::P_STRICT_TRUE_PEAK, 1.0),
    ]
}

/// The second variant of the baseline: Contour style, drive 12 dB.
pub fn contour() -> Vec<(usize, f32)> {
    vec![(m::P_DRIVE, 12.0)]
}

pub fn suite() -> Suite {
    let soft = |curve: f32, db: f32| vec![(m::P_SOFT_CLIP, 1.0), (m::P_SOFT_CLIP_CURVE, curve), (m::P_SOFT_CLIP_THRESHOLD, db)];
    Suite {
        heavy: heavy(),
        lively: vec![(m::P_DRIVE, 9.0), (m::P_CEILING, -1.0)],
        options: vec![
            ("contour-manual-fast", vec![(m::P_AUTO_RELEASE, 0.0), (m::P_RELEASE, 0.01)]),
            ("contour-manual", vec![(m::P_AUTO_RELEASE, 0.0)]),
            ("contour-manual-slow", vec![(m::P_AUTO_RELEASE, 0.0), (m::P_RELEASE, 3000.0)]),
            ("profile1", vec![(m::P_PROFILE, 1.0)]),
            ("profile2", vec![(m::P_PROFILE, 2.0)]),
            ("profile3", vec![(m::P_PROFILE, 3.0)]),
            ("leveller-auto", vec![(m::P_STYLE, 1.0)]),
            ("leveller-manual", vec![(m::P_STYLE, 1.0), (m::P_AUTO_RELEASE, 0.0), (m::P_RELEASE, 50.0)]),
            ("leveller-deep", vec![(m::P_STYLE, 1.0), (m::P_DRIVE, 18.0), (m::P_THRESHOLD, -30.0)]),
            ("strict-contour", vec![(m::P_STRICT_TRUE_PEAK, 1.0)]),
            ("strict-leveller", vec![(m::P_STYLE, 1.0), (m::P_STRICT_TRUE_PEAK, 1.0)]),
            ("strict-manual", vec![(m::P_STRICT_TRUE_PEAK, 1.0), (m::P_AUTO_RELEASE, 0.0), (m::P_RELEASE, 20.0)]),
            ("clip-wide", soft(0.0, -6.0)),
            ("clip-continuous", soft(1.0, -3.0)),
            ("clip-continuous-low", soft(1.0, -20.0)),
            ("clip-narrow", soft(2.0, -12.0)),
            ("clip-leveller-strict", with(&soft(1.0, -10.0), &[(m::P_STYLE, 1.0), (m::P_STRICT_TRUE_PEAK, 1.0)])),
            ("clip-wide-leveller", with(&soft(0.0, 0.0), &[(m::P_STYLE, 1.0)])),
            ("ceiling-30", vec![(m::P_CEILING, -30.0)]),
            ("ceiling0", vec![(m::P_CEILING, 0.0)]),
            ("threshold-30", vec![(m::P_THRESHOLD, -30.0)]),
            ("drive0", vec![(m::P_DRIVE, 0.0)]),
            ("drive18", vec![(m::P_DRIVE, 18.0)]),
            ("leveller-quiet", vec![(m::P_STYLE, 1.0), (m::P_DRIVE, 0.0), (m::P_CEILING, 0.0)]),
        ],
        moves: vec![
            Ev::Set(m::P_DRIVE, 14.0),
            Ev::Set(m::P_AUTO_RELEASE, 0.0),
            Ev::Set(m::P_RELEASE, 5.0),
            Ev::Set(m::P_SOFT_CLIP, 1.0),
            Ev::Set(m::P_CEILING, -6.0),
            Ev::Set(m::P_STRICT_TRUE_PEAK, 1.0),
            Ev::Set(m::P_SOFT_CLIP_CURVE, 1.0),
            Ev::Set(m::P_DRIVE, 3.0),
            Ev::Set(m::P_STYLE, 1.0),
            Ev::Set(m::P_AUTO_RELEASE, 1.0),
            Ev::Set(m::P_SOFT_CLIP_THRESHOLD, -9.0),
            Ev::Reset,
            Ev::Set(m::P_THRESHOLD, -12.0),
            Ev::Set(m::P_SOFT_CLIP_CURVE, 2.0),
            Ev::Set(m::P_STRICT_TRUE_PEAK, 0.0),
            Ev::Set(m::P_DRIVE, 0.0),
            Ev::Set(m::P_THRESHOLD, 0.0),
            Ev::Set(m::P_STYLE, 0.0),
            Ev::Set(m::P_PROFILE, 3.0),
            Ev::Set(m::P_SOFT_CLIP, 0.0),
            Ev::Set(m::P_CEILING, -0.2),
            Ev::Set(m::P_DRIVE, 10.0),
            Ev::Set(m::P_PROFILE, 1.0),
            Ev::Set(m::P_STRICT_TRUE_PEAK, 1.0),
            Ev::Set(m::P_RELEASE, 800.0),
            Ev::Set(m::P_AUTO_RELEASE, 0.0),
            Ev::Set(m::P_DRIVE, 0.0),
            Ev::Set(m::P_CEILING, 0.0),
        ],
    }
}

/// The rows of the speed table.
pub fn rows() -> Vec<Row<'static>> {
    vec![
        ("idle", Vec::new(), 1.0),
        ("heavy", heavy(), 1.0),
        ("contour", contour(), 1.0),
        ("idle quiet", Vec::new(), 0.1),
        ("heavy quiet", heavy(), 0.1),
        ("idle strict 50 dB down", vec![(m::P_STRICT_TRUE_PEAK, 1.0)], 0.003_162_277_7),
        // the limiter on a short manual release, so that only the strict stage's release stalls
        (
            "strict 50 dB down after one reduction",
            vec![(m::P_STRICT_TRUE_PEAK, 1.0), (m::P_AUTO_RELEASE, 0.0), (m::P_RELEASE, 10.0)],
            -0.003_162_277_7,
        ),
    ]
}

/// Rows that add one stage at a time, for the cost of each stage by difference.
pub fn stages() -> Vec<Row<'static>> {
    let lev = vec![(m::P_STYLE, 1.0), (m::P_DRIVE, 12.0), (m::P_THRESHOLD, -6.0)];
    let clip = [(m::P_SOFT_CLIP, 1.0), (m::P_SOFT_CLIP_CURVE, 1.0), (m::P_SOFT_CLIP_THRESHOLD, -3.0)];
    vec![
        ("contour drive 12", contour(), 1.0),
        ("contour drive 12 + strict", with(&contour(), &[(m::P_STRICT_TRUE_PEAK, 1.0)]), 1.0),
        ("contour manual drive 12", with(&contour(), &[(m::P_AUTO_RELEASE, 0.0)]), 1.0),
        ("leveller", lev.clone(), 1.0),
        ("leveller manual", with(&lev, &[(m::P_AUTO_RELEASE, 0.0)]), 1.0),
        ("leveller + clip", with(&lev, &clip), 1.0),
        ("leveller + strict", with(&lev, &[(m::P_STRICT_TRUE_PEAK, 1.0)]), 1.0),
        ("leveller + clip + strict (heavy)", heavy(), 1.0),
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
    // Round 3: the strict stage on material under, at and over the bound below which its kernel
    // sums are not worked, at every rate it is prepared for; the last case moves the ceiling
    // (and with it the bound) while it plays.
    let strict = [(m::P_STRICT_TRUE_PEAK, 1.0)];
    let leveller = [(m::P_STRICT_TRUE_PEAK, 1.0), (m::P_STYLE, 1.0), (m::P_CEILING, -3.0)];
    let rates = [22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0];
    for (k, sig) in [Sig::Faint, Sig::Edge, Sig::Hot, Sig::Quiet].into_iter().enumerate() {
        for (j, rate) in rates.into_iter().enumerate() {
            let calls = if (k + j) % 3 == 2 { Calls::Ragged } else { Calls::Fixed(BLOCKS[(k + 2 * j) % 5]) };
            let preset: &[(usize, f32)] = if j % 2 == 0 { &strict } else { &leveller };
            let mut c = case(&format!("strict-{sig:?}-{rate}"), rate, calls, preset, sig);
            c.secs = if rate > 100_000.0 { 0.05 } else { 0.2 };
            out.push(c);
        }
    }
    let mut c = case("strict-Edge-moves", 48_000.0, Calls::Fixed(64), &strict, Sig::Edge);
    c.secs = 0.5;
    c.events = vec![(0.1, Ev::Set(m::P_CEILING, -12.0)), (0.2, Ev::Set(m::P_CEILING, -0.2)), (0.3, Ev::Reset), (0.4, Ev::Set(m::P_CEILING, -1.0))];
    out.push(c);
    out
}
