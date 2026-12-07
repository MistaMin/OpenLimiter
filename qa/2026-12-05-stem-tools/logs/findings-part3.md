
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
it should not be, and the latency report is the same. Every render repeated.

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
