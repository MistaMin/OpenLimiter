# Round 2, offline: the stem tools of Stem Mastering at 29bf434, with the real model

Worker `the terminal`, for the coordinator `the terminal`
(msg_e8a043309ce2, msg_26b0d759b257, and the Unmask Floor addition msg_33dcf809ddef).
Findings only: no source edit, no git, no host build, nothing outward. Evidence folder: this one.

## What was measured

- Commit **29bf434** (`git archive` into `src-h3/`, not for git), as dispatched. The branch has moved since:
  c5f19e9 (tools are made at prepare), 0b53b8c, a249d0f, dd49640, 6faf1ce (head, 08:44), and the working tree has
  the owner's "Unmask works on its own" change in `unmask.rs` uncommitted. `git diff 29bf434 HEAD` on
  `crates/reso-suppress`, `crates/stems`, `crates/eq-parametric`, `crates/eq-core` is empty, so what is said about those
  crates holds for the head too; what is said about `crates/stem-master` (checks 2 to 5) is for 29bf434 only.
- Real model `crates/stems/build/4stems_fp16.onnx` (read only). Music: a 2.05 s excerpt of the round-1 host clip
  (`inputs/music48.wav`, 24 pages of 4096 at 48 kHz) for checks 1 to 6; two of the owner's finished songs for the Floor study.
- Rig `tools/h3probe` (Rust, links the module crate itself): the module is prepared at 48 kHz, put in offline mode, one capture
  pass, the stems are analysed by the real model (3 to 7 s for the excerpt), then playing passes of 512-sample blocks from
  timeline position 0, as a host plays them. A "render" is a reset and a pass, twice, the second one kept; every verdict
  needs the changed render to repeat bit for bit and the reference to come back after it (round-1 lessons Q3, Q4).
  The PrecisionEQ designs its filters on a thread of its own, in wall-clock time: its renders are paced (pause, then passes
  without a reset until two in a row are equal, then a third one a second later).
- Machine load while running: 45 to 145 (10 cores; other agents were on it). Recorded in `logs/*.txt` (`uptime` before and after).

## R1. Every one of the 1216 parameters acts, or is listed with its reason

Result: **1216 of 1216 act. 601 act at once** (from the tool's own switch and its section on, both ends of the range tried),
**615 act in some state of their tool**, **0 dead**. Per tool: `logs/check1-verdicts.tsv` (one row per parameter, with the
state or the number it acted at), `tools/merge1.py` makes it from the sweeps.

| tool | parameters | act at once | act in some state |
|---|---|---|---|
| stem levels, solos, mutes (mix) | 12 | 12 | 0 |
| compressor (voxComp) | 47 | 5 | 42 |
| DualSone vocals / drums | 20 / 20 | 20 / 20 | 0 |
| Dynamics Restore | 23 | 17 | 6 |
| multiband | 593 | 413 | 180 |
| Punch & Energy | 9 | 4 | 5 |
| clipper | 43 | 25 | 18 |
| overtones bass / drums / vocals | 18 / 18 / 18 | 15 / 16 / 17 | 3 / 2 / 1 |
| Suppressor | 30 | 2 | 28 |
| DynEQ | 277 | 18 | 259 |
| PrecisionEQ | 88 | 17 | 71 |

How the 25 rows that were dead in the first sweep were settled (two routes each):

- **Nine rows need their section on**: `mbandB4DecompCeilingType`, `bassOverAntiAlias`, `deqB1Range`, `deqB1Knee`,
  `deqB2Knee`, `deqB4Knee`, `deqB5Knee`, `deqB1RelFreq`, `deqB1RelQ`. Each acts in a state where its band is on, Dyn is on
  (the DynEQ ones), Relative is free (RelFreq, RelQ), the Decomp ceiling is on, or the bass overtone drive is high; the change
  is -35 to -67 dBFS (`bassOverAntiAlias`: -96 dBFS, an oversampling filter that only matters for the aliasing products),
  repeats bit for bit, and with the value put back the reference returns bit for bit. `logs/h3targets.txt`.
- **FINDING, 16 rows: `peqB1..B8Placement` and `peqB1..B8Pan` do nothing as soon as any audible band has Phase other than 0**
  (even 0.01), in the Linear Phase mode the stem tool holds the PrecisionEQ in. With every Phase at 0 they act (a +12 dB bell:
  Stereo against Mid Side at Pan -100: -1.5 dBFS; Pan -100 against +100: -1.1 dBFS) and the exact identities hold
  (Left = Stereo with Pan -100, Right = Stereo with Pan +100, Mid Side = Stereo at Pan 0: -240 dBFS, bit equal). With
  Phase 0.01 on band 1, or +50 on band 2, every one of those differences is -240 dBFS: bit equal to no change.
  Two routes: through the module, and the PrecisionEQ crate alone in Linear Phase waiting for its own `kernel_ready()`
  (`logs/h3peq2.txt`; the two routes agree to the digit). Cause, read in `src-h3/crates/eq-parametric/src/lp.rs:354`: the
  kernel design has a real path (placement matrix of the band's magnitude) and a complex path used as soon as any band has a
  free phase (`lp.rs:326-327`); the complex path multiplies the band's complex response by `band_matrix(1.0, placement, pan)`,
  which is the identity for every placement at gain 1, so the placement and the pan are lost. It is the crate's behaviour,
  not the module's (the stem tool only holds Linear Phase). The sweep missed it because every random state had some Phase
  other than 0. Not changed here.

Caveat: the PrecisionEQ rows of the sweep used the pacing without the third pass a second later (added afterwards). A repeat
of that sweep with the stronger pacing is listed at the end (R1 redo) if it was run.

## R2. Each tool changes only its own stem; Stem-choice tools follow and leave

Result: **23 of 23 tool-on-stem rows change only the stem the tool is on, 14 of 14 Stem moves while playing are right.**
Method (`h3route`, logs `h3route.txt`, `h3route2-nonpeq.txt`, `h3route2-peq.txt`): for each tool and each stem it offers, 7 states
(the tool's context, then 6 random states of all its parameters), each rendered with each of the four stems soloed and compared
with the same solo with every tool off, aligned by the reported latency, from sample 0 (0.1 s for the PrecisionEQ, see below).
The tool's own stem changed in 5 to 7 of 7 states (the rows under 7/7 are states in which the random settings leave the tool inert on
the excerpt); **the other three stems differed in 0 of 7 states, -240 dBFS (bit equal) every time**.
Second route: the whole mix with the tool on, less the whole mix with every tool off, equals the sum of the four stems' own
changes, sample for sample: within -102 to -144 dBFS in every row (three states with outputs of +40 to +100 dBFS, from
random settings that stack gains, show -42/-72/-90 dBFS: float rounding of those huge values, -140 dB relative; checked
sample by sample in `logs/h3sum-deq.txt`). Moves (`mband`, `supp`, `deq`, `peq`, each stem to the next while the transport plays,
Stem set at 0.5 s): before the move only the old stem changes, after it (from 1.4 s) only the new one, the other two -240 dBFS
throughout; 14 moves, all as expected. Supp offers vocals and other only (drums are refused by design), mband/deq/peq all four.

Rows: voxComp, voxSone, drumRestore, drumPunch, drumClip, bassOver, drumOver, voxOver, drumSone each on their one stem; mband, deq,
peq on each of four; supp on vocals and other.

Rig artefact found and removed on the way (not a module fault, but anyone repeating the check will meet it): the PrecisionEQ rows
first read "UNEXPECTED" (-17/-27/-19 dBFS on the other three stems). The difference was in the first 239 samples only
(the 5 ms gate of the stems opening after a reset, `GATE_S`) and exactly zero after them. A PrecisionEQ render cannot start from a
reset (its filters are designed again on a thread of its own and the passes after a reset do not repeat), so it starts with the
gate already open; every other render starts with the gate opening over 5 ms. `h3route` therefore compares from 0.1 s on,
with every tool. `logs/h3peqlat*.txt` shows it (first differing sample 0, last 238, then 0 samples differ at 2048 and 8192 latency).

## R3. Key Source with Ext Key (plugin sidechain, each of the four stems, no sidechain, own stem; key in step)

Result: **the stem keys are sample-exact copies of the plugin sidechain fed that stem; the tool follows the key it is given.
One tool, the multiband, reacts 61 ms before its key (a property of the multiband, below).**
Method (`h3keys`, `logs/h3keys2.txt`; `h3onset`, `h3mbkey`): nine cases, each tool with settings under which it depends strongly on
its key, on its stem and again behind another tool (a Suppressor or a PrecisionEQ) on the same stem so that the key has to be
delayed: compressor on vocals / behind a Suppressor, Dynamics Restore on drums / behind a PrecisionEQ, multiband on drums /
behind a PrecisionEQ, DynEQ on bass / on vocals behind a Suppressor, Suppressor on vocals. The tool's stem is soloed.
Route A: Ext Key = stem X must give the very same output as Ext Key = Sidechain when the plugin's sidechain carries exactly
stem X as the module has separated it (`rig.stem`), and a different one when that sidechain is one sample late.
Route B: a stem key equal to the tool's own stem against the tool's Internal detector; and the onset of the tool's reaction to a
burst in the key (`h3onset`).

| what | result |
|---|---|
| stem key = sidechain carrying that stem, 4 stems x 9 cases (36 pairs) | **bit equal, -240 dBFS, in 35 of 36 pairs**; the 36th is the Suppressor's own stem, which it refuses on purpose. In the 7 cases without a PrecisionEQ in front they are bit equal from the first sample. With a PrecisionEQ in front they are bit equal (Restore) or at most -117 dBFS apart (multiband, the PrecisionEQ's own rounding) from 0.25 s on |
| the same, with the sidechain one sample late | different in all 35: compressor -71 to -77 dBFS, Restore -45 to -77, DynEQ -73 to -86, Suppressor -87 to -100, multiband -96 to -107 (bit different; the multiband's long time constants make one sample small) |
| a stem key with a plugin sidechain present as well | the stem key wins: -240 dBFS in all 36 |
| the four stem keys against one another | four different outputs in every case |
| Ext Key = the tool's own stem | the Suppressor refuses it (bit equal to no key, by design: `not_by_itself`); compressor, DynEQ, Restore take it and equal their Internal detector from 0.25 s on (compressor -135, DynEQ -100 to -106, Restore -240 dBFS; from 0.5 s -132 to -240); **the multiband does not: -23 dBFS throughout, see below** |
| no sidechain, Ext Key = Sidechain | compressor = tool off (-240 dBFS); multiband, DynEQ, Restore, Suppressor = their Internal detector (-240 against Internal) |
| silent sidechain | the tool sees silence: it does not fall back to its Internal detector (compressor = tool off, -240) |

Why the first 0.25 s differ with a PrecisionEQ in front, and in the own-stem line: a render that has a PrecisionEQ in it cannot
start from a reset (its filters are designed again on a thread of its own), so it starts with the stems' gate open and with the
sidechain history of the pass before in the first `before` samples; the comparisons are therefore also made from 0.25 s.

**Observation (multiband): its external key is not band-split and not delayed by the band split; the multiband reacts 61 ms early.**
In `crates/multiband/src/lib.rs:547-549` every band's section gets the key as given (full band) while `band_left` is the output of
the linear-phase band split, 3047 samples late. `h3onset`: a 20 ms burst in the plugin sidechain at 0.9 s keys each tool on its
stem, gain of the stem against the tool off, in input time (output aligned by the reported latency):

| tool (stem), latency | gain first moves, from the burst | largest change |
|---|---|---|
| compressor (vocals), 87 | +0 samples | -26.2 dB at +960 |
| Dynamics Restore (drums), 103 | +64 | +5.3 dB at +928 |
| DynEQ (bass), 0 | +192 (its attack) | -23.2 dB at +2080 |
| Suppressor Unmask (vocals), 2047 | -1184 (its 2048 window: a frame that contains the burst's first samples ducks the whole frame) | -17.9 dB at +1792 |
| **multiband (drums), 3047** | **-2912 (61 ms before the burst)** | -17.7 dB at -1344, before the burst |

The multiband's own-stem key against its Internal detector is -22 to -23 dBFS apart from the first to the last sample, with the
gate, de-expander and limiter off as well, and for a key shifted by anything from -1024 to +1024 samples (`logs/h3mbkey.txt`): the
difference is that every band detects from the full-band key, not from its band. For a duck-the-bass-on-the-kick use the bass
is ducked before the kick sounds. The module aligns the key to the tool's input as it says (its job); how a tool then meets its key
is the tool's. Not changed here.

## R4. Suppressor Unmask: the key decides where; a silent key cuts nothing; the stem's own level changes nothing about where

Result: **all three hold** (module and crate, `h3unmask`, `tools/unmask.py`, `logs/h3unmask.txt`, `logs/unmask-py.txt`).
Setup: Suppressor on Other and on Vocals, Sidechain on, Unmask on, Depth 100, Sharpness 100; key = eight partials (344, 750, 1219,
1688, 2250, 2906, 3750, 4875 Hz, 0.1 each), through the plugin sidechain.

| claim | number |
|---|---|
| the key decides where | gain at the key's eight partials on Other: -18.0, -15.1, -15.4, -16.7, -15.1, -15.5, -10.8, -10.8 dB; midway between them -0.02, -0.01, -0.03, -0.09, -0.00, -0.00, -0.00 dB. On Vocals: -18.0, -15.1, -15.2, -16.8, -15.1, -15.3, -11.4, -10.8 dB; midway -0.03 to -0.10 dB |
| the key is a stem | Ext Key = Vocals on Other, per time-frequency cell: where the vocal stem is over -40 dBFS the Other is cut by a median 17.9 dB (100 % of cells by more than 6 dB, 794 cells), -60 to -40 dBFS: 17.5 dB (99 %, 10061 cells), -80 to -60: 14.4 dB (92 %, 35960), under -90: 2.0 dB (22 %, 11851; the cut spreads to the neighbours) |
| a silent key cuts nothing | gain 0.0 dB at every partial and midway; difference to the tool off -144.5 dBFS (Other), -141.0 (Vocals): float noise of the transform |
| Depth 0 with a loud key | -144.5 / -141.0 dBFS against tool off: nothing |
| the stem's own level changes nothing about where | the crate on Other and on Other 20 dB quieter, same key: the gain in every time-frequency bin above -90 dBFS differs by **0.000 dB at most** (99.9th percentile 0.0001 dB, 112476 cells); the gains at the partials are the same to 0.1 dB; Other and Vocals with the same key are cut at the same places |
| own stem as the key | refused: bit equal to no key, with Unmask on and off |
| no key | the Suppressor does its own resonance suppression (-14.1 dBFS against off on Other), as the crate documents |
| Sidechain switch off | Unmask on = Unmask off, **bit equal (-240 dBFS)**, loud key: at 29bf434 Unmask needs the switch (the owner's change, 2639837, is measured in the rerun at 01c9584) |

## R5. Every tool on and neutral: output = delayed input; reported latency = measured delay (REPORT 9.8)

Result: **14 of 14 cases ok** (`h3latency`, `logs/h3latency.txt`; offline, so a tool made on the worker is waited for and the known
conformance failure is not in this measurement). For each: the render with every named tool on and set to do nothing, against the
input shifted by the reported latency: the null, the null one sample earlier and one later, the lag of best correlation.

| case | reported = table | null at it | one sample off | best lag |
|---|---|---|---|---|
| nothing on | 0 = 0 | -240 | -6.7 dBFS | 0 |
| DynEQ | 0 = 0 | -240 | -6.7 | 0 |
| DynEQ look-ahead 20 ms | 960 = 960 | -240 | -6.7 | 960 |
| Suppressor | 2047 = 2047 | -141.0 | -6.7 | 2047 |
| PrecisionEQ Low / Medium / High / Maximum | 1024 / 2048 / 4096 / 8192 | -138.5 / -138.5 / -142.6 / -138.5 | -6.7 | same as reported |
| Suppressor and PrecisionEQ on the vocals | 4095 = 4095 | -138.5 | -6.7 | 4095 |
| Suppressor on vocals, PrecisionEQ on drums | 2048 = 2048 | -136.5 | -6.7 | 2048 |
| Suppressor, DynEQ, PrecisionEQ, compressor, DualSone on the vocals | 6342 = 6342 | -138.5 | -6.7 | 6342 |
| drum overtones, Punch & Energy, clipper | 2719 = 2719 | -150.5 | -6.7 | 2719 |
| every tool on, each on its start stem | 8029 = 8029 | -138.5 | -6.7 | 8029 |
| worst case (PrecisionEQ Maximum, DynEQ look-ahead 20 ms, all on the vocals that can be) | 16494 = 16494 | -138.5 | -6.7 | 16494 |

Each tool alone, doing nothing: null -240 dBFS (compressor, DualSone x2, Restore, Punch, three overtones, DynEQ) or -138.5 to -144.5
(multiband -144.5, clipper -144.5, Suppressor -141.0, PrecisionEQ -138.5: float rounding of their transforms). Reported latencies
alone: 87, 2160, 2160, 103, 3047, 32, 2686, 1, 1, 1, 2047, 0, 2048. As the tools come (defaults) the output is not the input, as
it should not be. Every render repeated.

## R6. Real model: one tool per stem on real music, and what a scaled-copy model could not show

Result (`h3real`, `logs/h3real.txt`; the 2.05 s excerpt of the round-1 clip and a 1.7 s intro without vocals):

- (a) The four real stems are different signals: correlation vocals/drums +0.020, vocals/bass +0.001, vocals/other +0.064,
  drums/bass +0.100, drums/other +0.038, bass/other +0.089 (a scaled copy of the input gives 1.000 for every pair); levels -23.3,
  -24.3, -26.2, -27.9 dBFS rms. The stems add up to the input to -135 dBFS (`h3keys`: sum of the module's stems against the input).
- (b) One tool on each stem at the same time (compressor on vocals, clipper at +18 dB on drums, overtones on bass, Suppressor Unmask
  keyed by the vocals on Other): each stem with all four on is **bit equal (-240 dBFS) to the same stem with only its own tool on**;
  against the tools off: vocals -7.1 dBFS (mean level -19.8 dB), drums +8.1 (+17.7 dB), bass -37.0 (0.0 dB), other -13.7 (-5.4 dB);
  all four padded to the longest chain, latency 2686.
- (c) DynEQ band at 80 Hz on the bass, Dyn, range -18 dB, threshold -45 dB, keyed by a stem: keyed by the vocals the bass is turned
  down up to 14.3 dB (mean 7.5) and the reduction follows the vocal level (correlation +0.55; other stems' levels +0.17, +0.18, -0.47);
  keyed by the drums up to 18.4 dB (mean 10.3), correlation with the drums +0.19, vocals +0.05, bass -0.25, other -0.05 (the weaker
  proof: the band sits at its range most of the time at that threshold; the bit-equal proof is R3).
- (d) Suppressor on Other, Unmask, keyed by the vocals, Floor -80 / -60 at Depth 100: where the vocal stem is over -35 dBFS the rest
  is cut by 5.4 / 1.7 dB on average (86 windows of 20 ms); in the intro without vocals (vocal stem -61.7 dBFS rms, loudest 20 ms
  window -43.3) where the vocal stem is under -60 dBFS: 0.0 dB / 0.0 dB (74 windows).

What a scaled-copy model could not have shown: (1) different stems: with scaled copies of the input every key has the same
envelope, so keying by the drums and by the vocals could not be told apart (c), nor could a stem key be told from the tool's own
input (R3's "stem keys that give the same output: none"); (2) a silent singer: a scaled copy of the input is never silent when the
mix plays, so there is no passage where only a leftover keys Unmask (d, the whole Floor study); (3) independence: with correlated
stems a tool that leaked into a neighbouring stem would be hidden under the same shape (b, R2); (4) stems that add up to the input
only to separation accuracy (-135 dBFS here), so the gate, the residual path and the "stems add up" rule run on real error, not on
an exact sum; (5) latency and key timing against real transients (R3's burst).

## R7. The Unmask Floor: how much of Other is turned down at -80, -70, -60 and -50 dB (the owner's question, msg_33dcf809ddef)

**At the Suppressor's default Depth of 0 % Unmask does nothing, at any Floor** (measured: 0.00 dB in every class and every band of
all five songs, Floor -80 to -50, `d0-f*` rows in `floor/song*/stems/floor-*.tsv`; the module's defaults are Depth 0 %, Floor -80 dB
(`h3listen`), and the cut needs `depth > 0` in `reso-suppress/src/engine.rs:372`).

What was measured. Commit **29bf434** (Unmask needs the Suppressor's Sidechain switch on; the switch was on in every run). The crates
this rests on, `reso-suppress` and `stems`, are byte-identical at the head 6faf1ce; the stem module's Unmask wrapper changed since
(2639837, not measured here). Real model `4stems_fp16.onnx`, **five finished songs of the owner's** (3 to 5 minutes each, whole songs):
A "This Is The End - Master" (194 s), B "02 Lyrical Kings" (251 s, rap, sung nearly all the way), C "End Vision - Master" (285 s),
D "Now Remix 20140112" (246 s), E "100PMS MIX status check 04-13" (183 s); B to E resampled to 48 kHz. Each song is separated once with
the stems engine (the `split` example, the same engine the module's worker runs), then the Suppressor module (the stem tool's crate,
unchanged) runs on the Other stem with the Vocals stem as the key, aligned sample for sample as the stem module feeds it, Sidechain and
Unmask on, everything else at its default (Selectivity 35 %, Sharpness 50, Attack/Release default, centre 3 kHz, width 10 octaves),
Depth {default 0, 50, 100} x Floor {-80, -70, -60, -50}. `tools/h3probe` `h3floor`, `tools/floor_analyze.py`, `tools/floor_summary.py`.
Second route: the stem module itself (Ext Key = Vocals, Other soloed) on a 24 s excerpt of song A and a 21.6 s excerpt of D
(`h3listen`): the module's output against the Suppressor crate run on the module's own stems is **bit equal, -240 dBFS, from 0.25 s on**, at
Floor -80 and -60 (the first 0.25 s differ by the 5 ms gate of the stems opening after a reset); a silent plugin sidechain as the key cuts
nothing (-138.5 / -147.0 dBFS, float noise). The analysis of the module's own excerpts agrees with the whole-song numbers
(`logs/floor-analyze-A-module.txt`, `-D-module.txt`).

How the Floor acts (read in `engine.rs:336-377`): per bin of a 2048-point frame (hop 512), the key's level in dB, where a full-scale sine reads
0 dB and a flat-spectrum noise reads its rms minus 25 dB (so a Floor of -80 dB is a broadband key of about -55 dBFS rms), smoothed over 20 ms;
a bin of Other is cut when the key's level is over Floor + knee (knee = 1 + 8 x Selectivity = 3.8 dB), by
`ceiling x tanh(1.5 x Depth x excess / ceiling)` with ceiling = 4 + 14 x Depth dB, times a ramp over the first 10 dB above the Floor,
then smoothed across neighbouring bins and by attack and release. It is the key's absolute level that counts, not the level of Other.

How the passages are told apart: the vocal stem's level per 85 ms frame, smoothed over a second, split where the histogram has its
valley (-48, -60, -50, -65, -69 dBFS rms in A to E). "Singer silent (leftover only)": a second or more at least 6 dB under the valley;
"singing": at least 6 dB over it; "in between": the rest (breaths, phrase tails). Seconds in each class (silent / in between / singing):
A 14.3 / 10.4 / 169.0, B 4.3 / 0.8 / 244.6, C 5.4 / 3.5 / 275.1, D 18.3 / 1.2 / 226.4, E 10.7 / 1.0 / 163.0. **The vocal stem is almost
digital silence where nobody sings**: median -87, -105, -84, -98, -129 dBFS rms in the silent passages (loudest 85 ms there -48 to -70).

### Overall, medians over the five songs (lowest..highest of the five)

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

### Per band (energy weighted, dB; 20-250, 250-500, 500-1k, 1k-2k, 2k-4k, 4k-8k, 8k-20k Hz)

#### Depth 100 %, per band, while singing: Other turned down (dB, energy weighted); median over the songs (lowest to highest)

| Floor | 20-250 | 250-500 | 500-1k | 1k-2k | 2k-4k | 4k-8k | 8k-20k |
|---|---|---|---|---|---|---|---|
| -80 | 6.8 (4.8..13.6) | 11.9 (7.7..15.9) | 11.4 (10.0..14.5) | 9.6 (5.7..11.8) | 9.1 (5.2..14.7) | 7.4 (4.0..10.8) | 6.5 (3.0..11.1) |
| -70 | 5.5 (2.9..10.5) | 10.0 (5.9..14.2) | 8.4 (6.2..11.0) | 6.3 (4.5..8.0) | 6.4 (3.4..11.2) | 3.8 (1.2..6.6) | 4.7 (1.1..7.1) |
| -60 | 4.4 (1.4..6.9) | 6.5 (3.2..10.3) | 6.0 (3.4..6.3) | 3.5 (2.2..4.8) | 3.3 (1.1..6.2) | 1.1 (0.1..2.7) | 2.8 (0.1..3.2) |
| -50 | 3.4 (0.7..4.4) | 4.1 (1.6..6.3) | 2.9 (1.5..3.8) | 1.6 (0.7..2.1) | 0.9 (0.1..1.9) | 0.2 (0.0..0.5) | 0.5 (0.0..1.0) |

#### Depth 100 %, per band, where the singer is silent (leftover only): Other turned down (dB, energy weighted); median over the songs (lowest to highest)

| Floor | 20-250 | 250-500 | 500-1k | 1k-2k | 2k-4k | 4k-8k | 8k-20k |
|---|---|---|---|---|---|---|---|
| -80 | 0.0 (0.0..0.3) | 0.1 (0.0..0.3) | 0.1 (-0.0..0.2) | 0.0 (0.0..0.4) | 0.0 (0.0..0.1) | 0.1 (0.0..0.3) | 0.0 (0.0..0.1) |
| -70 | 0.0 (0.0..0.1) | 0.0 (0.0..0.1) | 0.0 (0.0..0.1) | 0.0 (0.0..0.1) | 0.0 (0.0..0.0) | 0.0 (0.0..0.1) | 0.0 (0.0..0.0) |
| -60 | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) |
| -50 | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) |

#### Depth 50 %, per band, while singing: Other turned down (dB, energy weighted); median over the songs (lowest to highest)

| Floor | 20-250 | 250-500 | 500-1k | 1k-2k | 2k-4k | 4k-8k | 8k-20k |
|---|---|---|---|---|---|---|---|
| -80 | 5.3 (3.4..8.8) | 8.4 (6.3..10.2) | 7.9 (6.8..9.2) | 6.6 (4.6..7.7) | 6.5 (3.9..9.3) | 4.8 (2.6..7.0) | 5.0 (2.1..7.3) |
| -70 | 4.3 (2.0..6.8) | 6.8 (4.1..9.1) | 6.1 (4.2..7.0) | 4.4 (3.1..5.3) | 4.4 (2.2..7.0) | 2.4 (0.7..4.3) | 3.6 (0.7..4.8) |
| -60 | 3.4 (1.0..4.8) | 4.4 (2.2..6.8) | 4.1 (2.3..4.4) | 2.4 (1.5..3.2) | 2.0 (0.7..3.8) | 0.7 (0.1..1.7) | 2.0 (0.1..2.0) |
| -50 | 2.3 (0.5..3.0) | 2.9 (1.1..4.2) | 1.9 (0.9..2.5) | 1.0 (0.4..1.3) | 0.6 (0.1..1.1) | 0.1 (0.0..0.3) | 0.2 (0.0..0.6) |

#### Depth 50 %, per band, where the singer is silent (leftover only): Other turned down (dB, energy weighted); median over the songs (lowest to highest)

| Floor | 20-250 | 250-500 | 500-1k | 1k-2k | 2k-4k | 4k-8k | 8k-20k |
|---|---|---|---|---|---|---|---|
| -80 | 0.0 (0.0..0.2) | 0.0 (0.0..0.2) | 0.1 (-0.0..0.1) | 0.0 (0.0..0.2) | 0.0 (0.0..0.1) | 0.0 (0.0..0.2) | 0.0 (0.0..0.1) |
| -70 | 0.0 (0.0..0.1) | 0.0 (0.0..0.1) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) |
| -60 | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) |
| -50 | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) |

### By the level of the vocal stem, whatever the passage (for leftovers louder than these songs have)

frames (85 ms) per vocal level bin over the five songs: -120..-80: 357, -80..-70: 96, -70..-60: 91, -60..-50: 220, -50..-40: 446, -40..-30: 1378, -30..-20: 5828, -20..0: 4931

Depth 100 %, Other turned down (dB, energy weighted) by the vocal stem level of the frame (dBFS rms); median over the songs (lowest..highest)

| Floor | -120..-80 | -80..-70 | -70..-60 | -60..-50 | -50..-40 | -40..-30 | -30..-20 | -20..0 |
|---|---|---|---|---|---|---|---|---|
| -80 | 0.01 (0.00..0.05) | 0.08 (0.00..0.24) | 0.73 (0.41..1.82) | 1.80 (0.49..3.71) | 4.35 (1.06..6.49) | 6.71 (1.65..10.73) | 10.82 (7.20..13.27) | 11.95 (8.24..14.14) |
| -70 | 0.00 (0.00..0.02) | 0.02 (0.00..0.05) | 0.31 (0.20..0.55) | 1.01 (0.21..1.76) | 2.48 (0.55..3.96) | 4.87 (1.12..7.00) | 7.17 (5.96..9.40) | 7.17 (7.00..10.80) |
| -60 | 0.00 (0.00..0.01) | 0.00 (0.00..0.01) | 0.06 (0.04..0.26) | 0.60 (0.06..0.69) | 1.16 (0.21..2.02) | 3.09 (0.73..4.07) | 5.20 (3.85..5.85) | 5.28 (3.54..7.29) |
| -50 | 0.00 (0.00..0.00) | 0.00 (0.00..0.01) | 0.02 (0.00..0.11) | 0.18 (0.01..0.29) | 0.51 (0.07..0.92) | 1.38 (0.37..1.85) | 2.96 (1.65..3.02) | 3.14 (1.66..4.36) |

Depth 50 %, Other turned down (dB, energy weighted) by the vocal stem level of the frame (dBFS rms); median over the songs (lowest..highest)

| Floor | -120..-80 | -80..-70 | -70..-60 | -60..-50 | -50..-40 | -40..-30 | -30..-20 | -20..0 |
|---|---|---|---|---|---|---|---|---|
| -80 | 0.00 (0.00..0.03) | 0.05 (0.00..0.13) | 0.50 (0.30..1.10) | 1.19 (0.35..2.53) | 3.07 (0.80..4.63) | 5.04 (1.32..7.20) | 7.24 (5.69..8.56) | 8.02 (6.40..9.14) |
| -70 | 0.00 (0.00..0.01) | 0.01 (0.00..0.03) | 0.18 (0.12..0.33) | 0.72 (0.14..1.16) | 1.67 (0.38..2.76) | 3.61 (0.86..4.81) | 5.28 (4.61..6.26) | 5.30 (4.66..7.29) |
| -60 | 0.00 (0.00..0.01) | 0.00 (0.00..0.01) | 0.03 (0.02..0.15) | 0.38 (0.04..0.42) | 0.76 (0.14..1.32) | 2.10 (0.53..2.74) | 3.68 (2.56..3.88) | 3.80 (2.46..5.05) |
| -50 | 0.00 (0.00..0.00) | 0.00 (0.00..0.00) | 0.01 (0.00..0.06) | 0.10 (0.00..0.17) | 0.32 (0.04..0.56) | 0.88 (0.25..1.16) | 1.96 (1.06..2.00) | 2.17 (1.11..2.96) |

### Controls

Silent key: 0.00 dB everywhere (all five songs). Unmask off with the same key at Depth 100 (what the Suppressor does with a key
otherwise: it cuts what rings in the key): singer silent 0.00 to 0.32 dB, singing 2.6 to 4.0 dB, so Unmask on at -80 takes about three
times as much of Other while the singer sings as the older keyed behaviour. The share of key cells over Floor + knee, from the vocal stem alone (the
"key over" column of `logs/floor-analyze-*.txt`): singing 69 / 51 / 24 / 8 % at -80 / -70 / -60 / -50 (song A), silent 1 / 0 / 0 / 0 %.

### Listening examples (24 files, `qa/2026-12-05-stem-tools/listen/`, not for git: they are the owner's songs)

14 s each, 48 kHz, 24 bit, aligned to the same timeline. **Song A**, passage 15.3 to 29.3 s of "This Is The End - Master": the singer ends a
phrase in the first 2 s, is silent from 2 s to 5.5 s, comes back at 6 s and sings to the end. **Song D**, passage 5.6 to 19.6 s of
"Now Remix 20140112": the singer is silent for the first 6 s, sings from 6 s. Names `<song>_<other|mix>_<n>_<state>.wav`: `other` is
the Other stem alone, `mix` the whole mix through the module; n = 0 tool off, 1 Suppressor on Other keyed by the vocals with Unmask OFF
(Depth 100), 2 Unmask on Floor -80 Depth 100, 3 Floor -60 Depth 100, 4 Floor -80 Depth 50, 5 Floor -60 Depth 50. README in the folder.
What is in them, in numbers (`tools/listen_numbers.py`, `logs/listen-numbers.txt`): song D, silent first 6 s: 0.00 dB in every state; singing
part, Other alone: -11.7 dB (Floor -80, Depth 100), -6.5 (Floor -60), -8.2 / -4.3 (Depth 50), Unmask off -4.6; the whole mix
-0.4 / -0.3 dB. Song A: silent stretch untouched, the phrase tail and the return are turned down: Other alone -11.8 dB (-80, Depth 100),
-4.1 (-60), -7.4 / -2.9 (Depth 50) over the last 8 s; the first 6 s -0.4 dB overall because of the phrase tail (deepest 85 ms -9 dB).

### What the numbers say

At Floor -80 the quiet leftover is not what ducks Other (0.00 to 0.20 dB, no more than 10 % of frames over 0.5 dB, because these
separations leave the vocal stem near silent where nobody sings); what -80 does is take about 11 dB of Other while the singer sings,
in 98 to 100 % of the frames and in every band (7 to 12 dB, the highs less). Floor -60 takes 4.7 dB while singing (96 % of frames over
0.5 dB, 4-8 kHz only about 1 dB) and next to nothing in the in-between passages (median 0.08 dB, 0.87 in song A); -50 takes 2.9 dB (91 %, half of the frames over 3 dB, highs
untouched). A leftover that is louder than these songs have (vocal stem around -60 to -50 dBFS rms) would take 1.8 dB of Other at -80 and
0.6 dB at -60 (table by level). The choice of a default is the owner's; the numbers are for five songs and one model.

## Not done, decisions taken (owner away), and what comes next

- **Not tested**: any host (REAPER, Pro Tools) and any GUI; a build or install (none was made); the Unmask-on-its-own change
  (2639837) and the commits c5f19e9 and 6faf1ce (rerun at 01c9584, below); sample rates other than 48 kHz (the latency table is
  checked at 48 kHz only); the other model file; the 1216-parameter sweep and checks 2 to 6 ran on a 2.05 s excerpt (long time
  constants beyond 2 s are not exercised there; the Floor study ran on whole songs and on 22 to 24 s excerpts through the module).
- **Decisions** (nothing irreversible, nothing outward): (1) measured 29bf434 as dispatched, newer commits not mixed in; (2) the
  owner's finished songs were used as the real music for the Floor study, offline and locally; the audio derived from them sits in
  `floor/` and `listen/` here, ignored by git, and the copy of song A under `inputs/` is a link to the original; (3) five songs instead
  of the two asked for, because song B is sung almost all the way and offers only 4 s of silence; (4) comparisons that involve a
  PrecisionEQ render start at 0.1 s (check 2) or 0.25 s (check 3) because such a render cannot start from a reset; every other
  comparison starts at sample 0; (5) the Floor classes come from the vocal stem's own level (valley of its histogram), since no
  vocal multitrack exists for these songs.
- **Findings for the module's author**: (a) PrecisionEQ Placement/Pan inert once any audible band has Phase other than 0
  (`eq-parametric/src/lp.rs:354`, R1); (b) the multiband's external key is full band and reaches its bands 3047 samples before the
  audio (`multiband/src/lib.rs:547-549`, R3); (c) with Ext Key = Sidechain and no sidechain the compressor does nothing while the
  multiband, DynEQ, Restore and Suppressor use their own detector (R3, probably intended, worth a line in the manual);
  (d) the Suppressor's default Depth of 0 % makes Unmask do nothing until Depth is raised (R7).
- **Next, when told which commit** (the coordinator named **01c9584**, msg_4271534e2f95): a clean `git archive` copy, the same
  rig, checks 2, 3 and 5 again, and check 4 with Unmask on and the Sidechain switch off (must equal the switch on) and Unmask off
  (the switch decides as before).

## Rerun at the head 01c9584 (checks 2, 3, 5 and 4), asked for in msg_4271534e2f95

Clean copy: `git archive 01c9584` into `src-h4/` (not for git), the same rig as `tools/h4probe` (only the paths differ), the same
inputs and model; load 5 to 30; logs `logs/h4-*.txt`. 01c9584 contains c5f19e9 (every tool is made at prepare), 6faf1ce (a chain
changes without a step), 2639837 (Unmask works on its own) and the page commits; `reso-suppress`, `stems`, `eq-parametric`,
`eq-core` and `multiband` are byte-identical to 29bf434 (`git diff 29bf434 01c9584 -- crates/<those>` is empty).

- **Check 2: unchanged.** 23 of 23 rows only their own stem (other three -240 dBFS, bit equal), 14 of 14 Stem moves while playing right,
  0 unexpected cases in 1017 renders, in one run (the PrecisionEQ rows included); whole mix change = sum of the stems' changes
  within -90 to -144 dBFS (the same three random states with outputs of +40 to +100 dBFS give -42, -72, -90).
- **Check 3: unchanged, every number.** `logs/h4-keys.txt` and `logs/h3keys2.txt` differ in the timing line only: stem key = sidechain
  carrying that stem, bit equal in 35 of 35 pairs, one sample late different in all, the plugin sidechain ignored by a stem key, own
  stem refused by the Suppressor, the multiband's -23 dBFS against its Internal detector. The key onset (`logs/h4-onset.txt`) is the
  same: multiband -2912 samples, with the key delayed by its latency +128.
- **Check 5: unchanged, every number.** `logs/h4-latency.txt` equals `logs/h3latency.txt` line for line: 14 of 14 cases, reported
  latency = table = best lag, null -136.5 dBFS or better.
- **Check 4: unchanged numbers, and the two additions** (`logs/h4-unmask.txt`, `logs/h4-unmask-py.txt` = the 29bf434 file bit for
  bit): with **Unmask on, the Sidechain switch off equals the switch on, bit for bit (-240.0 dBFS)**, with a plugin-sidechain key and
  with a stem key (Ext Key = Vocals), on Other and on Vocals. At 29bf434 the switch off made Unmask on equal Unmask off (-240.0);
  now Unmask on against Unmask off with the switch off is -16.0 dBFS (Other) and -10.4 (Vocals). With **Unmask off the switch
  decides as before**: switch off against on with a loud key -16.0 dBFS (Other), -10.4 (Vocals), not bit equal; with the switch off
  and Unmask off the Suppressor does its own resonance suppression (-14.1 / -7.8 dBFS against off), as without a key.
- Not rerun at the head: check 1 (the head has 7 more parameters, the reverb send), check 6, the Floor study (the Suppressor crate
  and the stems engine are unchanged; with Unmask on the switch no longer matters, so its numbers hold with it off as well).

## V. The reverb send on the vocals (`voxVerb`, 0b53b8c) at the head 01c9584 (msg_97c29ab55ab5)

Offline, real model, the 2.05 s excerpt (vocals -22.4 dBFS rms), the stem module as a whole (`tools/h4probe`, `h4verb`, `logs/h4-verb.txt`). The
reference for the return is the reverb engine (`sp9ce-engine`) run alone, in blocks of 512, on the vocal stem as the module hands it over
(set as the report's table says: Predelay ms/1000, Reverb Time ms/1000, HF Damping Hz, Width %/100, Mix 100 %, the voicing's defaults, Send as a gain).
Seven parameters: `voxVerbOn` (off as it comes), `voxVerbSend` (-60 to 0 dB, -18; -60 is off), `voxVerbPreDelay` (0 to 200 ms, 40), `voxVerbType`
(Plate, Chamber, Hall, Room, Ambience), `voxVerbTime` (200 to 6000 ms, 1400), `voxVerbDamping` (500 to 20000 Hz, 6000), `voxVerbWidth` (0 to 200 %, 100).

1. **Every parameter acts, and the engine gets what the table says.** For every setting tried (Send -60, -30, -6, 0 dB; Pre-Delay 0, 5, 120, 200 ms;
   the four other Types; Time 0.2, 0.6, 3, 6 s; Damping 0.5, 2, 20 kHz; Width 0, 50, 200 %) the module's return (send on minus send off, vocals alone)
   differs from the default return (by -24 to -56 dBFS, Width/Damping the least) and equals the engine run alone to **-150 to -157 dBFS**. On: from silence to a
   peak of -28.1 dBFS. Send scales the return dB for dB (-6 dB: -16.1, 0 dB: -10.1, -30 dB: -40.1 dBFS peak). Width 0 % makes the return exactly mono
   (left-right correlation +1.000; 50 % +0.996, 100 % +0.985, 200 % +0.943: a narrow range of effect). HF Damping lowers the tail 0.5 to 3 s after the clip:
   -90.2 dBFS at 500 Hz, -79.8 at 2 kHz, -75.2 at 6 kHz, -74.2 at 20 kHz. Back at the defaults the first return comes back bit for bit. The first pass after a change
   of Type or of Damping to 500 Hz differs from the next by -150.5 dBFS (the engine smooths its parameters); from the second pass on they are bit equal.
2. **Off is bit for bit.** The output (full mix and vocals alone) with the send off, with it on at Send -60 dB (also with Hall, 6 s, width 200), and with Send 0 dB
   but off, is **bit equal (0 of 196608 samples differ)** to the output without the send. Send at -59 dB is not (peak of the difference -69.1 dBFS, the return itself).
   Switched off while it rings at 1.0 s: the return is gone exactly (bit equal) 240 samples (5 ms) after the block of the write. Send pulled to -60 dB while it rings: exactly gone
   1023 samples (21 ms, two blocks) after the first block of the write, not one block: the module hands a tool's written value on in the block after.
3. **The dry vocals are untouched and the return is the engine's reverb of the vocals.** Vocals alone, default setting: return rms -42.0 dBFS, peak -28.1 dBFS, **19.6 dB under
   the vocals** (the report says 22.6 dB with the toy model). Module on, less the engine's return, against the module off: **-150.5 dBFS** (float rounding). The first sound of the
   return is at sample 1920 = 40.0 ms with the Pre-Delay at 40 ms.
4. **Level, Mute, Solo.** Vocals Level -12, -24, +6 dB move the return by -12.00, -24.00, +6.00 dB (rms) and it equals the engine run on the leveled vocals (-150 to -181 dBFS).
   Vocals muted from the start: output with the send on is bit equal to off. Muted at 1.0 s: the return rings out (peak -32.3 dBFS before, -30.7 in the 0.1 s after, -70.1 in
   the last 0.2 s of the clip): nothing new goes in. Drums, bass or other alone with the send on: bit equal to off (0 samples differ). The return in the full mix equals the return with
   the vocals alone to -150.5 dBFS: nothing of another stem reaches it.
5. **No latency; stems and residual untouched.** Reported latency 0 with the send on and off; with a Suppressor on the vocals 2047 with it on and off; a write of the On switch moves it
   by 0 at once. The full mix with the send, less the engine's return of the vocals, against the mix without it: -156.5 dBFS (-150.5 with the Suppressor).
6. **The tail** (the clip ends, the transport plays on in silence, return peak per 10 ms; the return at the end of the clip is -33.5 dBFS at the defaults):

   | setting | below -60 dBFS after | below -100 dBFS | below -120 dBFS | under 1e-15 from |
   |---|---|---|---|---|
   | default (Plate, 1.4 s, Send -18 dB) | 0.67 s | 1.57 s | 2.0 s | 6.2 s |
   | Time 6 s, Send -18 dB | 2.96 s | 6.7 s | 8.9 s | 26.3 s |
   | Time 6 s, Send 0 dB | 4.63 s | 8.57 s | 10.5 s | 28.0 s |
   | Hall, Time 6 s, Send -18 dB | 2.35 s | 6.19 s | 8.08 s | 25.3 s |

   Transport stopped after the clip: the same (0.67 s, 1.57 s). The plugin tells its host no tail, so a bounce that ends with the last vocal sample cuts the return at the level above.
   **The slot switched off**: the chain skips the module in that block (`src/chain.rs`: `if !slot.on { continue }`), no fade, so the output goes from "mix plus return" to the mix and the
   step is the return's value at that sample: at the defaults -38.9 to -43.2 dBFS inside the playing clip (the mix peaks at -8 dBFS and moves by -11 to -20 dBFS from one sample to the
   next: the step is 20 to 32 dB under that), the loudest return of the clip -28.1 dBFS; with the vocals gone and the rest silent: -44.5 dBFS 20 ms after, **-35.9 dBFS 100 ms after**,
   -66.0 at 250 ms, -82.4 dBFS at 1 s. The step scales with Send dB for dB: at Send 0 dB up to -10.1 dBFS (the return's peak), about -18 dBFS 100 ms after the vocals stop.
   **Switched on again**: `Chain::set` resets the module; the return is exactly zero for the first 1920 samples (the Pre-Delay) and then equals the engine started from silence to -156.5 dBFS: no old tail.
7. **Pre-Delay in samples.** Through the module on the real vocals the return at P ms is the return at 0 ms later by exactly P x 48 samples: 1, 5, 10, 20, 40, 80, 120, 200 ms = 48, 240, 480, 960, 1920,
   3840, 5760, 9600 samples, **+0 samples at every setting** (best lag by cross-correlation). The engine alone on an impulse: first sample = the setting for Plate, Chamber and Room (loudest sample
   there too), for Ambience (its loudest sample is 954 to 996 samples after, its own early reflection); **Hall is different: its early reflections ignore the Pre-Delay** (first sound at sample 863 = 18 ms at
   0, 40 and 120 ms; before a 120 ms Pre-Delay a peak of -24.3 dBFS against -13.8 overall, 10.5 dB under; through the module on the real vocals -48.6 dBFS against -29.9, 18.7 dB under).
8. **What else.** (a) Writing Type while it rings throws the tail away at once and starts the new voicing from silence: a step of -35.7 dBFS here (the return's size at that instant; the
   return's own largest step is -39.6). (b) Writing Pre-Delay while it rings moves the delay line: the return jumps by steps of -42 to -44 dBFS (the return's own steps are -39.6): small. Time, HF Damping, Width, Send
   and the On switch (5 ms fade) are smooth: the largest step in the difference -47 to -73 dBFS; a Send write reaches the output only after the Pre-Delay (nothing in the first 20 ms). (c) The return is
   19.6 dB under the vocals at the defaults, 3 dB louder than the report's 22.6 dB (real vocals against the toy model). (d) With the Time at 6 s the tail is still above 1e-15 for 25 to 28 s.
   (e) Width at 200 % is only +0.94 correlated: the control has little range at the default Plate. (f) A render of the send is not bit repeatable on its first pass after a change of Type or of Damping (see 1).

## P. The PrecisionEQ fixes (06eae77, 4f1da3f, ce92581, fe52dda) and 3769584, checked on clean copies (msg_a7fb49ea9e24)

Before = ad39e97 (`src-h5`), after = 3769584 (`src-h6`), each a clean `git archive`. My own probes (`tools/pfix`: one source, built against both copies by
`zsh tools/pfix/build.sh` into `tools/pfix-before` and `tools/pfix-after`; logs `logs/pfix-before-*.txt` and `logs/pfix-after-*.txt`; comparisons
`tools/pfix_compare.py {phase,same,same2}`): the crate alone and the whole stem module with the real model. Real time = 10.7 ms of waiting per block of 512;
offline = as fast as the machine goes. **All five fixes hold.** Each fault shows at ad39e97 and is gone at 3769584.

| fix | at ad39e97 | at 3769584 |
|---|---|---|
| 06eae77 no audio lost after a reset | Linear Phase, flat, noise, a reset, noise. Real time: **512 samples missing right after the reset in 36 of 36 trials** (all four qualities, three runs). Offline bounce: **1024 to 3072 samples missing in 48 of 48 trials** (Low 1024, Medium 2048, High 2048 to 2560, Maximum 2048 to 3072), at places that change from run to run: two bounces differ by up to -12 dBFS. Stem module, real vocals, PrecisionEQ flat, a pass after a reset: **4 of 24 passes had 832 to 2048 samples wrong (-8.4 to -10.1 dBFS)**; it comes and goes (one run 0 of 8) | **0 samples missing in 84 of 84 crate trials** (three runs of 28) and **0 of 24 module passes**. Two offline bounces of the same case are bit equal or differ by -156.5 dBFS (1.5e-8, one float rounding step; at ad39e97 up to -12 dBFS); in real time the same, or bit equal; module passes are not bit equal to each other and were not at ad39e97 either (-156.5 against -148.6 and -149.0 dBFS) |
| 4f1da3f Placement and Pan with a designed filter | **1 of 8 placements right** (only Mid Side at Pan 0, which equals Stereo) in Mix and Analog ZL always, and in Linear Phase and Analog as soon as another band has a Phase (+50); 8 of 8 in Linear Phase and Analog with every Phase at 0. A +12 dB bell placed Left: right channel +12.0 dB in Analog ZL, Linear Phase and Analog with a Phase elsewhere (the band ignores the placement), +7.9 dB in Mix (expected 0); Mid in Mix: ll +10.2, lr -2.6 (expected +7.9, +3.5). Stem module (Linear Phase) with a Phase +50 on another band: Stereo against Mid Side, and Pan -100 against +100, differ by -240 dBFS, i.e. not at all | **8 of 8 placements as the placement says in all four modes, with every Phase at 0 and with a Phase +50 elsewhere** (2x2 gain at 1 kHz from impulses against the band's matrix: Left rr 0.0 dB, Mid ll +7.9 lr +3.5 dB ...). Stem module with a Phase +50 elsewhere: Stereo against Mid Side -1.5 dBFS and Pan -100 against +100 -1.1 dBFS, the same as with every Phase at 0, and Left = Stereo at Pan -100, Right = Stereo at +100, Mid Side = Stereo at Pan 0 are bit equal (-240 dBFS) |
| ce92581 a Phase on one band leaves the others' phase alone | a flat band at Phase +50 beside a +12 dB bell at 1 kHz (Phase 0) moves the bell's phase by **8.5, 16.6, 30.1, 35.4 deg at 100, 200, 400, 700 Hz and -36.2, -29.9, -16.0, -7.3 deg at 1.5, 2.5, 5, 10 kHz** (Linear Phase; Analog within 1.2 deg of the same); level moves 0.01 dB; Mix is not moved | **0.0 deg at every frequency, 0.00 dB**, Linear Phase and Analog; Mix as before. The commit's claim holds: a bell at Phase 100 beside the same neighbour gives the old result **bit for bit**, and in five sessions with several bands the Phase of every band that was at 0 set to +100 gives the old session bit for bit (impulse responses and the vocals, below) |
| fe52dda the latency is told when the audio has it | quality and mode changes (crate alone, real time, blocks of 32): the new figure told **at the write**, while the audio is still at the old delay: **ahead of the audio for 96 samples (Medium to Maximum), 224, 224, 224 and 192 samples** in the five cases (Maximum to Low, Low to High, Linear Phase to Zero Latency, Zero Latency to Linear Phase) | the old figure at the write, the new one **224 samples (4.7 ms) after it**, when the EQ's own fade has run out: ahead of the audio for **0 samples**, behind it 0, in all five cases. Stem module (no model; Medium to Maximum, Maximum to Low): the figure also moves 224 samples after the write; the module's own crossfade of its paths then reaches the new delay at 416; the figure therefore still leads the arrival of the new delay by **192 samples (4 ms), the same lead as at ad39e97** (figure at 0, new delay at 192); by my rule (figure new while the audio is still mostly the old delay) the module counts 96 samples ahead in both cases against 64 and 32 before: the start of its crossfade, not a new fault |
| 3769584 a setting made while a tool is off is told at the switch | 29 parameters of the 14 tools move the latency. Written while the tool is off, then switched on: **26 told at the write, 3 late**: the multiband's Zero Latency and the clipper's Anti-Alias and Oversampling (Oversampling 2685 to 2711 only in the third block of 4096 samples after the switch, 0.17 to 0.26 s later) | **28 of 29 at the write**; the clipper's two are told at the switch. Still late: the multiband's Zero Latency (in all three orders: off, right after the switch, running) and the clipper's Anti-Alias and Oversampling written while the tool runs, all as before. New by fe52dda, by design: the PrecisionEQ's quality written while the tool runs is told 224 samples after the write (the next block of 4096 in my probe) |

**Nothing else in the EQ's sound changes** (every Phase at 0, the real vocals through the EQ, no reset in the render, the filter ready before the first sample):

| crate alone, vocals | states | before against after |
|---|---|---|
| Zero Latency, Linear Phase, Analog (placements free): 8 bands, quality, window, gain, auto gain random | 60 | **60 of 60 bit equal** |
| the same three modes, EVERY parameter random: all 32 bands, Solo, Split, Digital+, Ultra Precision, 2x oversampling, width, side gain, pan, drive, polarity, split settings (coverage per mode: Solo in 4 to 8 states, Split bands in 15 to 22, Digital+ in 12 to 23, Ultra Precision in 6 to 18, 2x in 6, split solo in 2 to 5) | 72 | **72 of 72 bit equal**, latencies equal |
| Mix and Analog ZL, no band placed, 8 bands and again every parameter random | 22 each | **22 of 22 bit equal** in each |
| Mix and Analog ZL with bands placed | 22 each | **0 of 22 equal in each: the intended change of 4f1da3f** (largest sample difference -2.3 dBFS in Mix and +7.3 dBFS in Analog ZL, random gains up to 12 dB; the old output was the wrong one, see the placement row) |
| the stem module's PrecisionEQ (Linear Phase), 40 random states, Phase at 0 | 40 | **40 of 40 bit equal**, latencies equal (1024, 2048, 4096, 8192) |

**How much a session with a Phase on one band changes** (`tools/pfix_compare.py phase`; Linear Phase; the real vocals through the EQ; the left-to-left response, the centred kernel's delay taken out):

| session | level moved | phase of the response moved, at most (median) | the vocals, new minus old | energy before the response's main peak, old / new |
|---|---|---|---|---|
| high-pass 80 Hz at Phase +100, +4 dB bell 2.5 kHz and +2 dB high shelf 10 kHz at Phase 0 | 0.00 dB | 15.1 deg (0.8) | -35.6 dBFS rms: 15 dB under the vocals, 17 dB under what the EQ changes | below -120 / -29.3 dB |
| -4 dB bell 250 Hz at Phase 0 and +3 dB high shelf 8 kHz at Phase +50 | 0.02 dB | 13.0 deg (0.4) | -45.3 dBFS: 23 dB under the vocals, 26 under the EQ's change | -101.5 / -37.5 dB |
| four bands (low shelf, two bells, high shelf), one bell at Phase -100 | 0.00 dB | 11.1 deg (4.9) | -42.9 dBFS: 21 under the vocals, 24 under the change | -35.4 / -33.0 dB |
| +3 dB bell 1 kHz at Phase 0 and -3 dB bell 4 kHz at Phase +25 | 0.00 dB | 9.8 deg (2.3) | -39.7 dBFS: 18 under the vocals, 20 under the change | -49.3 / -30.6 dB |
| extreme: +12 dB bell 1 kHz at Phase 0 beside a flat band at Phase +50 | 0.01 dB | 36.8 deg (7.1) | -22.7 dBFS: 6 under the vocals, 7 under the change | below -120 / -15.8 dB |

Analog gives the same numbers as Linear Phase for the high shelf session and 36.8 deg (median 8.3) for the +12 dB bell session. **Mix is unchanged by the fix: 0.0 deg, 0.00 dB, the vocals bit equal (-300 dBFS)** in the three sessions I ran in Mix
(bell with the flat Phase +50 neighbour, the high shelf session, the two-bell session).

Said plainly, for the release notes: in Linear Phase and Analog, one band with a Phase used to make every band left at Phase 0 take its natural (minimum phase) response, so a session with a Phase of +25 to +100 rang almost only after a transient (energy before the main peak -49 dB
or lower, below -120 dB for the extreme one). Now the bands at Phase 0 are linear phase again, as in a session without any Phase, so they ring before a transient as well (-29 to -38 dB of the response's energy before the peak in the ordinary sessions, -16 dB for the +12 dB bell).
The level does not change (0.00 to 0.02 dB). The phase changes by 10 to 15 deg at most (median 0.4 to 4.9 deg) in the ordinary sessions and 37 deg for the extreme one, mostly in the octaves around the Phase band (the bell session: 100 to 700 Hz and 1.5 to 10 kHz). The vocals change by 15 to 23 dB
under their own level (6 dB for the extreme one). **To keep the old sound of such a session, set the Phase of every band that is at 0 to +100: bit for bit the old result in all five sessions I tried**
(the four above in Linear Phase and the high shelf session in Analog; impulse responses and the vocals, largest sample difference 0).

Limits: the stem module's figure still leads the arrival of the new delay by 192 samples (4 ms), as before 3769584 (the fix moves the crate's figure, the module's own crossfade follows); the module's reset fault is intermittent, so its 24 clean passes alone
do not prove the fix, the crate trials (0 of 84 against 84 of 84 with holes) do; the sound check covers the vocals only, Phase at 0 only (Phase sessions are the third commit's change), no host, 48 kHz only.

## K. The keys piece: e64f296, 93f98c5, 07d50dc, dc2a558 (msg_7452bbd4ae0b, part 1)

Clean `git archive dc2a558` in `src-h7` (and the commit before the piece, 3769584, in `src-h6`, for the same rig on both). Probes in `tools/h7probe` (dc2a558) and `tools/h6probe`
(3769584; the same sources, one shared target folder): `h7onset`, `h3onset`, `h3keys`, `h3mbkey`, `h7side`, `h7regress`, run by `tools/queue8.sh`, `queue9.sh`, `queue10.sh`; logs `logs/h7-*.txt` and
`logs/h6-*.txt`; the bit-for-bit comparison `tools/keys_compare.py`. The same song excerpt, model and settings as in R3 to R5. Everything runs offline, so the numbers repeat.
All three questions are answered yes, and nothing else moved.

**1. The multiband key (e64f296): in step with the band now.** A 20 ms burst in the plugin sidechain at 0.9 s keys the multiband on the drums (compressor sections on the sidechain, threshold -40 dB, ratio 8, 4 bands), as `h3onset`
has it. Gain of the stem against the tool off, from the burst, in samples (48 kHz). The sections of a band run in the order Decompressor, Gate, Compressor, De-Expander (`BAND_CHAIN`), so the compressor sits behind the first two.

| setting | latency | gain first beyond 1.5 dB, 3769584 | dc2a558 | largest change, before / after | last beyond 1.5 dB, before / after |
|---|---|---|---|---|---|
| defaults (2 ms look-ahead in every section) | 3047 | **-2912** | **-64** | -17.7 dB at -1344 / -17.7 dB at +640 | +22464 / +24928 |
| Decompressor look-ahead 10 ms (in front) | 3431 | -3296 | -64 | | |
| Gate look-ahead 10 ms (in front) | 3431 | -3296 | -64 | | |
| Decompressor and Gate 10 ms | 3815 | -3680 | -64 | | |
| Decompressor and Gate 0 ms | 3047 | -2720 | -64 | | |
| De-Expander 10 ms (behind the compressor) | 3431 | -2912 | -64 | | |
| Compressor look-ahead 10 ms (its own) | 3431 | -3232 | -384 | | |
| Compressor look-ahead 0 ms (its own) | 3047 | -2848 | 0 | | |
| all four sections 0 ms | 3047 | -2656 | 0 | | |
| all four sections 10 ms | 4583 | -4000 | -384 | | |
| Zero Latency on (sections without look-ahead; the 2560 split stays) | 2560 | -2560 | 0 | | |
| key delayed by 1000 samples | 3047 | -1920 | +960 | | |
| key delayed by 3047 samples (its latency) | 3047 | +128 | +2976 | | |

Before, the reaction came 2560 (the split) plus the look-ahead of the sections in front early (-2912 = -2560 - 256 - 96: the split, the two sections in front, the compressor's own look-ahead), and moved with every section's look-ahead.
Now it starts 64 samples before the burst, about the compressor's own look-ahead (2 ms = 96 samples, blurred by the 1.5 dB threshold and my 32-sample window); it does not move with the look-ahead of the sections in front or behind (-64 in all five cases), it moves with the compressor's own (-384 at 10 ms, 0 at 0 ms),
and it follows a delayed key one for one (+1000 gives +960, +3047 gives +2976). The commit's own number (2816 early) is mine without the compressor's look-ahead. The reaction now spans the burst (largest change after it, last at +24928).
Not changed, and not meant to be: the key is still the full-band key in every band, so the multiband keyed by its own stem is still far from its Internal detector (`h3mbkey`: -23.2 dBFS before, -25.1 after; with the key shifted by
-1024 to +1024 samples -22.3 to -24.6 after, -22.2 before): the timing was not the reason for that gap. The Linkwitz-Riley path of the commit message is not reachable from the stem tool: not measured.

**2. The compressor without a sidechain (93f98c5): its Internal detector, bit for bit; the other four still fall back.** `h3keys`, Ext Key on Sidechain, nothing in the plugin's sidechain, each of the nine cases (tool alone and behind another tool):

| tool (cases) | no sidechain against Internal, 3769584 | dc2a558 | against the tool off, 3769584 | dc2a558 |
|---|---|---|---|---|
| compressor on vocals, behind a Suppressor (2) | -7.1 dBFS | **-240.0 (bit equal)** | **-240.0 (did nothing)** | -7.1 |
| Dynamics Restore, behind PrecisionEQ (2) | -240.0 | -240.0 | -11.1 | -11.1 |
| multiband, behind PrecisionEQ (2) | -240.0 | -240.0 | -8.5 | -8.5 |
| DynEQ on bass, on vocals behind a Suppressor (2) | -240.0 | -240.0 | -18.7, -12.9 | same |
| Suppressor on vocals (1) | -240.0 | -240.0 | -7.8 | -7.8 |

A silent sidechain (connected, all zeros) is not "no sidechain": the tools still see silence, the compressor still equals the tool off (-240.0 dBFS), as at 3769584 (Restore, DynEQ -240.0; Suppressor -141.0; multiband -25.8). The new read-out (`view()[6]`, the view has 7 values
instead of 6): 0 with no sidechain, 1 with a silent sidechain, 1 with noise, 0 again with none, 1 again; a sidechain shorter than the block counts as none (0); the same with the host stopped and playing. (My rig's own pass ends with a block without
a sidechain, so the read-out must be taken from a block given by hand.)

**3. The Suppressor's Floor (07d50dc).** The stem tool: `suppFloor` default **-60 dB** (range -100 to 0), `suppDepth` default 0 %; at 3769584 -80 dB. The chain's module (`reso_suppress::ResonanceSuppressor::default()`, what `src/lib.rs` makes): floor default **-80 dB**, depth 0 %, unchanged.
Unmask on the other stem keyed by the vocals, Depth 100: the Floor untouched equals the Floor set to -60 dB bit for bit (-240.0 dBFS) and is -17.4 dBFS from -80. In my excerpt (21 frames with the voice above -40 dBFS) the other stem loses 4.9 dB at -80 and 1.8 dB at -60 (the commit's 11 and 5 dB
are from five songs: not redone). The tool itself did not change: with the Floor set to -80 dB the onset table of the Suppressor is the old default's (first move -1184, largest -17.9 dB at +1792, last +17056), with -60 dB the new default's (-640, -16.0 dB at +1664, +12352), on both builds.

**4. Nothing else moved** (`h7regress`: nine cases of `h3keys`, eleven scenarios each, raw outputs of the two builds compared bit for bit; the Suppressor with its Floor set to -80 so that its default does not hide anything; PrecisionEQ cases from 0.25 s):
Restore, DynEQ, Suppressor: bit equal in all 11 scenarios (Internal, off, no sidechain, silent, noise, the four stem keys, a stem key with noise, Internal with noise connected), also behind a PrecisionEQ or a Suppressor. Compressor: bit equal in 10, different only
without a sidechain (-7.1 dBFS: the tool off became the Internal detector). Multiband: bit equal with the Internal detector (also with noise connected), tool off, no sidechain, silent sidechain; different only where an external key is used (plugin sidechain with noise -17.7, the four stem keys -30.6 to -36.6, stem key with noise -34.7 dBFS):
the change that was meant. `h3onset` for the other tools: compressor +0, Restore +64, DynEQ +192, Suppressor -1184 with the Floor at its old value: the same numbers. dc2a558 (test tolerance): consistent with what I measure, two passes of the stem tool after a reset differ by -156.5 dBFS.

Limits: one song excerpt, 48 kHz, offline; no host; the multiband's key is still full band; a PrecisionEQ render starts with the key history of the pass before (first 0.25 s).
Rig traps met: blocks fed by hand at position 0 leave noise in the module's timeline (the Floor loss read 5.1 and 2.0 dB after them, 4.9 and 1.8 dB on a clean rig: the measurement now comes first, `logs/h7-side3.txt`);
at about 12:48 the untracked files of this folder were gone for a minute and came back with new times (the main repo's stash list holds `review-fixes-wip`; not proven to be the cause); one copied probe binary was an older build, found with `strings`: check a binary before trusting it (`out/`, `results/` and the build outputs of `tools/` now carry a `.gitignore`).
