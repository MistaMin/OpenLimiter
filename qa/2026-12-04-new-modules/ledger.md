# Scope ledger: first host test of the four new modules (2026-12-04)

Build under test: build 2, commit fcc0ec1 (`logs/build2-commit.txt`), universal, unsigned / ad-hoc, in the user plug-in folders; binary sha1 CLAP cbe3fb32, AU 50a19e98, VST3 fbf6bcdb (equal to `dist/`, checked 23:00).
Task: host test of the new modules. Findings only: no source edits, no commits.
Sources: issues #1, #2, #4, #7, #8, #9 (MistaMin/OpenLimiter-private); `crates/{multiband,clip-bands,codec-preview,stems,stem-master}/REPORT.md`; owner decisions in the project memory; the 1.0.4-Beta release ledger.

Status words: todo / verified / failed / unverified (why) / out of scope (who).

## Plugin as a whole

| ID | Item | Source | Test | Evidence | Status |
|---|---|---|---|---|---|
| P1 | Universal VST3, AU and CLAP build with the C codec libraries and the stem engine | dispatch | `scripts/build.sh`, `lipo -info` | logs/build.log (build 1: F1), logs/build2.log (fcc0ec1: exit 0, all five formats universal) | verified (build 2); build 1 failed, F1 |
| P2 | Binary size per format against 1.0.4 | dispatch | `du -sk` against `logs/sizes-1.0.4-dist.txt` | logs/sizes-build2.txt, logs/size-by-crate.txt, findings S1 | verified: 69-71.5 MB against 7.4-8.8 MB (S1) |
| P3 | Host loads the test build, not an install in `/Library` | dispatch, plugin-daw-test | `lsof -p <REAPER pid>` | suite-*/lsof.txt | verified: AU, CLAP and VST3 each loaded the user-folder test build; no OpenLimiter copy in /Library since 22:01 (E1) |
| P4 | auval passes | 1.0.4 ledger | `auval -v aufx OLim Ogrd` | logs/auval-b2.log | verified (build 2): SUCCEEDED, 15 -0.0 warnings |
| P5 | pluginval strictness 10, VST3 and AU | 1.0.4 ledger | pluginval | logs/pluginval-vst3.log, logs/pluginval-au.log | verified (build 2): both SUCCESS |
| P6 | clap-validator passes | 1.0.4 ledger | clap-validator | logs/clap-validator-b2.log | verified: 0 failed (intermittent scan-time / denormal warnings, see findings) |
| P7 | 3371 host parameters: no validator or host limit hit; scan and load time against 1.0.4 | dispatch, stem-master REPORT 8.4 | validator logs, timed REAPER add_fx | findings Observations | verified: no limit hit; add_fx 0.1 s CLAP (1.0.4 and build 2) |
| P8 | REAPER: load, finite non-silent render, deterministic, editor open/close/reopen, state save and reopen | plugin-daw-test | reaper_qa.py suite | suite-{clap,au,vst3}-{a,b}/report.md, logs/run-formats.log | verified for CLAP, AU, VST3: load, render, determinism, state over all parameters (a runs; the CLAP saved state decoded holds the set values), 5 editor cycles, editor opens 1200x913 (b runs). The b runs' "every parameter is shown in the GUI" covered 2 parameters only (Q2): not GUI coverage |
| P9 | 17 older modules and existing sessions behave as in 1.0.4-Beta: a 1.0.4 session reopens with identical sound | dispatch | `tools/step3.sh` with `session104.py` make (1.0.4) and check (build 2), `legacy/seed.json` | logs/step3.txt; legacy/session104-*-raw.wav | verified: all 17 older modules on; 0 of 1981 parameter texts differ; renders bit-identical to 1.0.4; latency 7707 both |

## OpenMultiband (`mband`, issue #1)

| ID | Item | Source | Test | Evidence | Status |
|---|---|---|---|---|---|
| M1 | Module in the chain as OpenMultiband; the built-in multiband stays | #1 | page screenshot, parameter layout | host/shots/mband.png; build/layout.json (`bands` slot still present) | verified |
| M2 | Every parameter changes the sound (1 to 6 bands, four sections per band, master limiter) | #1, REPORT Parameters | host sweep, then every row checked from the build 2 source (recheck, targeted recheck, external-key test; findings Q4) | sweep/module-sweep.md, dead-check.tsv, dead-targeted.tsv, dead-targeted-hostpasses.tsv, logs/keysource.txt | verified (build 2 source): every parameter acts |
| M3 | Every parameter has a control on the page (visual sweep) | plugin-qa rule 2 | UI test `every_parameter_can_be_reached` on the build 2 source | logs/ui-tests-b2.log (49 UI tests pass) | verified (harness; no host visual sweep: parameters sit on band and section tabs) |
| M4 | Host delay compensation matches the reported latency (default, Zero Latency) | dispatch | `tools/latency.py` at 44.1, 48, 96 kHz | logs/latency*.txt | verified |
| M5 | No mute on a live band-count, slope or Zero Latency switch | commit b4410fe | multiband crate contract and regression tests on the build 2 source | logs/multiband-tests-b2.log | verified (crate tests; no live automation in the host) |
| M6 | Page screenshot in the host, looked at | dispatch | hidden-window capture, looked at | host/shots/mband.png, spectra-now.png | verified |

## OpenClip (`clip`, issue #2)

| ID | Item | Source | Test | Evidence | Status |
|---|---|---|---|---|---|
| C1 | Module in the chain as OpenClip, 77 parameters | #2, REPORT | host parameter layout, page screenshot | build/layout.json (77), host/shots/clip.png | verified |
| C2 | Every parameter changes the sound | REPORT | host sweep, then every pass checked from the build 2 source (findings Q4) | sweep/module-sweep.md, dead-check.tsv, dead-targeted.tsv, dead-targeted-hostpasses.tsv, logs/keysource.txt | verified (build 2 source): every parameter acts |
| C3 | Every parameter has a control on the page | page task | UI test `every_parameter_can_be_reached` on the build 2 source | logs/ui-tests-b2.log | verified (harness) |
| C4 | Host delay compensation matches the reported latency (1x, 4x, Zero Latency) | dispatch, fix 5d8f888 | `tools/latency.py` at 44.1, 48, 96 kHz (default, oversampling max, zero latency) | logs/latency*.txt | verified |
| C5 | Page screenshot in the host, looked at | dispatch | hidden-window capture, looked at | host/shots/clip.png, clip-now.png | verified (page); its GR meter: C6 |
| C6 | The gain-reduction meter shows the clipper's real reduction | plugin-qa meter rules | `tools/clipmeter`, host capture | logs/clipmeter.txt; host/shots/gr-columns.png | failed (F3) |

## Codec Preview (`codec`, issue #4)

| ID | Item | Source | Test | Evidence | Status |
|---|---|---|---|---|---|
| K1 | Opus, Vorbis, MP3, AAC (AudioToolbox) each available and audible on this Mac | #4, owner (Mozilla route for AAC) | `tools/codec.py` | logs/codec.txt; host/codec/editor-Opus.png, editor-AAC.png | verified |
| K2 | Bitrate 96/128/192/256 changes the sound | REPORT | `module_sweep.py --only codec`, one host, repeatable references required | sweep-codec/module-sweep.md | verified: 4 of 4 in one host with repeatable references (load about 105) |
| K3 | Difference mode = decoded minus latency-aligned dry | REPORT | `tools/codec.py` | logs/codec.txt: -138.5 dBFS against codec minus dry | verified |
| K4 | Offline render contains codec audio; missed-frames read-out stays 0 | dispatch, REPORT view slot 9 | offline renders, 100 ms blocks, page status | logs/codec.txt; editor shows CODEC IN TIME after the bounces | verified |
| K5 | Host delay compensation matches the reported latency | dispatch | `tools/latency.py` at 44.1, 48, 96 kHz | logs/latency*.txt | verified |
| K6 | Page (difference particles) screenshot, looked at | owner decision 2 | hidden-window capture, looked at | host/codec/editor-Opus.png, editor-AAC.png | verified |
| K7 | Every Codec Preview parameter has a control on the page | plugin-qa rule 2 | UI test on the build 2 source, screenshot | logs/ui-tests-b2.log | verified (harness) |

## Stem Mastering (`stems`, issues #7, #8, #9)

| ID | Item | Source | Test | Evidence | Status |
|---|---|---|---|---|---|
| T1 | Without `OPENLIMITER_STEM_MODEL` the module passes audio untouched | dispatch, REPORT 7.3 | `tools/stems.py nomodel`, `latency.py` | logs/stems-nomodel.txt, latency*.txt | verified (CLAP) |
| T2 | With the model: play once, analysis runs, play again | dispatch | `tools/stems.py model` in CLAP and VST3 | logs/stems-model.txt, stems-model-vst3.txt, stemsprobe.txt | failed in CLAP (F4); verified in VST3 |
| T3 | Tools off: output nulls against the input (residual added back) | #7 | `tools/stems.py model` | logs/stems-model-vst3.txt: -999 dB | verified in VST3; CLAP: F4 |
| T4 | A soloed stem sounds like that stem | dispatch | each soloed stem against the engine's own split | logs/stems-model-vst3.txt: SNR 122-125 dB | verified in VST3; CLAP: F4 |
| T5 | Every stem path has the same latency; host compensation matches | #7 | `latency.py` (no model), `stems_unity.py` (stems present, VST3) | logs/latency*.txt, stems-unity.txt | verified |
| T6 | Per-stem dynamics (vocal comp/de-ess, vocal DualSone, drum DualSone, drum restore) act on their stem | #8 | offline sweep of the build 2 module with the real model (`stemsprobe` `stemsweep`) | logs/stemsweep.txt, sweep-stems/offline.tsv, logs/stemsweep-targets.txt | verified offline: each tool changes only its own stem; 686 of 712 parameters act, 26 key switches without effect (G2) |
| T7 | One Multiband on one stem, linear-phase crossover | #9 | `stems_unity.py`: multiband on drums, vocals, bass with every section off | logs/stems-unity.txt: -138.5 dBFS, lag 0; band gain heard | verified in VST3 |
| T8 | Page screenshot, looked at | dispatch | hidden-window capture, looked at | host/stems-nomodel/editor-nomodel.png | failed (G1: Solo and Mute read alike, no analysis state) |
| T9 | Every Stem Mastering parameter has a control on the page | plugin-qa rule 2 | UI test on the build 2 source | logs/ui-tests-b2.log | verified (harness); readability: T8 |

## Out of scope this round

| Item | Who |
|---|---|
| AAX, Pro Tools | task brief |
| Signing, notarizing, installer, PACE | task brief |
| Fixing anything | task brief (findings only) |

## Open questions

- Autogain and Delta: already plugin-wide (owner 2026-11-23); not asked again.
