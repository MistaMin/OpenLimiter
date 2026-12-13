//! The module under test, its presets and its hook, shared by both perf tests.
//!
//! What the digests take. The encoder and decoder run on the module's worker thread; in real time
//! a decoded frame is used when it has arrived and the delayed input otherwise, so which output
//! sample comes from the codec depends on the thread timing of the run, not on the code. The
//! codec's own bytes are also the libraries' (Opus, Vorbis, MP3, the system's AAC), not this
//! crate's audio-thread code, which is what the speed work changes. So the digests cover only
//! what the audio thread computes from its own input:
//! * cases that change the bitrate before every call: each change starts a new stream, and no
//!   position of a call is then late enough to be served by the codec (calls are shorter than
//!   the latency), so every monitor, the Equal loudness meters and trims and the read-outs run
//!   on the delayed input alone;
//! * cases with a platform entry and Platform level on, monitor Original and Equal loudness off:
//!   the gain follows the input meter only, and the output is the delayed input with that gain;
//!   the read-outs fed by decoded audio (true peak, overs, the band levels, late) are left out;
//! * the public loudness meter (`Loudness`) on its own, sample by sample.
//!
//! The read-outs of the codec probe (which codecs and rates this machine has, a failed stream)
//! are left out everywhere: the probe runs on its own thread.
use codec_preview::*;

pub type Unit = CodecPreview;
pub const UNIT: &str = "codec-preview";
/// Debug and release builds keep tables of their own (NaN bits may differ between them).
pub const PROFILE: &str = if cfg!(debug_assertions) { "-debug" } else { "" };
/// `idle`, `heavy` and `codec2` run as a host would, faster than real time: decoded audio reaches
/// the audio thread when the worker thread has made it, which depends on the timing of the run
/// (as in the first measurements). The `restarted` rows start a new stream before every block,
/// so that no decoded audio ever arrives and the work is the same in every build (`equal
/// restarted` runs the two Equal loudness meters on it); the cost of
/// the decoded path (the editor's band filters) is measured on its own (`bands.rs`, `bank_cost`).
/// The `bounce` rows run offline: the module waits for every decoded frame, so every position is
/// served (band filters, difference, meters on decoded audio); they are timed with the audio
/// thread's CPU clock, without the waits.
pub fn between(m: &mut Unit, row: &str, k: usize) {
    use olm_api::Module;
    match row {
        "idle restarted" => m.set_param(P_BITRATE, if k.is_multiple_of(2) { 3.0 } else { 5.0 }),
        "codec2 restarted" => m.set_param(P_BITRATE, if k.is_multiple_of(2) { 7.0 } else { 6.0 }),
        "equal restarted" => m.set_param(P_BITRATE, if k.is_multiple_of(2) { 3.0 } else { 5.0 }),
        _ if row.starts_with("bounce") && k == 0 => m.set_offline(true),
        _ => {}
    }
}
/// Length of a digest case unless it says otherwise, seconds.
pub const SECS: f64 = 0.3;

/// Hook 1: zero latency on; 2: the plug-in's loudness reset; 3: offline (a bounce: with latency
/// the module waits for every decoded frame).
pub fn hook(m: &mut Unit, h: u32) {
    use olm_api::Module;
    match h {
        1 => m.set_zero_latency(true),
        2 => m.reset_loudness(),
        3 => m.set_offline(true),
        _ => {}
    }
}

/// The slots of `view()` no worker or probe thread writes.
const OWN: [usize; 11] = [
    VIEW_PLATFORM,
    VIEW_PLATFORM_CODEC,
    VIEW_PLATFORM_RATE,
    VIEW_PLATFORM_TARGET_DB,
    VIEW_PLATFORM_MEASURED_DB,
    VIEW_PLATFORM_ELAPSED_S,
    VIEW_PLATFORM_GAIN_DB,
    VIEW_PLATFORM_FLAGS,
    VIEW_EQUAL_TRIM_DB,
    VIEW_OFFLINE_INEXACT,
    VIEW_OFFLINE_MISSED_FRAMES,
];

/// The same and the read-outs of decoded audio, which a restarted stream keeps empty.
const OWN_RESTARTED: [usize; 14 + 2 * VIEW_BANDS] = {
    let mut s = [0usize; 14 + 2 * VIEW_BANDS];
    let mut i = 0;
    while i < 11 {
        s[i] = OWN[i];
        i += 1;
    }
    s[11] = VIEW_TRUE_PEAK_DB;
    s[12] = VIEW_OVER_ZERO;
    s[13] = VIEW_OVER_MINUS_ONE;
    let mut b = 0;
    while b < 2 * VIEW_BANDS {
        s[14 + b] = VIEW_DIFFERENCE_DB + b;
        b += 1;
    }
    s
};

pub fn view_slots(c: &super::Case) -> Option<&'static [usize]> {
    Some(if c.alternate.is_some() { &OWN_RESTARTED } else { &OWN })
}

pub fn join(parts: &[&[(usize, f32)]]) -> Vec<(usize, f32)> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

/// The heavy preset of the module baseline: highest bitrate, platform entry 3, Platform level
/// and Equal loudness on.
pub fn heavy() -> Vec<(usize, f32)> {
    vec![(P_BITRATE, 7.0), (P_PLATFORM, 3.0), (P_PLATFORM_LEVEL, 1.0), (P_LEVEL_MATCH, 1.0)]
}

/// The baseline's second variant: the second codec at the highest bitrate.
pub fn second_codec() -> Vec<(usize, f32)> {
    vec![(P_CODEC, 1.0), (P_BITRATE, 7.0)]
}

pub fn rows() -> Vec<super::Row<'static>> {
    vec![
        ("idle", Vec::new(), 1.0),
        ("heavy", heavy(), 1.0),
        ("codec2", second_codec(), 1.0),
        ("idle restarted", Vec::new(), 1.0),
        ("codec2 restarted", second_codec(), 1.0),
        ("equal restarted", vec![(P_LEVEL_MATCH, 1.0)], 1.0),
        ("bounce", Vec::new(), 1.0),
        ("bounce equal", vec![(P_LEVEL_MATCH, 1.0)], 1.0),
    ]
}

/// One block of 512 of the module per preset at 48 kHz, and the loudness meter alone.
pub fn stage_table() {
    use olm_api::Module;
    let mut text = String::from("stage | cycles per sample | instructions per sample\n");
    let src = super::programme(48_000.0, 512 * 200, 0x2545_f491, 1.0);
    for tp in [true, false] {
        let mut m = Loudness::new(48_000.0);
        m.set_true_peak(tp);
        super::stage(&mut text, &format!("loudness meter, true peak {tp}"), src.len() as f64, || {
            for &x in &src {
                m.process(x, -x, true);
            }
            std::hint::black_box(m.readings());
        });
    }
    for (name, sets, _) in rows() {
        let mut m = Unit::default();
        for (i, v) in &sets {
            m.set_param(*i, *v);
        }
        m.prepare(48_000.0, 512);
        let (mut l, mut r) = (src.clone(), src.clone());
        super::stage(&mut text, &format!("module {name}"), src.len() as f64, || {
            l.copy_from_slice(&src);
            r.copy_from_slice(&src);
            for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
                m.process(a, b);
            }
        });
    }
    super::stage_done(&text);
}
