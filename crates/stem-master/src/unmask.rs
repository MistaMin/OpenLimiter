//! The Suppressor as a stem has it: the module, with one switch more.

use olm_api::{Meters, Module, ParamDesc};
use reso_suppress::ResonanceSuppressor;
use std::sync::LazyLock;

/// The module's parameters and, last, Unmask.
static PARAMS: LazyLock<Vec<ParamDesc>> = LazyLock::new(|| {
    let mut params = ResonanceSuppressor::default().params().to_vec();
    params.push(ParamDesc::toggle("unmask", "Unmask", false));
    params
});

/// With its Sidechain switch on the Suppressor looks at its key in place of its input. Unmask
/// says what it does with what it sees there. Off, it takes out of its stem what rings in the
/// key, as the module does. On, it ducks its stem bin by bin where the key has energy, so that
/// the key's stem is heard through it: the key alone says where.
#[derive(Default)]
pub(crate) struct StemSuppressor(ResonanceSuppressor);

impl Module for StemSuppressor {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        self.0.prepare(sample_rate, max_block);
    }

    fn reset(&mut self) {
        self.0.reset();
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if index + 1 < PARAMS.len() {
            self.0.set_param(index, value);
        } else if index + 1 == PARAMS.len() && !value.is_nan() {
            self.0.set_unmask(value >= 0.5);
        }
    }

    fn latency(&self) -> usize {
        self.0.latency()
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.0.process(left, right);
    }

    fn process_keyed(&mut self, left: &mut [f32], right: &mut [f32], key_left: &[f32], key_right: &[f32]) {
        self.0.process_keyed(left, right, key_left, key_right);
    }

    fn meters(&self) -> Meters {
        self.0.meters()
    }

    fn view(&self, out: &mut [f32]) -> usize {
        self.0.view(out)
    }
}
