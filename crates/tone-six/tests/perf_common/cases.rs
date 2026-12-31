//! The digest cases.
#![allow(clippy::type_complexity)]
use super::*;
use tone_six::design::SHAPE_LABELS;
use tone_six::*;

pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    // idle, heavy and linked at every rate, every block size and a ragged run
    for (pn, preset) in [("idle", Vec::new()), ("heavy", heavy()), ("linked", linked())] {
        for rate in RATES {
            for (k, b) in BLOCKS.into_iter().enumerate() {
                let sig = [Sig::Program, Sig::Hot, Sig::Tones][k % 3];
                out.push(case(&format!("{pn}-{rate}-b{b}"), rate, Calls::Fixed(b), &preset, sig));
            }
            out.push(case(&format!("{pn}-{rate}-ragged"), rate, Calls::Ragged, &preset, Sig::Tones));
        }
        out.push(case(&format!("{pn}-22050-b64"), EDGE_RATES[0], Calls::Fixed(64), &preset, Sig::Tones));
        out.push(case(&format!("{pn}-384000-b512"), EDGE_RATES[1], Calls::Fixed(512), &preset, Sig::Tones));
    }
    // every shape in every band, both sets, stereo and mid/side
    for shape in 0..SHAPE_LABELS.len() {
        for (k, (name, more)) in [
            ("lr", vec![(P_LINK, 0.0)]),
            ("ms", vec![(P_LINK, 0.0), (P_MATRIX, 1.0), (P_LOW_CUT_ON, 1.0)]),
        ]
        .into_iter()
        .enumerate()
        {
            let sets = join(&[
                &more,
                &all_bands(0, F_TYPE, shape as f32),
                &all_bands(1, F_TYPE, ((shape + 3) % SHAPE_LABELS.len()) as f32),
                &all_bands(0, F_GAIN, 9.0),
                &all_bands(1, F_GAIN, -4.5),
                &all_bands(0, F_DEPTH, -30.0),
                &all_bands(1, F_WIDTH, 0.3),
            ]);
            let i = shape * 2 + k;
            let calls = if i % 6 == 5 { Calls::Ragged } else { Calls::Fixed(BLOCKS[i % 5]) };
            out.push(case(&format!("shape{shape}-{name}"), RATES[i % 3], calls, &sets, [Sig::Tones, Sig::Hot][k]));
        }
    }
    let options: Vec<(&str, Vec<(usize, f32)>)> = vec![
        ("eq-off", join(&[&heavy(), &[(P_EQ_ON, 0.0)]])),
        ("lowcut-only", vec![(P_LOW_CUT_ON, 1.0), (P_LOW_CUT_FREQ, 200.0)]),
        ("lowcut-2hz", vec![(P_LOW_CUT_ON, 1.0), (P_LOW_CUT_FREQ, 2.0)]),
        ("ms-flat", vec![(P_MATRIX, 1.0)]),
        ("bands-off", join(&[&heavy(), &all_bands(0, F_ON, 0.0), &all_bands(1, F_ON, 0.0)])),
        ("some-off", join(&[&heavy(), &[(band_param(0, 1, F_ON), 0.0), (band_param(1, 4, F_ON), 0.0)]])),
        ("extremes", join(&[&all_bands(0, F_GAIN, 12.0), &all_bands(0, F_WIDTH, 0.02), &all_bands(0, F_FREQ, 20000.0)])),
        ("extremes-low", join(&[&all_bands(0, F_GAIN, -12.0), &all_bands(0, F_WIDTH, 4.0), &all_bands(0, F_FREQ, 20.0)])),
        ("one-band", vec![(band_param(0, 3, F_GAIN, ), 3.0)]),
    ];
    for (k, (name, more)) in options.iter().enumerate() {
        let calls = if k % 6 == 5 { Calls::Ragged } else { Calls::Fixed(BLOCKS[k % 5]) };
        out.push(case(name, RATES[k % 3], calls, more, [Sig::Tones, Sig::Program, Sig::Hot][k % 3]));
    }
    // a NaN held in the state, finite calls after it: the lanes must not take that state over
    let mut c = case("poisoned-state", 48_000.0, Calls::Fixed(3), &[(band_param(0, 0, F_GAIN), 6.0)], Sig::Poison);
    c.secs = 0.01;
    out.push(c);
    // a section's flush pending at a call boundary (the sign of the zeros after it shows it)
    let mut c = case("pending-flush", 48_000.0, Calls::Fixed(1), &[(band_param(0, 1, F_GAIN), 6.0)], Sig::ZeroTail);
    c.events = vec![(0.01, Ev::Set(band_param(0, 1, F_GAIN), 0.0))];
    c.secs = 0.3;
    out.push(c);
    // hostile input
    for (pn, preset) in [("idle", Vec::new()), ("heavy", heavy())] {
        for (k, sig) in [Sig::Silence, Sig::Subnormal, Sig::NotFinite, Sig::Huge, Sig::Quiet, Sig::Settle].into_iter().enumerate() {
            out.push(case(&format!("{pn}-{sig:?}"), RATES[k % 3], Calls::Fixed(BLOCKS[1 + k % 4]), &preset, sig));
        }
    }
    // parameter moves (glides, fades, matrix and EQ switches, shape changes) and resets
    let b = |set, band, field| band_param(set, band, field);
    let moves: Vec<(&str, Vec<(usize, f32)>, Vec<(f64, Ev)>)> = vec![
        ("move-gain", Vec::new(), vec![(0.05, Ev::Set(b(0, 2, F_GAIN), 12.0)), (0.15, Ev::Set(b(0, 2, F_GAIN), -3.0)), (0.2, Ev::Set(b(0, 2, F_GAIN), 0.0))]),
        ("move-freq", heavy(), vec![(0.05, Ev::Set(b(0, 1, F_FREQ), 4000.0)), (0.1, Ev::Set(b(1, 5, F_FREQ), 300.0))]),
        ("move-width-depth", heavy(), vec![(0.05, Ev::Set(b(0, 3, F_WIDTH), 0.1)), (0.1, Ev::Set(b(0, 3, F_TYPE), 1.0)), (0.15, Ev::Set(b(0, 3, F_DEPTH), -80.0))]),
        ("move-shape", heavy(), vec![(0.05, Ev::Set(b(0, 0, F_TYPE), 4.0)), (0.12, Ev::Set(b(1, 5, F_TYPE), 9.0)), (0.2, Ev::Set(b(0, 0, F_TYPE), 2.0))]),
        ("move-on-off", heavy(), vec![(0.05, Ev::Set(b(0, 2, F_ON), 0.0)), (0.1, Ev::Set(b(1, 2, F_ON), 0.0)), (0.2, Ev::Set(b(0, 2, F_ON), 1.0))]),
        ("move-matrix", heavy(), vec![(0.05, Ev::Set(P_MATRIX, 0.0)), (0.2, Ev::Set(P_MATRIX, 1.0))]),
        ("move-eq-on", linked(), vec![(0.05, Ev::Set(P_EQ_ON, 0.0)), (0.15, Ev::Set(P_EQ_ON, 1.0))]),
        ("move-link", heavy(), vec![(0.08, Ev::Set(P_LINK, 1.0)), (0.2, Ev::Set(P_LINK, 0.0))]),
        ("move-lowcut", heavy(), vec![(0.05, Ev::Set(P_LOW_CUT_FREQ, 150.0)), (0.12, Ev::Set(P_LOW_CUT_ON, 0.0)), (0.2, Ev::Set(P_LOW_CUT_ON, 1.0))]),
        ("move-reset", heavy(), vec![(0.05, Ev::Set(b(0, 4, F_GAIN), -12.0)), (0.07, Ev::Reset), (0.15, Ev::Set(P_MATRIX, 0.0)), (0.16, Ev::Reset)]),
        ("move-to-flat", heavy(), vec![(0.05, Ev::Set(P_LOW_CUT_ON, 0.0))]),
        ("move-garbage", heavy(), vec![(0.1, Ev::Set(b(0, 1, F_GAIN), f32::NAN)), (0.15, Ev::Set(b(0, 1, F_FREQ), 1.0e9)), (0.2, Ev::Set(99, 3.0))]),
        ("move-lowcut-long", vec![(P_LOW_CUT_ON, 1.0)], (1..=40).map(|k| (0.05 + 0.005 * k as f64, Ev::Set(P_LOW_CUT_FREQ, 20.0 + 12.0 * k as f32))).collect()),
        ("move-shelf-to-bell", vec![(b(0, 0, F_GAIN), 6.0), (b(1, 5, F_GAIN), -6.0)], vec![(0.1, Ev::Set(b(0, 0, F_TYPE), 0.0)), (0.1, Ev::Set(b(1, 5, F_TYPE), 0.0))]),
    ];
    for (k, (name, sets, events)) in moves.into_iter().enumerate() {
        let calls = if k % 4 == 3 { Calls::Ragged } else { Calls::Fixed(BLOCKS[1 + k % 4]) };
        let mut c = case(name, RATES[k % 3], calls, &sets, [Sig::Tones, Sig::Program][k % 2]);
        c.events = events;
        out.push(c);
    }
    // a whole flat setting after a move: flatten every band and the low cut
    let mut c = case("move-all-flat", 48_000.0, Calls::Fixed(64), &heavy(), Sig::Program);
    c.events = (0..BANDS).flat_map(|k| [(0.05, Ev::Set(b(0, k, F_GAIN), 0.0)), (0.05, Ev::Set(b(1, k, F_GAIN), 0.0))]).chain([(0.05, Ev::Set(P_LOW_CUT_ON, 0.0)), (0.05, Ev::Set(P_MATRIX, 0.0))]).collect();
    c.secs = 0.6;
    out.push(c);
    out
}
