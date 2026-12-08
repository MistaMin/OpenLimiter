//! The door: the song handed over from another thread, without the module.

mod common;
use common::*;
use olm_api::Module;
use stem_master::*;

#[test]
fn the_door_follows_the_timeline_and_closes_with_the_module() {
    let mut m = StemMaster::default();
    m.set_model(&model());
    let door = m.door();
    assert_eq!((door.generation(), door.state()), (0, None), "nothing before prepare");
    assert!(!door.supply(0, &[0.5; 8], &[0.5; 8]));

    m.prepare(RATE, BLOCK);
    assert_eq!(door.generation(), 1);
    let (left, right) = music(4 * PAGE, 5);
    // From another thread, while the module plays nothing: the same as `supply`.
    let other = door.clone();
    std::thread::spawn(move || assert!(other.supply(0, &left, &right))).join().unwrap();
    wait_ready(&mut m, RATE, 4);
    assert_eq!(door.state(), Some(STATE_READY));
    let (left, right) = music(4 * PAGE, 5);
    m.set_param(stem_param(VOCALS, P_SOLO), 1.0);
    play(&mut m, &left, &right, 0);
    let (soloed, _) = play(&mut m, &left, &right, 0);
    assert!(soloed[PAGE..].iter().any(|x| x.abs() > 1e-3), "the stems are in use");

    // The same rate again keeps the timeline; another rate starts an empty one.
    m.prepare(RATE, BLOCK);
    assert_eq!(door.generation(), 1);
    m.prepare(RATE * 2.0, BLOCK);
    assert_eq!((door.generation(), door.state()), (2, Some(STATE_EMPTY)));

    drop(m);
    assert_eq!(door.state(), None);
    assert!(!door.supply(0, &[0.5; 8], &[0.5; 8]), "nothing once the module is gone");
}

/// A stretch handed over is not reported ready before the worker has taken it in: until then the
/// state says captured. (Observed in the ARA test under load: "ready" right after an edit's
/// hand-over, while the stems were still those of the audio before the edit.)
#[test]
fn a_stretch_handed_over_is_not_ready_before_the_worker_took_it_in() {
    let mut m = StemMaster::default();
    m.set_model(&model());
    m.prepare(RATE, BLOCK);
    let door = m.door();
    let (left, right) = music(4 * PAGE, 5);
    assert!(door.supply(0, &left, &right));
    wait_ready(&mut m, RATE, 4);
    // The worker is held back, as a loaded machine can: the hand-over waits in its inbox.
    m.stall_worker(std::time::Duration::from_millis(1500));
    let (left, right) = music(4 * PAGE, 6);
    assert!(door.supply(0, &left, &right));
    assert_eq!(door.state(), Some(STATE_CAPTURED), "handed over, not taken in yet");
    assert_eq!(view(&m)[VIEW_STATE], STATE_CAPTURED as f32, "the page is told the same");
    wait_ready(&mut m, RATE, 4);
    assert_eq!(door.state(), Some(STATE_READY));
}

/// While the feed says it is handing an edit over (in more than one stretch, the next not given
/// yet), the module does not report ready: the stems are not yet those of the whole edit.
#[test]
fn ready_waits_while_an_edit_is_being_handed_over() {
    let mut m = StemMaster::default();
    m.set_model(&model());
    m.prepare(RATE, BLOCK);
    let door = m.door();
    let (left, right) = music(4 * PAGE, 5);
    assert!(door.supply(0, &left, &right));
    wait_ready(&mut m, RATE, 4);
    door.handing(true);
    assert_eq!(door.state(), Some(STATE_CAPTURED), "an edit is being handed over");
    assert_eq!(view(&m)[VIEW_STATE], STATE_CAPTURED as f32);
    door.handing(false);
    assert_eq!(door.state(), Some(STATE_READY));
}
