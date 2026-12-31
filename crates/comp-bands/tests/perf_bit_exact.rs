//! Digests of the module, kept per target in `tests/perf_bit_exact/<arch>-<os>.txt`.
//!
//! Every case runs a signal through the module with one setting, one block size (or a ragged
//! run of call lengths) and maybe a schedule of parameter changes and resets, and folds the
//! bits of every output sample, `latency()`, `meters()` and `view()` of every call into FNV-1a
//! digests.
//!
//! Record (only from the build a file documents):
//! `PERF_BIT_EXACT_RECORD=1 cargo test --release --test perf_bit_exact`.

mod perf_common;
use comp_bands::BandCompressor;
use perf_common::*;

#[test]
fn bit_exact_to_the_recorded_digests() {
    let got: Vec<(String, (u64, u64))> = cases().iter().map(|c| (c.name.clone(), digest::<BandCompressor>(c))).collect();
    check(env!("CARGO_MANIFEST_DIR"), &lines(&got));
}
