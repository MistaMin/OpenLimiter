//! Speed table: microseconds per block (mean and 99th percentile), cycles and instructions per
//! stereo sample of the presets at 48 kHz (blocks of 64 and 512) and 96 kHz (512). Ignored by
//! default; run with `cargo test --release --test perf_bench -- --ignored --nocapture --test-threads=1`.

mod perf_common;
use perf_common::*;

#[test]
#[ignore]
fn speed_table() {
    perf_common::speed_table(UNIT, &rows());
}

/// The cost of the stages on their own.
#[test]
#[ignore]
fn stage_table() {
    perf_common::stage_table();
}
