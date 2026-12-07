PrecisionEQ fixes 06eae77, 4f1da3f, ce92581, fe52dda and the stem module's 3769584: all five hold (my own measurements)

VERDICT
All five fixes hold. At ad39e97 every fault shows in my probes; at 3769584 it is gone. Nothing else in the EQ's sound changes with every Phase at 0 and no reset in the render: bit equal, in 216 of 216 random states (crate in five modes, and the stem module) outside Mix and Analog ZL with bands placed (those change on purpose, 4f1da3f). The third commit changes how a session with a Phase on one band sounds by at most 15 degrees of phase in ordinary sessions (37 in an extreme one) and 0.02 dB of level; the old sound comes back bit for bit when the Phase of the other bands is set to +100.

METHOD
Clean `git archive` copies: ad39e97 (before) and 3769584 (after), in qa/2026-12-05-stem-tools/src-h5 and src-h6. One probe source (tools/pfix) built against both. The crate alone (offline bounce and real time) and the whole stem module with the real model. Logs: logs/pfix-before-*.txt, logs/pfix-after-*.txt. Comparison: tools/pfix_compare.py. Text and tables: findings.md section P.

1. 06eae77 - no audio lost after a reset
 ad39e97: Linear Phase, flat, noise, reset, noise. Real time: 512 samples missing right after the reset in 36 of 36 trials (all four qualities, three runs). Offline bounce: 1024 to 3072 samples missing in 48 of 48 trials, at places that change from run to run (two bounces differ by up to -12 dBFS). Stem module, real vocals, EQ flat: 4 of 24 passes after a reset had 832 to 2048 samples wrong (-8.4 to -10.1 dBFS); it comes and goes (one run had 0 of 8).
 3769584: 0 samples missing in 84 of 84 crate trials; 0 of 24 module passes. Two offline bounces of the same case are bit equal or differ by -156.5 dBFS (1.5e-8, one float rounding step). Module passes are not bit equal to each other, and were not at ad39e97 either (-156.5 against -148.6 dBFS).

2. 4f1da3f - Placement and Pan with a designed filter
 ad39e97: 1 of 8 placements right (only Mid Side at Pan 0) in Mix and Analog ZL always, and in Linear Phase and Analog as soon as another band has a Phase (+50). Example, +12 dB bell placed Left: the right channel gets +12.0 dB (the band ignores the placement) in Analog ZL, and in Linear Phase and Analog with a Phase elsewhere; +7.9 dB in Mix. In the stem module with a Phase +50 on another band, Stereo against Mid Side and Pan -100 against +100 differ by -240 dBFS: the controls do nothing.
 3769584: 8 of 8 placements right in all four modes, with every Phase at 0 and with a Phase +50 elsewhere (2x2 gain at 1 kHz from impulses against the band's matrix). Stem module with the Phase: -1.5 and -1.1 dBFS (the same as without the Phase), and Left = Stereo at Pan -100, Right = Stereo at +100, Mid Side = Stereo at Pan 0 are bit equal.

3. ce92581 - a Phase on one band no longer changes the phase of the others
 ad39e97: a flat band at Phase +50 beside a +12 dB bell at 1 kHz (Phase 0) moves the bell's phase by 8.5, 16.6, 30.1, 35.4 deg at 100, 200, 400, 700 Hz and -36.2, -29.9, -16.0, -7.3 deg at 1.5, 2.5, 5, 10 kHz (Linear Phase; Analog within 1.2 deg of the same). Level moves 0.01 dB. Mix is not moved.
 3769584: 0.0 deg at every frequency, 0.00 dB, in Linear Phase and Analog. Mix as before. The commit's claim holds: a bell at Phase 100 beside the same neighbour gives the old result bit for bit (largest sample difference 0).

4. fe52dda - latency told when the audio has it
 ad39e97: the new figure is told at the write while the audio is still at the old delay: ahead of the audio for 96 samples (Medium to Maximum), 224, 224, 224, 192 (Maximum to Low, Low to High, Linear Phase to Zero Latency, Zero Latency to Linear Phase). Measured in blocks of 32 samples, real time.
 3769584: the old figure at the write, the new one 224 samples (4.7 ms) after it, when the EQ's fade has run out. Ahead of the audio 0 samples, behind it 0, in all five cases.
 Limit, whole module (no model; Medium to Maximum and Maximum to Low): the figure also moves 224 samples after the write, then the module's own crossfade of its paths reaches the new delay at 416. So the module still tells the figure 192 samples (4 ms) before the new delay has fully arrived: the same lead as at ad39e97 (figure at 0, new delay at 192). The fix is exact for the crate and does not change that lead in the module.

5. 3769584 (stem module) - a setting made while a tool is off is told at the switch
 29 parameters of the 14 tools move the latency. Written while the tool is off, then switched on: ad39e97 told 26 at the write and 3 late (multiband Zero Latency, clipper Anti-Alias, clipper Oversampling; Oversampling 2685 to 2711 only 0.17 to 0.26 s after the switch). 3769584 tells 28 of 29 at the write; the clipper's two are fixed.
 Still late, as before: multiband Zero Latency (off, right after the switch, running), clipper Anti-Alias and Oversampling written while the tool runs. New by fe52dda, by design: the PrecisionEQ's quality written while the tool runs is told 224 samples after the write.

NOTHING ELSE CHANGES (every Phase at 0, real vocals, no reset, filter ready before the first sample)
 Zero Latency, Linear Phase, Analog: 60 of 60 states bit equal with 8 random bands, and 72 of 72 with EVERY parameter random (all 32 bands, Solo, Split, Digital+, Ultra Precision, 2x oversampling, width, side gain, pan, drive, polarity, split settings; coverage in each mode: Solo in 4 to 8 states, Split bands in 15 to 22, Digital+ in 12 to 23, Ultra Precision in 6 to 18, 2x in 6, split solo in 2 to 5).
 Mix and Analog ZL: no band placed 22 of 22 bit equal in each. With bands placed 0 of 22 equal in each: the intended change (largest sample difference -2.3 dBFS in Mix, +7.3 dBFS in Analog ZL with random gains up to 12 dB).
 Stem module, PrecisionEQ, 40 random states: 40 of 40 bit equal, latencies equal (1024, 2048, 4096, 8192).

FOR THE RELEASE NOTES - a session with a Phase on one band (Linear Phase; real vocals through the EQ)
 Before, one band with a Phase made every band left at Phase 0 take its natural (minimum phase) response. Now those bands are linear phase again, as in a session without any Phase, so they ring before a transient too. Level: 0.00 to 0.02 dB in all sessions.
 high-pass 80 Hz at +100, +4 dB bell 2.5 kHz and +2 dB high shelf 10 kHz at 0: phase moves at most 15.1 deg (median 0.8); vocals change -35.6 dBFS, 15 dB under the vocals.
 -4 dB bell 250 Hz at 0, +3 dB high shelf 8 kHz at +50: 13.0 deg (0.4); -45.3 dBFS, 23 dB under the vocals.
 four bands, one bell at -100: 11.1 deg (4.9); -42.9 dBFS, 21 dB under.
 +3 dB bell 1 kHz at 0, -3 dB bell 4 kHz at +25: 9.8 deg (2.3); -39.7 dBFS, 18 dB under.
 extreme, +12 dB bell beside a flat band at +50: 36.8 deg (7.1); -22.7 dBFS, 6 dB under.
 Analog: the same sessions give the same size (high shelf session identical; the +12 dB bell session 36.8 deg, median 8.3). Mix: unchanged, 0.0 deg, the vocals bit equal, in 3 sessions.
 Advice that holds: to keep the old sound of a session, set the Phase of every band that is at 0 to +100. Bit for bit the old result in 5 of 5 sessions (four in Linear Phase, one in Analog; impulse responses and the vocals, largest sample difference 0).
 Energy of the response before its main peak (ringing before a transient), old / new: -101.5 / -37.5 dB (high shelf +50), below -120 / -29.3 (high-pass +100), -49.3 / -30.6 (+25), below -120 / -15.8 (extreme).

LIMITS AND NOTHING TO HIDE
 The module's reset fault is intermittent, so its 24 clean passes alone do not prove the fix; the crate trials (84 of 84 clean against 84 of 84 with holes) do.
 The sound check covers the vocals, 48 kHz, Phase at 0 in the "nothing else changes" part, and no host. The module's latency lead of 192 samples (item 4) is the author's call.
 Not done, as ordered: the PrecisionEQ sweep repeat.
 Part 2 (the SDK's VST3 shell commit) is waiting for the commit hash.
