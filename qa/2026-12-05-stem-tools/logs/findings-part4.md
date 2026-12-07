
## R7. The Unmask Floor: how much of Other is turned down at -80, -70, -60 and -50 dB (the owner's question, msg_33dcf809ddef)

**At the Suppressor's default Depth of 0 % Unmask does nothing, at any Floor** (measured: 0.00 dB in every class and every band of
all five songs, Floor -80 to -50, `d0-f*` rows in `floor/song*/stems/floor-*.tsv`; the module's defaults are Depth 0 %, Floor -80 dB
(`h3listen`), and the cut needs `depth > 0` in `reso-suppress/src/engine.rs:371`).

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

How the Floor acts (read in `engine.rs:343-380`): per bin of a 2048-point frame (hop 512), the key's level in dB, where a full-scale sine reads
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

{{compact}}

### Per band (energy weighted, dB; 20-250, 250-500, 500-1k, 1k-2k, 2k-4k, 4k-8k, 8k-20k Hz)

{{perband}}

### By the level of the vocal stem, whatever the passage (for leftovers louder than these songs have)

{{bylevel}}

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
0.5 dB, 4-8 kHz only about 1 dB) and nothing in the in-between passages; -50 takes 2.9 dB (91 %, half of the frames over 3 dB, highs
untouched). A leftover that is louder than these songs have (vocal stem around -60 to -50 dBFS rms) would take 1.8 dB of Other at -80 and
0.6 dB at -60 (table by level). The choice of a default is the owner's; the numbers are for five songs and one model.
