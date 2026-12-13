//! The digest cases (see `preset.rs` for what they take and why).
#![allow(clippy::type_complexity)]
use super::*;
use codec_preview::*;

pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    // A new stream before every call: every monitor, Equal loudness, every rate and block size.
    let restarted: Vec<(&str, Vec<(usize, f32)>)> = vec![
        ("codec", Vec::new()),
        ("difference", vec![(P_MONITOR, 1.0)]),
        ("original", vec![(P_MONITOR, 2.0)]),
        ("equal-codec", vec![(P_LEVEL_MATCH, 1.0)]),
        ("equal-difference", vec![(P_LEVEL_MATCH, 1.0), (P_MONITOR, 1.0)]),
        ("equal-original", vec![(P_LEVEL_MATCH, 1.0), (P_MONITOR, 2.0)]),
    ];
    for (n, (pn, preset)) in restarted.iter().enumerate() {
        for rate in RATES {
            for (k, b) in BLOCKS.into_iter().enumerate() {
                let sig = [Sig::Program, Sig::Hot, Sig::Tones][(k + n) % 3];
                let mut c = case(&format!("{pn}-{rate}-b{b}"), rate, Calls::Fixed(b), preset, sig);
                c.alternate = Some((P_BITRATE, 2.0, 5.0));
                out.push(c);
            }
            let mut c = case(&format!("{pn}-{rate}-ragged"), rate, Calls::Ragged, preset, Sig::Tones);
            c.alternate = Some((P_CODEC, 0.0, 1.0));
            out.push(c);
        }
        let mut c = case(&format!("{pn}-384000-b512"), EDGE_RATES[1], Calls::Fixed(512), preset, Sig::Hot);
        c.alternate = Some((P_BITRATE, 0.0, 7.0));
        out.push(c);
        let mut c = case(&format!("{pn}-22050-b64"), EDGE_RATES[0], Calls::Fixed(64), preset, Sig::Program);
        c.alternate = Some((P_BITRATE, 1.0, 3.0));
        out.push(c);
    }
    // Equal loudness long enough for its trim to move, hostile input
    for (k, sig) in [Sig::Program, Sig::Silence, Sig::Subnormal, Sig::NotFinite, Sig::Quiet, Sig::Settle].into_iter().enumerate() {
        let mut c = case(&format!("equal-long-{sig:?}"), RATES[k % 3], Calls::Fixed(BLOCKS[1 + k % 4]), &[(P_LEVEL_MATCH, 1.0), (P_MONITOR, (k % 3) as f32)], sig);
        c.alternate = Some((P_BITRATE, 4.0, 6.0));
        c.secs = if k == 0 { 4.0 } else { 1.0 };
        out.push(c);
    }
    // Platform level, monitor Original: the gain starts after 10 s of measurement
    for p in 1..=PLATFORMS.len() {
        let rate = RATES[p % 3];
        let calls = if p % 4 == 3 { Calls::Ragged } else { Calls::Fixed(BLOCKS[1 + p % 4]) };
        let gain = [Sig::Program, Sig::Quiet, Sig::Hot][p % 3];
        let mut c = case(&format!("platform{p}"), rate, calls, &[(P_PLATFORM, p as f32), (P_PLATFORM_LEVEL, 1.0), (P_MONITOR, 2.0)], gain);
        c.secs = if p <= 3 || p == 6 || p == 10 { 12.0 } else { 1.0 };
        out.push(c);
    }
    // level switches and the loudness reset during the run
    let mut c = case("platform-moves", 48_000.0, Calls::Fixed(64), &[(P_PLATFORM, 1.0), (P_PLATFORM_LEVEL, 1.0), (P_MONITOR, 2.0)], Sig::Program);
    c.secs = 13.0;
    c.events = vec![(10.5, Ev::Set(P_PLATFORM_LEVEL, 0.0)), (10.8, Ev::Set(P_PLATFORM_LEVEL, 1.0)), (11.5, Ev::Hook(2)), (12.0, Ev::Set(P_PLATFORM, 6.0)), (12.5, Ev::Reset)];
    out.push(c);
    let mut c = case("equal-moves", 44_100.0, Calls::Ragged, &[(P_LEVEL_MATCH, 1.0), (P_MONITOR, 2.0)], Sig::Hot);
    c.secs = 1.5;
    c.alternate = Some((P_BITRATE, 4.0, 6.0));
    c.events = vec![(0.5, Ev::Set(P_LEVEL_MATCH, 0.0)), (0.8, Ev::Set(P_LEVEL_MATCH, 1.0)), (1.0, Ev::Hook(2)), (1.2, Ev::Reset)];
    out.push(c);
    // Bounces: offline with latency, so every decoded frame is waited for and used (the codec
    // libraries' bytes, so per target). Monitors codec and difference, Equal loudness, a platform.
    for (k, (name, sets)) in [
        ("bounce-codec", vec![]),
        ("bounce-difference-equal", vec![(P_MONITOR, 1.0), (P_LEVEL_MATCH, 1.0)]),
        ("bounce-platform", vec![(P_PLATFORM, 7.0), (P_PLATFORM_LEVEL, 1.0)]),
        ("bounce-codec2-Huge", vec![(P_CODEC, 1.0), (P_LEVEL_MATCH, 1.0)]),
    ]
    .into_iter()
    .enumerate()
    {
        let sig = [Sig::Program, Sig::Tones, Sig::Hot, Sig::Huge][k];
        let calls = if k == 1 { Calls::Ragged } else { Calls::Fixed(BLOCKS[2 + k % 3]) };
        let mut c = case(name, RATES[k % 3], calls, &sets, sig);
        c.secs = 0.6;
        c.events = vec![(0.0, Ev::Hook(3))];
        out.push(c);
    }
    let mut c = case("equal-restarted-Huge", 48_000.0, Calls::Fixed(512), &[(P_LEVEL_MATCH, 1.0)], Sig::Huge);
    c.alternate = Some((P_BITRATE, 2.0, 5.0));
    out.push(c);
    // zero latency (the input passes, made finite), also offline
    for (k, sig) in [Sig::Program, Sig::NotFinite].into_iter().enumerate() {
        let mut c = case(&format!("zero-latency-{sig:?}"), RATES[k], Calls::Fixed(BLOCKS[2 + k]), &[], sig);
        c.setup = Some(1);
        out.push(c);
        let mut c = case(&format!("zero-latency-offline-{sig:?}"), RATES[k + 1], Calls::Ragged, &[(P_MONITOR, 2.0)], sig);
        c.setup = Some(1);
        c.events = vec![(0.0, Ev::Hook(3))];
        out.push(c);
    }
    out
}

/// The loudness meter alone, every reading after every call, at every rate the module takes,
/// stereo and mono, with and without true peak, the sliding window moved, resets.
pub fn extra() -> Vec<(String, (u64, u64))> {
    let mut out = Vec::new();
    let sigs = [Sig::Program, Sig::Hot, Sig::Tones, Sig::Quiet, Sig::Silence, Sig::Subnormal, Sig::NotFinite, Sig::Settle];
    let mut k = 0;
    for rate in [22_050.0f32, 44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0] {
        for (tp, stereo) in [(true, true), (false, true), (true, false)] {
            let sig = sigs[k % sigs.len()];
            let block = [1usize, 64, 512, 4096, 333][k % 5];
            let secs = if k % 4 == 0 { 6.0 } else { 1.0 };
            k += 1;
            let n = (rate as f64 * secs) as usize;
            let (l, r) = signal(sig, n, rate as f64, 0x7357 ^ n as u64);
            let mut m = Loudness::new(rate as f64);
            m.set_true_peak(tp);
            let (mut audio, mut all) = (Fnv::start(), Fnv::start());
            let mut pos = 0;
            let mut turn = 0;
            while pos < n {
                let e = (pos + block).min(n);
                if turn == 40 {
                    m.set_window(2.5);
                }
                if turn == 90 && k % 2 == 0 {
                    m.reset();
                }
                if stereo && turn % 3 == 2 {
                    let inter: Vec<f32> = (pos..e).flat_map(|i| [l[i], r[i]]).collect();
                    m.process_interleaved(&inter, 2);
                } else {
                    for i in pos..e {
                        m.process(l[i], r[i], stereo);
                    }
                }
                let g = m.readings();
                for v in [g.momentary, g.short_term, g.sliding, g.integrated, g.range, g.true_peak, g.max_momentary, g.max_short_term, g.elapsed, g.sample_peak] {
                    audio.f(v);
                }
                all.word(g.range_stable as u64);
                pos = e;
                turn += 1;
            }
            all.word(audio.0);
            out.push((format!("loudness-{rate}-tp{tp}-stereo{stereo}-{sig:?}"), (audio.0, all.0)));
        }
    }
    out
}
