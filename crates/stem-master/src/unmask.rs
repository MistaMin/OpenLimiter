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

/// The index of the module's Sidechain switch.
static SIDECHAIN: LazyLock<usize> = LazyLock::new(|| ResonanceSuppressor::param_index("sidechain").unwrap_or(usize::MAX));

/// With its Sidechain switch on the Suppressor looks at its key in place of its input, and takes
/// out of its stem what rings in the key, as the module does. With Unmask on it ducks its stem
/// bin by bin where the key has energy, so that the key's stem is heard through it: the key
/// alone says where. Unmask works on its own: it uses the key whether the Sidechain switch is
/// on or not, so there is no state in which Unmask is on and nothing happens. The switch keeps
/// its value and its meaning for when Unmask is off.
#[derive(Default)]
pub(crate) struct StemSuppressor {
    module: ResonanceSuppressor,
    /// What the Sidechain switch says, and Unmask.
    sidechain: f32,
    unmask: bool,
}

impl Module for StemSuppressor {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        self.module.prepare(sample_rate, max_block);
    }

    fn reset(&mut self) {
        self.module.reset();
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if value.is_nan() || index >= PARAMS.len() {
            return;
        }
        if index + 1 == PARAMS.len() {
            self.unmask = value >= 0.5;
            self.module.set_unmask(self.unmask);
        } else if index == *SIDECHAIN {
            self.sidechain = value;
        } else {
            return self.module.set_param(index, value);
        }
        // The module uses its key when its switch is on: with Unmask it is, whatever the switch says.
        self.module.set_param(*SIDECHAIN, if self.unmask { 1.0 } else { self.sidechain });
    }

    fn latency(&self) -> usize {
        self.module.latency()
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.module.process(left, right);
    }

    fn process_keyed(&mut self, left: &mut [f32], right: &mut [f32], key_left: &[f32], key_right: &[f32]) {
        self.module.process_keyed(left, right, key_left, key_right);
    }

    fn meters(&self) -> Meters {
        self.module.meters()
    }

    fn view(&self, out: &mut [f32]) -> usize {
        self.module.view(out)
    }
}
