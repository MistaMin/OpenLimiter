//! `ZlEngine::process_settled` against the full control pass. Two engines get the same blocks and
//! the same settings: one always makes the full pass, the other takes the shortcut whenever its
//! caller has set nothing and the engine allows it. Every output bit and the design count must
//! be the same, on any platform.

use eq_core::engine::{any_solo, BandState, ZlEngine, BANDS};
use eq_core::types::StereoMode;

struct Rng(u64);

impl Rng {
    fn block(&mut self, n: usize) -> Vec<f32> {
        (0..n)
            .map(|_| {
                self.0 ^= self.0 << 13;
                self.0 ^= self.0 >> 7;
                self.0 ^= self.0 << 17;
                ((self.0 >> 40) as f32 / (1u32 << 24) as f32 - 0.5) * 0.5
            })
            .collect()
    }
}

fn prepared(sr: f64, p: &[BandState; BANDS]) -> Box<ZlEngine> {
    let mut e = Box::<ZlEngine>::default();
    e.prepare(sr);
    e.snap_smoothers(p, any_solo(p));
    e.apply_band_targets(p, &[0.0; BANDS], true);
    e
}

/// One block the long way, as both EQ modules make it.
fn full(e: &mut ZlEngine, p: &[BandState; BANDS], ultra: bool, l: &mut [f32], r: &mut [f32]) {
    e.set_smoother_targets(p, any_solo(p));
    e.set_ultra(ultra);
    e.update_split_flags(p);
    e.set_digital_plus(0);
    e.process_segment(p, l, r, None, false, &mut |_, _, _, _, _| {});
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

#[test]
fn settled_blocks_match_the_full_pass() {
    for sr in [44_100.0, 96_000.0] {
        for block in [1usize, 7, 64, 512] {
            let mut p: [BandState; BANDS] = std::array::from_fn(BandState::new);
            let (mut a, mut b) = (prepared(sr, &p), prepared(sr, &p));
            let mut rng = Rng(0x1234_5678_9abc_def1);
            let mut ultra = false;
            let mut taken = 0;
            // Enough blocks between two moves for a 25 ms ramp to end and an idle stretch to follow.
            let gap = (0.06 * sr) as usize / block + 4;
            for k in 0..9 * gap {
                let mut set = k == 0;
                if k % gap == 0 {
                    set = true;
                    match k / gap {
                        1 => p[1].gain_db = 6.0,
                        2 => p[0].frequency = 1000.0,
                        3 => p[2].active = false,
                        4 => p[2].active = true,
                        5 => p[1].stereo = StereoMode::MidSide,
                        6 => ultra = true,
                        7 => p[0].solo = true,
                        // Set to what it is: a full pass that changes nothing.
                        _ => p[1].gain_db = 6.0,
                    }
                }
                let (mut la, mut ra) = (rng.block(block), rng.block(block));
                let (mut lb, mut rb) = (la.clone(), ra.clone());
                full(&mut b, &p, ultra, &mut lb, &mut rb);
                if set || !a.process_settled(&mut la, &mut ra) {
                    full(&mut a, &p, ultra, &mut la, &mut ra);
                } else {
                    taken += 1;
                }
                assert_eq!(bits(&la), bits(&lb), "left, {sr} Hz, block {block}, call {k}");
                assert_eq!(bits(&ra), bits(&rb), "right, {sr} Hz, block {block}, call {k}");
                assert_eq!(a.design_updates, b.design_updates, "designs, {sr} Hz, block {block}, call {k}");
            }
            assert!(taken > 9 * gap / 4, "the shortcut ran {taken} times in {} blocks", 9 * gap);
        }
    }
}

#[test]
fn only_a_pass_that_changed_nothing_settles() {
    let mut p: [BandState; BANDS] = std::array::from_fn(BandState::new);
    let mut e = prepared(48_000.0, &p);
    let (mut l, mut r) = (vec![0.1f32; 64], vec![0.1f32; 64]);
    assert!(!e.settled(), "settled before any block");
    assert!(!e.process_settled(&mut l, &mut r));
    assert_eq!(bits(&l), bits(&[0.1f32; 64]), "a refused block was touched");
    full(&mut e, &p, false, &mut l, &mut r);
    assert!(e.settled());

    // A ramp: not settled until it has ended (25 ms is 19 blocks of 64 at 48 kHz).
    p[0].gain_db = 3.0;
    let mut blocks = 0;
    loop {
        full(&mut e, &p, false, &mut l, &mut r);
        if e.settled() {
            break;
        }
        blocks += 1;
        assert!(blocks < 100, "never settled");
    }
    assert!(blocks >= 19, "settled after {blocks} blocks of a 19-block ramp");

    // A dynamic pass never settles.
    e.process_segment(&p, &mut l, &mut r, None, true, &mut |_, _, _, _, _| {});
    assert!(!e.settled());
    full(&mut e, &p, false, &mut l, &mut r);
    assert!(e.settled());

    // Every call that writes what a pass reads unsettles it, and so does a split.
    type Call = fn(&mut ZlEngine, &[BandState; BANDS]);
    let calls: [(&str, Call); 9] = [
        ("prepare", |e, _| e.prepare(48_000.0)),
        ("set_ultra", |e, _| e.set_ultra(false)),
        ("set_digital_plus", |e, _| e.set_digital_plus(0)),
        ("update_split_flags", |e, p| e.update_split_flags(p)),
        ("snap_smoothers", |e, p| e.snap_smoothers(p, false)),
        ("set_smoother_targets", |e, p| e.set_smoother_targets(p, false)),
        ("apply_band_targets", |e, p| e.apply_band_targets(p, &[0.0; BANDS], true)),
        ("settle", |e, p| e.settle(p, false)),
        ("skip_smoothers", |e, _| e.skip_smoothers(64)),
    ];
    for (name, call) in calls {
        call(&mut e, &p);
        assert!(!e.settled(), "settled after {name}");
        full(&mut e, &p, false, &mut l, &mut r);
        full(&mut e, &p, false, &mut l, &mut r);
        assert!(e.settled(), "not settled again after {name}");
    }
    e.split_engaged = true;
    assert!(!e.process_settled(&mut l, &mut r), "settled with the split engaged");
    full(&mut e, &p, false, &mut l, &mut r);
    assert!(!e.settled(), "a pass with the split engaged settled");
    e.split_engaged = false;
    full(&mut e, &p, false, &mut l, &mut r);
    assert!(e.settled());
    p[3].active = true;
    p[3].split_on = true;
    for _ in 0..40 {
        full(&mut e, &p, false, &mut l, &mut r);
    }
    assert!(!e.settled(), "settled with a split band");
}
