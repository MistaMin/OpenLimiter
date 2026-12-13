//! Digests of the module, kept per target and profile in `tests/perf_bit_exact/`, recorded from
//! the unmodified DSP (commit 813660a, the same sources as 5334247, before the speed work).
//!
//! Every case runs a signal through the module with one setting, one block size (or a ragged
//! run of call lengths) and maybe a schedule of parameter changes and resets, and folds the
//! bits of every output sample, `latency()`, `meters()`, `lift_db()` and `view()` of every call
//! into FNV-1a digests, raw bits (a NaN with its sign and payload). One table per target and
//! profile (`<arch>-<os>.txt` release, `<arch>-<os>-debug.txt` debug).
//!
//! Record (only from the build a file documents):
//! `PERF_BIT_EXACT_RECORD=1 cargo test [--release] [--target ...] --test perf_bit_exact`.

mod perf_common;

#[test]
fn bit_exact_to_the_reference_build() {
    perf_common::run_all();
}
