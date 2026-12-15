# OpenLimiter 1.1.0-Beta: identity, compatibility and pre-flight audit

- Date: 2026-12-15 (local machine)
- Repository: `/Volumes/Developer/OpenGrid/OpenLimiter`
- Target: `abff74071d5b8d73b2f92da3d13fcea118f96310` (HEAD, working tree clean)
- Baseline: `v1.0.4-Beta` (`351cb73`)
- OpenPluginSDK: `deps/OpenPluginSDK` → `/Volumes/Developer 2/Dependencies/OpenPluginSDK-pin-b90dfbd`, HEAD `b90dfbd3d88256706e8662547b66f52c079939ac` (= `SDK_REV`), clean
- Method: read-only. No `cargo` run, no commit, push, tag or workflow dispatch. Source comparison used `git show`/`git diff`. The signing script was read before it was run. Its checks are read-only: keychain lookup, `notarytool history`, `wraptool --version`, `iloktool auths`.
- Not touched: `qa/2026-12-15-release-1.1.0-beta/build.log` and `full-tier.log` belong to another run. `build.log` was still being written during this audit.

## Summary

| # | Item | Result | Finding |
|---|---|---|---|
| 1 | Version and identity (RL-2, PR-2) | PASS (static) | Version 1.1.0-beta. Bundle, manufacturer and AU flags unchanged. PluginInfo, AAX and LV2 ids unchanged. Class ids derive from the same id. |
| 2 | Parameter compatibility (PR-3) | PASS (static), RISK | Legacy indices, ids, names and defaults unchanged. The test was not run. Position range widened from 1–17 to 1–24. |
| 3a | Signing and notarization environment (RL-3) | PASS | `verify_signing_env.sh` exit 0. Both Developer ID identities, `AC_NOTARY`, wraptool 6.0.1 and iLok all present. |
| 3b | SDK discovery for `scripts/build.sh` | BLOCKED | VST3 and AU SDKs not found. AAX found. ARA not found (the build would drop ARA silently). |
| 3c | Build signing variables | OPEN | `CODESIGN_IDENTITY`, `PACE_ACCOUNT`, `PACE_WCGUID` not set in this worker's environment. |
| 3d | SDK pin | PASS | HEAD `b90dfbd` = `SDK_REV` = workflow `OPENPLUGIN_SDK_REF`. Clean. |
| 4 | Validators and hosts (RL-4) | BLOCKED (partial) | auval, Avid AAX Validator, REAPER, OpenGrid9, Pro Tools present. pluginval and clap-validator missing. |
| 5a | Windows and Linux workflow (RL-5) | PASS (static) | Pins match, required files tracked, `Cargo.lock` consistent with the version bump and new modules. |
| 5b | CI result on `abff740` | BLOCKED (pending) | Run 49539169563 still in progress when checked. No run dispatched. |

## 1. Version and identity (RL-2, PR-2)

- `Cargo.toml:4`: `version = "1.1.0-beta"`. The 1.0.4 baseline had `1.0.4-beta`. PASS.
- `scripts/build.sh:60-61` (HEAD) pass `--bundle-id com.opengrid.openlimiter --manufacturer OpenGrid --au-subtype OLim --au-manufacturer Ogrd --au-version release`. These lines are unchanged context in `git diff 351cb73 HEAD -- scripts/build.sh`. PASS.
- Other `build.sh` changes, none of them identity: `SDK_REV` 247999b → b90dfbd (line 18), ARA discovery with `OP_ARA_SDK`/`OL_NO_ARA` and `--ara-sdk` (lines 34-35, 62), `CFLAGS` prefix maps and `LIBOPUS_BUNDLED=1` (lines 54-57).
- Every flag `build.sh` passes exists in the SDK's `scripts/build_plugin.sh` at b90dfbd. PASS.
- `src/lib.rs:147` `PluginInfo::new("com.opengrid.openlimiter", "OpenLimiter", "OpenGrid", …)`. Same as 351cb73 (`src/lib.rs:127`). PASS.
- `src/lib.rs:905-906` AAX ids `OpGd` / `OLim` / `OLmM` / `OLmS`. Same as 351cb73 (`:675-676`). PASS.
- `src/lib.rs:900-901` LV2 URI `https://opengrid.studio/plugins/openlimiter`. Same as 351cb73 (`:670-671`). PASS.
- CLAP id: `OpenLimiter` does not override `clap_id`. The SDK default (`openplugin-core/src/lib.rs:1401`, `None`) uses `PluginInfo::id`. PASS.
- VST3 class ids: derived as `mix(info.id, 1)` and `mix(info.id, 2)` (`openplugin-host/src/shell.rs:776-777` at b90dfbd). The `mix` function is byte-identical at 247999b and b90dfbd. `src/` uses no identity pins (no `with_host_id`, `ParamPins`, `vst3_ids` or `au_ids`). PASS (static; ids not computed).
- Parameter ids are derived from table position, so they follow section 2. PASS.
- SDK pin change: `crates/openplugin-core/src/identity.rs` is unchanged between 247999b and b90dfbd. The changes in `shell.rs`, `openplugin-core/src/lib.rs` and `state.rs` add session data as an OPCH envelope. The bare OPST path (`SNAPSHOT_MAGIC`) is still in the diff. Not tested. PASS (static).

## 2. Parameter compatibility (PR-3)

- `tests/compatibility.rs` (18 lines) and `tests/params-1.0.4.tsv` (1981 rows) were both added in commit `48f0e54` ("Keep every 1.0.4 parameter at its index"). Neither exists at `351cb73`. The fixture has 1981 rows, five tab-separated fields each and no duplicate ids. The test is not `#[ignore]`d. Intact.
- `LEGACY_SLOTS = 17` (`src/lib.rs:88`). `modules()` at 351cb73 lists exactly 17 slots, Classic Limiter through Smart Limiter. HEAD keeps those 17 in the same order and appends four: OpenMultiband, OpenClip, Codec Preview and Stem Mastering.
- Static index proof, comparing 1.0.4 and HEAD:
  - Classic `PARAMS` in `src/lib.rs` is identical.
  - All 16 legacy module crates and the dither crate (`requantiser`) are identical. Fourteen are multi-line tables: shaper, limiter-modes, tone-six, comp-sone, limiter-clear, limiter-wall, comp-harmonic, dyn-decompress, dyn-deexpand, harmonics, limiter-smart, requantiser, eq-parametric (`src/params.rs`) and eq-dynamic (`src/params.rs`). Three build their tables in functions, compared by body: comp-dual (`all_params`), comp-bands (`GLOBAL_PARAMS`, `BAND_PARAMS`, `build_params`) and reso-suppress (`table()`).
  - The plugin's own parameters (dither, input gain L/R, input link, rack shown, autogain, delta) have the same definitions and order in `TABLE` (`src/lib.rs:101-142`).
  - `info_for` (`src/chain.rs`) is identical, so ids and names match.
  - Layout: `legacy_len = slot[17].base − own_param_count()`. Legacy params fill indices 0–1966, the plugin's own 1967–1980, new slots start at 1981. PASS.
- The test itself was not executed. Linux and Windows CI run it (section 5).

### RISK: position range changed

- 1.0.4: `param_infos()` used `n = slots.len()` = 17 (`351cb73:src/chain.rs:126,133`). Each `chain.N.position` ran 1–17 in 17 steps. The fixture confirms it: all 17 position rows have max 17.
- HEAD: `position_max` is fixed at 24 (`src/lib.rs:98`, `src/chain.rs:167-180`). The same parameters run 1–24 in 24 steps.
- The test passes because it accepts a range "at least as wide".
- Effect depends on storage. A host that stores normalized 0..1 values (VST3 automation is the main case) reads a 1.0.4 position differently. Example: position 9 is normalized 0.5, which reads as 12.5 on 1–24. The mapping is monotone, so slot order survives unless rounding creates ties. By hand, the 17 default positions produce no ties. Displayed numbers and automation values do change. I did not check how the SDK's OPST state encodes values.
- Decision needed: keep 1.0.4's 1–17 for legacy positions, or accept the change and note it in the changelog.

## 3. Signing, notarization and build environment (RL-3)

- `verify_signing_env.sh` (read before running): exit 0, all four sections pass.
  - `Developer ID Application: Marcos Deida (ZQYU67JUBH)`: found.
  - `Developer ID Installer: Marcos Deida (ZQYU67JUBH)`: found.
  - Notary profile `AC_NOTARY`: `notarytool history` succeeds.
  - wraptool `/Applications/PACEAntiPiracy/Eden/Fusion/Current/bin/wraptool`: `6.0.1 GM (b6847)`.
  - iLok: PACE signing authorization found on the connected iLok.
  PASS.
- Signing variables read by `build.sh` (`CODESIGN_IDENTITY`, `WRAPTOOL`, `PACE_ACCOUNT`, `PACE_WCGUID`) are not set in this worker's environment. OPEN. Without `CODESIGN_IDENTITY` the build is unsigned. AAX signing needs the PACE values. Export them in the release shell; values are not recorded here.
- SDK discovery (`scripts/build.sh:20-35`). Searched: `$ROOT/..`, `$ROOT/../..`, `Dependencies`/`SDKs` beside the repo and in `$HOME`, `/Volumes/Developer 2/Dependencies`, and `/Volumes/Developer/OpenGrid` to depth 7.
  - VST3 SDK (`VST3_SDK`, folder `vst3sdk`): NOT FOUND. BLOCKED: `build.sh` exits at line 30 with "VST3 SDK not found; set VST3_SDK".
  - AU SDK (`AU_SDK`, folder `AudioUnitSDK`): NOT FOUND. BLOCKED: exits at line 31.
  - AAX SDK (`AAX_SDK`, folder `aax-sdk-2-8-1`): FOUND at `/Volumes/Developer/OpenGrid/aax-sdk-2-8-1` through `$ROOT/..`. PASS.
  - ARA SDK (`OP_ARA_SDK`, folder `ARA_SDK`): NOT FOUND. Not fatal: line 35 builds without ARA. RISK: unless `OP_ARA_SDK` is set, the VST3, AU and CLAP builds ship without ARA 2.
- SDK pin: `deps/OpenPluginSDK` HEAD `b90dfbd3d88256706e8662547b66f52c079939ac` = `SDK_REV` (`build.sh:18`) = workflow `OPENPLUGIN_SDK_REF`. Working tree clean. PASS.

## 4. Validators and hosts inventory (RL-4)

| Tool | Status | Path / version |
|---|---|---|
| auval | Installed | `/usr/bin/auval` (system tool; no version reported) |
| pluginval | Not installed | Not on PATH; no `/Applications/pluginval.app`; not found under searched folders |
| clap-validator | Not installed | Not on PATH; not found under searched folders |
| Avid AAX Validator | Installed, not run | `/Volumes/Developer 2/Dependencies/aax-validator-dsh-2024-6-0-138bab0d-mac-arm64/` (`CommandLineTools/dsh`, `Frameworks/AAXValidator.framework`). Version 2024.6.0 from the folder name. |
| `dsh` on PATH | Wrong tool | `/opt/homebrew/bin/dsh` is a Node script from `@deepseek-ai/dsh`, not Avid's DigiShell. Use the full path above. |
| REAPER | Installed | `/Applications/REAPER.app`, 7.80.0 (9d9fa70u) |
| OpenGrid9 | Installed | `/Applications/OpenGrid9.app`, build 9.8.294 |
| Pro Tools | Installed | `/Applications/Pro Tools.app`, 25.10.0.144 |
| SDK `host_smoke` | Present, not run | `deps/OpenPluginSDK/scripts/host_smoke/` (`run.py`, `reaper_smoke.lua`, `og9_worker.lua`). Drives REAPER and OpenGrid9, both installed. |
| SDK AAX validation script | Present | `deps/OpenPluginSDK/scripts/aax_validate.sh` (b90dfbd) |

Result: BLOCKED for pluginval and clap-validator. Nothing was installed.

## 5. Windows and Linux CI and machines (RL-5)

- Workflow: `.github/workflows/build.yml`, "Windows and Linux builds". Triggers: `workflow_dispatch`, push to `main`, tags `v*`.
  - `windows` (windows-latest): tests, VST3 and CLAP build, path-leak scan, Inno Setup installer.
  - `linux` (ubuntu-22.04): tests, CLAP and LV2 build, tar.gz archive.
  - Both run `cargo test --release --locked`, which includes `tests/compatibility.rs`.
  - macOS is not in CI. The workflow header says macOS is built, signed and notarized on the owner's Mac.
  - Machines: GitHub-hosted runners only. No self-hosted labels.
- Consistency: `OPENPLUGIN_SDK_REF` = `SDK_REV` = b90dfbd. The Windows bundle id and manufacturer match `build.sh`. The pinned refs exist on GitHub: `MistaMin/OpenPluginSDK` at b90dfbd, and `steinbergmedia/vst3sdk` tag `v3.8.1_build_84`. The SDK scripts CI calls exist at b90dfbd (`scripts/build_plugin_linux.sh`, `scripts/windows/build_plugin.ps1`), and every flag CI passes is in them. PASS (static).
- Files CI needs are tracked: `Cargo.lock`, `scripts/windows-opus-toolchain.cmake`, `installer/windows.iss`, `LICENSE`, `BINARY_LICENSE.txt`, `THIRD_PARTY_LICENSES.md`, `Licenses/*`. `deps/` is gitignored (`.gitignore:33`), so the CI SDK checkout does not collide with the local symlinks. PASS.
- `Cargo.lock` (tracked): the root package `openlimiter` is `1.1.0-beta`, and lists `multiband`, `clip-bands`, `codec-preview`, `stem-master` and `model-install`. Consistent with `--locked`. Not verified by cargo. PASS (static).
- CI on the target commit (`gh run list --repo MistaMin/OpenLimiter --limit 5`, `gh run view`):
  - Run 49539169563, `abff740`, "Bump version to 1.1.0-beta and align README structure": in progress when checked. PENDING. It runs the compatibility test on Linux and Windows.
  - Run 49538224265, `669e9b6` (docs): in progress.
  - Run 49536908783, `cf7a9ab` (merge): success.
  - 1.0.4 release runs (2026-11-28): success.
  BLOCKED until run 49539169563 completes. No run was dispatched.

## Open items for the owner

1. Position range: keep 1.0.4's 1–17 for legacy positions, or accept and document the change (section 2).
2. VST3 and AU SDKs are not on this machine. Set `VST3_SDK` and `AU_SDK`, or place the SDKs in a folder `build.sh` searches, before a build can run (section 3).
3. ARA: decide whether 1.1.0 ships ARA (set `OP_ARA_SDK`) or documents its absence (section 3).
4. Export `CODESIGN_IDENTITY`, `PACE_ACCOUNT`, `PACE_WCGUID` and, if needed, `WRAPTOOL` in the release shell.
5. Install pluginval and clap-validator if the release gate requires them.
6. When run 49539169563 completes, confirm its Linux and Windows test jobs pass, including `every_parameter_of_1_0_4_is_where_it_was`.

## Not checked

- No `cargo` was run: not the compatibility test, `build.sh`, clippy or the SDK test list.
- Identity values were derived from source, not computed.
- Whether the OPST state stores normalized or plain values was not checked.
- `auval -a` and `host_smoke` were not run.
