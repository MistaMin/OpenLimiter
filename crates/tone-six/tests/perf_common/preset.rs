//! The module under test and its presets, shared by both perf tests.
use tone_six::*;

pub type Unit = ToneSix;
pub const UNIT: &str = "tone-six";
/// Debug and release builds keep tables of their own (NaN bits may differ between them).
pub const PROFILE: &str = if cfg!(debug_assertions) { "-debug" } else { "" };

/// Nothing happens between the blocks of a speed-table row.
pub fn between(_m: &mut Unit, _row: &str, _k: usize) {}
/// Length of a digest case unless it says otherwise, seconds.
pub const SECS: f64 = 0.3;

/// No hook.
pub fn hook(_m: &mut Unit, _h: u32) {}

/// The module has no `view()`.
pub fn view_slots(_c: &super::Case) -> Option<&'static [usize]> {
    None
}

pub fn join(parts: &[&[(usize, f32)]]) -> Vec<(usize, f32)> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

/// One band field at the same value in all six bands of a channel set.
pub fn all_bands(set: usize, field: usize, v: f32) -> Vec<(usize, f32)> {
    (0..BANDS).map(|b| (band_param(set, b, field), v)).collect()
}

/// The heavy preset of the module baseline: all six bands at +6 dB, the second set at -6 dB,
/// sets unlinked, Mid/Side matrix, low cut on.
pub fn heavy() -> Vec<(usize, f32)> {
    join(&[
        &all_bands(0, F_GAIN, 6.0),
        &all_bands(1, F_GAIN, -6.0),
        &[(P_LINK, 0.0), (P_MATRIX, 1.0), (P_LOW_CUT_ON, 1.0)],
    ])
}

/// Linked sets, stereo, all six bands at +6 dB (both channels run the same filters).
pub fn linked() -> Vec<(usize, f32)> {
    all_bands(0, F_GAIN, 6.0)
}

pub fn rows() -> Vec<super::Row<'static>> {
    vec![("idle", Vec::new(), 1.0), ("heavy", heavy(), 1.0), ("linked", linked(), 1.0)]
}

/// One block of 512 of the module per preset at 48 kHz.
pub fn stage_table() {
    use olm_api::Module;
    let mut text = String::from("stage | cycles per sample | instructions per sample\n");
    for (name, sets, _) in rows() {
        let mut m = Unit::default();
        for (i, v) in &sets {
            m.set_param(*i, *v);
        }
        m.prepare(48_000.0, 512);
        let src = super::programme(48_000.0, 512 * 200, 0x2545_f491, 1.0);
        let (mut l, mut r) = (src.clone(), src.clone());
        super::stage(&mut text, &format!("module {name}"), (512 * 200) as f64, || {
            l.copy_from_slice(&src);
            r.copy_from_slice(&src);
            for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
                m.process(a, b);
            }
        });
    }
    super::stage_done(&text);
}

/// No digests beyond the module cases.
pub fn extra() -> Vec<(String, (u64, u64))> {
    Vec::new()
}
