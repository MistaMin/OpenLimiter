//! `dynamics`: the gate/expander, the compressor and the look-ahead limiter of OpenDynamics.
//!
//! Every section is a gain multiplier and nothing else: no saturation, no clipper, no
//! waveshaping. The audio is only ever `x * g`, with `g` from an exact static curve
//! ([`curve`]) smoothed by ballistics on the gain in dB, in f64.
//!
//! Topology (feed-forward, log domain, after the published "smooth branching" detector):
//!
//! ```text
//! key -> key high-pass -> key low-pass -> rectify (peak |x|, or RMS) -> dB -> stereo link
//!     -> static curve (target gain, dB) -> [look-ahead: hold the deepest target]
//!     -> attack / release one-pole on the gain in dB -> gain
//! audio -> look-ahead delay -> x * gain -> out
//! ```
//!
//! Ballistics on the gain, not on the level, keep the static curve exact in the steady
//! state and the time constants independent of level and ratio.
#![deny(unsafe_code)]

pub mod auto;
pub mod curve;
/// Deterministic `exp` and `log10` (the owner's ruling 4): the product's one copy, the file of
/// the dynamics crates byte for byte. Its NEON pair alone allows unsafe code.
pub mod dmath;
mod detector;
pub mod gate;
pub mod keyboost;
pub mod comp;
pub mod limiter;
/// The sections' building blocks, open to the tests of the module that hosts them.
#[doc(hidden)]
pub mod parts;

pub use comp::Compressor;
pub use gate::Gate;
pub use limiter::Limiter;

/// Read-out slots every OpenDynamics section writes (the de-expander and decompressor crates
/// use the same first four).
pub mod view {
    /// Signed gain per channel, dB (negative = down), the furthest from 0 in the block.
    pub const GAIN: usize = 0;
    /// Detector level per channel, dBFS, the highest in the block.
    pub const DETECTOR: usize = 2;
    pub const LEN: usize = 4;
}

pub(crate) const FLOOR_DB: f64 = -200.0;

/// A function's last result, kept while its input repeats bit for bit: the function is then not
/// called again. For the `log10` and `exp` of a level that is held and of a gain at rest, which
/// repeat for long stretches. The same input bits give the same result, so nothing changes.
#[derive(Clone, Copy, Default)]
pub struct Kept {
    input: u64,
    output: f64,
    set: bool,
}

impl Kept {
    #[inline(always)]
    pub fn of(&mut self, input: f64, function: impl FnOnce(f64) -> f64) -> f64 {
        let bits = input.to_bits();
        if !self.set || bits != self.input {
            self.output = function(input);
            self.input = bits;
            self.set = true;
        }
        self.output
    }
}

#[inline]
pub(crate) fn db_to_lin(db: f64) -> f64 {
    (db * (std::f64::consts::LN_10 / 20.0)).exp()
}

/// `db_to_lin` with the deterministic `exp` of the owner's ruling 4: the compressor's gain alone,
/// where it measured faster in place than the system's (ruling C).
#[inline]
pub(crate) fn db_to_lin_dmath(db: f64) -> f64 {
    dmath::exp(db * (std::f64::consts::LN_10 / 20.0))
}

#[inline]
pub(crate) fn lin_to_db(v: f64) -> f64 {
    if v > 1.0e-10 {
        20.0 * v.log10()
    } else {
        FLOOR_DB
    }
}

/// `lin_to_db` with the deterministic, monotonic `log10` of the owner's ruling 4: the dB of a
/// block's largest level is then the largest of their dB, one conversion a block (ruling C: kept
/// where it measured faster in place than the system's per-sample form, the read-out maxima).
#[inline]
pub(crate) fn lin_to_db_dmath(v: f64) -> f64 {
    if v > 1.0e-10 {
        20.0 * dmath::log10(v)
    } else {
        FLOOR_DB
    }
}

#[inline]
pub(crate) fn clean(x: f64) -> f32 {
    if x.is_finite() {
        x as f32
    } else {
        0.0
    }
}
