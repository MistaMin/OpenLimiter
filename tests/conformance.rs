//! TS-1: the conformance kit on this plugin. Debug builds run Options::quick() (the Stop hook);
//! release builds run every rate and block size (the commit tester).

use openlimiter::OpenLimiter;
use openplugin::testing::{Options, conformance};

openplugin::testing::install_allocator!();

#[test]
fn conforms() {
    let mut options = if cfg!(debug_assertions) { Options::quick() } else { Options::default() };
    // Switching modules, look-ahead or linear-phase modes changes the delay by design; the host is told.
    options.latency_depends_on_params = true;
    // Stem Mastering makes a tool when it is first switched on, on its worker thread, and tells
    // the tool's latency when the tool is there. The kit does not play in real time, so that
    // moment is bounded on the clock and not in frames (the derivation is with the constant).
    options.latency_settle_wall_ms = stem_master::LATENCY_SETTLE_WALL_MS;
    conformance(OpenLimiter::default, options).assert_pass();
}
