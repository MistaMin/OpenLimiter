//! The module under test, its presets and its hook, shared by both perf tests.
use reso_suppress::*;

pub type Unit = ResonanceSuppressor;
pub const UNIT: &str = "reso-suppress";
/// Debug and release builds keep tables of their own (NaN bits may differ between them).
pub const PROFILE: &str = if cfg!(debug_assertions) { "-debug" } else { "" };

/// Nothing happens between the blocks of a speed-table row.
pub fn between(_m: &mut Unit, _row: &str, _k: usize) {}
/// Length of a digest case unless it says otherwise, seconds.
pub const SECS: f64 = 0.3;

/// Hook 1: unmasking on (not a parameter).
pub fn hook(m: &mut Unit, h: u32) {
    if h == 1 {
        m.set_unmask(true);
    }
}

/// Every slot of `view()` is the module's own.
pub fn view_slots(_c: &super::Case) -> Option<&'static [usize]> {
    None
}

pub fn join(parts: &[&[(usize, f32)]]) -> Vec<(usize, f32)> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

/// The four focus amounts at one value.
pub fn focus_all(amount: f32) -> Vec<(usize, f32)> {
    (0..FOCUS_REGIONS).map(|r| (focus_param(r, 0), amount)).collect()
}

/// The heavy mastering preset of the module baseline: depth 100 %, hard mode, Mid-Side,
/// sharpness 80 %, selectivity 60 %, four focus bands at 50 %, mix 90 %.
pub fn heavy() -> Vec<(usize, f32)> {
    join(&[
        &[(P_DEPTH, 100.0), (P_HARD, 1.0), (P_MID_SIDE, 1.0), (P_SHARPNESS, 80.0), (P_SELECTIVITY, 60.0), (P_MIX, 90.0)],
        &focus_all(50.0),
    ])
}

/// The baseline's second variant: depth 100 % only.
pub fn depth_only() -> Vec<(usize, f32)> {
    vec![(P_DEPTH, 100.0)]
}

pub fn rows() -> Vec<super::Row<'static>> {
    vec![("idle", Vec::new(), 1.0), ("heavy", heavy(), 1.0), ("depth100", depth_only(), 1.0)]
}

/// One hop of the module per preset at 48 kHz (blocks of a hop, 512), and the transform pair
/// of 2048 points the module runs twice per hop (four times with a key).
pub fn stage_table() {
    use olm_api::Module;
    let mut text = String::from("stage | cycles per unit | instructions per unit\n");
    let fft = eq_core::fft::Fft::new(11);
    let input: Vec<eq_core::cx::C32> = (0..2048).map(|i| eq_core::cx::C32::new(((i * 7919) % 1000) as f32 * 1.0e-3 - 0.5, 0.0)).collect();
    let mut buf = input.clone();
    super::stage(&mut text, "transform pair 2048 (copy, forward, inverse)", 1000.0, || {
        for _ in 0..1000 {
            buf.copy_from_slice(&input);
            fft.forward(&mut buf);
            fft.inverse(&mut buf);
        }
        std::hint::black_box(&buf);
    });
    for (name, sets, _) in rows() {
        let mut m = Unit::default();
        for (i, v) in &sets {
            m.set_param(*i, *v);
        }
        m.prepare(48_000.0, 512);
        let src = super::programme(48_000.0, 512 * 200, 0x2545_f491, 1.0);
        let (mut l, mut r) = (src.clone(), src.clone());
        super::stage(&mut text, &format!("module {name}, one hop of 512"), 200.0, || {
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
