# Plugin QA: VST3: OpenLimiter

| Check | Status | Detail |
|---|---|---|
| loads | PASS | VST3: OpenLimiter (OpenGrid), 3889 parameters |
| finite output | PASS | peak -3.5 dBFS |
| not silent | PASS | rms -14.9 dBFS |
| deterministic render | PASS | repeat differs by -240.0 dB |
| editor opens | PASS | 1200x913, 8.2% animates by itself |
| every parameter changes the sound | PASS |  |
| every parameter is shown in the GUI | PASS |  |
| state survives save and reopen | PASS |  |
| editor reopens | PASS | 5 close/open cycles |

| # | Parameter | Context | Audio | Visual |
|---|---|---|---|---|
| 0 | Gain L |  | ok (-1.9 dB) | ok (4.967%) |
| 1 | Gain R |  | ok (-1.8 dB) | ok (4.953%) |
| 2 | Threshold |  | ok (-4.2 dB) | ok (6.474%) |
| 3 | Soft Clip |  | ok (-14.8 dB) | ok (6.019%) |
| 4 | Release A | random state 1 | CONDITIONAL (-10.7 dB) | ok (6.246%) |
| 5 | Release M | random state 1 | CONDITIONAL (-10.7 dB) | ok (5.911%) |
| 6 | Auto Release | random state 1 | CONDITIONAL (-10.7 dB) | ok (6.688%) |
| 7 | Output |  | ok (-3.5 dB) | ok (7.776%) |
| 8 | Delay L |  | ok (-0.9 dB) | ok (6.915%) |
| 9 | Delay R |  | ok (-0.9 dB) | ok (7.060%) |
| 10 | Delay Fine L |  | ok (-0.4 dB) | ok (7.170%) |
| 11 | Delay Fine R |  | ok (-0.4 dB) | ok (7.467%) |
| 12 | Phase Inv L |  | ok (2.5 dB) | ok (7.667%) |
| 13 | Phase Inv R |  | ok (1.3 dB) | ok (7.828%) |
| 14 | Delay Unit | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.051%) |
| 15 | Upsample | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.210%) |
| 16 | Link | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.199%) |
| 17 | Headroom | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.503%) |
| 18 | Dither |  | ok (-38.7 dB) | ok (8.693%) |
| 19 | No Latency |  | ok (-1.7 dB) | ok (8.932%) |
| 20 | Classic Limiter On |  | ok (-1.7 dB) | ok (8.770%) |
| 21 | Classic Limiter Position | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.905%) |
| 22 | Punch & Energy Curve | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.217%) |
| 23 | Punch & Energy Threshold | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.228%) |
