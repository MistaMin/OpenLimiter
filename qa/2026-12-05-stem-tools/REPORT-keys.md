Keys piece e64f296, 93f98c5, 07d50dc, dc2a558: all three hold, nothing else moved (my own measurements)

VERDICT
On a clean copy of dc2a558 (qa/2026-12-05-stem-tools/src-h7), with the same rig, song excerpt, model and settings as before, set against the commit before the piece (3769584, src-h6) in the same session: (1) the multiband's key is now in step with its band; (2) the compressor without a sidechain is its Internal detector bit for bit, and the other four still fall back; (3) the stem Suppressor starts at -60 dB, the chain's at -80 dB. Compared bit for bit in 99 renders per build, nothing else changed. Evidence: findings.md section K, logs/h7-*.txt and logs/h6-*.txt, tools/h7probe, tools/h6probe, tools/keys_compare.py.

1. The multiband key (e64f296): in step with the band
 Same test as before (h3onset): a 20 ms burst in the plugin sidechain at 0.9 s keys the multiband on the drums; when does the stem's gain first move by 1.5 dB, in samples from the burst (48 kHz)?
   defaults (2 ms look-ahead in every section):  3769584 -2912   dc2a558 -64
   Decompressor 10 ms (in front of the compressor): -3296 -> -64
   Gate 10 ms (in front):                           -3296 -> -64
   Decompressor and Gate 10 ms:                     -3680 -> -64
   Decompressor and Gate 0 ms:                      -2720 -> -64
   De-Expander 10 ms (behind):                      -2912 -> -64
   Compressor's own look-ahead 10 ms / 0 ms:        -3232 -> -384 / -2848 -> 0
   all four sections 0 ms / 10 ms:                  -2656 -> 0 / -4000 -> -384
   Zero Latency on (the 2560 split stays):          -2560 -> 0
   key delayed by 1000 samples / by 3047:           -1920 -> +960 / +128 -> +2976
 So the reaction no longer comes 2.9 to 4.0 thousand samples before the key. It starts about where the compressor's own look-ahead puts it (2 ms), does not move with the look-ahead of the sections in front or behind, moves with the compressor's own, and follows a delayed key one for one. The reaction now spans the burst (largest change at +640, last at +24928; before at -1344 and +22464).
 Every other tool as before (h3onset): compressor +0, Dynamics Restore +64, DynEQ +192, Suppressor -1184 with its Floor at the old value: the same numbers.
 Not changed and not meant to be: each band still takes the full-band key, so the multiband keyed by its own stem is still far from its Internal detector (-25.1 dBFS, before -23.2); timing was not the reason. The Linkwitz-Riley path is not reachable from the stem tool: not measured.

2. The compressor without a sidechain (93f98c5)
 Ext Key on Sidechain, nothing in the plugin's sidechain, nine cases (each keyed tool alone and behind another tool): the compressor (2 cases) was the tool off (-240.0 dBFS) and is now its Internal detector bit for bit (-240.0 against Internal, -7.1 from off). Dynamics Restore, multiband, DynEQ, Suppressor (7 cases): Internal bit for bit (-240.0), as before.
 A silent sidechain (connected, zeros) is still silence: compressor = tool off (-240.0), Restore and DynEQ -240.0, Suppressor -141.0, multiband -25.8; the same numbers as before.
 The new read-out, view()[6] (the view has 7 values, 6 before): 0 with no sidechain, 1 with a silent one, 1 with noise, 0 again with none; a sidechain shorter than the block counts as none (0); the same with the host stopped and playing.

3. The Suppressor's Floor (07d50dc)
 Stem tool: suppFloor default -60 dB (range -100 to 0), Depth default 0 %. The chain's module (what src/lib.rs makes): floor default -80 dB, Depth 0 %, unchanged. The default is what the DSP uses: Unmask on the Other stem keyed by the vocals, Depth 100, Floor untouched = Floor set to -60 bit for bit (-240.0 dBFS), -17.4 dBFS from -80. In my excerpt the other stem loses 4.9 dB at -80 and 1.8 dB at -60 while the voice sings (the commit's 11 and 5 dB are from five songs, not redone). The tool itself is unchanged: the onset table at Floor -80 is the old default's, at -60 the new one's, on both builds.

4. Nothing else moved
 Nine key cases, eleven scenarios each (Internal, off, no sidechain, silent, noise, four stem keys, a stem key with noise, Internal with noise connected), raw outputs of both builds bit for bit (the Suppressor with its Floor set to -80 so its new default hides nothing): Restore, DynEQ, Suppressor bit equal in all 11, also behind a PrecisionEQ or a Suppressor. Compressor bit equal in 10; only "no sidechain" differs (the intended change). Multiband bit equal with its Internal detector (also with noise connected), tool off, no sidechain, silent sidechain; it differs only where an external key is used (plugin sidechain with noise -17.7, the four stem keys -30.6 to -36.6, stem key with noise -34.7 dBFS): the intended change.
 dc2a558 (test tolerance): consistent with what I measure; two passes of the stem tool after a reset differ by -156.5 dBFS.

TWO THINGS YOU SHOULD KNOW
 - At about 12:48 the untracked files of my QA folder (tools, scripts, logs, binaries) were gone for about a minute and then came back with new times. The main repo's stash list holds "review-fixes-wip" on next, which would do exactly that; I did not see who ran it, so this is a likely cause, not a proven one. qa/2026-12-05-stem-tools is not ignored by git. One probe binary I had copied turned out to be an older build (found with `strings`); I rebuilt it and reran everything it touched, and nothing in the numbers above comes from the interrupted runs. I added .gitignore files to my out/, results/ and the build outputs under tools/ (the owner's rule: derived audio stays out of the repo). Anyone stashing with untracked files in this repo can take other tabs' work away the same way.
 - Limits: one song excerpt, 48 kHz, offline, no host.

Part 2 (stem storage, second render finds its stems without an analysis, with the real model) waits for the commit hash.
