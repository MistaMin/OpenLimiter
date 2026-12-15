# Plugin QA: VST3: OpenLimiter

| Check | Status | Detail |
|---|---|---|
| loads | PASS | VST3: OpenLimiter (OpenGrid), 3889 parameters |
| finite output | PASS | peak -3.5 dBFS |
| not silent | PASS | rms -14.9 dBFS |
| deterministic render | PASS | repeat differs by -240.0 dB |
| editor opens | PASS | 1200x913, 7.3% animates by itself |
| every parameter changes the sound | PASS |  |
| every parameter is shown in the GUI | PASS |  |
| state survives save and reopen | PASS |  |
| editor reopens | PASS | 5 close/open cycles |

| # | Parameter | Context | Audio | Visual |
|---|---|---|---|---|
| 1981 | OMB Input Gain | random state 1 | CONDITIONAL (-9.7 dB) | ok (3.941%) |
| 1982 | OMB Output Gain | random state 1 | CONDITIONAL (-9.7 dB) | ok (4.609%) |
| 1983 | OMB Zero Latency | random state 1 | CONDITIONAL (-6.3 dB) | ok (4.291%) |
| 1984 | OMB Bands | random state 1 | CONDITIONAL (-9.7 dB) | ok (5.032%) |
| 1985 | OMB Crossover Slope | random state 1 | CONDITIONAL (-9.6 dB) | ok (5.975%) |
| 1986 | OMB Crossover 1 | random state 1 | CONDITIONAL (-8.6 dB) | ok (6.406%) |
| 1987 | OMB Crossover 2 | random state 1 | CONDITIONAL (-9.2 dB) | ok (6.609%) |
| 1988 | OMB Crossover 3 | random state 1 | CONDITIONAL (-10.7 dB) | ok (6.809%) |
| 1989 | OMB Crossover 4 | random state 1 | CONDITIONAL (-10.7 dB) | ok (6.642%) |
| 1990 | OMB Crossover 5 | random state 1 | CONDITIONAL (-10.7 dB) | ok (6.791%) |
| 1991 | OMB Limiter On | random state 1 | CONDITIONAL (-10.7 dB) | ok (7.079%) |
| 1992 | OMB Limiter Threshold | random state 1 | CONDITIONAL (-10.7 dB) | ok (7.454%) |
| 1993 | OMB Limiter Ceiling | random state 1 | CONDITIONAL (-10.7 dB) | ok (7.861%) |
| 1994 | OMB Limiter Attack | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.097%) |
| 1995 | OMB Limiter Release | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.355%) |
| 1996 | OMB Limiter Stereo Link | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.468%) |
| 1997 | OMB Limiter Clean | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.814%) |
| 1998 | OMB Limiter Bass Hold | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.061%) |
| 1999 | OMB Limiter Auto Attack | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.873%) |
| 2000 | OMB Limiter Auto Release | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.975%) |
| 2001 | OMB Band 1 Gain | random state 1 | CONDITIONAL (-6.7 dB) | ok (8.858%) |
| 2002 | OMB Band 1 Solo | random state 1 | CONDITIONAL (-9.7 dB) | ok (9.015%) |
| 2003 | OMB Band 1 Mute | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.020%) |
| 2004 | OMB Band 1 Bypass | random state 1 | CONDITIONAL (-8.2 dB) | ok (8.899%) |
| 2573 | OpenClip Input Gain | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.005%) |
| 2574 | OpenClip Output Gain | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.062%) |
| 2575 | OpenClip Zero Latency | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.901%) |
| 2576 | OpenClip Bands | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.731%) |
| 2577 | OpenClip Crossover Slope | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.821%) |
| 2578 | OpenClip Crossover 1 | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.771%) |
| 2579 | OpenClip Crossover 2 | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.918%) |
| 2580 | OpenClip Crossover 3 | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.717%) |
| 2581 | OpenClip Crossover 4 | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.615%) |
| 2582 | OpenClip Crossover 5 | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.814%) |
| 2583 | OpenClip Algorithm | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.014%) |
| 2584 | OpenClip Shape | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.000%) |
| 2585 | OpenClip Character | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.083%) |
| 2586 | OpenClip Single/Multi Blend | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.153%) |
| 2587 | OpenClip Dry/Wet Mix | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.235%) |
| 2588 | OpenClip Single Drive | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.145%) |
| 2589 | OpenClip Single Ceiling | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.530%) |
| 2590 | OpenClip Output Ceiling On | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.841%) |
| 2591 | OpenClip Output Ceiling | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.039%) |
| 2592 | OpenClip Anti-Alias | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.879%) |
| 2593 | OpenClip Oversampling | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.995%) |
| 2594 | OpenClip Drawn Curve | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.082%) |
| 2595 | OpenClip Curve Point 1 | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.070%) |
| 2596 | OpenClip Curve Point 2 | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.065%) |
| 2650 | OpenClip On |  | ok (-1.5 dB) | ok (8.935%) |
| 2652 | Codec Preview Codec |  | ok (-0.2 dB) | ok (8.873%) |
| 2653 | Codec Preview Bitrate | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.042%) |
| 2654 | Codec Preview Monitor | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.874%) |
| 2655 | Codec Preview Platform | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.954%) |
| 2656 | Codec Preview Platform level | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.974%) |
| 2657 | Codec Preview Equal loudness | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.941%) |
| 2658 | Codec Preview On |  | ok (-0.8 dB) | ok (9.144%) |
| 2659 | Codec Preview Position |  | ok (-0.9 dB) | ok (9.014%) |
| 2660 | Stems Vocals Level | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.052%) |
| 2661 | Stems Vocals Solo | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.092%) |
| 2662 | Stems Vocals Mute | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.156%) |
| 2663 | Stems Drums Level | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.885%) |
| 2664 | Stems Drums Solo | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.037%) |
| 2665 | Stems Drums Mute | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.989%) |
| 2666 | Stems Bass Level | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.017%) |
| 2667 | Stems Bass Solo | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.056%) |
| 2668 | Stems Bass Mute | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.937%) |
| 2669 | Stems Other Level | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.916%) |
| 2670 | Stems Other Solo | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.946%) |
| 2671 | Stems Other Mute | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.739%) |
| 2672 | Stems VComp On | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.022%) |
| 2673 | Stems VComp Input Gain | random state 1 | CONDITIONAL (-10.7 dB) | ok (8.935%) |
| 2674 | Stems VComp Output Gain | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.036%) |
| 2675 | Stems VComp Limiter Drive | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.151%) |
| 2676 | Stems VComp Safety Limiter | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.135%) |
| 2677 | Stems VComp Ceiling Type | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.035%) |
| 2678 | Stems VComp Band Solo | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.110%) |
| 2679 | Stems VComp Channel Mode | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.218%) |
| 2680 | Stems VComp Ganged Set | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.164%) |
| 2681 | Stems VComp Auto Make-Up | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.071%) |
| 2682 | Stems VComp Look-Ahead | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.136%) |
| 2683 | Stems VComp Detector | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.007%) |
| 3883 | Stems On | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.084%) |
| 3884 | Stems Position | random state 1 | CONDITIONAL (-10.7 dB) | ok (9.120%) |
