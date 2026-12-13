//! Speed table: microseconds per block, cycles and instructions per stereo sample of the idle
//! (default) and the heavy preset on the programme signal, and of both on the same signal 20 dB
//! down (under the ceiling), at 48 kHz (blocks of 64 and 512) and 96 kHz (512). Ignored by
//! default; run with `cargo test --release --test perf_bench -- --ignored --nocapture`.

mod perf_common;
use dyn_decompress::Decompressor;
use perf_common::*;

#[test]
#[ignore]
fn speed_table() {
    perf_common::speed_table::<Decompressor>(
        "dyn-decompress",
        &[("idle", Vec::new(), 1.0), ("heavy", heavy(), 1.0), ("idle quiet", Vec::new(), 0.1), ("heavy quiet", heavy(), 0.1)],
    );
}
