//! The digest cases.
#![allow(clippy::type_complexity)]
use super::*;
use reso_suppress::*;

pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    // idle and heavy at every rate, every block size and a ragged run
    for (pn, preset) in [("idle", Vec::new()), ("heavy", heavy()), ("depth100", depth_only())] {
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
    // Two overlapping frames' NaNs of both signs: the operand order of the overlap-add decides.
    // Release only: a debug build of the reference had the other order (release is what ships).
    if !cfg!(debug_assertions) {
        out.push(case("overlap-nan", 48_000.0, Calls::Fixed(512), &[], Sig::Spikes));
    }
    // depth 1 % on its own, hard and Mid/Side heavy with huge samples (they overflow the transform)
    out.push(case("depth1", 48_000.0, Calls::Fixed(64), &[(P_DEPTH, 1.0)], Sig::Tones));
    let mut c = case("heavy-ms-Huge", 48_000.0, Calls::Ragged, &[(P_DEPTH, 100.0), (P_HARD, 1.0), (P_MID_SIDE, 1.0), (P_MIX, 90.0)], Sig::Huge);
    c.secs = 0.5;
    out.push(c);
    let lively: Vec<(usize, f32)> = vec![(P_DEPTH, 70.0), (P_SELECTIVITY, 20.0)];
    let options: Vec<(&str, Vec<(usize, f32)>)> = vec![
        ("soft30", vec![(P_DEPTH, 30.0)]),
        ("soft100-sharp0", vec![(P_DEPTH, 100.0), (P_SHARPNESS, 0.0)]),
        ("soft100-sharp100", vec![(P_DEPTH, 100.0), (P_SHARPNESS, 100.0)]),
        ("hard50", vec![(P_DEPTH, 50.0), (P_HARD, 1.0)]),
        ("select0", vec![(P_SELECTIVITY, 0.0)]),
        ("select100", vec![(P_SELECTIVITY, 100.0)]),
        ("attack-fast", vec![(P_ATTACK, 1.0), (P_RELEASE, 20.0)]),
        ("attack-slow", vec![(P_ATTACK, 500.0), (P_RELEASE, 2000.0)]),
        ("floor-100", vec![(P_FLOOR, -100.0)]),
        ("floor-20", vec![(P_FLOOR, -20.0)]),
        ("floor0", vec![(P_FLOOR, 0.0)]),
        ("region-narrow", vec![(P_CENTRE, 100.0), (P_WIDTH, 0.1)]),
        ("region-mid", vec![(P_CENTRE, 5000.0), (P_WIDTH, 2.0)]),
        ("region-top", vec![(P_CENTRE, 20000.0), (P_WIDTH, 1.0)]),
        ("mix0", vec![(P_MIX, 0.0)]),
        ("mix50", vec![(P_MIX, 50.0)]),
        ("link0", vec![(P_LINK, 0.0)]),
        ("link50", vec![(P_LINK, 50.0)]),
        ("delta", vec![(P_DELTA, 1.0)]),
        ("midside", vec![(P_MID_SIDE, 1.0)]),
        ("midside-link0", vec![(P_MID_SIDE, 1.0), (P_LINK, 0.0)]),
        ("focus+100", focus_all(100.0)),
        ("focus-100", focus_all(-100.0)),
        ("focus-mixed", vec![(focus_param(0, 0), 100.0), (focus_param(0, 2), 40.0), (focus_param(1, 0), -60.0), (focus_param(1, 2), 0.025), (focus_param(3, 0), 0.4)]),
    ];
    for (k, (name, more)) in options.iter().enumerate() {
        let calls = if k % 6 == 5 { Calls::Ragged } else { Calls::Fixed(BLOCKS[k % 5]) };
        let sig = [Sig::Tones, Sig::Program, Sig::Hot][k % 3];
        out.push(case(name, RATES[k % 3], calls, &join(&[&lively, more]), sig));
    }
    // depth 0 with every option that does not cut: the analysis still runs
    for (k, (name, more)) in [("idle-delta", vec![(P_DELTA, 1.0)]), ("idle-midside", vec![(P_MID_SIDE, 1.0)]), ("idle-mix0", vec![(P_MIX, 0.0)])].iter().enumerate() {
        out.push(case(name, RATES[k % 3], Calls::Fixed(BLOCKS[(k + 2) % 5]), more, Sig::Tones));
    }
    // a key
    for (k, (name, more, setup, sidechain)) in [
        ("key-off", vec![(P_DEPTH, 80.0)], None, false),
        ("key-on", vec![(P_DEPTH, 80.0)], None, true),
        ("key-on-midside", vec![(P_DEPTH, 80.0), (P_MID_SIDE, 1.0)], None, true),
        ("key-unmask", vec![(P_DEPTH, 80.0), (P_FLOOR, -40.0)], Some(1), true),
        ("key-unmask-hard", vec![(P_DEPTH, 100.0), (P_HARD, 1.0), (P_FLOOR, -60.0)], Some(1), true),
        ("key-unmask-depth0", vec![(P_FLOOR, -60.0)], Some(1), true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut sets = more;
        if sidechain {
            sets.push((P_SIDECHAIN, 1.0));
        }
        let mut c = case(name, RATES[k % 3], Calls::Fixed(BLOCKS[1 + k % 4]), &sets, Sig::Program);
        c.keyed = true;
        c.key_sig = if k % 2 == 0 { Sig::Tones } else { Sig::Hot };
        c.setup = setup;
        out.push(c);
    }
    // hostile input, idle and heavy
    for (pn, preset) in [("idle", Vec::new()), ("heavy", heavy())] {
        for (k, sig) in [Sig::Silence, Sig::Subnormal, Sig::NotFinite, Sig::Quiet, Sig::Huge].into_iter().enumerate() {
            out.push(case(&format!("{pn}-{sig:?}"), RATES[k % 3], Calls::Fixed(BLOCKS[1 + k % 4]), &preset, sig));
        }
        let mut c = case(&format!("{pn}-NotFinite-key"), 48_000.0, Calls::Ragged, &join(&[&preset, &[(P_SIDECHAIN, 1.0)]]), Sig::Tones);
        c.keyed = true;
        c.key_sig = Sig::NotFinite;
        out.push(c);
    }
    // silence-settle: the run of silence passes the settle time (release 20 ms: 0.84 s)
    for (k, (name, more)) in [("settle-idle", vec![(P_RELEASE, 20.0)]), ("settle-heavy", join(&[&heavy(), &[(P_RELEASE, 20.0)]]))].iter().enumerate() {
        let mut c = case(name, RATES[k], Calls::Fixed(BLOCKS[2 + k]), more, Sig::Settle);
        c.secs = 3.0;
        out.push(c);
        let mut c = case(&format!("{name}-key"), RATES[k + 1], Calls::Ragged, &join(&[more, &[(P_SIDECHAIN, 1.0)]]), Sig::Settle);
        c.secs = 3.0;
        c.keyed = true;
        c.key_sig = Sig::Settle;
        out.push(c);
    }
    // parameter moves and resets during the run
    let moves: Vec<(&str, Vec<(usize, f32)>, Vec<(f64, Ev)>)> = vec![
        ("move-depth-up", Vec::new(), vec![(0.1, Ev::Set(P_DEPTH, 100.0)), (0.2, Ev::Set(P_HARD, 1.0))]),
        ("move-depth-down", heavy(), vec![(0.1, Ev::Set(P_DEPTH, 0.0)), (0.25, Ev::Set(P_DEPTH, 40.0))]),
        ("move-depth-down-long", vec![(P_DEPTH, 100.0), (P_RELEASE, 2000.0)], vec![(0.08, Ev::Set(P_DEPTH, 0.0))]),
        ("move-midside", lively.clone(), vec![(0.07, Ev::Set(P_MID_SIDE, 1.0)), (0.2, Ev::Set(P_MID_SIDE, 0.0))]),
        ("move-reset", heavy(), vec![(0.1, Ev::Reset), (0.2, Ev::Set(P_MIX, 30.0))]),
        ("move-focus", lively.clone(), vec![(0.05, Ev::Set(focus_param(2, 0), 80.0)), (0.12, Ev::Set(focus_param(2, 1), 500.0)), (0.2, Ev::Set(focus_param(2, 0), 0.0))]),
        ("move-release", lively.clone(), vec![(0.1, Ev::Set(P_RELEASE, 20.0)), (0.2, Ev::Set(P_ATTACK, 300.0))]),
        ("move-delta", lively.clone(), vec![(0.1, Ev::Set(P_DELTA, 1.0)), (0.2, Ev::Set(P_DELTA, 0.0))]),
        ("move-link", lively.clone(), vec![(0.1, Ev::Set(P_LINK, 0.0)), (0.2, Ev::Set(P_LINK, 70.0))]),
        ("move-garbage", lively.clone(), vec![(0.1, Ev::Set(P_DEPTH, f32::NAN)), (0.15, Ev::Set(P_MIX, 1.0e9)), (0.2, Ev::Set(P_ATTACK, -5.0))]),
        ("move-depth-1", Vec::new(), vec![(0.05, Ev::Set(P_DEPTH, 1.0)), (0.2, Ev::Set(P_HARD, 1.0))]),
        ("move-width", lively.clone(), vec![(0.05, Ev::Set(P_CENTRE, 3000.0)), (0.1, Ev::Set(P_WIDTH, 0.3)), (0.15, Ev::Set(P_WIDTH, 3.0))]),
        ("move-centre", lively.clone(), vec![(0.05, Ev::Set(P_WIDTH, 0.5)), (0.1, Ev::Set(P_CENTRE, 300.0)), (0.15, Ev::Set(P_CENTRE, 8000.0))]),
    ];
    for (k, (name, sets, events)) in moves.into_iter().enumerate() {
        let calls = if k % 4 == 3 { Calls::Ragged } else { Calls::Fixed(BLOCKS[1 + k % 4]) };
        let mut c = case(name, RATES[k % 3], calls, &sets, [Sig::Tones, Sig::Program][k % 2]);
        c.events = events;
        out.push(c);
    }
    out
}
