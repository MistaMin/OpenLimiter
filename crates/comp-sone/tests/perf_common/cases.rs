//! The digest cases: shared by `perf_bit_exact.rs` and `perf_reference.rs`.
#![allow(clippy::type_complexity)]
use super::*;
use comp_sone::*;

pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    // idle and heavy at every rate, every block size and a ragged run
    for (pn, preset) in [("idle", Vec::new()), ("heavy", heavy())] {
        for rate in RATES {
            for (k, b) in BLOCKS.into_iter().enumerate() {
                let sig = if k % 2 == 0 { Sig::Program } else { Sig::Hot };
                out.push(case(&format!("{pn}-{rate}-b{b}"), rate, Calls::Fixed(b), &preset, sig));
            }
            out.push(case(&format!("{pn}-{rate}-ragged"), rate, Calls::Ragged, &preset, Sig::Hot));
        }
        out.push(case(&format!("{pn}-22050-b64"), EDGE_RATES[0], Calls::Fixed(64), &preset, Sig::Program));
        out.push(case(&format!("{pn}-384000-b512"), EDGE_RATES[1], Calls::Fixed(512), &preset, Sig::Program));
    }
    // a setting that works on the programme signal and knows its level after 0.2 s
    let lively = [(idx::THRESHOLD, -24.0), (idx::SLOW_WINDOW, 0.0), (idx::SLOW_ATTACK, 50.0), (idx::SLOW_RELEASE, 200.0)];
    let mut options: Vec<(String, Vec<(usize, f32)>)> = Vec::new();
    for m in 0..4 {
        for d in 0..2 {
            options.push((format!("mode{m}-detector{d}"), vec![(idx::MODE, m as f32), (idx::DETECTOR, d as f32)]));
        }
        options.push((format!("mode{m}-autogain"), vec![(idx::MODE, m as f32), (idx::AUTO_GAIN, 1.0), (idx::INPUT, 6.0)]));
        options.push((format!("mode{m}-mix50-delta"), vec![(idx::MODE, m as f32), (idx::MIX, 50.0), (idx::DELTA, 1.0)]));
    }
    let more: Vec<(&str, Vec<(usize, f32)>)> = vec![
        ("slow-off", vec![(idx::SLOW_ON, 0.0)]),
        ("fast-off", vec![(idx::FAST_ON, 0.0)]),
        ("both-off", vec![(idx::SLOW_ON, 0.0), (idx::FAST_ON, 0.0)]),
        ("slow-off-series", vec![(idx::SLOW_ON, 0.0), (idx::MODE, 1.0)]),
        ("fast-off-mix", vec![(idx::FAST_ON, 0.0), (idx::MODE, 3.0)]),
        ("ratios1", vec![(idx::SLOW_RATIO, 1.0), (idx::FAST_RATIO, 1.0)]),
        ("ratios-max", vec![(idx::SLOW_RATIO, 10.0), (idx::FAST_RATIO, 20.0)]),
        ("slow-attack5000", vec![(idx::SLOW_ATTACK, 5000.0)]),
        ("slow-release100", vec![(idx::SLOW_RELEASE, 100.0)]),
        ("slow-release10000", vec![(idx::SLOW_RELEASE, 10000.0)]),
        ("window400", vec![(idx::SLOW_WINDOW, 1.0)]),
        ("crest0", vec![(idx::FAST_CREST, 0.0)]),
        ("crest24", vec![(idx::FAST_CREST, 24.0)]),
        ("fast-attack0.5", vec![(idx::FAST_ATTACK, 0.5)]),
        ("fast-attack30", vec![(idx::FAST_ATTACK, 30.0)]),
        ("fast-attack3-led", vec![(idx::FAST_ATTACK, 3.0), (idx::MODE, 2.0)]),
        ("fast-release5", vec![(idx::FAST_RELEASE, 5.0)]),
        ("fast-release1000", vec![(idx::FAST_RELEASE, 1000.0)]),
        ("lookahead0", vec![(idx::FAST_LOOKAHEAD, 0.0)]),
        ("lookahead50", vec![(idx::FAST_LOOKAHEAD, 50.0), (idx::FAST_ATTACK, 2.0)]),
        ("input-24", vec![(idx::INPUT, -24.0)]),
        ("input+24", vec![(idx::INPUT, 24.0)]),
        ("input+12-autogain-delta", vec![(idx::INPUT, 12.0), (idx::AUTO_GAIN, 1.0), (idx::DELTA, 1.0)]),
        ("output-24", vec![(idx::OUTPUT, -24.0)]),
        ("output+24", vec![(idx::OUTPUT, 24.0), (idx::MIX, 30.0)]),
        ("mix0", vec![(idx::MIX, 0.0)]),
        ("mix0-autogain", vec![(idx::MIX, 0.0), (idx::AUTO_GAIN, 1.0)]),
        ("delta", vec![(idx::DELTA, 1.0)]),
        ("threshold0", vec![(idx::THRESHOLD, 0.0)]),
        ("threshold-40", vec![(idx::THRESHOLD, -40.0), (idx::AUTO_GAIN, 1.0)]),
        ("threshold-40-mix", vec![(idx::THRESHOLD, -40.0), (idx::MODE, 3.0), (idx::FAST_CREST, 2.0)]),
    ];
    options.extend(more.into_iter().map(|(n, s)| (n.to_string(), s)));
    for (k, (name, more)) in options.iter().enumerate() {
        let calls = if k % 6 == 5 { Calls::Ragged } else { Calls::Fixed(BLOCKS[k % 5]) };
        let sig = [Sig::Program, Sig::Hot][k % 2];
        out.push(case(name, RATES[k % 3], calls, &join(&[&lively, more]), sig));
    }
    // the 3 s window needs longer to know the level
    for (k, more) in [vec![(idx::SLOW_WINDOW, 2.0)], vec![(idx::SLOW_WINDOW, 2.0), (idx::MODE, 3.0), (idx::AUTO_GAIN, 1.0), (idx::THRESHOLD, -30.0)]].into_iter().enumerate() {
        let mut c = case(&format!("window3000-{k}"), RATES[k], if k == 0 { Calls::Fixed(4096) } else { Calls::Ragged }, &more, Sig::Program);
        c.secs = 4.5;
        out.push(c);
    }
    // parameters moving while it plays
    let moves = |secs: f64| -> Vec<(f64, Ev)> {
        let ev = [
            Ev::Set(idx::THRESHOLD, -30.0),
            Ev::Set(idx::MODE, 1.0),
            Ev::Set(idx::FAST_ATTACK, 2.0),
            Ev::Set(idx::FAST_LOOKAHEAD, 20.0),
            Ev::Set(idx::INPUT, 6.0),
            Ev::Set(idx::MODE, 3.0),
            Ev::Set(idx::AUTO_GAIN, 1.0),
            Ev::Set(idx::SLOW_WINDOW, 1.0),
            Ev::Set(idx::FAST_ATTACK, 30.0),
            Ev::Set(idx::DELTA, 1.0),
            Ev::Set(idx::DETECTOR, 1.0),
            Ev::Set(idx::MIX, 40.0),
            Ev::Reset,
            Ev::Set(idx::SLOW_WINDOW, 0.0),
            Ev::Set(idx::MODE, 2.0),
            Ev::Set(idx::FAST_ON, 0.0),
            Ev::Set(idx::DELTA, 0.0),
            Ev::Set(idx::OUTPUT, -6.0),
            Ev::Set(idx::FAST_ON, 1.0),
            Ev::Set(idx::SLOW_ON, 0.0),
            Ev::Set(idx::FAST_LOOKAHEAD, 100.0),
            Ev::Set(idx::FAST_ATTACK, 0.5),
            Ev::Set(idx::INPUT, 0.0),
            Ev::Set(idx::SLOW_ON, 1.0),
            Ev::Set(idx::MODE, 0.0),
            Ev::Set(idx::AUTO_GAIN, 0.0),
            Ev::Set(idx::FAST_RELEASE, 20.0),
            Ev::Set(idx::SLOW_RATIO, 8.0),
            Ev::Set(idx::DETECTOR, 0.0),
            Ev::Set(idx::MIX, 100.0),
        ];
        ev.into_iter().enumerate().map(|(k, e)| (secs * (k as f64 + 1.0) / 32.0, e)).collect()
    };
    for (k, (rate, calls)) in [(48_000.0, Calls::Fixed(64)), (96_000.0, Calls::Fixed(32)), (44_100.0, Calls::Fixed(4096)), (48_000.0, Calls::Ragged), (48_000.0, Calls::Fixed(1)), (96_000.0, Calls::Fixed(512))].into_iter().enumerate() {
        let mut c = case(&format!("moves{k}"), rate, calls, &lively, if k % 2 == 0 { Sig::Program } else { Sig::Hot });
        c.secs = 5.0;
        c.events = moves(c.secs);
        out.push(c);
    }
    // hostile main input in every mode, with both detectors; at 1 kHz the K-weighting runs away
    // until its square overflows, so the gains turn NaN and meet NaN samples at the output
    for m in 0..4 {
        for (d, rate, calls) in [(0, 1000.0, Calls::Fixed(64)), (1, 1000.0, Calls::Ragged), (0, 48_000.0, Calls::Fixed(512)), (1, 48_000.0, Calls::Fixed(32))] {
            let sets = join(&[&lively, &[(idx::MODE, m as f32), (idx::DETECTOR, d as f32)]]);
            let mut c = case(&format!("HostileMain-mode{m}-detector{d}-{rate}"), rate, calls, &sets, Sig::HostileMain);
            c.secs = if rate < 2000.0 { 40.0 } else { 3.0 };
            out.push(c);
        }
    }
    // quiet, silent, pausing and hostile input
    let hostile: [(&str, Vec<(usize, f32)>); 4] = [
        ("idle", Vec::new()),
        ("heavy", heavy()),
        ("lively-flat", join(&[&lively, &[(idx::DETECTOR, 1.0), (idx::MODE, 1.0)]])),
        ("lively-autogain-delta", join(&[&lively, &[(idx::AUTO_GAIN, 1.0), (idx::DELTA, 1.0), (idx::INPUT, -6.0), (idx::MODE, 2.0)]])),
    ];
    for (k, sig) in [Sig::Quiet, Sig::Silence, Sig::Subnormal, Sig::NotFinite, Sig::Settle, Sig::Huge].into_iter().enumerate() {
        for (j, (pn, preset)) in hostile.iter().enumerate() {
            let calls = if j % 3 == 2 { Calls::Ragged } else { Calls::Fixed(BLOCKS[(k + j) % 5]) };
            let mut c = case(&format!("{sig:?}-{pn}"), RATES[(k + j) % 3], calls, preset, sig);
            if sig == Sig::Settle {
                c.secs = 3.0;
            }
            if sig == Sig::NotFinite {
                c.events = vec![(0.9, Ev::Reset)];
            }
            out.push(c);
        }
    }
    out
}
