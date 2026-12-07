# Scope ledger: host round 2 in REAPER, do stems survive a render?

Project: OpenLimiter   Branch / commit: next; build 3 = 4b05db2 (superseded), build 4 = 9b9798e (the one reported)   Started: 2026-12-05   Agent: dispatched worker of the coordinator
Brief: design/p0/task-host-round2.md; changes: msg_e86671b1c55c (build 4), msg_08ffc6935eef (priority order, probe), msg_5c0f22c281fd (nothing on the local disk), msg_e5dac8cbf0e3 (gate steps 1 to 3), msg_499c7b2559a9 (hold heavy runs)

Sources of scope:
- Request: "Host round 2 in REAPER on a new build: do stems survive a render?" parts A to D (brief above)
- Detail of each row: findings.md; numbers in logs/ and host/

Status words: verified = measured on the build named; failed = measured and wrong; todo = not yet measured (held or not reached); unverified = could not be measured (reason).

## Items (VST3 unless named; build 4 = 9b9798e)

| ID | Item | Source | Code | GUI | Test | Evidence | Status |
|---|---|---|---|---|---|---|---|
| A1 | Song, plugin, Stems On with one stem down 6 dB, played once in real time, waits for "ready" | brief A.1 | crates/stem-master | none: a state of the page | tools/a_stems.py play | logs/a-vst3-pr.txt, a-vst3-b4.txt: 25.9 s wall clock, position 23.97 s, ready 12 to 16 s later, list of 283 pages | verified (b3, b4) |
| A2 | Offline render has its stems from the first block | A.2 | store.rs, lib.rs block() | none | tools/analysis.py diff_report | b4: stems in from frame 304 (64 samples of proof + 5 ms gate), rest -118 to -149 dBFS rms; BUT 2 to 25% of full-speed renders have unprocessed stretches (see A8a) | failed at the rate (clean renders pass) |
| A3 | A second render nulls against the first | A.3 | same | none | an.null | clean pairs: bit equal; a render with a stretch does not null | failed at the rate |
| A4 | Online render (real time) from its first block | A.4 | same | none | speed variant RENDER_1X=2 | b4: clean once with stems; 7 online renders limiter-only clean (host/probe-rt, logs/rt-gate.txt) | verified (b4) |
| A5 | Holding place: content and size for the song | A.5 | store.rs | none | tools/hostlib2.py holding_summary | b4 after play: 1 list of 283 pages, stem files 35 MB in all (other tabs' test files share the folder, E5) | verified (b4) |
| A6 | Quit, restart, open, render without playing: stems from the first block; open time with and without stems | A.6 | store.rs | none | tools/a_stems.py restart | b3: bit equal, open 2.99 s with stems; b4: first render after reopening had a stretch (SDK gate); open time on b4 not yet taken | b3 verified; b4 partly (todo: open time) |
| A7 | Two instances on two songs, quit and reopen: what each has at once, what only after its song played | A.7 | store.rs lists | none | tools/a_multi.py vst3 a7 | not run on b4 (held: writes the stems folder) | todo |
| A8 | Faults: (a) render starting unprocessed then processed, (b) two renders not nulling, (c) the wrong song's stems for even one block after switching song | A.8 | | | tools/a_multi.py vst3 a8 | (a) and (b) FOUND on b3 and b4: cause = SDK gate (logs/report-step1-caller.txt); (c) b3 run in logs/m-vst3-b3-a8.txt, b4 not run | (a) (b) failed with cause; (c) b4 todo |
| A9 | Priority step 1 (coordinator): do the stretches still come on b4, counts, and does a render differ from module-off elsewhere | msg_08ffc6935eef | | | catch / repeat series | plain renders 2 of 16, after the pass 1 of 2, reopened 1 of 1; elsewhere no difference | verified: still come |
| A10 | Priority step 2: does a lost page still stay lost (list joins / older list) | msg_08ffc6935eef | store.rs | none | a long render with a stretch, then renders | not measured: a stretch costs no page on b4 in the series seen, no new list was written; needs a clean run with the stems folder | todo |
| A11 | Priority step 3: cause of the stretches, with probe rings | msg_08ffc6935eef | SDK block.rs 448, lib.rs with_exclusive | none | probe build, tools/ringscan.py | rings: the module is not called (position gaps = stretch lengths); SDK probe: REAPER's main thread, set_track_info, 2 per object, 90 to 220 ms after creation, wait of enter_state | verified |
| A12 | Gate step 2: real time, saves and track changes, hot signal | msg_e5dac8cbf0e3 | | | tools/rt_gate.py play | 0 dry blocks in 100 s with 12 saves, 300 renames, 300 colours, 150 undo points; saves ungated (median 32 us) | verified (b4) |
| A13 | Gate step 3: released 1.0.4-Beta | msg_e5dac8cbf0e3 | | | tools/rt_gate.py offline, quiet | 0 of 437 full-speed renders with a hole, 8 online equal; build 4 clean 9 of 398 | verified (no hole seen; cause of the difference unknown) |
| B1 | A.1 to A.3 in CLAP | brief B | | | a_stems.py clap | not run | todo |
| B2 | A.1 to A.3 in AU | brief B | | | a_stems.py au | not run | todo |
| C1 | F3: clipper gain-reduction meter reads nothing where nothing is clipped | brief C | | clipper page | | not run | todo |
| C2 | G1: Stem Mastering page: status, strips, S and M, tool chips, named switches, reverb send chip | brief C | | page | screenshots | not run | todo |
| C3 | G2: stem tools' keys through a real host sidechain | brief C | | | bridge `send` | not run | todo |
| C4 | Screenshots of the page: no model, listening, analysing, ready, restored from disk | brief C | | page | screencapture -l | not run | todo |
| D1 | A fast bounce of build 4 can pass 1 to 4 blocks unprocessed (a limiter then passes +5 to +8.6 dBFS over its 0 dBFS ceiling; 3.5% of renders with a hot song) | found | SDK gate.rs enter_state, lib.rs set_track_info | none | rt_gate.py offline (float) | findings.md; host/probe-rt-pf | verified, reported |
| D2 | The holding place is shared with other processes' tests (their lists can be adopted) | found | store.rs | none | | findings.md E5 | verified |
| D3 | Default renders in a harness are 24-bit PCM and clip overs (not the plug-in's) | found | | | | findings.md E6 | verified |
| D7 | Pull request 71 (SDK 4ed7cce) with the plug-in at 703dab6: no render differs, no sample over the ceiling, bounce and real time (VST3) | order (acceptance) | SDK gate | none | acceptance.py acc | logs/report-pr71-acceptance.txt | verified |
| D8 | The same on the head 0f3a7b1, VST3 bounce and real time; CLAP bounce of the +20 dBFS song | order (second acceptance) | SDK gate, CLAP render setter | none | acceptance.py 0f3a; clap_series.py | logs/report-pr71-acceptance.txt | verified (CLAP: bounce only) |

## Parameters (host list vs ledger)

Host list dumped from: VST3 build 4 (3886 parameters; 1.0.4-Beta: 1985). The parameters this round touches: Stems On (3880), Stems Other Level (2666), Classic Limiter On (20), Gain L/R, Threshold, Output (read only). All other parameters are outside this round (the brief names none): not in a row, by scope.

## Exceptions (each needs a reason)

| Parameter / check | Exception | Reason | Decided by |
|---|---|---|---|
| none taken | | | |

## Open questions

- Why the released 1.0.4-Beta shows no hole while build 4 does (same SDK pin, same state declaration): the timing of REAPER's two track-info calls per object is the guess; needs the probe on the tag's source (a build: held).
- Whether older pins (1.0.3-Beta, SDK d93d926) take the gate in set_track_info: not read.

## Out of scope

| Item | Decided by | Where |
|---|---|---|
| The SDK fix of the gate (an offline render must never skip a block) | coordinator / owner: the SDK author's work | msg_e5dac8cbf0e3 |
