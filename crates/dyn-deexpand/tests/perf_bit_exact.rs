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
use dyn_deexpand::{index as ix, DeExpander};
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
                let sig = if k % 2 == 0 { Sig::Program } else { Sig::Quiet };
                out.push(case(&format!("{pn}-{rate}-b{b}"), rate, Calls::Fixed(b), &preset, sig));
            }
            out.push(case(&format!("{pn}-{rate}-ragged"), rate, Calls::Ragged, &preset, Sig::Hot));
        }
    }
    // a setting that lifts the body of the programme signal, to hang the options on
    let lively = [(ix::THRESHOLD, -10.0), (ix::RATIO, 3.0), (ix::RANGE, 18.0)];
    let options: [(&str, Vec<(usize, f32)>); 30] = [
        ("peak", vec![(ix::DETECTOR, 0.0)]),
        ("rms", vec![(ix::DETECTOR, 1.0)]),
        ("link0", vec![(ix::STEREO_LINK, 0.0)]),
        ("link35", vec![(ix::STEREO_LINK, 35.0)]),
        ("link35-peak", vec![(ix::STEREO_LINK, 35.0), (ix::DETECTOR, 0.0)]),
        ("lookahead0", vec![(ix::LOOKAHEAD, 0.0)]),
        ("lookahead10", vec![(ix::LOOKAHEAD, 10.0)]),
        ("lookahead0-peak", vec![(ix::LOOKAHEAD, 0.0), (ix::DETECTOR, 0.0)]),
        ("knee0", vec![(ix::KNEE, 0.0)]),
        ("knee24", vec![(ix::KNEE, 24.0)]),
        ("ratio1", vec![(ix::RATIO, 1.0)]),
        ("ratio8", vec![(ix::RATIO, 8.0)]),
        ("range0", vec![(ix::RANGE, 0.0)]),
        ("range36", vec![(ix::RANGE, 36.0), (ix::RATIO, 8.0)]),
        ("floor-low", vec![(ix::FLOOR, -120.0)]),
        ("floor-high", vec![(ix::FLOOR, -20.0)]),
        ("hold0", vec![(ix::HOLD, 0.0)]),
        ("hold500", vec![(ix::HOLD, 500.0)]),
        ("fast", vec![(ix::ATTACK, 0.01), (ix::RELEASE, 1.0), (ix::HOLD, 0.0)]),
        ("slow", vec![(ix::ATTACK, 100.0), (ix::RELEASE, 5000.0)]),
        ("window1", vec![(ix::DETECTOR, 1.0), (ix::DETECTOR_WINDOW, 1.0)]),
        ("window500", vec![(ix::DETECTOR, 1.0), (ix::DETECTOR_WINDOW, 500.0)]),
        ("key-hp", vec![(ix::KEY_HIGH_PASS, 300.0)]),
        ("key-lp", vec![(ix::KEY_LOW_PASS, 3000.0)]),
        ("key-both", vec![(ix::KEY_HIGH_PASS, 2000.0), (ix::KEY_LOW_PASS, 500.0), (ix::DETECTOR, 0.0)]),
        ("mix0", vec![(ix::MIX, 0.0)]),
        ("mix50", vec![(ix::MIX, 50.0)]),
        ("threshold0", vec![(ix::THRESHOLD, 0.0)]),
        ("threshold-80", vec![(ix::THRESHOLD, -80.0)]),
        ("all-up", vec![(ix::THRESHOLD, 0.0), (ix::RATIO, 8.0), (ix::RANGE, 36.0), (ix::FLOOR, -120.0), (ix::KNEE, 12.0)]),
    ];
    for (k, (name, more)) in options.iter().enumerate() {
        let calls = if k % 6 == 5 { Calls::Ragged } else { Calls::Fixed(BLOCKS[k % 5]) };
        let sig = [Sig::Program, Sig::Hot, Sig::Quiet][k % 3];
        out.push(case(name, RATES[k % 3], calls, &with(&lively, more), sig));
    }
    // the external key: selected and given, selected and not given, given and not selected
    for (k, (name, src, keyed)) in [("key-ext", 1.0, true), ("key-ext-absent", 1.0, false), ("key-unused", 0.0, true)].into_iter().enumerate() {
        for det in 0..2usize {
            let s = with(&lively, &[(ix::KEY_SOURCE, src), (ix::DETECTOR, det as f32), (ix::KEY_HIGH_PASS, 150.0)]);
            let mut c = case(&format!("{name}-det{det}"), 48_000.0, Calls::Fixed(BLOCKS[(k + det) % 5]), &s, Sig::Program);
            c.keyed = keyed;
            out.push(c);
        }
    }
    // parameters moving while it plays
    let moves = |secs: f64| -> Vec<(f64, Ev)> {
        let ev = [
            Ev::Set(ix::THRESHOLD, -20.0),
            Ev::Set(ix::RATIO, 6.0),
            Ev::Set(ix::LOOKAHEAD, 7.0),
            Ev::Set(ix::DETECTOR, 0.0),
            Ev::Set(ix::FLOOR, -40.0),
            Ev::Set(ix::KEY_HIGH_PASS, 200.0),
            Ev::Set(ix::RANGE, 30.0),
            Ev::Set(ix::DETECTOR, 1.0),
            Ev::Reset,
            Ev::Set(ix::KEY_LOW_PASS, 5000.0),
            Ev::Set(ix::LOOKAHEAD, 0.0),
            Ev::Set(ix::KNEE, 0.0),
            Ev::Set(ix::MIX, 40.0),
            Ev::Set(ix::HOLD, 0.0),
            Ev::Set(ix::STEREO_LINK, 20.0),
            Ev::Set(ix::DETECTOR_WINDOW, 80.0),
            Ev::Set(ix::KEY_HIGH_PASS, 10.0),
            Ev::Set(ix::LOOKAHEAD, 10.0),
            Ev::Set(ix::ATTACK, 5.0),
            Ev::Set(ix::RELEASE, 20.0),
            Ev::Set(ix::THRESHOLD, -5.0),
            Ev::Set(ix::FLOOR, -100.0),
        ];
        ev.into_iter().enumerate().map(|(k, e)| (secs * (k as f64 + 1.0) / 24.0, e)).collect()
    };
    for (k, (rate, calls)) in [(48_000.0, Calls::Fixed(64)), (96_000.0, Calls::Fixed(32)), (44_100.0, Calls::Fixed(4096)), (48_000.0, Calls::Ragged), (48_000.0, Calls::Fixed(1)), (96_000.0, Calls::Fixed(512))].into_iter().enumerate() {
        let mut c = case(&format!("moves{k}"), rate, calls, &lively, if k % 2 == 0 { Sig::Program } else { Sig::Hot });
        c.secs = if matches!(calls, Calls::Fixed(4096)) { 1.5 } else { 0.4 };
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
    let got: Vec<(String, (u64, u64))> = cases().iter().map(|c| (c.name.clone(), digest::<DeExpander>(c))).collect();
    check(env!("CARGO_MANIFEST_DIR"), &lines(&got));
}
