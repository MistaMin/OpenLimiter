//! Digests of the module against the reference build (commit 5334247, before the speed work).
//!
//! Every case runs a signal through the module with one setting, one block size (or a ragged
//! run of call lengths) and maybe a schedule of parameter changes and resets, and folds the
//! bits of every output sample, `latency()`, `meters()`, `lift_db()` and `view()` of every call
//! into FNV-1a digests. The digests of the reference build are kept per target in
//! `tests/perf_bit_exact/<arch>-<os>.txt`.
//!
//! Record (only from the build a file documents):
//! `PERF_BIT_EXACT_RECORD=1 cargo test --release --test perf_bit_exact`.

mod perf_common;
use comp_dual::{index as ix, CompDual};
use perf_common::*;

fn with(base: &[(usize, f32)], more: &[(usize, f32)]) -> Vec<(usize, f32)> {
    let mut s = base.to_vec();
    s.extend_from_slice(more);
    s
}

fn cases() -> Vec<Case> {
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
    }
    // a setting that compresses, to hang the options on
    let lively = [(sp(0, ix::THRESHOLD), -30.0), (sp(1, ix::THRESHOLD), -24.0), (sp(0, ix::RATIO), 4.0), (sp(1, ix::RATIO), 8.0), (ix::LIMITER_GAIN, 6.0)];
    // every band of each set in every channel mode (the band split and which channels share it)
    for mode in 0..3 {
        for gang in 0..2 {
            for (f1, f2) in [(0, 3), (1, 2), (2, 1), (3, 0), (3, 3), (0, 0)] {
                if mode != 0 && gang == 1 {
                    continue;
                }
                let s = with(&lively, &[(ix::CHANNEL_MODE, mode as f32), (ix::GANGED_SET, gang as f32), (sp(0, ix::FILTER_TYPE), f1 as f32), (sp(1, ix::FILTER_TYPE), f2 as f32)]);
                let k = mode + gang + f1 + 2 * f2;
                out.push(case(&format!("mode{mode}-gang{gang}-bands{f1}{f2}"), RATES[k % 3], Calls::Fixed(BLOCKS[k % 5]), &s, if k % 2 == 0 { Sig::Hot } else { Sig::Program }));
            }
        }
    }
    // every limiter type, on and off, with each detector
    for det in 0..2 {
        for (ln, lim) in [("off", vec![(ix::LIMITER_ON, 0.0)]), ("t0", vec![(ix::LIMITER_TYPE, 0.0)]), ("t1", vec![(ix::LIMITER_TYPE, 1.0)]), ("t2", vec![(ix::LIMITER_TYPE, 2.0)])] {
            let s = with(&with(&lively, &[(ix::DETECTOR, det as f32), (ix::LIMITER_GAIN, 12.0)]), &lim);
            out.push(case(&format!("det{det}-lim-{ln}"), 48_000.0, Calls::Fixed(BLOCKS[(det + ln.len()) % 5]), &s, Sig::Hot));
        }
    }
    // every other option, one at a time
    let band = [(sp(0, ix::FILTER_TYPE), 1.0), (sp(1, ix::FILTER_TYPE), 2.0)];
    let options: [(&str, Vec<(usize, f32)>); 30] = [
        ("solo", with(&band, &[(ix::BAND_SOLO, 1.0)])),
        ("solo-full", vec![(ix::BAND_SOLO, 1.0)]),
        ("sum", vec![(ix::PARALLEL_MODE, 1.0)]),
        ("blend30", vec![(ix::PARALLEL_MODE, 2.0), (ix::PARALLEL_MIX, 30.0)]),
        ("blend-band", with(&band, &[(ix::PARALLEL_MODE, 2.0), (ix::PARALLEL_MIX, 55.0), (ix::CHANNEL_MODE, 1.0)])),
        ("auto-makeup", vec![(ix::AUTO_MAKEUP, 1.0)]),
        ("makeup", vec![(sp(0, ix::MAKEUP), 6.0), (sp(1, ix::MAKEUP), -6.0), (ix::CHANNEL_MODE, 1.0)]),
        ("auto-release", vec![(sp(0, ix::AUTO_RELEASE), 1.0), (sp(0, ix::AUTO_RELEASE_TIME), 30.0)]),
        ("upward", vec![(sp(0, ix::RATIO), 0.5), (sp(0, ix::THRESHOLD), -40.0)]),
        ("upward-hard", vec![(sp(0, ix::RATIO), 0.2), (sp(0, ix::SOFT_KNEE), 0.0), (sp(0, ix::THRESHOLD), -50.0)]),
        ("ratio1000", vec![(sp(0, ix::RATIO), 1000.0)]),
        ("knee0", vec![(sp(0, ix::SOFT_KNEE), 0.0)]),
        ("knee50", vec![(sp(0, ix::SOFT_KNEE), 50.0)]),
        ("lookahead5", vec![(ix::LOOKAHEAD, 5.0)]),
        ("lookahead63", vec![(ix::LOOKAHEAD, 63.0)]),
        ("rms-short", vec![(ix::DETECTOR, 1.0), (ix::RMS_TIME, 0.12)]),
        ("rms-long", vec![(ix::DETECTOR, 1.0), (ix::RMS_TIME, 8000.0)]),
        ("hold", vec![(sp(0, ix::RELEASE_DELAY), 50.0)]),
        ("fast", vec![(sp(0, ix::ATTACK), 0.02), (sp(0, ix::RELEASE_FAST), 0.02), (sp(0, ix::RELEASE_SLOW), 0.02), (sp(0, ix::RELEASE_AVERAGE), 0.02)]),
        ("slow", vec![(sp(0, ix::ATTACK), 800.0), (sp(0, ix::RELEASE_FAST), 8000.0), (sp(0, ix::RELEASE_SLOW), 8000.0)]),
        ("narrow-low", with(&band, &[(sp(0, ix::BANDWIDTH), 1.0 / 6.0), (sp(0, ix::CENTER_FREQ), 41.0)])),
        ("wide-high", with(&band, &[(sp(0, ix::BANDWIDTH), 8.0), (sp(0, ix::CENTER_FREQ), 17_740.0), (sp(1, ix::CENTER_FREQ), 9000.0)])),
        ("per-channel-linked", vec![(ix::CHANNEL_MODE, 1.0), (ix::KEY_LINK, 1.0)]),
        ("mid-side-linked", with(&band, &[(ix::CHANNEL_MODE, 2.0), (ix::KEY_LINK, 1.0)])),
        ("input-down", vec![(ix::INPUT_GAIN, -12.0), (ix::OUTPUT_GAIN, 6.0)]),
        ("input-bottom", vec![(ix::INPUT_GAIN, -60.0)]),
        ("output-bottom", vec![(ix::OUTPUT_GAIN, -60.0)]),
        ("input-up", vec![(ix::INPUT_GAIN, 12.0), (ix::LIMITER_GAIN, 30.0), (ix::LIMITER_TYPE, 2.0)]),
        ("threshold0", vec![(sp(0, ix::THRESHOLD), 0.0), (sp(1, ix::THRESHOLD), 0.0)]),
        ("gang-set2-band", vec![(ix::GANGED_SET, 1.0), (sp(1, ix::FILTER_TYPE), 0.0), (sp(1, ix::CENTER_FREQ), 2000.0)]),
    ];
    for (k, (name, more)) in options.iter().enumerate() {
        let calls = if k % 6 == 5 { Calls::Ragged } else { Calls::Fixed(BLOCKS[k % 5]) };
        out.push(case(name, RATES[k % 3], calls, &with(&lively, more), if k % 2 == 0 { Sig::Hot } else { Sig::Program }));
    }
    // the external key: with and without the key filter and the band, in every channel mode
    for (k, (name, more, keyed)) in [
        ("key", vec![(ix::KEY_SOURCE, 1.0)], true),
        ("key-absent", vec![(ix::KEY_SOURCE, 1.0)], false),
        ("key-unused", vec![(ix::KEY_SOURCE, 0.0)], true),
        ("key-band", with(&band, &[(ix::KEY_SOURCE, 1.0)]), true),
        ("key-band-filter", with(&band, &[(ix::KEY_SOURCE, 1.0), (ix::KEY_FILTER, 1.0)]), true),
        ("key-band-filter-absent", with(&band, &[(ix::KEY_SOURCE, 1.0), (ix::KEY_FILTER, 1.0)]), false),
        ("key-band-filter-pc", with(&band, &[(ix::KEY_SOURCE, 1.0), (ix::KEY_FILTER, 1.0), (ix::CHANNEL_MODE, 1.0), (ix::KEY_LINK, 1.0)]), true),
        ("key-band-filter-ms", with(&band, &[(ix::KEY_SOURCE, 1.0), (ix::KEY_FILTER, 1.0), (ix::CHANNEL_MODE, 2.0), (ix::DETECTOR, 1.0)]), true),
        ("key-half-band-ms", vec![(ix::KEY_SOURCE, 1.0), (ix::KEY_FILTER, 1.0), (ix::CHANNEL_MODE, 2.0), (sp(1, ix::FILTER_TYPE), 0.0)], true),
    ]
    .into_iter()
    .enumerate()
    {
        let calls = if k % 4 == 3 { Calls::Ragged } else { Calls::Fixed(BLOCKS[k % 5]) };
        let mut c = case(name, RATES[(k + 1) % 3], calls, &with(&lively, &more), Sig::Program);
        c.keyed = keyed;
        out.push(c);
    }
    // parameters moving while it plays
    let moves = |secs: f64| -> Vec<(f64, Ev)> {
        let ev = [
            Ev::Set(sp(0, ix::THRESHOLD), -40.0),
            Ev::Set(sp(0, ix::FILTER_TYPE), 1.0),
            Ev::Set(ix::LOOKAHEAD, 7.0),
            Ev::Set(ix::DETECTOR, 1.0),
            Ev::Set(sp(0, ix::CENTER_FREQ), 2000.0),
            Ev::Set(ix::LIMITER_TYPE, 2.0),
            Ev::Set(ix::CHANNEL_MODE, 2.0),
            Ev::Set(sp(1, ix::FILTER_TYPE), 2.0),
            Ev::Set(ix::PARALLEL_MODE, 2.0),
            Ev::Reset,
            Ev::Set(ix::PARALLEL_MIX, 40.0),
            Ev::Set(sp(0, ix::BANDWIDTH), 0.5),
            Ev::Set(ix::BAND_SOLO, 1.0),
            Ev::Set(ix::LIMITER_ON, 0.0),
            Ev::Set(ix::BAND_SOLO, 0.0),
            Ev::Set(ix::CHANNEL_MODE, 1.0),
            Ev::Set(ix::LIMITER_ON, 1.0),
            Ev::Set(ix::LIMITER_TYPE, 0.0),
            Ev::Set(sp(0, ix::FILTER_TYPE), 3.0),
            Ev::Set(ix::KEY_LINK, 1.0),
            Ev::Set(ix::AUTO_MAKEUP, 1.0),
            Ev::Set(sp(1, ix::FILTER_TYPE), 3.0),
            Ev::Set(ix::LOOKAHEAD, 0.02),
            Ev::Set(ix::CHANNEL_MODE, 0.0),
            Ev::Set(ix::DETECTOR, 0.0),
            Ev::Set(ix::INPUT_GAIN, -6.0),
            Ev::Set(sp(0, ix::RATIO), 0.5),
            Ev::Set(ix::GANGED_SET, 1.0),
            Ev::Set(ix::OUTPUT_GAIN, 3.0),
            Ev::Set(ix::PARALLEL_MODE, 1.0),
        ];
        ev.into_iter().enumerate().map(|(k, e)| (secs * (k as f64 + 1.0) / 32.0, e)).collect()
    };
    for (k, (rate, calls)) in [(48_000.0, Calls::Fixed(64)), (96_000.0, Calls::Fixed(32)), (44_100.0, Calls::Fixed(4096)), (48_000.0, Calls::Ragged), (48_000.0, Calls::Fixed(1)), (96_000.0, Calls::Fixed(512))].into_iter().enumerate() {
        let mut c = case(&format!("moves{k}"), rate, calls, &lively, if k % 2 == 0 { Sig::Hot } else { Sig::Program });
        c.secs = if matches!(calls, Calls::Fixed(4096)) { 1.5 } else { 0.5 };
        c.events = moves(c.secs);
        out.push(c);
    }
    // quiet, silent, settling and hostile input
    for (k, sig) in [Sig::Quiet, Sig::Silence, Sig::Subnormal, Sig::NotFinite, Sig::Settle].into_iter().enumerate() {
        for (pn, preset) in [("idle", Vec::new()), ("heavy", heavy()), ("lively", lively.to_vec())] {
            let calls = if pn == "lively" { Calls::Ragged } else { Calls::Fixed(BLOCKS[(k + pn.len()) % 5]) };
            let mut c = case(&format!("{sig:?}-{pn}"), RATES[(k + pn.len()) % 3], calls, &preset, sig);
            c.secs = if sig == Sig::Settle { 0.6 } else { 0.2 };
            out.push(c);
        }
    }
    out
}

#[test]
fn bit_exact_to_the_reference_build() {
    let got: Vec<(String, (u64, u64))> = cases().iter().map(|c| (c.name.clone(), digest::<CompDual>(c))).collect();
    check(env!("CARGO_MANIFEST_DIR"), &lines(&got));
}
