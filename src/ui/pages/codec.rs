//! The page for the "codec" module. A stub on the generic grid until its own page is built.
use super::Generic;
use crate::ui::page::Page;

pub fn page(count: usize) -> Box<dyn Page> {
    Box::new(Generic::new(count, &[]))
}

/// `(listens to the sidechain key, output can pass its ceiling)`: a decoded signal can overshoot.
pub fn chip_flags(_values: &[f32]) -> (bool, bool) {
    (false, true)
}
