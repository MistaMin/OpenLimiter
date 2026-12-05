# Findings (hypotheses until reproduced a second way; each says how it was confirmed)

## Close-out: build 2 (commit fcc0ec1), 2026-12-04 / 05

| What | CLAP | VST3 | AU |
|---|---|---|---|
| Load, render, repeatable render, state save and reopen over every parameter, editor open and 5 reopens | PASS | PASS | PASS |
| Validators | clap-validator PASS | pluginval strictness 10 PASS | auval PASS, pluginval strictness 10 PASS |
| OpenMultiband: every parameter acts, latency, page | PASS | not tried per module | not tried per module |
| OpenClip: every parameter acts, latency, page | PASS, but FAIL: gain-reduction meter (F3) | not tried per module | not tried per module |
| Codec Preview: four codecs, Difference, offline bounce, latency, page | PASS | not tried per module | not tried per module |
| Stem Mastering without a model | PASS (audio untouched) | not tried | not tried |
| Stem Mastering with the model | FAIL: never gets stems (F4) | PASS: analysis, tools-off null, soloed stems equal the engine's, stem multiband null and latency | not tried |
| Stem Mastering page | FAIL (G1; same editor in every format) | FAIL (G1) | FAIL (G1) |
| A 1.0.4 session with the 17 older modules (and the moved shell parameters, F2) | PASS: renders bit-identical, 0 of 1981 parameter texts differ | not tried | not tried |

Independent of the format (build 2 source, offline): every parameter of OpenMultiband, OpenClip and Codec Preview acts. Stem Mastering: each tool changes only its own stem; 686 of 712 parameters act, 26 Key Source and Key Filter switches have no effect (G2). The live-switch crate tests of OpenMultiband and the 49 UI tests (every parameter has a control) pass.

Build: all five formats build universal (F1 fixed in fcc0ec1). Size 69-71.5 MB against 7.4-8.8 MB (S1, owner question).

Open faults: F3 (clipper meter; being fixed elsewhere, also in the stand-alone clipper's known issues), F4 (CLAP timeline position, in the SDK), G1 (Stem Mastering page not built), G2 (stem Key Source switches). For the QA method: Q3 (render twice before judging; earlier release sweeps took single renders), Q4 (a host "ok" can be false) and Q2.

### Not tested, and why
- An external sidechain key through a host: the host bridge sets no sidechain routing. OpenMultiband's Key Source was shown to act offline.
- Live switches in the host (band count, slope, Zero Latency): the bridge writes no automation. Crate tests only.
- Stem Mastering with stems in CLAP: blocked by F4. With the model in AU: not run.
- Per-module sweeps, latency and screenshots in VST3 and AU: this round did them in CLAP (stems in VST3).
- A 1.0.4 session in VST3 or AU: the owner's allowance for putting 1.0.4 back covered the user CLAP folder only.
- A host parameter sweep of Stem Mastering to the end: stopped on the overload notice; the offline sweep replaces it, so its parameters are not each proven through a host.
- A host visual sweep of the new pages (parameters sit on band and section tabs): the UI reach test instead.
- AAX and Pro Tools: outside this round. LV2: built, not loaded in a host.
- Intel: the binaries are universal; only the Apple silicon slice ran on this Mac. Windows and Linux: not built or run here.
- Real-time playback: every host check is an offline render, so the codec's late path, CPU load and editor speed were not measured (and the machine was overloaded for part of the night).
- Listening. Sample rates other than 44.1, 48 and 96 kHz in the host. Autogain, Delta and chain order were not tested again. Stems across a session reload (not built: stem-master REPORT 7.4).

### Exceptions, each with its reason
1. OpenMultiband and OpenClip verdicts rest on offline checks of the build 2 source, not on the host sweep alone: 285 host-dead rows (the retry cannot reach bands 5 and 6; Key Source needs a key: 101 project recheck, 162 targeted recheck, 22 external-key test), and every host pass checked again (Q4).
2. Stem Mastering: Key Source and the vocal compressor's Key Filter count as no effect by design (G2), not as passes.
3. The b suites' "every parameter is shown in the GUI" covered 2 parameters (Q2) and is not used as evidence.
4. Codec Difference is judged on a copy of the music at -6 dB: the original clips the 24-bit render.
5. Latency is judged by the impulse position; the cross-correlation lags of 84-184 samples are the minimum-phase crossovers' phase.
6. The 1.0.4 session is seeded near the defaults (legacy/seed.json): seeding every parameter at random mutes the chain (Q1).
7. auval: 15 "did not retain default value" warnings (-0.0 against 0.0). clap-validator: scan-time and denormal warnings in some runs.
8. Load was not recorded beside measurements before 00:12 (see "Load on this Mac").

### Decisions taken while the owner was away (each can be changed)
- The 4-host stems sweep was stopped and replaced by the offline sweep.
- The stem checks that need stems ran in VST3, because CLAP gets none.
- 1.0.4 went into the user CLAP folder while only VST3 hosts of this test were running.
- The QA tools now take the test-script folder from the DAW_TEST_SCRIPTS environment variable.

## F1. VST3, AU and AAX do not link: AudioToolbox missing (BUILD, confirmed two ways) - FIXED in fcc0ec1, verified
- `scripts/build.sh` (VST3_SDK, AU_SDK as in the memory file) exits 2. CLAP and LV2 build; the CMake shells fail:
  `Undefined symbols for architecture arm64: _AudioConverterDispose, _AudioConverterFillComplexBuffer, _AudioConverterGetProperty, _AudioConverterGetPropertyInfo, _AudioConverterNew, _AudioConverterSetProperty`, referenced from `codec_preview::codec::aac` in `libopenlimiter.a` (logs/build.log line 334 on).
- Cause (read in code): `crates/codec-preview/src/codec/aac.rs:77` declares `#[link(name = "AudioToolbox", kind = "framework")]`. A Rust staticlib does not carry framework links. The SDK's `native/CMakeLists.txt:162-176` names a fixed framework list for the static library (CoreFoundation, Foundation, Security, SystemConfiguration, AppKit, CoreGraphics), and AudioToolbox is not on it. CLAP and LV2 are cdylibs linked by rustc, so they get it.
- Repro: `VST3_SDK=... AU_SDK=... scripts/build.sh`.
- Workaround used for this QA only (no source edit): the CMake step re-run in `build/release-work/qa-1204-cmake` with `-DCMAKE_MODULE_LINKER_FLAGS=-framework AudioToolbox`, VST3 and AU only (logs/build-workaround.log). The fix belongs in the SDK (a way for a plugin to add frameworks) or in the plugin's build script.
- In `dist/`, the VST3, AU and AAX bundles were still the 1.0.4 ones after build 1; only CLAP and LV2 were replaced.
- Fix verified: build 2 from fcc0ec1 with plain `scripts/build.sh` (logs/build2.log) exits 0 and builds VST3, AU, CLAP, LV2 and AAX, all universal (logs/sizes-build2.txt). The workaround is dropped. Build 1 (5be5692) is not reproducible from `scripts/build.sh`.

## F2. Shell parameters moved: 1.0.4 sessions and automation - CONFIRMED in the host, FIXED in 48f0e54, fix verified in the host
- `src/lib.rs:85-121` appends the 14 shell parameters (Requantise x8, Input Gain L/R, Input Link, Rack Modules, Autogain, Delta) after all chain slots. The four new slots (2 + 1404 parameters) moved them from 1967..1980 (1.0.4) to 3357..3370.
- OpenLimiter pins no host ids (`with_host_id` unused), so per `deps/OpenPluginSDK/crates/openplugin-core/src/identity.rs` the host id is the index and the state is saved by position (OPST version 1).
- Expected effect: a 1.0.4 session reopens with its Requantise / Input Gain / Link / Autogain / Delta values written into `mband.input`.. `mband.*` (OpenMultiband, off), and the shell parameters at their defaults. Host automation of those 14 parameters retargets the same way. Contradicts the project rule "slots are append-only so host parameter indices stay stable" and PR-3.
- Host route (`tools/f2gain.py`, CLAP in REAPER, lsof for each binary): a 1.0.4 session (the /Library 1.0.4 CLAP) whose only change is Input Gain L -4.8 dB / R -7.2 dB:
  - build 1 (5be5692, before the fix): parameters 1975/1976 read "OMB Crossover 4 = 20.0 Hz", "OMB Crossover 5 = 20.0 Hz"; the render differs from 1.0.4 by -9.7 dBFS (peak -5.8 dBFS). F2 confirmed.
  - build 2 (fcc0ec1): Input Gain L = -4.8 dB, R = -7.2 dB; the render is bit-identical to 1.0.4. Fix verified.

## S1. Bundle size: 69-71.5 MB against 7.4-8.8 MB (owner question)
- Build 2 (fcc0ec1), universal: VST3 69 320 KB, AU 69 244 KB, CLAP 68 840 KB, LV2 70 196 KB, AAX 71 512 KB; 1.0.4: 7 588, 7 512, 7 404, 8 276, 8 832 KB.
- Linked code (`size -m`, CLAP): __TEXT arm64 22.0 MB (1.0.4: 2.7 MB), x86_64 27.7 MB (1.0.4: 3.1 MB).
- What it is made of (`logs/size-by-crate.txt`, __TEXT+__DATA of the static library's archive members, arm64, before the linker drops dead code, 34.0 MB): the stem engine's ONNX runtime (`tract_core` 9.2, `tract_onnx` 2.7, `tract_nnef` 2.0, `tract_transformers` 1.6, `tract_hir` 1.5, `tract_linalg` 1.4, `tract_data` 1.2, `tract_onnx_opl` 1.0) = 20.5 MB, 60 %; the editor (goodlookindri*, openplugin_dri) 4.5 MB, 13 %; the plugin, modules, SDK and std 5.7 MB, 17 %; the C codecs (Opus, Vorbis, Ogg) 1.9 MB, 6 %; compiler builtins 1.0 MB; MP3 (rusty_mp3) 0.4 MB.
- So almost all of the growth is the ONNX runtime the stem engine links (tract_nnef, tract_transformers and the ONNX operator sets are candidates to leave out if the model needs only plain ONNX ops). Not checked: which tract features the model really needs.

## Environment
- OpenLimiter 1.0.4-Beta is installed system-wide (root, `/Library/Audio/Plug-Ins/{VST3,Components,CLAP}`, pkg receipts com.opengrid.openlimiter.pkg.*). Not removed (brief).

## Observations (not faults; recorded for comparison)
- clap-validator: build 1 and 2, 0 failed. The `scan-time` (136-222 ms) and `process-audio-denormals` (2.3-9.4x) warnings appear in some runs and not others; 1.0.4 was clean in both of its runs (denormals 1.34x once).
- auval: AU VALIDATION SUCCEEDED (build 1 and 2), 3371 parameters; 15 "Parameter did not retain default value" warnings, all -0.0 against 0.0 (1.0.4: 3), the new ones on OpenMultiband's Comp Make-Up and Key Low-Pass.
- pluginval 1.0.4 (tool version), strictness 10, in process: VST3 SUCCESS (35 s), AU SUCCESS (41 s), build 2. Error lines are lilv reading `.DS_Store` in the LV2 folders, as in 1.0.4; AU also "WARNING: Disabling non-main buses failed".
- Scan/load: REAPER add_fx 0.1 s (VST3 1.0.4, CLAP 1.0.4 and build 2), AU 0.8 s (1.0.4); reopening a session 0.2-0.6 s with build 2. No host or validator limit hit at 3371 parameters (auval lists all 3371; REAPER shows 3374 with its own three).
- REAPER and CLAP/AU parameter changes: the plugin receives them while processing; a session saved straight after setting values (no render in between) keeps the old values. Host behaviour, noted so later tests render before saving.

## Q1. Why the earlier seeded 1.0.4 CLAP sessions rendered silent or dry (not a plugin fault)
- `legacy/legacy104-clap.rpp` holds only default values (decoded: tools/replay_state.py): saved before the plugin had processed, the CLAP trap noted under Observations. Its renders equal the dry signal bit for bit in 1.0.4 and build 2, so those nulls proved nothing.
- `legacy/legacy104-clap2.rpp` holds the seeded values and they mute by themselves. Offline through the plugin code (tools/replay, second route): chain -187 dBFS; Classic Limiter alone -99 dBFS (Output -89 dB seeded), Loudness MAX alone -137 dBFS (Input Gain -90 dB, Output -43 dB), Overtone Generator alone -50 dBFS (Listen on). Seeding every parameter uniformly in 0.25..0.75 does this.
- Replacement: `legacy/seed.json` (tools/seed.py): all 17 older modules on, continuous settings within 8 % of default (Final Wall and Floor Lifter pushed until they act), toggles and choices default. Offline: each module alone changes the signal, the chain peaks -1.9 dBFS.

## E1. Every OpenLimiter copy was removed from this Mac during the run (environment, not a plugin fault)
- 22:01:16 the user plug-in folders changed (build 2 VST3, AU, CLAP gone), 22:01:34 `/Library/Audio/Plug-Ins` (1.0.4 VST3, AU, CLAP, LV2 gone). Pkg receipts com.opengrid.openlimiter.pkg.* are still listed.
- Not done by this test (no command here writes to those folders; /Library needs admin). OpenGrid Plugin Manager was started 22:00:55 and its `downloads/removal/remove.sh` (rewritten 22:01) removes OpenPreamp, so the owner appears to be uninstalling by hand. That OpenLimiter went the same way is an inference.
- The CLAP suite had loaded build 2 before that (lsof: user-folder path) and finished; the AU suite and the CLAP editor check that followed failed at add_fx ("could not instantiate") because nothing was installed.
- Asked before putting any build back.

## E1 resolved (22:46)
- The owner approved putting build 2 back (and VST3 testing, and 1.0.4 in the user CLAP folder for a few minutes). Reinstalled 22:46 (logs/install.txt). User-folder binaries equal `dist/` by sha1; `/Library/Audio/Plug-Ins` holds no OpenLimiter.

## Suite results, build 2 (all exit 0, logs/run-formats.log)
- CLAP, AU, VST3: load, finite, not silent (rms -14.9 dBFS, peak -3.5 dBFS), repeat render differs by -240 dB, state save and reopen over every parameter (a runs), 5 editor close/open cycles, editor opens 1200x913 (b runs). Host parameter count 3374 (CLAP, AU), 3375 (VST3: one more `Bypass` entry than CLAP).

## Q2. "every parameter is shown in the GUI: PASS" in the b runs is not coverage (QA method, not a plugin fault)
- `tools/run_formats.sh` ran the b suites with `--max-params 2` to get the editor-opens capture. The visual check therefore tried only `Gain L` and `Gain R` (suite-*-b/report.md has two parameter rows). The earlier summary lines saying every parameter is shown must be read as "2 of 3374". GUI coverage is tracked separately (ledger M3, C3, K7, T9).


## Q3. In REAPER the first render after a parameter change is not a clean measurement (QA method; reaches earlier sweeps)
- `tools/probe.py`, logs/probe.txt (CLAP) and logs/probe-vst3.txt (VST3): after any change, render 1 differs from render 3 by about -105 dB (a gain move) to -6 dB (a change that moves the latency); render 2 equals render 3 bit for bit.
- `qa/tools/module_sweep.py` takes its reference as the first render after switching a module on and calls renders the same below -100 dB: for a module with latency every parameter then differs and reads "ok", so a dead parameter would pass. The generic suite's audio sweep (plugin-daw-test, reaper_qa.py) also takes single renders. This round's first sweep run was stopped for this (logs/sweep-unsettled-INVALID.log); the copy in `tools/` now renders twice and judges the second.
- So the "ok" rows of earlier release sweeps made with the original tool are weaker than they read. They were not re-run here.

## Results, build 2: latency compensation (PASS)
- `tools/latency.py` (logs/latency.txt, latency-44100.txt, latency-96000.txt): at 44.1, 48 and 96 kHz every pure-delay setting nulls against dry exactly (OpenMultiband one band with everything off; Stem Mastering without a model with no tool, the vocal compressor, the multiband, all five tools). Every other setting of mband, clip and codec has its impulse peak 0 to 6 samples from dry (codecs 0; crossover and zero-latency filters 1 to 6).
- The "reported" column is read after the render, at the device rate (48 kHz); alignment is judged by the impulse at the render rate.

## Results, build 2: Codec Preview (PASS)
- `tools/codec.py` (logs/codec.txt), offline renders at 128 kb/s: Opus, Vorbis, MP3, AAC: lag 0; codec minus dry -35 to -37 dBFS rms on music at -17.8 dBFS rms; repeat renders identical; none of 98 music blocks of 100 ms dry or silent; Difference equals codec minus dry within -138.5 dBFS (24-bit renders). Page: four codecs available, "CODEC IN TIME", no "BOUNCE INEXACT" after the bounces (host/codec/editor-*.png, Opus and AAC looked at).
- Not a fault: on the original music (peaks at 0 dBFS) decoded audio overshoots and the 24-bit render clips; Difference and codec minus dry then differ almost only at samples where the codec render is at full scale (logs/codec-fullscale-music.txt). The -6 dB copy `host-music.wav` removes it.

## Results, build 2: Stem Mastering without a model (PASS)
- logs/stems-nomodel.txt: both passes null against dry exactly, latency 0. A vocals solo renders silence (documented: stem-master REPORT 7.2).

## F3. OpenClip's gain-reduction meter shows reduction that did not happen (DISPLAY, confirmed two ways)
- `crates/clip-bands/crates/clip/src/lib.rs:401-408` and `457-465`: a clipper's reduction is the block's input peak minus the same block's output peak, but its output is delayed by its latency (126 samples at the defaults). At an onset a loud input block is compared with a quiet delayed output.
- Offline (`tools/clipmeter`, logs/clipmeter.txt): module defaults, noise bursts at -30 dBFS (nothing to clip), blocks of 512: the meter reads up to 170.4 dB, 47 of 375 blocks above 1 dB. Zero Latency on: up to 2.3 dB (block peaks move with the crossover's phase; output rms equals input rms).
- Host: OpenClip page right after playing music that peaks at -6 dBFS with the ceiling at 0 dB: the shared GR meter is lit to the bottom of its 24 dB scale (host/shots/clip-now.png, side by side with OpenMultiband in host/shots/gr-columns.png).
- Effect: GR meter, history GR line, rack chip activity, Chain GR read-out (`src/lib.rs:515-545` uses the value for display only). The audio is not affected.
- The stand-alone clipper has the same lines (OpenClipMultiband `crates/clip/src/lib.rs:376-439`): by the owner's decision of 2026-12-04 it belongs in that product's known issues too.

## G1. Stem Mastering page: Solo and Mute read the same, and nothing shows the analysis (GUI, confirmed two ways)
- host/stems-nomodel/editor-nomodel.png: each stem's two switches read alike ("STEMS VOCA..." twice, and so on), knob labels are cut, the 712 parameters sit on 60 pages of 12.
- Code: `src/ui/pages/stems.rs` is the generic grid; nothing under `src/` reads the module's state, progress or error view slots.
- Effect: Solo and Mute can be told apart only by position; with no model, or before an analysis ends, a soloed stem is silent and the page gives no reason.

## F4. Stem Mastering gets no stems in CLAP: the SDK reports the free-running sample counter as the timeline position (FUNCTION, confirmed four ways; reported at once)
- Host, CLAP (logs/stems-model.txt): the first pass nulls, then 600 s of replays never give a vocal stem (host/stems-model/editor-timeout.png). The model variable was in the host process; the worker thread sleeps (logs/sample-stems.txt).
- Host, VST3, same build and script (logs/stems-model-vst3.txt): stems 6 s after the capture pass; the stem checks all pass (below).
- Code: OpenPluginSDK 247999b `crates/openplugin-targets/src/clap.rs:1012` hands `process.steady_time` to `apply_transport`, and `:1699` sets `Transport.sample_pos` from it. The ARA path in the same file (`:2709`) computes the position from `song_pos_seconds`. VST3 uses `projectTimeSamples` (native/vst3/OpenPluginVST3.cpp:1522).
- Offline (`tools/stemsprobe`, logs/stemsprobe.txt): the build 2 module with the real model, offline pass of the 10 s file: vocals solo at the captured positions -24.2 dBFS; the same audio with positions counting on: silence; at the captured positions again: -24.2 dBFS.
- Effect: in CLAP hosts every play of a region lands at new positions: solos are silent, mutes and tools do nothing. Any SDK plugin that reads `Transport.sample_pos` in CLAP has the same wrong position.
- A fix belongs in the SDK (sample_pos from `song_pos_seconds` x rate, rounded, when the transport has seconds). Nothing was changed here.

## Results, build 2: Stem Mastering with the model, VST3 (PASS; CLAP fails, F4)
- logs/stems-model-vst3.txt: tools off nulls against dry (-999 dB), repeat identical; each soloed stem equals the engine's own split of the dry render (`crates/stems` split example) to about -147 dBFS rms (SNR 122-125 dB), the other stems sit at about -21 dBFS from it; the four solos add up to dry except the first 236 samples (the 5 ms fade of the gate; the residual is silent while a stem is soloed).
- The engine alone on the same render: four stems add back to the input within -153 dBFS rms (logs/split48.txt, engine48/).
- Note: the 10 s test music has no vocals in its first 2 s.

## Results: a 1.0.4 session reopened in build 2 (PASS)
- `tools/step3.sh` with `session104.py` (logs/step3.txt): 1.0.4's CLAP sat in the user CLAP folder from 23:54:35 to 23:56:13 at the latest, build 2 was put back from `dist/` and confirmed by sha1 (cbe3fb32). No running host held the CLAP at the swap.
- Session made in 1.0.4 with all 17 older modules on (`legacy/seed.json`: continuous settings within 8 % of default, Final Wall and Floor Lifter pushed until they act). Reopened in build 2: 0 of 1981 older parameter texts differ; both renders bit-identical to 1.0.4's own render files (0 of 192000 frames differ); latency 7707 in both; the processing is audible (peak difference to dry -0.1 dBFS).
- Tool note: logs/step3.txt prints -138.5 dBFS for the cross-build difference. That was the tool re-saving the 1.0.4 render with one-step rounding; the host files compare equal. Tool fixed.

## Results, build 2: Stem Mastering multiband with stems present, VST3 (PASS)
- `tools/stems_unity.py` (logs/stems-unity.txt): tools off nulls (-999 dB, latency 0); the stem multiband with its 24 sections and limiter off nulls against dry at -138.5 dBFS (24-bit) on drums, vocals and bass, lag 0, reported latency 3047; band 1 gain at maximum is heard.

## Load on this Mac during the measurements (10 cores)
Load was not recorded beside each result at first. What is known (1, 5, 15 min):
- 2026-12-04 23:08: 5.5 / 7.5 / 8.6. 2026-12-05 00:12: 219 / 198 / 161. 00:14: 249 / 214 / 172. 00:15: 233 / 219 / 178.
- Taken 23:10-23:25, load not recorded, low to moderate at the start: Q3 probes, latency (all three rates), Codec Preview, Stem Mastering without a model, page captures. Each rests on bit-identical repeats or exact nulls, so load did not decide them.
- 23:14-23:37, load not recorded and rising: the mband/clip/codec host sweep (4 hosts). No silent or failed rows; its dead rows are judged only by the offline rechecks.
- 23:25-23:37: the CLAP stems run. Its failure stands: read in the code, reproduced offline, VST3 passes.
- 23:49-23:56, load probably high: VST3 stems checks, stem multiband nulls, the 1.0.4 session. All passed with exact or bit-identical comparisons.
- 23:52-00:12, load up to about 220: the 4-host VST3 stems sweep, stopped on the notice. Only its finished groups with no dead row count as evidence; its dead counts are hypotheses. The offline sweep (tools/stemsprobe, deterministic) replaces it.

## Results, build 2: parameter sweeps of OpenMultiband, OpenClip, Codec Preview (PASS)
- Host, CLAP (`tools/module_sweep.py` copy, two renders per measurement; sweep/module-sweep.md; 23:14-23:37, load not recorded): OpenClip (77 and its switch): 38 ok, 40 conditional, 0 dead. Codec Preview (3 and its switch): 4 ok. OpenMultiband (590 and its switch): 128 ok, 178 conditional, 285 dead. No non-finite output.
- The 285 dead rows, each resolved from the build 2 source (offline, independent of load):
  - 101 by the project's `recheck_dead_parameters` (sweep/dead-check.tsv).
  - 162 by a targeted copy of it (`tools/targeted_recheck.py`: solo, mute and bypass at defaults, all six bands, the group's section on; sweep/dead-targeted.tsv).
  - 22, every one a Key Source switch, by an external-key test (logs/keysource.txt): with a key that differs from the input all 24 Key Source switches change the output (-38 to -7 dBFS).
- Corrected by Q4: no host "ok" is taken alone; the verdict rests on the offline checks. Not tried: an external key through a host sidechain.
- QA notes: the host sweep cannot reach bands 5 and 6 (the band count lies outside its retry window), and the project recheck also randomizes mute and bypass, so band 1's gate was live in only 1 of its 40 states.
- Live switches (band count, slope, Zero Latency): the multiband crate's contract and regression tests pass on the build 2 source, the 44.1, 48 and 96 kHz live-switch tests included (logs/multiband-tests-b2.log, load about 270). Not tried in the host.
- GUI reach: the 49 UI tests pass on the build 2 source, `every_parameter_can_be_reached` included (logs/ui-tests-b2.log).

## Q4. A host sweep group can pass parameters that cannot act (QA method; corrects the sweep results above)
- Indices 2101-2140 of the settled OpenMultiband sweep (band 2 gate and compressor, the first job of one host, 23:15) and the Dynamics Restore group of the stopped stems sweep (23:55) each reported every parameter "ok" at the first try. The gate is off by default and the stem tools get no key, so that cannot be: the group's reference render did not match the later renders. Cause not established (a host restart after a latency change, or load).
- So no host "ok" is taken alone. All 382 OpenMultiband and OpenClip parameters the host passed were checked again from the build 2 source with the targeted recheck (sweep/host-passes-rechecked.txt, sweep/dead-targeted-hostpasses.tsv, logs/recheck-hostpasses.log): 380 act; the 2 that stayed dead there are band 2 Key Source switches, which act with an external key (logs/keysource.txt).
- The sweep copy in tools/ now renders once after loading, requires each reference to repeat, and marks the group skipped if it does not. Codec Preview re-run with it in one host (sweep-codec/, load about 105): 4 of 4 ok, no group skipped.

## Results, build 2: Stem Mastering parameters and tools, offline (replaces the stopped host sweep)
- `tools/stemsprobe` bin `stemsweep` (logs/stemsweep.txt, sweep-stems/offline.tsv; 00:16-01:29, load 228/218/179 falling to 72/115/178): the build 2 module with the real model, one analysis of a 2 s excerpt with vocals and drums, then deterministic playback passes, every render settled.
- Each tool changes only its own stem: vocal compressor (5 of 6 settings) and vocal DualSone (6/6) only the vocals; drum DualSone, Dynamics Restore and the stem multiband (6/6) only the drums; the other stems stay equal to the tools-off split.
- 712 module parameters: 462 act, 213 conditional, 37 dead in the retries. Of the dead rows, 25 are Key Source switches (Dynamics Restore and the 24 of the stem multiband): the stem tools are run without a key (crates/stem-master/src/lib.rs, `tool.module.process`), so External has no effect. The vocal compressor's Key Filter only filters an external key (crates/comp-dual/src/lib.rs, `det` under `ext`): no effect for the same reason.
- The other 11 were tried again with what they need forced on, up to 300 states (logs/stemsweep-targets.txt): 11 act, none stays dead. So 686 of 712 parameters act, and the 26 without effect are the Key Source and Key Filter switches above.
- The stopped host sweep (VST3, 4 hosts, heavy load) is not used as evidence: its Dynamics Restore group passed all 21 parameters at the first try, Key Source and Ceiling Type among them, which cannot act at the defaults (Q4).

## G2. In Stem Mastering, "Key Source = External" turns the vocal compressor off (FUNCTION, read in code; owner decision)
- The stem tools get no key. The vocal compressor then listens to silence when its Key Source is External (crates/comp-dual/src/lib.rs, the key falls back to zero), so it stops compressing; Dynamics Restore and the multiband ignore the switch. 26 Key Source and Key Filter switches are exposed to the host and the page with no effect at all. (The second round's keys from stems may change this.)
