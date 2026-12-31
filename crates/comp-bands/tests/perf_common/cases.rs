//! The digest cases: shared by `perf_bit_exact.rs` and `perf_reference.rs`.
#![allow(clippy::type_complexity)]
use super::*;
use comp_bands::*;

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
    // a setting that works on the body of the programme signal, to hang the options on
    let lively = join(&[&all_bands(B_THRESHOLD, -14.0), &all_bands(B_RATIO, 4.0)]);
    let limiter = join(&[&[(P_BAND_LIMITER, 1.0)], &all_bands(B_CEILING, -18.0)]);
    let lift = [(P_MODE, MODE_LIFT)];
    let mut options: Vec<(String, Vec<(usize, f32)>)> = Vec::new();
    for m in 0..4 {
        options.push((format!("mode{m}"), vec![(P_MODE, m as f32)]));
        options.push((format!("mode{m}-limiter"), join(&[&[(P_MODE, m as f32)], &limiter])));
    }
    for d in 0..9 {
        options.push((format!("detector{d}"), vec![(P_DETECTOR, d as f32)]));
        options.push((format!("detector{d}-unlinked"), vec![(P_DETECTOR, d as f32), (P_MODE, MODE_PARALLEL_UNLINKED)]));
    }
    for la in [0.0, 0.4, 5.0, 15.0] {
        options.push((format!("lookahead{la}"), vec![(P_LOOKAHEAD, la)]));
        options.push((format!("lookahead{la}-fast"), join(&[&[(P_LOOKAHEAD, la)], &all_bands(B_ATTACK, 0.3), &all_bands(B_RELEASE, 20.0)])));
    }
    let more: Vec<(&str, Vec<(usize, f32)>)> = vec![
        ("limiter-fast", join(&[&limiter, &[(P_BAND_LIMITER_RELEASE, 10.0)]])),
        ("limiter-slow", join(&[&limiter, &[(P_BAND_LIMITER_RELEASE, 1000.0)]])),
        ("limiter-ceilings", join(&[&limiter, &[(band_param(0, B_CEILING), -24.0), (band_param(3, B_CEILING), 0.0)]])),
        ("limiter-unlinked", join(&[&limiter, &[(P_MODE, MODE_PARALLEL_UNLINKED)]])),
        ("wet-off", vec![(P_MODE, MODE_PARALLEL), (P_WET_GAIN, -40.0)]),
        ("wet-6", vec![(P_MODE, MODE_PARALLEL), (P_WET_GAIN, -6.0)]),
        ("wet+6", vec![(P_MODE, MODE_PARALLEL_UNLINKED), (P_WET_GAIN, 6.0)]),
        ("lift0", join(&[&lift, &all_bands(B_LIFT, 0.0)])),
        ("lift20", join(&[&lift, &all_bands(B_LIFT, 20.0)])),
        ("lift50", join(&[&lift, &all_bands(B_LIFT, 50.0)])),
        ("lift-low-threshold", join(&[&lift, &all_bands(B_THRESHOLD, -25.0), &all_bands(B_LIFT, 44.0)])),
        ("lift-guard4", join(&[&lift, &[(P_FLOOR_GUARD_RATIO, 4.0), (P_FLOOR_GUARD_THRESHOLD, -10.0)]])),
        ("lift-guard-inf", join(&[&lift, &[(P_FLOOR_GUARD_RATIO, 100.0), (P_FLOOR_GUARD_THRESHOLD, -3.0)]])),
        ("lift-guard-limiter", join(&[&lift, &limiter, &[(P_FLOOR_GUARD_RATIO, 2.0)]])),
        ("split1-off", vec![(P_SPLIT_1, 20.0)]),
        ("split2-off", vec![(P_SPLIT_2, 20.0)]),
        ("split3-off", vec![(P_SPLIT_3, 20000.0)]),
        ("split4-off", vec![(P_SPLIT_4, 20000.0)]),
        ("splits-off", vec![(P_SPLIT_1, 20.0), (P_SPLIT_2, 20.0), (P_SPLIT_3, 20000.0), (P_SPLIT_4, 20000.0)]),
        ("splits-odd", vec![(P_SPLIT_1, 4000.0), (P_SPLIT_2, 31.0), (P_SPLIT_3, 100.0), (P_SPLIT_4, 19000.0)]),
        ("ratio1", all_bands(B_RATIO, 1.0)),
        ("ratio-inf", all_bands(B_RATIO, 100.0)),
        ("attack-fast", all_bands(B_ATTACK, 0.3)),
        ("attack-slow", all_bands(B_ATTACK, 350.0)),
        ("release-fast", all_bands(B_RELEASE, 20.0)),
        ("release-slow", all_bands(B_RELEASE, 7000.0)),
        ("makeup", vec![(band_param(0, B_MAKEUP), -24.0), (band_param(2, B_MAKEUP), 12.0), (band_param(4, B_MAKEUP), 3.5)]),
        ("makeup-parallel", vec![(P_MODE, MODE_PARALLEL), (band_param(1, B_MAKEUP), -9.0), (band_param(3, B_MAKEUP), 6.0)]),
        ("solo2", vec![(band_param(2, B_SOLO), 1.0)]),
        ("solo04-limiter", join(&[&limiter, &[(band_param(0, B_SOLO), 1.0), (band_param(4, B_SOLO), 1.0)]])),
        ("bypass1", vec![(band_param(1, B_BYPASS), 1.0)]),
        ("bypass-all", all_bands(B_BYPASS, 1.0)),
        ("bypass-unlinked-limiter", join(&[&limiter, &[(P_MODE, MODE_PARALLEL_UNLINKED), (band_param(3, B_BYPASS), 1.0)]])),
        ("reference-24", vec![(P_REFERENCE, -24.0)]),
        ("reference0", vec![(P_REFERENCE, 0.0)]),
        ("thresholds-high", all_bands(B_THRESHOLD, 20.0)),
        ("thresholds-low", all_bands(B_THRESHOLD, -25.0)),
    ];
    options.extend(more.into_iter().map(|(n, s)| (n.to_string(), s)));
    for (k, (name, more)) in options.iter().enumerate() {
        let calls = if k % 6 == 5 { Calls::Ragged } else { Calls::Fixed(BLOCKS[k % 5]) };
        let sig = [Sig::Program, Sig::Hot][k % 2];
        out.push(case(name, RATES[k % 3], calls, &join(&[&lively, more]), sig));
    }
    // the external key: selected and given, selected and not given, given and not selected
    for (k, (name, src, keyed)) in [("key-ext", 1.0, true), ("key-ext-absent", 1.0, false), ("key-unused", 0.0, true)].into_iter().enumerate() {
        for mode in [MODE_DOWNWARD, MODE_PARALLEL_UNLINKED] {
            let s = join(&[&lively, &[(P_KEY_SOURCE, src), (P_MODE, mode)]]);
            let mut c = case(&format!("{name}-mode{mode}"), 48_000.0, Calls::Fixed(BLOCKS[(k + mode as usize) % 5]), &s, Sig::Program);
            c.keyed = keyed;
            out.push(c);
        }
    }
    // parameters moving while it plays
    let moves = |secs: f64| -> Vec<(f64, Ev)> {
        let ev = [
            Ev::Set(band_param(0, B_THRESHOLD), -20.0),
            Ev::Set(P_MODE, MODE_PARALLEL_UNLINKED),
            Ev::Set(band_param(1, B_RATIO), 8.0),
            Ev::Set(P_LOOKAHEAD, 3.0),
            Ev::Set(P_DETECTOR, 0.0),
            Ev::Set(P_BAND_LIMITER, 1.0),
            Ev::Set(band_param(2, B_CEILING), -20.0),
            Ev::Set(P_MODE, MODE_DOWNWARD),
            Ev::Set(P_SPLIT_1, 20.0),
            Ev::Set(P_DETECTOR, 3.0),
            Ev::Set(P_MODE, MODE_PARALLEL_UNLINKED),
            Ev::Reset,
            Ev::Set(P_SPLIT_1, 300.0),
            Ev::Set(P_SPLIT_4, 20000.0),
            Ev::Set(band_param(3, B_SOLO), 1.0),
            Ev::Set(P_MODE, MODE_LIFT),
            Ev::Set(P_FLOOR_GUARD_RATIO, 3.0),
            Ev::Set(band_param(3, B_SOLO), 0.0),
            Ev::Set(P_BAND_LIMITER, 0.0),
            Ev::Set(P_MODE, MODE_PARALLEL),
            Ev::Set(P_WET_GAIN, -12.0),
            Ev::Set(band_param(4, B_BYPASS), 1.0),
            Ev::Set(P_BAND_LIMITER, 1.0),
            Ev::Set(P_BAND_LIMITER_RELEASE, 15.0),
            Ev::Set(P_LOOKAHEAD, 15.0),
            Ev::Set(band_param(0, B_ATTACK), 0.3),
            Ev::Set(band_param(0, B_RELEASE), 20.0),
            Ev::Set(P_MODE, MODE_PARALLEL_UNLINKED),
            Ev::Set(P_REFERENCE, -20.0),
            Ev::Set(P_SPLIT_4, 6000.0),
            Ev::Set(P_MODE, MODE_DOWNWARD),
            Ev::Set(band_param(4, B_BYPASS), 0.0),
        ];
        ev.into_iter().enumerate().map(|(k, e)| (secs * (k as f64 + 1.0) / 34.0, e)).collect()
    };
    for (k, (rate, calls)) in [(48_000.0, Calls::Fixed(64)), (96_000.0, Calls::Fixed(32)), (44_100.0, Calls::Fixed(4096)), (48_000.0, Calls::Ragged), (48_000.0, Calls::Fixed(1)), (96_000.0, Calls::Fixed(512))].into_iter().enumerate() {
        let mut c = case(&format!("moves{k}"), rate, calls, &lively, if k % 2 == 0 { Sig::Program } else { Sig::Hot });
        c.secs = if matches!(calls, Calls::Fixed(4096)) { 3.0 } else { 1.0 };
        c.events = moves(c.secs);
        out.push(c);
    }
    // quiet, silent and hostile input
    let hostile: [(&str, Vec<(usize, f32)>); 7] = [
        ("idle", Vec::new()),
        ("heavy", heavy()),
        ("unlinked-limiter", join(&[&lively, &limiter, &[(P_MODE, MODE_PARALLEL_UNLINKED), (P_DETECTOR, 2.0)]])),
        ("lift-guard", join(&[&lively, &lift, &[(P_FLOOR_GUARD_RATIO, 4.0)]])),
        ("peak-ratio1", join(&[&all_bands(B_RATIO, 1.0), &[(P_DETECTOR, 0.0)]])),
        ("peak-ratio1-unlinked-limiter", join(&[&all_bands(B_RATIO, 1.0), &limiter, &[(P_DETECTOR, 0.0), (P_MODE, MODE_PARALLEL_UNLINKED)]])),
        ("crest-lift", join(&[&lively, &lift, &[(P_DETECTOR, 5.0)]])),
    ];
    for (k, sig) in [Sig::Quiet, Sig::Silence, Sig::Subnormal, Sig::NotFinite, Sig::Huge].into_iter().enumerate() {
        for (j, (pn, preset)) in hostile.iter().enumerate() {
            let calls = if j % 3 == 2 { Calls::Ragged } else { Calls::Fixed(BLOCKS[(k + j) % 5]) };
            let mut c = case(&format!("{sig:?}-{pn}"), RATES[(k + j) % 3], calls, preset, sig);
            if sig == Sig::NotFinite || sig == Sig::Huge {
                // the detectors stay dead after a non-finite sample until a reset
                c.secs = 0.6;
                c.events = vec![(0.45, Ev::Reset)];
            }
            out.push(c);
        }
    }
    // silence long enough to settle: with the default times (1.4 s), with short ones, with the
    // limiter, in the mode that keeps its memory, and with a key that is or is not silent
    let short = join(&[&lively, &all_bands(B_RELEASE, 20.0)]);
    let mut c = case("settle-default", 48_000.0, Calls::Fixed(512), &[], Sig::Settle);
    c.secs = 4.0;
    out.push(c);
    for (k, rate) in RATES.into_iter().chain(EDGE_RATES).enumerate() {
        let mut c = case(&format!("settle-short-{rate}"), rate, if k == 1 { Calls::Ragged } else { Calls::Fixed(BLOCKS[k]) }, &short, Sig::Settle);
        c.secs = 1.0;
        out.push(c);
    }
    let settle: [(&str, Vec<(usize, f32)>, bool, Sig); 6] = [
        ("limiter", join(&[&short, &limiter, &[(P_BAND_LIMITER_RELEASE, 10.0)]]), false, Sig::Hot),
        ("unlinked", join(&[&short, &[(P_MODE, MODE_PARALLEL_UNLINKED)]]), false, Sig::Hot),
        ("lift", join(&[&short, &lift]), false, Sig::Hot),
        ("lift-guard-keeps", join(&[&short, &lift, &[(P_FLOOR_GUARD_RATIO, 4.0)]]), false, Sig::Hot),
        ("key-loud", join(&[&short, &[(P_KEY_SOURCE, 1.0)]]), true, Sig::Hot),
        ("key-silent", join(&[&short, &[(P_KEY_SOURCE, 1.0)]]), true, Sig::Settle),
    ];
    for (k, (name, sets, keyed, key_sig)) in settle.into_iter().enumerate() {
        let mut c = case(&format!("settle-{name}"), 48_000.0, if k % 2 == 0 { Calls::Fixed(64) } else { Calls::Ragged }, &sets, Sig::Settle);
        c.secs = 1.0;
        c.keyed = keyed;
        c.key_sig = key_sig;
        out.push(c);
    }
    // a hostile key: NaNs of both signs, quiet and signalling with random payloads, infinities,
    // subnormals and +-MAX, as a host may pass it
    let hostile_key: [(&str, Vec<(usize, f32)>); 4] = [
        ("downward", lively.clone()),
        ("unlinked-limiter", join(&[&lively, &limiter, &[(P_MODE, MODE_PARALLEL_UNLINKED)]])),
        ("lift-guard", join(&[&lively, &lift, &[(P_FLOOR_GUARD_RATIO, 4.0)]])),
        ("peak-ratio1-unlinked", join(&[&all_bands(B_RATIO, 1.0), &[(P_DETECTOR, 0.0), (P_MODE, MODE_PARALLEL_UNLINKED)]])),
    ];
    for (k, (name, sets)) in hostile_key.iter().enumerate() {
        let mut c = case(&format!("key-hostile-{name}"), RATES[k % 3], if k == 3 { Calls::Ragged } else { Calls::Fixed(BLOCKS[k + 1]) }, &join(&[sets, &[(P_KEY_SOURCE, 1.0)]]), Sig::Program);
        c.keyed = true;
        c.key_sig = Sig::HostileKey;
        c.secs = 0.6;
        c.events = vec![(0.45, Ev::Reset)];
        out.push(c);
    }
    // a hostile main input (huge finite samples, NaNs of both signs, quiet and signalling with random
    // payloads, infinities, subnormals, +-MAX), as a slot after Sidechain Listen gets it, in every
    // mode, with the limiter on and off, alone and with a hostile key
    for m in 0..4 {
        for (j, keyed) in [false, true].into_iter().enumerate() {
            let lim: &[(usize, f32)] = if (m + j) % 2 == 0 { &limiter } else { &[] };
            let key: &[(usize, f32)] = if keyed { &[(P_KEY_SOURCE, 1.0)] } else { &[] };
            let sets = join(&[&lively, lim, key, &[(P_MODE, m as f32)]]);
            let calls = if j == 1 && m % 2 == 1 { Calls::Ragged } else { Calls::Fixed(BLOCKS[(m + 2 * j) % 5]) };
            let mut c = case(&format!("main-hostile-mode{m}-key{j}"), RATES[(m + j) % 3], calls, &sets, Sig::HostileMain);
            c.keyed = keyed;
            c.key_sig = Sig::HostileKey;
            c.secs = 0.6;
            out.push(c);
        }
    }
    // the hold after a gap with a NaN queued (review F1): ratio 1 and one key or input sample
    // whose square overflows (a NaN target), the ratio raised while the right side is loud,
    // linked for 700 samples (the right holds are not pushed), then Parallel Unlinked again
    let spike = join(&[
        &all_bands(B_RATIO, 1.0),
        &all_bands(B_THRESHOLD, -20.0),
        &all_bands(B_ATTACK, 0.3),
        &[(P_MODE, MODE_PARALLEL_UNLINKED), (P_DETECTOR, 0.0), (P_SPLIT_1, 20.0), (P_SPLIT_2, 20.0), (P_SPLIT_3, 10000.0), (P_SPLIT_4, 12000.0)],
    ]);
    let spikes = [(1, Calls::Fixed(1), true), (20, Calls::Fixed(32), true), (50, Calls::Fixed(1), true), (100, Calls::Ragged, true), (1, Calls::Fixed(1), false), (20, Calls::Fixed(64), false)];
    for (k, (q, calls, keyed)) in spikes.into_iter().enumerate() {
        let at = |s: usize| (s as f64 + 0.5) / 48_000.0;
        let sets = join(&[&spike, &[(P_KEY_SOURCE, if keyed { 1.0 } else { 0.0 })]]);
        let mut c = case(&format!("spike{k}-q{q}"), 48_000.0, calls, &sets, if keyed { Sig::Program } else { Sig::Spike(q) });
        c.keyed = keyed;
        c.key_sig = Sig::Spike(q);
        c.events = (0..BANDS).map(|b| (at(2001 + q), Ev::Set(band_param(b, B_RATIO), 8.0))).collect();
        c.events.push((at(2401 + q), Ev::Set(P_MODE, MODE_DOWNWARD)));
        c.events.push((at(3101 + q), Ev::Set(P_MODE, MODE_PARALLEL_UNLINKED)));
        out.push(c);
    }
    // low rates, where `ring - max_delay` bounds the staged chunk (8 samples at 8 kHz, 16 at
    // 16 kHz, against 32 at 32 kHz and over): the longest lookahead, fast attacks, low thresholds
    let low = join(&[&lively, &all_bands(B_THRESHOLD, -30.0), &all_bands(B_ATTACK, 0.3), &[(P_LOOKAHEAD, 15.0)]]);
    for rate in [8_000.0, 16_000.0] {
        let runs = [(Calls::Fixed(32), MODE_DOWNWARD), (Calls::Fixed(512), MODE_PARALLEL_UNLINKED), (Calls::Ragged, MODE_PARALLEL), (Calls::Fixed(64), MODE_LIFT)];
        for (k, (calls, mode)) in runs.into_iter().enumerate() {
            let lim: &[(usize, f32)] = if k % 2 == 1 { &limiter } else { &[] };
            out.push(case(&format!("low-{rate}-{k}"), rate, calls, &join(&[&low, lim, &[(P_MODE, mode)]]), [Sig::Program, Sig::Hot][k % 2]));
        }
    }
    out
}
