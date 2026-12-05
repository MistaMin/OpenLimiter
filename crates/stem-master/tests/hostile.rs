//! Hostile input and hard ends, from the review of 5be55ff. The first two tests are the
//! reviewer's own, unchanged but for being in one file; each failed on that commit.
//!
//! `extreme_timeline_position_does_not_panic` needs overflow checks to fail without its fix:
//! `cargo test --test hostile` (the test profile has them), not `--release`.

mod common;

use common::{model, ready, view, wait_ready, BLOCK, PAGE, RATE};
use olm_api::{Kind, Module, ParamDesc};
use std::time::{Duration, Instant};
use stem_master::{StemMaster, DRUMS, STATE_ERROR, VIEW_ACTIVE, VIEW_READY_S, VIEW_STATE};

// Review section: Parameters, state and hostile input.
// A two-frame callback at i64::MAX straddles the signed timeline boundary.
// With overflow checks enabled, processing must bypass unavailable pages without panicking.
#[test]
fn extreme_timeline_position_does_not_panic() {
    let mut module = StemMaster::with_tools(Vec::new());
    module.prepare(48_000.0, 2);
    module.set_transport(true, i64::MAX);
    let mut left = [0.125, -0.25];
    let mut right = [-0.125, 0.25];
    module.process(&mut left, &mut right);
    assert_eq!(left, [0.125, -0.25]);
    assert_eq!(right, [-0.125, 0.25]);
}

// Review section: Parameters, state and hostile input.
// Store an infinity behind a one-sample residual delay and automate the delay to zero.
// The first finite input during the tap transition must produce a finite output.
struct VariableDelay {
    samples: usize,
    previous: [f32; 2],
}

impl Module for VariableDelay {
    fn params(&self) -> &'static [ParamDesc] {
        const PARAMS: [ParamDesc; 1] = [ParamDesc::new("delay", "Delay", 0.0, 1.0, 1.0, Kind::Plain)];
        &PARAMS
    }

    fn prepare(&mut self, _: f32, _: usize) {
        self.reset();
    }

    fn reset(&mut self) {
        self.previous = [0.0; 2];
    }

    fn set_param(&mut self, _: usize, value: f32) {
        self.samples = usize::from(value >= 0.5);
    }

    fn latency(&self) -> usize {
        self.samples
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.samples == 1 {
            for (left, right) in left.iter_mut().zip(right) {
                std::mem::swap(left, &mut self.previous[0]);
                std::mem::swap(right, &mut self.previous[1]);
            }
        }
    }
}

#[test]
fn delay_transition_does_not_poison_a_finite_sample() {
    let tool = VariableDelay { samples: 1, previous: [0.0; 2] };
    let mut module = StemMaster::with_tools(vec![(DRUMS, Box::new(tool))]);
    module.set_param(module.tool_on(0).unwrap(), 1.0);
    module.prepare(48_000.0, 2);
    assert_eq!(module.latency(), 1);

    // With no stems ready, the impulse and the finite samples take the residual path.
    module.process(&mut [0.0, f32::INFINITY], &mut [0.0; 2]);
    let delay = module.params().iter().position(|p| p.id == "tool0Delay").unwrap();
    module.set_param(delay, 0.0);
    let mut left = [0.25];
    let mut right = [0.25];
    module.process(&mut left, &mut right);
    assert!(left[0].is_finite(), "finite input gave {} during the delay change", left[0]);
    assert!(right[0].is_finite());
}

/// Two frames at the largest value a float holds, over a stretch whose stems are in use, and then
/// the song again: the stems come back into use. Before, the squares of those samples were
/// infinite, the detector's averages stopped being numbers, and the gate stayed shut for good.
#[test]
fn an_absurd_sample_does_not_shut_the_gate_for_good() {
    let (mut m, l, r) = ready(24, 32);
    let (mut out_l, mut out_r) = (l.clone(), r.clone());
    let at = 6 * PAGE + 100;
    out_l[at..at + 2].fill(f32::MAX);
    out_r[at..at + 2].fill(-f32::MAX);
    let mut active = Vec::new();
    for (k, (x, y)) in out_l.chunks_mut(BLOCK).zip(out_r.chunks_mut(BLOCK)).enumerate() {
        m.set_transport(true, (k * BLOCK) as i64);
        m.process(x, y);
        active.push(view(&m)[VIEW_ACTIVE]);
    }
    assert!(out_l.iter().chain(&out_r).all(|v| v.is_finite()));
    // The page with those samples is no longer the captured input. From some pages on the stems
    // are in use again, and the output is the input.
    let back = active.iter().rposition(|a| *a < 1.0).map_or(0, |k| k + 1);
    println!("two samples of f32::MAX at block {}: the stems are in use again from block {back}", at / BLOCK);
    assert!(back <= 12 * PAGE / BLOCK, "the gate is shut until block {back} of {}", active.len());
    assert!(out_l[12 * PAGE..] == l[12 * PAGE..] && out_r[12 * PAGE..] == r[12 * PAGE..]);
}

/// Dropping the module ends its worker at once. A worker with nothing to do looks ten times a
/// second, and the drop used to wait for its next look: a host's main thread sat in that wait.
#[test]
fn dropping_the_module_does_not_wait_for_the_worker() {
    let mut modules: Vec<StemMaster> = (0..20).map(|_| StemMaster::with_tools(Vec::new())).collect();
    modules.iter_mut().for_each(|m| m.prepare(48_000.0, 64));
    // After two seconds without input a worker rests.
    std::thread::sleep(Duration::from_millis(2300));
    let start = Instant::now();
    modules.clear();
    let took = start.elapsed();
    println!("20 modules dropped while their workers rest: {:.1} ms (a tenth of a second each would be the wait for the next look)", took.as_secs_f64() * 1e3);
    assert!(took < Duration::from_millis(400), "{took:?}");
}

/// Another model: the stems of the one before are not the module's any more. They are taken
/// back, and the song is analysed again with the model that is set.
#[test]
fn a_new_model_takes_the_old_stems_back() {
    let (mut m, ..) = ready(8, 33);
    let idle = |m: &mut StemMaster, until: &dyn Fn(&[f32]) -> bool, what: &str| {
        let start = Instant::now();
        loop {
            m.set_transport(false, 0);
            m.process(&mut [0.0; 16], &mut [0.0; 16]);
            if until(&view(m)) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "{what}: view {:?}", view(m));
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    m.set_model(std::path::Path::new("/nowhere/no-model.onnx"));
    idle(&mut m, &|v| v[VIEW_READY_S] == 0.0 && v[VIEW_STATE] == STATE_ERROR as f32, "the old stems are still there");
    m.set_model(&model());
    wait_ready(&mut m, RATE, 8);
}
