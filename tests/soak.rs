//! TS-2 and TS-3. Ignored in a plain `cargo test`; the commit tester runs them with `--ignored`.
//! OPENPLUGIN_SOAK_SEEDS sets the number of seeds (24 per commit, 200 for a release).

use openlimiter::OpenLimiter;
use openplugin::testing::{Options, conformance};

openplugin::testing::install_allocator!();

fn seeds() -> u64 {
    std::env::var("OPENPLUGIN_SOAK_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(24)
}

#[test]
#[ignore]
fn soak_many_seeds() {
    for seed in 1..=seeds() {
        let report = conformance(OpenLimiter::default, Options {
            fuzz_sessions: 12,
            latency_depends_on_params: true,
            // As in the conformance run: a stem tool made on demand tells its latency when it is made.
            latency_settle_wall_ms: stem_master::LATENCY_SETTLE_WALL_MS,
            ..Options::default()
        }.with_seed(seed));
        assert!(report.passed(), "seed {seed}:\n{report}");
    }
}

#[test]
#[ignore]
fn fuzz_strict() {
    // Switching modules, look-ahead or linear-phase modes changes the delay by design; the host is told.
    let options = Options {
        fuzz_sessions: 32,
        strict_hostile_output: true,
        strict_denormals: true,
        latency_depends_on_params: true,
        latency_settle_wall_ms: stem_master::LATENCY_SETTLE_WALL_MS,
        ..Options::default()
    };
    conformance(OpenLimiter::default, options).assert_pass();
}
