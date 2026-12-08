# Host round 2: do stems survive a render? (findings; a finding is a hypothesis until reproduced a second way)

Coordinator brief: `design/p0/task-host-round2.md` (msg_72734362a085), then msg_e86671b1c55c (the store changed: 9b9798e, build 4).
Method: this folder's tools (`tools/`): hostlib2.py (REAPER driver with a private resource folder), rq/ (copy of the skill's REAPER driver and bridge with added commands: transport, tracks,
sends, set_source, render with bounds, open with timing), a_stems.py (part A), analysis.py (per-second difference against the module-off render, against what it should be).
Song: excerpt of an owner's song, 24.0 s, 48 kHz (host/songs/songA.wav, not for git). "Something heard": Stems Other Level -6 dB (the stem is steady from the first second).
Expected difference (module on minus module off) = (10^(-6/20) - 1) x the other stem of the engine's own split (crates/stems `split` example, same model, offline). The rest = difference - expected.

## Environment facts found while setting up (not plug-in faults)
- E1. The owner's REAPER settings name an audio device (a virtual one) that is absent: a test REAPER started from the owner's settings folder cannot play in real time (transport state stays 0).
  Fix used from 13:16: REAPER started with `-cfgfile <qa>/host/cfg/reaper.ini` (this REAPER 7.80 honours it: GetResourcePath() answers with that folder), a copy of the owner's plug-in caches and licence,
  its own startup hook in that folder's Scripts, and a silent virtual device (an input AND an output are needed: with an empty input REAPER shows a modal "You have not yet selected an audio device" that stops
  the bridge from loading), at 48 kHz, block 512. Real-time playback then runs at 1.0x (24.0 s of song in 25.8 s of wall clock including the stop).
- E2. Two short smoke instances at 13:13 and 13:15 ran through the harness's stock driver on the owner's own REAPER settings and saved them when they quit (reaper.ini and reaper-reginfo2.ini 13:15:47, reaper-midihw.ini 13:15:13).
  Round 1 did the same. Nothing in ~/Library/Application Support/REAPER has been modified since 13:15:47. Told to the coordinator (msg_6c589abd5dbb). Nothing was restored or rewritten.
- E3. Q3 again: the first render after a parameter change is not clean (module off, first render: not equal to the second). Every comparison below uses renders after a real-time pass or a second render.
- E4. A screenshot or a REAPER dialog that blocks start-up is found by listing the windows of the REAPER pid and capturing them (screencapture -l<id> works on hidden windows).

## Build 3 (4b05db2): installed 13:18:44, sha1 CLAP 802dddee, VST3 532a4e90, AU eb6531d4 (logs/install-b3.txt); build 2 moved to installed-b2/ (sha1 cbe3fb32, fbf6bcdb, 50a19e98)
The build: `scripts/build.sh` in a clean `git archive` copy (logs/build3.log), exit 0, VST3, AU, CLAP, LV2 (no AAX SDK near this copy), universal, 68 MB each, ad-hoc signed. 3886 host parameters (build 2: 3375).
Plug-in loaded by REAPER: the user-folder VST3 (lsof). No system copy exists.

### VST3, one real-time pass, then offline renders (A.1, A.2, A.3, A.5, A.6; logs/a-vst3.txt, a-vst3-r2.txt)
- A.1 real-time play of the 24.0 s song: 25.8 s wall clock, position at the stop 23.99 s. Stems on disk 15 s after its end: one stem file 18,562,548 bytes (283 pages x 65,592 + 12), one list of 20,456 bytes (283 pages).
- A.2/A.3: renders 1 and 2 after the pass: difference to the module-off render equals the expected change to -119 .. -130 dBFS rms in every second from the second on; the first second reads -69 dBFS because of the first 256 frames
  (the 5 ms fade-in of the gate); from frame 256 on the rest stays under -80 dBFS. The two renders are bit equal. The stem file's modification time moved to the render (read by the new object).
- A.5 holding place after those renders: one list, one stem file, 18.6 MB; no new list for the new objects (they take the last list used in the process; nothing differed).
- A.6 quit, start, open the session (2.99 s with the stems on disk), render WITHOUT playing: the same numbers bit for bit, twice; one list and one stem file still.
- Render speeds: the project's render speed is stored as RENDER_1X in the project (0 full-speed offline, 1 = 1x offline, 2 = online: 24.6 s for the 24 s song, 1x 24.4 s; value 3 behaves as 0); `tools/rq/ext.lua` reads the saved session with another value and reopens it.
  Online and 1x renders in a fresh process: same numbers as offline.
### Fault found on build 3: unprocessed stretches in renders, per host block (reported msg_6c589abd5dbb)
- In 16 plain offline renders in a row (no reopening): 2 had a stretch. In 8 reopenings with 2 renders each: 5 of 16. In a further series: 5 of 13 (load 16). Directly after the playback pass 0 of 4; fresh process after a restart 0 of 5.
- At sample level (5 stretches): inside, the output equals the module-off render exactly (difference exactly 0); the edges are abrupt (the rest jumps from -120 to -30 dBFS inside 16 frames: not the 5 ms gate); every edge is a multiple of 512 frames (the host's block); the stretches are 19, 11, 5, 5 and 4 blocks
  (9728, 5632, 2560, 2560, 2048 frames) and not whole pages (offsets in the page 3584, 0, 512, 512, 2560). Two earlier ones were 24 blocks each. So the decision is per host block in the audio thread, not per page.
- Consequence: after a 24 s online render with 3 pages unprocessed a NEW list of 280 pages was written and every later object took it: the pages stayed lost for 5 renders over 3 minutes although the first list (283 pages) was on disk. After a restart with only the good list: all back.
- Hypothesis (not proven): a block whose transport the module saw as not playing, or whose position it did not know, is passed with no stems looked up (crates/stem-master/src/lib.rs, block(): position None, stems read as zeros, residual = input).

## Build 4 (9b9798e): see the sections below when written

### More environment facts (found while measuring build 4)
- E5. The stems holding place (~/Library/Caches/OpenLimiter/stems) is shared by every process of the user that runs the plug-in's stem module, tests of other worktrees (`cargo test` of store-fix-2, ara-regions) included: their lists and stem files appear in it while a host test runs. A new object with no identifier takes the newest list, so a foreign list can be the first one an object adopts.
- E6. REAPER's default render in this harness is 24-bit PCM: anything above 0 dBFS is clipped in the file. For levels over full scale use the float blob `ZXZhdyAAAAAAAAAA` (base64 of 'evaw' + 32 + 0; env RENDER_FORMAT, tools/fmt_probe.py found it).
- E7. REAPER does not run its script loop (defer) while a render command runs: a change made by the loop during a render happened 8 of 400 times. Changes during a render need another route; changes during transport play work (tools/rq/ext.lua `hammer`).
- E8. zsh here-documents and numpy/OpenMP take their temp files from TMPPREFIX and /tmp, not TMPDIR: with the startup disk full they fail ("can't create temp file for here document"). Set TMPPREFIX=/Volumes/Developer/tmp/zsh with TMPDIR.
- E9. The startup disk was filled to 0.1 GB at 15:07 by macOS's own aerial-wallpaper service (idleassetsd), not by a test (coordinator's finding); my files on it: the stems folder, and until 15:06 a probe copy of the VST3 (deleted by me, identical to vendor/src-b4p/dist-probe).

## Build 4 (9b9798e): the unprocessed stretches come from the SDK's gate, not from the stem module
- The fault of build 3 is still there on build 4: plain renders in a row 2 of 16 (frames 98816..148480, 133632..184320), directly after the playback pass 1 of 2 (20 blocks), reopened session 1 of 1; the stretches are exactly the host blocks in which the plug-in was not called. Elsewhere the render equals the module-off render plus the expected stems from frame 304 on (64 samples of proof + the 5 ms gate), -118 to -149 dBFS rms of rest. (logs/a-vst3-b4.txt)
- Probe build (copy of 9b9798e under vendor/src-b4p, never delivered: ring of what each block was given and did, tools/probe-lib.diff, tools/ringscan.py): in 4 of 16 failing renders the ring has a hole in the position sequence exactly as long as the stretch (50176, 27136, 1536, 1024 frames); transport fresh, pages in the table, no worker line, no queue full, latency 0, one prepare/reset/offline per object. The module is not called.
- SDK probe (copy of SDK 247999b under vendor/sdk-probe, never delivered): with_exclusive callers and every run of dry blocks on one clock (logs/report-step1-caller.txt, host/probe-sdk/sdk-gate.log):
  113 of 113 gate calls are HostSession::set_track_info from REAPER's main thread, two per plug-in object, 90 to 220 ms after its creation; none is a save or load (the plug-in's state is parameters only: no gate). The callback holds 0 to 3 us; the blocks are lost in the WAIT: enter_state() sets the STATE bit first, so every block that starts meanwhile goes dry, then waits for the block in flight (64 spins, yield_now): waits 0 us 60, 1-99 us 36, 100-999 us 10, 1-10 ms 6, over 10 ms 1 (median 0, p90 158 us, max 10085 us). The six stretches of that series (12288, 21504, 1024, 7680, 3584, 5120 frames) are six runs of dry blocks of the same frame counts, each inside one call's wait.
- Real time (host/probe-rt, logs/rt-gate.txt): 4 plays of 25 s with 12 saves, 300 renames, 300 colour changes, 150 undo points: 0 dry blocks; saves = 27 ungated state calls (median 32 us, max 336 us); renames and colours reach the plug-in not at all; 7 online renders clean.
- The case that matters (host/probe-rt-pf, float renders, hot song peak +20 dBFS, limiter on, ceiling 0.00): 7 of 199 full-speed renders had 1 to 4 dry blocks carrying the input through unlimited: +5.27 to +8.56 dBFS, 114 to 473 samples over the ceiling, and the limiter's envelope differs from a clean render for 71000 to 117000 frames after.
- Released 1.0.4-Beta (pkg sha256 checked, VST3 loaded from my own folder release104/VST3): 0 of 437 full-speed offline renders with a hole (build 4 clean bundle: 9 of 398); 8 online renders bit equal. Same SDK pin 247999b and same state declaration. Why it is clean is not known (timing of REAPER's two calls?); needs the probe on the tag's source.

## 2026-12-07 (continuation). Builds used: "fix build" = head 9860300 + SDK 0235f72 (pull request 71): VST3 sha1 118ae9eb101b (vendor/src-9860/dist-fix), CLAP sha1 1ca3fd140554 (dist-fix-clap, logs/build-fix-clap.log). The head is now 703dab6, one line further (crates/stem-master/src/lib.rs, a guard against a subtraction from zero).

### Environment facts
- E10. "File: New project" and "save a copy" leave REAPER asking "Save unsaved project before closing?" (modal: the bridge stops). Load proj/empty.rpp with the bridge command open2 (noprompt) instead.
- E11. A recorded take (track record mode "stereo output, latency compensated") lies 1024 frames early against the offline render of the same project at block 512: align by cross-correlation before comparing.

### Render-hole fix, part 2 (logs/report-pr71-part2.txt): 0 of 398 bounces with a hole (build 4: 9 of 398); in real time the recorded output equals the offline render to -144.7 dBFS through 12 saves, 300 renames, 300 colour changes, 150 undo points (control: a host bypass of one loop run is detected). verified.

### F3 (round 1: the clipper meter showed reduction that did not happen): FIXED in the host. verified.
- Fix build, VST3, OpenClip alone, screenshots while playing: music at -6 dBFS peak (4 instants), noise bursts at -30 dBFS (4 instants): the GR column is dark in all eight (host/c-vst3/f3-columns.png).
- Control: the same song at +6 dBFS peak lights it (about 1.5 and 6 dB, host/c-vst3/f3-hot-columns.png): the meter is not dead. Log logs/c-pages.txt.

### D4. FAULT: Stem Mastering on and a model file that cannot be opened = an offline render all but hangs (FUNCTION; unreleased branch; confirmed two ways)
- Condition measured: OPENLIMITER_STEM_MODEL names a file that does not exist (today the only way a model is named, src/lib.rs "stem_module"). Fix build VST3.
- 0.10 s of audio took 255.5 s to render, 0.20 s took 330.5 s; a 2 s render was at about a fifth after 10 minutes ("0.00x realtime", REAPER expected 44 more; host/g1-nomodel/hung-render.png). Controls, same script: variable unset 2 s in 0.6 s and 24 s in 1.2 s; real model 0.6 s and 1.1 s. Real-time play is not affected (6.13 s of position in 6.2 s). Load 7 to 20, another agent in the heavy slot (logs/d-offline-wait.txt).
- Where it waits (process sample during the hang, logs/sample-hung-render.txt): the render thread in thread::sleep under StemMaster::run.
- Why (READ in 9860300 = 703dab6): crates/stem-master/src/store.rs:797 pending() answers u32::MAX while the model identity is not worked out; identify() fails for ever on a file that cannot be opened (worker.rs retries each pass), so lib.rs await_pages() waits its whole OFFLINE_BUDGET of 5 s again for every block it is asked for. In the code since 9b9798e (build 4); 1.0.4-Beta has no stem module.
- A user meets it when the named model is moved, renamed, unreadable or on a drive that is not there; and it would meet every user if a later build names a default model path that does not exist yet.
- Not tried: a model file that exists but is damaged or unreadable by permission; CLAP and AU (same code).

### G1 (the Stem Mastering page; round 1: not built): the page is there and tells its states. verified (fix build, VST3, screenshots host/g1*/ , montage host/g1/g1-states.png)
- Four strips with Level, S and M (read apart), tool chips per stem (vocals 6 incl. the reverb send VVerb, drums 6, bass 2, other none), the selected tool with named switches.
- Status line: "No audio yet - press play; the input passes unchanged", "Listening - N s recorded", "Analysing - 0%", "Stems ready - 23 s of the timeline", after quit and restart "Stems ready" at once without playing; variable unset: "No model installed - audio passes unchanged" in red.
- D5 (seen): with no model the page says "Listening - N s recorded" while it plays; "No model installed" shows only after the transport stops. The "!" on the rack chip means "output can pass its ceiling" and is ALWAYS on for this module, by design (READ pages/stems.rs:550; corrected 12-07: an earlier text here said it goes out when the stems are ready).
- The project with stems to restore opened in 3.03 s (load 8 to 11).

### G2 (stem tools keys through a real host sidechain). verified (fix build, VST3; logs/c-g2.txt, second run)
- Track 2 sends noise bursts to channels 3/4 of the plug-in track. VComp, DRest, multiband, Supp, DEQ: key switch External = key muted and key playing give different renders, the difference in the burst seconds (rms -22.9, -20.0, -23.9, -46.1, -32.6 dBFS); key switch Internal = bit equal. 
- D6: with NOTHING routed (stereo track, no send) External is not the same as Internal for any of the five: it is the tool switched off (VComp, DRest, DEQ bit equal to off; Supp -161 dBFS; multiband -42 dBFS). READ: commit 93f98c5 says that without a sidechain a keyed tool goes by its own detector; in REAPER that case does not arise (assumption: REAPER hands the plug-in a silent sidechain bus).

### Part A on the first fix build, VST3 (logs/a-vst3-fix.txt), empty stems folder; interrupted for the acceptance series at 16:50
- A.1 play 25.7 s wall clock to 23.98 s, ready 14 s later, list of 283 pages, 1 stem file 23.2 MB.
- A.2, A.3 and reopened renders at full speed (2), online (2), 1x not yet: stems in from frame 304, 0 unprocessed pages of 281 and 0 stretches in every one; session opens in 0.63 to 0.69 s. Online render again (A.4 step): rest under -80 dBFS from frame 320.
- NOT YET: the 1x offline render, A.6 (restart, render without playing; the step script compared against a file name of an older step: tools/a_stems.py line 219 wants seq_on1.wav), open time without stems, A.7, A.8.

### Acceptance of pull request 71 (18:07): plug-in 703dab6 + SDK 4ed7cce, VST3 sha1 e5738635d304
- PASSED. Float full-speed bounces: 0 of 199 differ at +20 dBFS (load 6.5 to 39.7) and 0 of 199 at +6 dBFS (load 6.1 to 11.4), 0 samples over 0.00 dBFS; real time recorded output equals the offline render to -144.7 dBFS with 12 saves, 300 renames, 300 colour changes, 150 undo points (bypass control detected). logs/report-pr71-acceptance.txt, logs/acceptance-acc.txt.
- Correction: the build 4 clean-bundle and released 1.0.4-Beta bounce series of 12-05 were 24-bit renders (afinfo on host/rt-vst3-b4, b4h, 104, 104h /offtmp.wav): their hole counts stand, they show nothing about levels over full scale.

### Second acceptance (19:28): plug-in 703dab6 + SDK 0f3a7b1 (head of pull request 71), VST3 sha1 1b59d6044fed, CLAP 579a8639c229
- PASSED. VST3 float bounces 0 of 199 differ at +20 dBFS (load 6.5 to 25.2) and at +6 dBFS (load 7.6 to 75.1); real time equal to the offline render to -144.7 dBFS with saves, renames, colours, undo points (load 17.4 to 58.7; bypass control: 18923 frames off, 4 samples over). CLAP +20: 0 of 50, sample-equal to the VST3 render. logs/report-pr71-acceptance.txt.
- E12. REAPER takes the CLAP search path from `clap_path_macos-aarch64` in [reaper] of the config file; naming only a private folder there keeps it from loading a CLAP of the same name from the user folder (lsof).
- E13. A git-archive copy gives every file the commit date: after pointing a path dependency at a new copy, touch the files, or cargo keeps what it built from the old one.

## 2026-12-07 evening: the merged SDK. "merged build" = plug-in 703dab6 + SDK source tree of 0f3a7b1 = of merge commit b90dfbd (same tree 33dcbed): VST3 sha1 1b59d6044fed, CLAP 579a8639c229 (vendor/src-703/dist-0f3a)
### Part C again on the merged build, VST3 (logs/c-pages.txt, c-g2.txt, c-m.stdout.txt; load 14 to 76, both heavy places held): as on the first fix
- F3: GR column dark in 8 shots (music -6 dBFS, bursts -30 dBFS), lit with the +6 dBFS song (host/c-vst3-m/f3-columns.png).
- G1: no audio yet, listening, analysing 0 to 100 %, ready (24 s), restored without playing, no model (red, after the stop only: D5 as before) (host/g1-m/g1-states.png). Project with stems to restore opened in 3.75 s (load 39).
- G2: the five keyed tools follow a host sidechain, same figures as on the first fix (-22.9, -20.0, -23.9, -46.1, -32.6 dBFS in the burst seconds); Internal bit equal; D6 as before.

### Part A on the merged build, VST3, one instance (logs/a-vst3-m.txt; load 28 to 72, other agents in both heavy places)
- A.1 play 26.9 s of clock to 23.99 s, ready 16 s later: one list of 283 pages, one stem file, 23.2 MB (A.5).
- A.2, A.3: stems in from frame 304; 0 unprocessed pages of 281, 0 stretches. A.4 online render and the 1x offline render: bit equal to A.2.
- A.6: REAPER quit and started, session opened, rendered without playing, twice: bit equal to the first render after the play.
- A.8 a, b: 20 times reopen plus 2 renders: 0 of 40 with an unprocessed page or stretch (build 4: 2 to 25 %).
- A.10 (does a lost page stay lost): not applicable on this SDK, no block is skipped; on build 4 no page was lost in the series seen.

### A7-F. FAULT: two Stem Mastering instances on two songs: an offline render gives only ONE of them its stems (FUNCTION; unreleased branch; confirmed two ways)
- logs/a7-confirm-m.txt (merged build): both tracks played once, both analysed (two lists of 283 pages). Mix of both tracks, 3 renders: share of song A change 1.000, of song D 0.005; track D alone is bit equal to module-off. Song D played again by itself: now D has 0.999 and A has 0.002; track A alone bit equal to module-off.
- logs/m-vst3-m-a7.txt: the same after quit and reopen, and after playing both again. Never the other song's stems: the loser passes unchanged, and nothing on the screen of a bounce says so.
- One instance, song put back (A.8, logs/m-vst3-m-a8.txt, and the same on build 3): song A analysed, then song D analysed on the same track, then A put back: A renders with no stems although its list is on disk.
- Why (READ, 703dab6): the session carries no list identifier (src/lib.rs:162 sets only the folder; the state is parameters only), so each new object (REAPER builds one per render) takes "the list used last here in this process, else the newest" (crates/stem-master/src/store.rs:720), whatever instance or song it is for.
- A mastering session with several songs on several tracks meets this.

### A.8 c and a small observation
- No wrong song's stems for even one block: song D right after the switch, 3 renders, bit equal to module-off.
- Seen once (A.7): two renders of the same 21 s differ in the last 384 frames only: one has the stems on the page the render ends inside, the other not (peak of the difference -28.8 dBFS).

### Step 3: why did the released 1.0.4-Beta show no hole in 437 renders? IT HAS THE FAULT. verified.
All: REAPER full-speed bounce, 32-bit float, song peaking +20 dBFS, limiter on, ceiling 0.00 dBFS, 200 renders compared per build, builds taking turns of 100.
- The released binary (VST3 sha1 b821b4d9dea3), load 31 to 110: output differs in 65 of 200 (34, 31), every one over the ceiling, up to 15605 samples, highest peak +13.6 dBFS (logs/rt-gate-r104now.txt). Build 4 clean (61504ea582f5), same turns: 40 of 200 (28, 12), highest +14.35 (rt-gate-b4now.txt).
- Probe build of the v1.0.4-Beta source (SDK 247999b plus logging, now with the blocks done at each gate call), load 63 to 142: output differs 55 of 200; build 4 probe build 48 of 200 (rt-gate-p104.txt, rt-gate-pb4.txt; tools/probe_calls.py on host/probe-rt-p104 and -pb4/sdk-gate.log).
  Both the same: 811 gate calls, all set_track_info (the host telling the track); 299 (release source) and 269 (build 4) land while the object is rendering, after 11 and 54 blocks (median); the wait for the block in flight is 0 us in 110 and 98 of them, 1 ms or more in 22 and 20, longest 4.9 and 4.5 ms; the call itself holds 1 us; 136 and 130 runs of dry blocks, median 6 and 10 blocks, longest 107 and 162 (not every dry run changes the file).
- So the release is not different in kind. The 0 of 437 of 12-05 was taken at load 5 to 8; the rate rises steeply with load (build 4: 9 of 398 at load 4 to 10, 40 of 200 at 31 to 110). READ: the state thread, once it has announced, spins and then yields while blocks pass dry, so a loaded machine drops more blocks per call.
- Not explained: why at load 5 to 8 the release showed none while build 4 showed 2 % (437 and 398 renders are too many for chance). Not measured again at low load.

### A.6 open time (logs/a-vst3-m.txt, opens.stdout.txt): fresh REAPER each time, load 116 to 145
- With stems to restore 3.53, 2.29, 1.77 s; with an empty holding place 1.34, 1.52, 1.59 s (in turn).

### Part B, CLAP on the merged build (logs/a-clap-m.txt; load 42 to 78)
- A.1 to A.3 pass: ready 18 s after the play, 283 pages, 23.2 MB; offline renders after the play: stems in from frame 240, 0 unprocessed pages, A.2 and A.3 bit equal. Reopened (full speed, online, full speed): from frame 304, no stretches. Online and 1x renders bit equal to each other; against A.2 they differ in frames 0 to 302 only (the stems come in 64 frames later in a reopened session). Round 1's CLAP timeline fault did not show.
- AU: NOT RUN. Testing the Audio Unit of this build means installing it into the user's plug-in folder: needs the owner.

### Part D on the merged build
- D4 (offline render hangs with a model file that cannot be opened) is still there: 0.10 s of audio took 225.9 s (load 105 to 150); real-time play unaffected (logs/d-offline-wait.txt).
- After the analysis (logs/d-session-m.txt): a render of 10 s to 16 s only has the stems from its first block (share 1.000). A bounce at 44.1 or 96 kHz from the 48 kHz session has them, first render included (share 1.000; REAPER keeps the plug-in at the project rate, all lists are 48000, so this is not the plug-in running at another rate).
- D9 (seen): the item moved 0.5 s later on the timeline after the analysis: two renders are bit equal to module-off (no stems, no stale stems), and nothing says so in a bounce. Moved back: stems again (0.998). Playing again is needed after any such edit.

### Corrected release 1.0.5-beta under load (21:30): PASSED. logs/report-hotfix-105-acceptance.txt
- 40 busy loops of tools/hotfix_series.py plus other agents: load 149 to 228. Released 1.0.4 and corrected VST3 in turns of 20: released 54 of 200 differ (51 over the ceiling, up to +14.35 dBFS, longest stretch over 0 dBFS 73582 frames), corrected 0 of 200; corrected CLAP 0 of 50. References bit equal to each other and to the quiet-machine render within one 24-bit step.
- E14. A reference made under load can itself be a hole (it was, once): check it for samples over the ceiling and against a quiet render before comparing.

