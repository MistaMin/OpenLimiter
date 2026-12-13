//! Digests of the module against the reference build (commit 5334247, before the speed work).
//!
//! Every case runs a signal through the module with one setting, one block size (or a ragged
//! run of call lengths) and maybe a schedule of parameter changes and resets, and folds the
//! bits of every output sample, `latency()`, `meters()`, `lift_db()` and `view()` of every call
//! into FNV-1a digests. The digests are kept per target in
//! `tests/perf_bit_exact/<arch>-<os>.txt`: they hang on the system's maths library (the filter
//! design and the parameter conversions), so a target without a file runs the cases and
//! compares nothing.
//!
//! Record (only from the build a file documents):
//! `PERF_BIT_EXACT_RECORD=1 cargo test --release --test perf_bit_exact`.

mod perf_common;
use perf_common::*;

#[test]
fn bit_exact_to_the_reference_build() {
    let got: Vec<(String, (u64, u64))> = cases(&suite()).iter().map(|c| (c.name.clone(), digest::<Unit>(c))).collect();
    check(env!("CARGO_MANIFEST_DIR"), &lines(&got));
}
