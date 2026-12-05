//! The module tells the latency its audio has. A setting that moves the latency is told when the
//! module's own fade has run out, 5 ms after the write, in the block in which that happens:
//! whatever the block sizes, far inside the 50 ms of audio a host test allows after a write.

mod common;

use common::*;
use eq_parametric::ParametricEq;
use olm_api::Module;

/// Writes `id` = `value` between two blocks and plays on in blocks of the sizes of `plan`
/// (cycled). Returns the samples from the end of the block of the write (the first block after
/// it) to the start of the block in which `latency()` moved, and the latency after.
fn moved_after(m: &mut ParametricEq, id: &str, value: f32, plan: &[usize]) -> (usize, usize) {
    let before = m.latency();
    set(m, id, value);
    assert_eq!(m.latency(), before, "{id}: the latency moved at the write, ahead of the audio");
    let (mut played, mut first) = (0, None);
    for k in 0..200_000 {
        let n = plan[k % plan.len()];
        let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
        m.process(&mut l, &mut r);
        let end_of_first = *first.get_or_insert(n);
        if m.latency() != before {
            return (played.max(end_of_first) - end_of_first, m.latency());
        }
        played += n;
    }
    panic!("{id}: the latency never moved from {before}");
}

#[test]
fn a_new_latency_is_told_when_the_fade_has_run_out_whatever_the_blocks() {
    // The block plans a host test uses, and two that are worst for a switch at a block's start:
    // a write in a tiny block before a huge one.
    let plans: [&[usize]; 7] = [&[1], &[7], &[64], &[333], &[4096], &[1, 4096], &[100, 4096, 3]];
    // Every setting that moves the latency, in every processing mode (0 Zero Latency, 1 Linear
    // Phase, 2 Analog, 3 Mix, 4 Analog ZL): the quality, the oversampling, a band's split, and
    // the mode itself. One after the other on one module, each once the one before is over.
    let writes: [(&str, f32); 17] = [
        ("processingMode", 1.0),
        ("linearPhaseQuality", 3.0),
        ("oversample2x", 1.0),
        ("oversample2x", 0.0),
        ("processingMode", 2.0),
        ("linearPhaseQuality", 0.0),
        ("oversample2x", 1.0),
        ("processingMode", 3.0),
        ("linearPhaseQuality", 2.0),
        ("oversample2x", 0.0),
        ("processingMode", 4.0),
        ("oversample2x", 1.0),
        ("processingMode", 0.0),
        ("b1Split", 1.0),
        ("processingMode", 1.0),
        ("b1Split", 0.0),
        ("processingMode", 0.0),
    ];
    for rate in [44_100.0f32, 48_000.0, 96_000.0] {
        let (fade, allowed) = ((0.005 * rate).round() as usize, (0.050 * rate) as usize);
        let (mut worst, mut moves) = ((0, String::new()), 0);
        for plan in plans {
            let mut m = ParametricEq::default();
            set(&mut m, "b1On", 1.0);
            m.prepare(rate, 4096);
            for (k, (id, value)) in writes.iter().enumerate() {
                // What came before is long over (the module waits up to half a second for a
                // filter): it sounds at the latency it tells.
                let n = (0.6 * rate) as usize;
                let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
                run(&mut m, &mut l, &mut r, 512);
                // The latency of the settings: what a module that has not run yet tells.
                let mut settings = ParametricEq::default();
                set(&mut settings, "b1On", 1.0);
                writes[..=k].iter().for_each(|(id, value)| set(&mut settings, id, *value));
                settings.prepare(rate, 4096);
                let (from, to) = (m.latency(), settings.latency());
                if from == to {
                    set(&mut m, id, *value);
                    continue;
                }
                let (after, now) = moved_after(&mut m, id, *value, plan);
                assert_eq!(now, to, "{rate} Hz, blocks {plan:?}, {id} to {value}: the latency of the settings");
                assert!(after <= fade, "{rate} Hz, blocks {plan:?}, {id} to {value}: the latency moved from {from} to {now} in a block that starts {after} samples after the block of the write; the fade is {fade}");
                moves += 1;
                if after >= worst.0 {
                    worst = (after, format!("{id} to {value}, {from} to {now}, blocks {plan:?}"));
                }
            }
        }
        println!("{rate} Hz: {moves} moves of the latency; at the worst it moves in a block that starts {} samples after the block of the write ({}); the fade is {fade} samples, a host test allows {allowed}", worst.0, worst.1);
        assert!(moves >= 7 * 12, "{moves} moves: the writes no longer move the latency");
    }
}
