Round 2 report: the stem tools at 29bf434, offline, real model (checks 1 to 6) and the Unmask Floor (owner's question).
Everything is in qa/2026-12-05-stem-tools/ (findings.md has the numbers of every row, ledger.md the verdicts, logs/, tools/h3probe the rig, listen/ the listening files). No source edit, no git, no build or install, nothing outside that folder.
Load while running: 10 to 145 (other agents were on the machine; uptime beside every run in logs/).

THE ROWS
R1  1216 of 1216 parameters act: 601 at once, 615 in some state of their tool, 0 dead. Nine that looked dead need their section on (all act, with the value put back the reference returns bit for bit). A repeat of the PrecisionEQ rows with stronger pacing is still running (its first pass is identical: 17 act, 71 suspects, Placement/Pan dead in the retries as before); I will add its result to the next report.
R2  23 of 23 tool-on-stem rows change only their own stem (the other three -240 dBFS, bit equal); whole mix change = sum of the four stems' changes (second route) within rounding; 14 of 14 Stem moves while playing right (old stem released, new taken, others untouched).
R3  Stem keys: bit equal to the plugin sidechain fed that stem in 35 of 35 pairs (from the first sample; from 0.25 s where a PrecisionEQ is in front; the 36th pair is the Suppressor's own stem, refused on purpose), one sample late differs in all 35, a plugin sidechain alongside is ignored, four stems give four different outputs. One property: see 2 below.
R4  Unmask: cut exactly where the key has its partials (-11 to -18 dB there, 0.0 to -0.1 dB midway); silent key cuts nothing; the same stem 20 dB quieter gives the same gain in every time-frequency cell (0.000 dB largest difference); own stem as key is refused; with the Sidechain switch off Unmask on = off (-240 dBFS) at 29bf434.
R5  14 of 14 cases of REPORT 9.8: reported latency = table (0, 0, 960, 2047, 1024, 2048, 4096, 8192, 4095, 2048, 6342, 2719, 8029, 16494); with every tool on and neutral the output equals the input delayed by it to -136.5 dBFS or better; one sample earlier or later -6.7 dBFS; best lag by correlation = reported in all 14.
R6  Real stems are different signals (correlation +0.00 to +0.10 pairwise; a scaled copy gives 1.000); one tool per stem together = each tool alone, bit equal. What a scaled copy could not show: different keys, a silent singer, leakage under correlated stems, stems that add up only to -135 dBFS, key timing against real transients (details in findings.md R6).

FOR THE MODULE'S AUTHOR (my evidence is in findings.md, nothing changed)
1  PrecisionEQ Placement and Pan (16 parameters) do nothing once any audible band has Phase other than 0 (sent earlier; lp.rs:354).
2  The multiband's external key (stem or plugin sidechain) is full band and is not delayed by its linear-phase band split: the bands react 2912 samples (61 ms) BEFORE the key event (compressor +0, Restore +64, DynEQ +192, Suppressor -1184 inside its 2048 window, multiband -2912; crates/multiband/src/lib.rs:547-549, logs/h3onset.txt). Its own stem as key therefore differs from its Internal detector by -23 dBFS throughout. Second route: with the plugin sidechain delayed by exactly the multiband's latency (3047 samples) the same burst starts the reaction at +128 samples (the attack; DynEQ +192), so the whole difference is the key reaching the bands before the audio.
3  With Ext Key = Sidechain and no sidechain the compressor does nothing; the multiband, DynEQ, Restore and Suppressor use their own detector. Probably intended; worth a line in the manual.
4  The Suppressor's default Depth is 0 %: Unmask does nothing at any Floor until Depth is raised (measured, below).

UNMASK FLOOR (owner's question). Commit 29bf434 (Sidechain on); reso-suppress and stems are byte-identical at the head. Five finished songs of the owner's (3 to 5 minutes, whole songs, A to E) separated by the real model; Suppressor on Other, key = the vocal stem, Unmask on; also the module itself on excerpts of A and D: bit equal to the crate from 0.25 s on.
At the default Depth of 0 % Unmask does nothing at any Floor: 0.00 dB in every class and every band, all five songs.
How Other is turned down, median over the five songs (lowest..highest). "Silent" = the singer is silent, only the leftover keys it (the vocal stem is near digital silence there: median -84 to -129 dBFS rms); "in between" = breaths and phrase tails; frames are 85 ms.
Depth 100 %, median over the songs (lowest..highest)

| Floor | silent: Other down (dB) | silent: frames over 0.5 dB | in between: dB | in between: frames over 0.5 dB | singing: dB | singing: frames over 0.5 dB | singing: frames over 3 dB |
|---|---|---|---|---|---|---|---|
| -80 | 0.06 (0.00..0.20) | 6 (0..10) % | 0.44 (0.00..2.22) | 41 (0..89) % | 10.7 (6.7..11.0) | 99 (98..100) % | 95 (95..97) % |
| -70 | 0.02 (0.00..0.05) | 0 (0..5) % | 0.22 (0.00..1.36) | 34 (0..44) % | 7.6 (5.7..8.4) | 98 (97..99) % | 92 (89..95) % |
| -60 | 0.00 (0.00..0.02) | 0 (0..2) % | 0.08 (0.00..0.87) | 0 (0..35) % | 4.7 (3.3..5.9) | 96 (93..97) % | 79 (60..89) % |
| -50 | 0.00 (0.00..0.01) | 0 (0..0) % | 0.03 (0.00..0.43) | 0 (0..22) % | 2.9 (1.5..3.3) | 91 (71..95) % | 50 (12..68) % |

Depth 50 %, median over the songs (lowest..highest)

| Floor | silent: Other down (dB) | silent: frames over 0.5 dB | in between: dB | in between: frames over 0.5 dB | singing: dB | singing: frames over 0.5 dB | singing: frames over 3 dB |
|---|---|---|---|---|---|---|---|
| -80 | 0.04 (0.00..0.11) | 2 (0..10) % | 0.32 (0.00..1.57) | 39 (0..89) % | 7.5 (5.4..7.7) | 98 (98..100) % | 93 (92..96) % |
| -70 | 0.01 (0.00..0.03) | 0 (0..4) % | 0.15 (0.00..1.03) | 11 (0..40) % | 5.3 (4.2..6.0) | 97 (97..98) % | 87 (80..92) % |
| -60 | 0.00 (0.00..0.01) | 0 (0..1) % | 0.05 (0.00..0.63) | 0 (0..32) % | 3.3 (2.2..4.1) | 94 (90..96) % | 68 (36..81) % |
| -50 | 0.00 (0.00..0.00) | 0 (0..0) % | 0.02 (0.00..0.29) | 0 (0..16) % | 2.0 (0.9..2.3) | 86 (57..93) % | 26 (3..44) % |
Per band while singing, Depth 100 and Depth 50 (dB, median over the songs; 20-250, 250-500, 500-1k, 1k-2k, 2k-4k, 4k-8k, 8k-20k Hz):
Depth 100 %, per band, while singing: Other turned down (dB, energy weighted); median over the songs (lowest to highest)

| Floor | 20-250 | 250-500 | 500-1k | 1k-2k | 2k-4k | 4k-8k | 8k-20k |
|---|---|---|---|---|---|---|---|
| -80 | 6.8 (4.8..13.6) | 11.9 (7.7..15.9) | 11.4 (10.0..14.5) | 9.6 (5.7..11.8) | 9.1 (5.2..14.7) | 7.4 (4.0..10.8) | 6.5 (3.0..11.1) |
| -70 | 5.5 (2.9..10.5) | 10.0 (5.9..14.2) | 8.4 (6.2..11.0) | 6.3 (4.5..8.0) | 6.4 (3.4..11.2) | 3.8 (1.2..6.6) | 4.7 (1.1..7.1) |
| -60 | 4.4 (1.4..6.9) | 6.5 (3.2..10.3) | 6.0 (3.4..6.3) | 3.5 (2.2..4.8) | 3.3 (1.1..6.2) | 1.1 (0.1..2.7) | 2.8 (0.1..3.2) |
| -50 | 3.4 (0.7..4.4) | 4.1 (1.6..6.3) | 2.9 (1.5..3.8) | 1.6 (0.7..2.1) | 0.9 (0.1..1.9) | 0.2 (0.0..0.5) | 0.5 (0.0..1.0) |

Depth 50 %, per band, while singing: Other turned down (dB, energy weighted); median over the songs (lowest to highest)

| Floor | 20-250 | 250-500 | 500-1k | 1k-2k | 2k-4k | 4k-8k | 8k-20k |
|---|---|---|---|---|---|---|---|
| -80 | 5.3 (3.4..8.8) | 8.4 (6.3..10.2) | 7.9 (6.8..9.2) | 6.6 (4.6..7.7) | 6.5 (3.9..9.3) | 4.8 (2.6..7.0) | 5.0 (2.1..7.3) |
| -70 | 4.3 (2.0..6.8) | 6.8 (4.1..9.1) | 6.1 (4.2..7.0) | 4.4 (3.1..5.3) | 4.4 (2.2..7.0) | 2.4 (0.7..4.3) | 3.6 (0.7..4.8) |
| -60 | 3.4 (1.0..4.8) | 4.4 (2.2..6.8) | 4.1 (2.3..4.4) | 2.4 (1.5..3.2) | 2.0 (0.7..3.8) | 0.7 (0.1..1.7) | 2.0 (0.1..2.0) |
| -50 | 2.3 (0.5..3.0) | 2.9 (1.1..4.2) | 1.9 (0.9..2.5) | 1.0 (0.4..1.3) | 0.6 (0.1..1.1) | 0.1 (0.0..0.3) | 0.2 (0.0..0.6) |
Where the singer is silent every band is turned down by 0.0 to 0.4 dB at -80 and 0.0 dB at -60 and -50 (tables in findings.md).
If a separation left a louder leftover (vocal stem, rms per frame): -70..-60 dBFS turns Other down 0.7 dB at Floor -80 (0.06 at -60); -60..-50: 1.8 dB (0.6); -50..-40: 4.4 dB (1.2); -40..-30: 6.7 dB (3.1) at Depth 100, medians (by-level table in findings.md, with Depth 50).
What I hear in the numbers: at -80 the quiet leftover is not what ducks Other (0.00 to 0.20 dB, at most 10 % of frames over 0.5 dB); what -80 does is take about 11 dB of Other while the singer sings, in 98 to 100 % of the frames and in every band (7 to 12 dB, the highs less). Raising the Floor to -60 cuts that to 4.7 dB (4-8 kHz only about 1 dB) and leaves the in-between passages alone (0.08 dB); at -50 it is 2.9 dB with the highs untouched. The default is the owner's call; five songs, one model.
Listening files: qa/2026-12-05-stem-tools/listen/ (24 WAVs, 14 s, 24 bit 48 kHz, not for git: they are the owner's songs; README there). Song A passage 15.3 to 29.3 s of "This Is The End - Master" (a phrase ends in the first 2 s, silence until 5.5 s, the singer returns at 6 s); song D passage 5.6 to 19.6 s of "Now Remix 20140112" (silent for 6 s, then sings). For each: Other alone and the full mix; tool off, Unmask OFF (Depth 100), Unmask on at Floor -80 and -60 at Depth 100, and at Floor -80 and -60 at Depth 50. In numbers (Other alone, last 8 s): D -11.7 dB at -80/Depth 100, -6.5 at -60, -8.2 and -4.3 at Depth 50, first 6 s untouched (0.00 dB); A -11.8, -4.1, -7.4, -2.9.

NOT TESTED / DECISIONS
Not tested: any host or GUI, 44.1/96 kHz, the other model file, the Unmask-on-its-own change and c5f19e9/6faf1ce (all of that is the rerun). Checks 1 to 6 ran on a 2.05 s excerpt. Decisions (owner away, none irreversible): measured 29bf434 as dispatched; used five of the owner's finished songs locally and offline (derived audio stays in this folder, ignored by git); compared PrecisionEQ renders from 0.1/0.25 s because such a render cannot start from a reset.
NEXT: rerun at 01c9584 as you asked: checks 2, 3, 5 and check 4 with the Sidechain switch off = on, on a fresh clean copy. Starting now.
