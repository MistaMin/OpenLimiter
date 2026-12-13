//! Speed table: microseconds per block, cycles and instructions per stereo sample of the idle
//! (default) and the heavy preset on the programme signal, at 48 kHz (blocks of 64 and 512) and
//! 96 kHz (512). Ignored by default; run with
//! `cargo test --release --test perf_bench -- --ignored --nocapture`.

mod perf_common;
use dyn_deexpand::DeExpander;
use perf_common::*;

#[test]
#[ignore]
fn speed_table() {
    perf_common::speed_table::<DeExpander>("dyn-deexpand", &[("idle", Vec::new(), 1.0), ("heavy", heavy(), 1.0)]);
}
