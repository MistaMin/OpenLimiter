//! Speed table: microseconds per block, cycles and instructions per stereo sample of the rows
//! (`perf_common::rows`) at 48 kHz (blocks of 64 and 512) and 96 kHz (512), and with
//! `PERF_SAMPLE=1` the share of the module's own code and of its tools. Ignored by default; run
//! with `cargo test --release --test perf_bench -- --ignored --nocapture --test-threads=1`.

mod perf_common;

#[test]
#[ignore]
fn speed_table() {
    perf_common::speed_table();
}
