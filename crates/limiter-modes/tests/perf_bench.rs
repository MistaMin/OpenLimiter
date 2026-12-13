//! Speed table: microseconds per block, cycles and instructions per stereo sample of the idle
//! (default) and the heavy preset on the programme signal, and of both on the same signal 20 dB
//! down, at 48 kHz (blocks of 64 and 512) and 96 kHz (512). Ignored by default; run with
//! `cargo test --release --test perf_bench -- --ignored --nocapture`.

mod perf_common;
use perf_common::*;

#[test]
#[ignore]
fn speed_table() {
    perf_common::speed_table::<Unit>(UNIT, &rows());
}

/// The cost of each stage by difference: rows that add one stage at a time.
#[test]
#[ignore]
fn stage_table() {
    perf_common::speed_table::<Unit>(UNIT, &stages());
}
