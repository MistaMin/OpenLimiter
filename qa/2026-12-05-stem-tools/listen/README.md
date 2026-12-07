# Listening examples for the Unmask Floor (round 2, commit 29bf434)

24 files, 14 s each, 48 kHz, 24 bit stereo, all cut from the same timeline (the module's latency removed), so any two
files of one song and one kind line up sample for sample. The WAVs are made from the owner's own finished songs: they stay
here (`.gitignore` ignores `*.wav`), never in a repository.

Made with the stem module itself (real model), Suppressor on the Other stem, Ext Key = Vocals, Sidechain switch on (needed
at 29bf434), Unmask as named, Selectivity, Sharpness, Attack, Release, Centre and Width at their defaults.

| song | passage in the song | what happens in the 14 s |
|---|---|---|
| A: "This Is The End - Master" | 15.3 to 29.3 s | the singer ends a phrase in the first 2 s, is silent from 2 s to 5.5 s, comes back at 6 s and sings to the end |
| D: "Now Remix 20140112" | 5.6 to 19.6 s | the singer is silent for the first 6 s, sings from 6 s to the end |

`<song>_<kind>_<n>_<state>.wav`

- kind `other`: the Other stem alone (what the Suppressor is on). kind `mix`: the whole mix through the module (all stems and the residual).
- n 0 `tool-off`: the Suppressor off, for comparison.
- n 1 `unmask-off_depth100`: the Suppressor on, keyed by the vocals, Unmask OFF, Depth 100 (it cuts what rings in the key).
- n 2 `unmask_floor-80_depth100`, n 3 `unmask_floor-60_depth100`: Unmask on, Depth 100, Floor -80 and -60 dB.
- n 4 `unmask_floor-80_depth50`, n 5 `unmask_floor-60_depth50`: the same at Depth 50.

At the default Depth of 0 % Unmask does nothing, so there is no file for it: it is the same as n 0.

What the files contain, in numbers (`logs/listen-numbers.txt`): level change against n 0 over the first 6 s and the last 8 s.

| file | A, other, 6 s then 8 s | D, other, 6 s then 8 s |
|---|---|---|
| 1 unmask off, depth 100 | -0.42, -3.12 dB | -0.00, -4.64 dB |
| 2 floor -80, depth 100 | -0.44, -11.78 | -0.00, -11.66 |
| 3 floor -60, depth 100 | -0.26, -4.10 | -0.00, -6.49 |
| 4 floor -80, depth 50 | -0.37, -7.40 | -0.00, -8.24 |
| 5 floor -60, depth 50 | -0.20, -2.94 | -0.00, -4.30 |

(Song A's first 6 s contain the end of a phrase, which is what is turned down there; the silent stretch itself is untouched.)
