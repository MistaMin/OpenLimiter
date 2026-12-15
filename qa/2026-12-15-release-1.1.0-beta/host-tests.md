# OpenLimiter 1.1.0-Beta: real-host smoke tests (RL-4 part 2)

- Date: 2026-12-15, this Mac (macOS 15.7.5, Apple M1 Max).
- Build under test: the installed bundles in `~/Library/Audio/Plug-Ins/`. Each one is byte-identical to `dist/` (`diff -rq`): VST3, AU, LV2 and CLAP. SHA-256 prefixes: VST3 binary `594948adc7e7a0ea`, AU binary `4b2d9114433cf0ff`, LV2 `OpenLimiter.dylib` `2fda66056e342009`.
- Hosts: REAPER 7.80.0 (9d9fa70u), `/Applications/REAPER.app`. OpenGrid9 9.8.294, `/Applications/OpenGrid9.app`.
- Not touched: no rebuild, re-sign, source edit, commit, push or tag. `target/openplugin-commit` untouched. `auval`, `pluginval`, `clap-validator` and `aax_validate.sh` not run.

## Result

| # | Check | Host | Result | Evidence |
|---|---|---|---|---|
| 1 | Load, 1.1.0 build (3889 parameters) | REAPER | PASS | `reaper-vst3/report.md` |
| 2 | Finite output, peak -3.5 dBFS; not silent, rms -14.9 dBFS | REAPER | PASS | `reaper-vst3/report.md` |
| 3 | Deterministic render, repeat differs by -240.0 dB | REAPER | PASS | `reaper-vst3/report.md` |
| 4 | Editor opens (1200x913); 5 close/open cycles | REAPER | PASS | `reaper-vst3/report.md` |
| 5 | Parameter sound check, first 24 (same set as 1.0.4): 14 ok, 10 CONDITIONAL, 0 DEAD | REAPER | PASS | `reaper-vst3/report.md` |
| 6 | Parameter GUI check, first 24 | REAPER | PASS, 24/24 | `reaper-vst3/report.md` |
| 7 | State save and reopen, first 24 | REAPER | PASS | `reaper-vst3/report.md` |
| 8 | New-module sample, 83 parameters: all nine checks | REAPER | PASS, 0 DEAD; 4 ok, 79 CONDITIONAL; GUI 83/83 | `reaper-vst3/new-modules/report.md` |
| 9 | Save and reopen, every value, VST3 (3886) | OpenGrid9 | PASS, 0 mismatches | `og9/run_og9.log`, `og9/OpenLimiter_VST3_*.json` |
| 10 | Save and reopen, every value, AU (3885) | OpenGrid9 | PASS, 0 mismatches | `og9/run_og9.log`, `og9/OpenLimiter_AU_*.json` |
| 11 | Save and reopen, every value, LV2 (3893) | OpenGrid9 | **FAIL**, 2 values differ | `og9/run_og9.log`, `og9/OpenLimiter_LV2_load.json` |
| 12 | `og9-strict.py` on the output folder (VST3, AU) | OpenGrid9 | PASS, exit 0, 0 and 0 mismatches | terminal output below |

The REAPER tests are samples: 24 + 83 of 3889 parameters. A full sweep was not run (see Limits).

Overall: the 1.1.0 build loads in both hosts with the expected parameter counts. REAPER passes its checks on the sampled parameters. OpenGrid9 passes save/reopen for VST3 and AU. LV2 fails save/reopen on two parameters. The LV2 failure is the owner's call, because the same class of failure was present in the 1.0.4 LV2 run, which the harness marked PASS.

## Parameter counts (the 1.1.0 build was loaded)

| Host and format | 1.0.4 | 1.1.0 | Change |
|---|---|---|---|
| REAPER VST3 | 1985 | 3889 | +1904 |
| OpenGrid9 VST3 | 1982 | 3886 | +1904 |
| OpenGrid9 AU | 1981 | 3885 | +1904 |
| OpenGrid9 LV2 | 1989 | 3893 | +1904 |

- The +1904 equals the four new modules' parameters: OMB (OpenMultiband) 592, OpenClip 79, Codec Preview 8 and Stems 1225. The old `Bypass` moved to the end of the list, so the new Bypass is counted in the total.
- REAPER is 3 higher than OpenGrid9 VST3 in both builds, so the host offset is unchanged.
- Labels 0–1980 are identical to 1.0.4 in VST3, AU and LV2 (`legacy_labels_match`).
- The scanner also read the bundle identity: VST3 `version="1.1.0-beta"` (`og9/scan-vst3-openlimiter.log`); AU `version="65792"`, which is 1.1.0 (`og9/scan-au-openlimiter.log`).

## Commands run

### Environment (for the REAPER harness)
- `/usr/bin/python3` (3.9.6) has numpy 2.0.2 but no PIL. The harness needs both. A venv was built outside the repo: `/usr/bin/python3 -m venv --system-site-packages <T>/qa-venv` and `<T>/qa-venv/bin/pip install pillow` (PIL 11.3.0). `<T>` is `/private/var/folders/ws/dc4h6lrj7j18p3kv5ydd62040000gn/T/opencode`.
- Harness files, unchanged: REAPER `/Volumes/Developer/DSP Engineering Wiki/skills/plugin-daw-test/scripts/reaper_qa.py` (SHA-256 `059df344…`) and `reaper_bridge.lua` (`99662f76…`). This is the canonical copy, older than the 1.0.4 run. The `reaper_qa.py` in `qa/2026-12-05-host-round2/tools/rq/` is identical; its bridge is newer and was not used. OpenGrid9: `/Volumes/Developer/OpenGrid/qa/og9qa_run.py` (`16eae820…`) and `og9qa_worker.lua` (`b295ad43…`). Strict compare: `qa/2026-11-26-sdk-19fac89/og9-strict.py` (`96a8b461…`).

### REAPER VST3
1. `sh qa/2026-12-15-release-1.1.0-beta/reaper-vst3/run_reaper.sh "<abs>/reaper-vst3" --max-params 24`. Exit 0, 13:51:47 to 14:19:08. Inside the script: `reaper_qa.py launch`, then `suite --fx "VST3: OpenLimiter" --max-params 24`, then `quit`.
2. `sh qa/2026-12-15-release-1.1.0-beta/reaper-vst3/run_reaper.sh "<abs>/reaper-vst3/new-modules" --only "$(cat .../new-modules/only-regex.txt)" --max-params 0`. Exit 0. It ran concurrently with run 1, in its own REAPER instance.
   - Selection (`new-modules/selected-params.txt`): the first 24 OMB, the first 24 OpenClip, all 8 Codec Preview, the first 24 Stems, and `OpenClip On`, `Stems On`, `Stems Position`.

### OpenGrid9
3. VST3 scanner, with the environment the `opengrid9-lua` wrapper sets: `ardour-vst3-scanner -f -v ~/Library/Audio/Plug-Ins/VST3/OpenLimiter.vst3`. Exit 0. It refreshed `~/Library/Caches/OpenGrid9/vst-arm64`.
4. AU scanner: `ardour-au-scanner -f -v aufx OLim Ogrd`. Exit 0. It wrote `~/Library/Caches/OpenGrid9/auv2-arm64`.
5. `python3 qa/2026-12-15-release-1.1.0-beta/og9/run_og9.py qa/2026-12-15-release-1.1.0-beta/og9 VST3 AU LV2`. Exit 1, 13:57:23 to 13:58:38. Results in `og9/run_og9.log`:
   ```
   VST3 PASS count=3886 ref=1982 new=1905 legacy_match=True pattern=3886 strict_mismatches=0
   AU   PASS count=3885 ref=1981 new=1904 legacy_match=True pattern=3885 strict_mismatches=0
   LV2  FAIL count=3893 ref=1989 new=1912 legacy_match=True pattern=3893 strict_mismatches=2
   ```
   `run_og9.py` reuses the phases of `og9qa_run.py` (not edited), sets its output folder, and adds the strict compare for all three formats. It also runs the real binary `Contents/lib/opengrid9-lua` with the wrapper's environment (see Failed attempts).
6. `python3 qa/2026-11-26-sdk-19fac89/og9-strict.py qa/2026-12-15-release-1.1.0-beta/og9`. Exit 0:
   ```
   qa/2026-12-15-release-1.1.0-beta/og9 VST3 strict mismatches 0 []
   qa/2026-12-15-release-1.1.0-beta/og9 AU strict mismatches 0 []
   ```
   The script does not cover LV2.

## Details

### REAPER
- Parity run, first 24 parameters (`reaper-vst3/report.md`): every check PASS, `failed []`. The 24 rows and the 10 CONDITIONAL parameters are the same as in the 1.0.4 report: Release A, Release M, Auto Release, Delay Unit, Upsample, Link, Headroom, Classic Limiter Position, Punch & Energy Curve, Punch & Energy Threshold.
- The editor animates 8.2% of its pixels by itself (1.0.4: 0.4%). The harness masks these regions, so this is not a failure. The editor's animated area is larger in 1.1.0.
- New-module sample (`reaper-vst3/new-modules/report.md`): 83 rows, index range 1981–3884, every check PASS, `failed []`. Audio: 4 ok, 79 CONDITIONAL, 0 DEAD. Visual: 83 ok.
  - The 4 that change the default output, with the harness's difference level in dB: `OpenClip On` (index 2650, -1.5 dB), `Codec Preview Codec` (-0.2 dB), `Codec Preview On` (-0.8 dB), `Codec Preview Position` (-0.9 dB).
  - The 79 CONDITIONAL parameters, including all of OMB's and Stems' samples, do not change the output at the default settings. They act only once the random-state retry has turned other switches on (random state 1). Their modules are gated. The harness checks that a parameter moves the sound, not that the GUI shows the switch that enables it, so that part is not verified.
- Save and reopen compares the plugin's own serialized state, and PASS in both runs.
- The two REAPER runs were concurrent, and both quit cleanly.

### OpenGrid9 LV2 (FAIL)
- Two values differ after save and reopen (`og9/run_og9.log`, final run):
  - index 3885 `Stems VVerb HF Damping`: set 1.0, read 0.0 after reopen; setting it again reads 1.0.
  - index 3886 `Stems VVerb Width`: pattern 28248, read 29560. The first LV2 run read 29316, so this readback is not stable between runs.
- The 1.0.4 LV2 run had the same kind of failure: `Input Link` 1.0 to 0.0, and `Rack Modules` 13858 to 14459 (`qa/2026-11-29-release-1.0.4-beta/og9/OpenLimiter_LV2_load.json`). Its harness verdict was PASS, because `og9qa_run.py` checks LV2 for loading only. The cause (plugin LV2 state versus OpenGrid9's LV2 host) is not established here.

## Failed attempts and fixes (kept as evidence)
- REAPER first run: `ModuleNotFoundError: No module named 'PIL'` in `capture()`, exit 1 after 18 s. Fixed with the venv above. That first log was overwritten by the rerun.
- OpenGrid9 first runs, all three formats: create exit -6 (SIGABRT) after about 45 s. Two causes:
  1. The VST3 scan cache was older than the new bundle, which the OpenGrid9 README says makes create crash. Fixed by the VST3 scanner (step 3).
  2. The headless binary and the scanner reference `/Volumes/Developer/Dev Projects/OpenGrid9/build/libs/...`, which no longer exists. dyld aborts on the missing `libardourcp.dylib` (`og9/diag/vst3-create-attempt1.log`, `vst3-create-attempt2.log`).
  - `DYLD_LIBRARY_PATH` set on the wrapper `MacOS/opengrid9-lua` did not help. That file is a `/bin/sh` script, and sh drops `DYLD_*` variables before it execs the real binary. `run_og9.py` therefore runs `Contents/lib/opengrid9-lua` directly, with the wrapper's `ARDOUR_*` variables and `DYLD_LIBRARY_PATH` set to the bundle's `lib`. A direct create then reports `CREATE OK` (`og9/diag/vst3-create-attempt3.log`).
- AU create before the AU scan: exit 139 (SIGSEGV), `og9/diag/au-create-attempt1.log`. Fixed by step 4. The AU plugin was not in OpenGrid9's cache.

## Local changes and side effects
- REAPER: each launch rewrites `~/Library/Application Support/REAPER/Scripts/__startup.lua` with the same managed content that was already there (it loads the wiki bridge). Both of my REAPER instances were quit. Shared owners now contain only PID 88974, the GodEQ QA session's REAPER (`PLUGIN_QA_DIR=/Volumes/Developer/OpenGrid/GodEQ/qa/2026-12-13-pr2/reaper/sweep-5`, running since 2026-12-14). That instance and PID 6692 were not touched. The loader stays managed while 88974 runs. The original state had no user `__startup.lua`, and the harness restores that once the last owner exits.
- OpenGrid9: scan caches written under `~/Library/Caches/OpenGrid9`. No file in `/Applications/OpenGrid9.app` changed during the session (checked by modification time).
- Venv in `<T>/qa-venv`, outside the repo.

## Limits and not covered
- Not run: a full REAPER sweep of all 3889 parameters. The 24-parameter run alone took about 27 minutes, mostly in the random-state retries, which set every parameter over the bridge on each of five seeds. A full sweep would take many hours. The coverage is the 24 + 83 samples above.
- Not run: CLAP in a host (not requested), Pro Tools, other hosts, listening tests.
- AAX: not hosted. `qa/2026-12-15-release-1.1.0-beta/build-verify.md` reports the AAX is not PACE-wrapped (wraptool: "flat file, not a package"). Do not ship it until that is fixed.
- LV2: the bundle is unsealed (`build-verify.md`, finding 3). OpenGrid9 loaded it anyway.
- Validators (`auval`, `pluginval`, `clap-validator`, `aax_validate.sh`): not run, per the task.

## Artifacts
- This file: `qa/2026-12-15-release-1.1.0-beta/host-tests.md`.
- REAPER parity: `reaper-vst3/report.md`, `report.json`, `reaper-suite-parity.log`, `reaper.log`, `run_reaper.sh`, `editor_*.png`.
- REAPER new modules: `reaper-vst3/new-modules/report.md`, `report.json`, `reaper-suite-new-modules.log`, `only-regex.txt`, `selected-params.txt`, `editor_*.png`.
- OpenGrid9: `og9/run_og9.py`, `og9/run_og9.log`, `og9/og9qa-report.json`, `og9/OpenLimiter_{VST3,AU,LV2}_{create,pattern,load}.json`, `og9/scan-vst3-openlimiter.log`, `og9/scan-au-openlimiter.log`, `og9/sessions/`.
- OpenGrid9 diagnostics: `og9/diag/` (failed and direct attempts, and the diagnostic create JSON).
