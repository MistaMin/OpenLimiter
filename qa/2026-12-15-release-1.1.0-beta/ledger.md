# OpenLimiter 1.1.0-Beta release

**Source:** `dcf783b` for every platform (clean tree), OpenPluginSDK `b90dfbd`. The later release commit adds this record and `RELEASE_NOTES.md` only.

| Platform | Where | Output |
|---|---|---|
| macOS | this Mac (arm64), `scripts/build.sh`, release, universal arm64 + x86_64, minos 11.0, ARA 2 | VST3, AU, CLAP, LV2, AAX |
| Windows x64 | GitHub Actions run 49566809755 at `dcf783b`, windows-latest | VST3, CLAP; Inno Setup installer, not code-signed |
| Linux x86_64 | GitHub Actions run 49566809755 at `dcf783b`, ubuntu-22.04 | CLAP, LV2 (no editor), tar.gz |

## What changed since 1.0.4-Beta

- Four new modules appended to the movable chain (twenty-one total, keeping every 1.0.4 parameter at its original index):
  - **OpenMultiband:** up to six bands with De-compressor, Gate, Compressor, De-expander and ceiling limiter, optional linear-phase crossover and Zero Latency mode.
  - **OpenClip:** 1-to-6 band clipper with six algorithms (Honey, Flint, Ghost, Ember, Magnet, Volt), custom drawn curve, phase-aligned Single/Multi/Dry blend and up to 8x oversampling.
  - **Codec Preview:** latency-aligned Opus, Vorbis, MP3 and AAC auditioning (48–320 kb/s) with 14 streaming platform presets, decoded true-peak readouts and difference monitoring.
  - **Stem Mastering:** on-device 4-stem separation (Vocals, Drums, Bass, Other) with residual preservation, per-stem tools, stems as sidechain key sources, ARA 2 pre-analysis when first in the chain, and a first-run SHA-256-verified model installer.
- Editor: any module page (and Requantise) opens in its own pop-out window alongside History and Loudness Radar.
- Bit-exact DSP speed-ups across the core engine and every module crate, guarded by raw-bit NaN golden tests on arm64 and x86_64.
- Release-candidate fixes on `dcf783b`: heap-allocated `ZlEngine` band banks (fixing AU `pluginval` 512 KB thread stack overflow), shortened 3 new `OpenMultiband` sub-parameter IDs so all 3,885+ parameter IDs fit AAX's 31-character limit, and remapped resolved `~/.cargo/registry` symlink target in `scripts/build.sh` so zero local paths leak into binaries.

## Checks on the release build (`dcf783b`)

| Check | Result | Evidence |
|---|---|---|
| Full tier on `dcf783b` (lint, clippy, release tests with full conformance, soak, strict fuzz, bench) | PASS 6/6 (`1253 s`) | `rc2-dcf783b/full-tier-report.txt` |
| Compatibility & safety tests (`every_parameter_of_1_0_4_is_where_it_was`, `every_parameter_id_fits_aax_31_chars`, `plugin_prepares_within_512kb_thread_stack`) | PASS 3/3 | `tests/compatibility.rs` |
| Release soak, 200 seeds (`OPENPLUGIN_SOAK_SEEDS=200 --budget 10000`) | PASS 1/1 (`7984 s`) | `rc2-dcf783b/soak-200.log`, `rc2-dcf783b/rl1-summary.md` |
| Build & bundle verification: 7/7 Mach-O universal (`x86_64 arm64`), `minos 11.0`, ARA 2 linked, `codesign --verify --deep --strict` 5/5 PASS, **0 path leaks** (`/Users/marcosdeida` and `/Volumes/Developer`) | PASS | `rc2-dcf783b/verify-and-validators.md`, `rc2-dcf783b/verify-raw.log` |
| `auval -v aufx OLim Ogrd`: version `1.1.0`, Sidechain bus present, 3,908 PASS, 0 FAIL | PASS | `rc2-dcf783b/auval.log` |
| `pluginval` strictness 10 with editor tests, VST3 and AU | PASS (both `SUCCESS`, exit 0) | `rc2-dcf783b/pluginval-vst3-rerun.log`, `rc2-dcf783b/pluginval-au-rerun.log` |
| `clap-validator`: 33 passed, 0 failed, 1 warning (`scan-time`), 10 skipped | PASS | `rc2-dcf783b/clap-validator.log` |
| AAX: PACE Eden signature (`F0BC4C20-E72E-11F1-AC32-00505692AD3E`), verified (`Mista Min` / `OpenLimiter`) | PASS | `rc2-dcf783b/aax-sign-verify.log` |
| AAX Validator 2024.6 on signed AAX | 10/10 plugin tests PASS (including `test.page_table.automation_list`); 3 `E_ABORTED` (`info.productids`, `info.support.general`, `test.data_model`) inside Avid's `SysInfo.rb:249` on a non-APFS mount; `test.cycle_counts` skipped (HDX) | `rc2-dcf783b/aax-validator/aax_validate.summary.txt` |
| REAPER 7.80 VST3 (run on `abff740` before the 3 blocker fixes): 3,889 params, 24-param parity + 83-param new-module sample, finite, deterministic (`-240 dB`), GUI 100%, 5 editor cycles, save/reopen | PASS 9/9 (both runs) | `host-tests.md` |
| OpenGrid9 (run on `abff740`): VST3 (3,886) and AU (3,885) save/reopen 0 strict mismatches; LV2 (3,893) loads (2 tail-port readback mismatches, same class as 1.0.4) | PASS (VST3, AU) / LV2 loads | `host-tests.md` |
| Manual PDF rebuilt (`1.1.0 Beta`) and visually checked (`pdftoppm`) | PASS | `output/pdf/OpenLimiter-User-Manual.pdf` |
| Windows and Linux CI (`dcf783b`): tests, builds, installer/tarball | PASS | GitHub Actions run 49566809755 |
| Listening, Pro Tools live session, other hosts; Windows and Linux in a host; Windows code signing | not done | owner / no machines |

## Installer and files (`dcf783b`)

| Check | Result | Evidence |
|---|---|---|
| macOS `.pkg`: Developer ID Installer signed, notarized (`Accepted`), stapled, Gatekeeper `Notarized Developer ID` | PASS | `rc2-dcf783b/pkg-build.log` |
| macOS `.pkg` full expand (`pkgutil --expand-full`): 0 `._*` / `.DS_Store` files, 5/5 `codesign --verify --deep --strict`, expanded AAX `wraptool verify` PASS | PASS | verified locally |
| Linux archive: CLAP, LV2 and licences only, 0 `._*` / `.DS_Store` files | PASS | verified locally |
| Manifest: schema 2, three `modern` archives (macOS 11.0 universal, Windows 10.0 x64, Linux glibc 2.35 x86_64); sizes and SHA-256 verified | PASS | `opengrid-manifest.json` |

| File | Bytes | SHA-256 |
|---|---|---|
| `OpenLimiter-1.1.0-Beta-macos.pkg` | 114396319 | `05869f50c1cd90bbe54e44df9c71e6aa8b7b0227060ba65380ff95aa329967ba` |
| `OpenLimiter-1.1.0-Beta-windows-x64-setup.exe` | 16217517 | `a9c14a6651e3026d4607d0de0d8caf01ba23b313f4b58480fd0ef87255748d87` |
| `OpenLimiter-1.1.0-Beta-linux-x86_64.tar.gz` | 23487787 | `b5616cdfe1a25d42dd6a19a1adfcaeda71ba08c2474795f30e90eb11418df963` |
| `OpenLimiter-1.1.0-Beta-User-Manual.pdf` | 1979773 | `ecb351aa3c56220e61a292e859b197d6c202546c5ccbdcaf1b642de43da58764` |
