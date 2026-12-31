# OpenLimiter 1.1.0-Beta rc2 — verify and validators

Commit: `dcf783b2b48b52be657b9409de314444541cc833` (HEAD verified before the build; `git status` showed only this qa folder as untracked).
Scope: rebuild of all 5 universal macOS bundles with signing, verification, install, and format validators. No source files, commits, pushes or tags were touched. `target/openplugin-commit` was not touched.

## Summary

| Format | Validator | Result |
|---|---|---|
| VST3 | pluginval --strictness-level 10 (rerun) | PASS (SUCCESS, exit 0) |
| AU | auval -v aufx OLim Ogrd | PASS (AU VALIDATION SUCCEEDED, exit 0) |
| AU | pluginval --strictness-level 10 (rerun) | PASS (SUCCESS, exit 0) |
| CLAP | clap-validator | PASS (exit 0) |
| AAX | aax_validate.sh (DSH 2024.6.0) | FAIL (exit 1): 3 tests E_ABORTED in the validator's own code, see below |
| Bundle checks | lipo, vtool, codesign, path leaks | PASS for all 5 formats |
| PACE | wraptool verify | Signature verified (Mista Min / OpenLimiter); "signed, but not wrapped" as expected |

Overall: the bundles are good. The AAX run is not a clean pass, because three tests aborted inside the validator and did not reach the plugin.

## Build

- Command: `scripts/build.sh` with the signing env vars from the brief. Exit 0. Logs: `build.log` (first run) and `build-rebuild.log` (after the libopus cache clean).
- First run: `strings` found `/Volumes/Developer/caches/cargo-registry` paths in 5 Mach-O binaries (117 hits each), from the cached `libopus_sys` CMake build. The script's own "no build path found" check passed anyway, so it does not catch this leak.
- Fix (no source edits): removed only `build/target/aarch64-apple-darwin/release/build/libopus_sys-f12fe257bed4ab07` and `build/target/x86_64-apple-darwin/release/build/libopus_sys-c7a3eb4c4818757b`, then re-ran `scripts/build.sh`. Exit 0.
- SDK symlinks in `build/sdk-links/` were already present and pointing to the paths in the brief.

## Bundle verification (after the rebuild) — `verify-raw.log`

Binaries checked: 7 Mach-O (CLAP main + libOpenPluginARA.dylib, LV2 OpenLimiter.dylib, VST3, AU, AAX, AAX PACE `__Pace_Eden`).

- `lipo -archs`: 7/7 report `x86_64 arm64`.
- `vtool -show-build`: 7/7 `minos 11.0`.
- `codesign --verify --deep --strict`: 5/5 PASS (OpenLimiter.clap, OpenLimiter.lv2/OpenLimiter.dylib, OpenLimiter.vst3, OpenLimiter.component, OpenLimiter.aaxplugin).
- Path-leak scan (`strings -a`), `/Users/marcosdeida` and `/Volumes/Developer`: **0 hits in all 7 binaries** (before the libopus fix: 117 `/Volumes/Developer` hits in each of the 5 plug-in binaries; 0 `/Users/marcosdeida`).
- PACE: `wraptool verify --verbose --in dist/OpenLimiter.aaxplugin` → "The digital signature was verified", Signer name Mista Min, Product name OpenLimiter, Product GUID D40475D0-E72E-11F1-8EC5-005056920FF7. Then "The caller specified a flat file... The binary was signed, but not wrapped." (expected for this Signing-Only GUID). Exit 0.

## Install

Installed with `COPYFILE_DISABLE=1 ditto` into:
- `~/Library/Audio/Plug-Ins/Components/OpenLimiter.component`
- `~/Library/Audio/Plug-Ins/VST3/OpenLimiter.vst3`
- `~/Library/Audio/Plug-Ins/CLAP/OpenLimiter.clap`
- `~/Library/Audio/Plug-Ins/LV2/OpenLimiter.lv2`

Then `killall -9 AudioComponentRegistrar`; sleep 1.

## Validators

### auval — `auval.log` — PASS
- `AU VALIDATION SUCCEEDED.`, exit 0.
- 3908 PASS lines, 0 FAIL lines.

### pluginval VST3 — `pluginval-vst3.log` (first run) and `pluginval-vst3-rerun.log` (rerun) — PASS
- First run printed `SUCCESS` at 15:57 but the process did not exit. It was stopped at 16:57 (exit 143) after an hour of idle. The rerun ran alone and exited cleanly: `SUCCESS`, exit 0, 0 FAILED lines.
- Harmless noise in both logs: lilv errors for `.DS_Store` inside `~/Library/Audio/Plug-Ins/LV2`. Removing that `.DS_Store` would clear them.

### pluginval AU — `pluginval-au.log` (first run) and `pluginval-au-rerun.log` (rerun) — PASS
- First run was killed by SIGKILL (exit 137) during the sample-rate tests at 16:57. No kill was sent by this worker to that process, so the cause is unknown.
- Rerun alone: `SUCCESS`, exit 0, 0 FAILED lines. One pluginval warning: "Disabling non-main buses failed" (not a failure).

### clap-validator — `clap-validator.log` — PASS
- 44 tests run, 33 passed, 0 failed, 1 warning, 10 skipped. Exit 0.

### AAX validator — `aax-validator-run.log`, `aax-validator/` — FAIL (exit 1)
- Summary (`aax-validator/aax_validate.summary.txt`): 10 E_COMPLETED_PASS, 3 E_ABORTED, 1 SKIPPED_NEEDS_DSP_HARDWARE.
- Aborted: `info.productids`, `info.support.general`, `test.data_model`. The raw log shows the validator's own `SysInfo.rb:249` NoMethodError (`undefined method '[]' for nil:NilClass`). These tests did not get past the validator's Ruby code, so this is a validator-environment problem, not a plugin result. It still needs a rerun or a look at the validator's SysInfo on this machine before AAX can be called clean.
- `test.data_model` also logged "Test timed out before completing its target iterations".
- Parameter warnings: 70 lines "WARNING: Number of steps is high for a discrete parameter".
- `test.cycle_counts` was skipped (needs DSP hardware).

## Not part of this report

Three files appeared in this qa folder at 16:08 that this worker did not create: `full-tier.log`, `full-tier.json`, `full-tier-report.txt` (an OpenPlugin full-tier test result on this commit: PASSED, 6/6), and an empty `soak-200.log`. They were left untouched and are not used in any result above.

## Open items

1. AAX: rerun after the validator's `SysInfo.rb` failure is handled; the three aborted tests are unverified.
2. `build.sh`'s "no build path found" check did not catch the libopus leak. The check should scan for `/Volumes/Developer` as well as `/Users/`.
3. Remove the `.DS_Store` in `~/Library/Audio/Plug-Ins/LV2` to quiet the lilv errors.
