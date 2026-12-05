# Plugin QA: VST3: OpenLimiter (OpenGrid)

| Check | Status | Detail |
|---|---|---|
| loads | PASS | VST3: OpenLimiter (OpenGrid), 3375 parameters |
| finite output | PASS | peak -3.5 dBFS |
| not silent | PASS | rms -14.9 dBFS |
| deterministic render | PASS | repeat differs by -240.0 dB |
| editor opens | SKIPPED | visual checks disabled |
| state survives save and reopen | PASS |  |
| editor reopens | PASS | 5 close/open cycles |

| # | Parameter | Context | Audio | Visual |
|---|---|---|---|---|
| 0 | Gain L |  | -  | -  |
| 1 | Gain R |  | -  | -  |
| 2 | Threshold |  | -  | -  |
| 3 | Soft Clip |  | -  | -  |
| 4 | Release A |  | -  | -  |
| 5 | Release M |  | -  | -  |
| 6 | Auto Release |  | -  | -  |
| 7 | Output |  | -  | -  |
| 8 | Delay L |  | -  | -  |
| 9 | Delay R |  | -  | -  |
| 10 | Delay Fine L |  | -  | -  |
| 11 | Delay Fine R |  | -  | -  |
| 12 | Phase Inv L |  | -  | -  |
| 13 | Phase Inv R |  | -  | -  |
| 14 | Delay Unit |  | -  | -  |
| 15 | Upsample |  | -  | -  |
| 16 | Link |  | -  | -  |
| 17 | Headroom |  | -  | -  |
| 18 | Dither |  | -  | -  |
| 19 | No Latency |  | -  | -  |
| 20 | Classic Limiter On |  | -  | -  |
| 21 | Classic Limiter Position |  | -  | -  |
| 22 | Punch & Energy Curve |  | -  | -  |
| 23 | Punch & Energy Threshold |  | -  | -  |
| 24 | Punch & Energy Drive |  | -  | -  |
| 25 | Punch & Energy Mix |  | -  | -  |
| 26 | Punch & Energy Oversample 4x |  | -  | -  |
| 27 | Punch & Energy Upward amount |  | -  | -  |
| 28 | Punch & Energy Upward threshold |  | -  | -  |
| 29 | Punch & Energy Transient amount |  | -  | -  |
| 30 | Punch & Energy On |  | -  | -  |
| 31 | Punch & Energy Position |  | -  | -  |
| 32 | Loudness MAX Style |  | -  | -  |
| 33 | Loudness MAX Character |  | -  | -  |
| 34 | Loudness MAX Learn Target (LUFS) |  | -  | -  |
| 35 | Loudness MAX Learn: Measured Loudness (LUFS) |  | -  | -  |
| 36 | Loudness MAX Drive |  | -  | -  |
| 37 | Loudness MAX Ceiling |  | -  | -  |
| 38 | Loudness MAX True Peak Ceiling |  | -  | -  |
| 39 | Loudness MAX Stereo Link |  | -  | -  |
| 40 | Loudness MAX Input Gains Linked |  | -  | -  |
| 41 | Loudness MAX Input Gain |  | -  | -  |
| 42 | Loudness MAX Input Gain Left |  | -  | -  |
| 43 | Loudness MAX Input Gain Right |  | -  | -  |
| 44 | Loudness MAX Output Gains Linked |  | -  | -  |
| 45 | Loudness MAX Output Gain |  | -  | -  |
| 46 | Loudness MAX Output Gain Left |  | -  | -  |
| 47 | Loudness MAX Output Gain Right |  | -  | -  |
| 48 | Loudness MAX Unity Gain |  | -  | -  |
| 49 | Loudness MAX On |  | -  | -  |
| 50 | Loudness MAX Position |  | -  | -  |
| 51 | SimplEQ EQ On |  | -  | -  |
| 52 | SimplEQ Channel Matrix |  | -  | -  |
| 53 | SimplEQ Link Channel Sets |  | -  | -  |
| 54 | SimplEQ Low Cut On |  | -  | -  |
| 55 | SimplEQ Low Cut Frequency |  | -  | -  |
| 56 | SimplEQ Band 1 On |  | -  | -  |
| 57 | SimplEQ Band 1 Type |  | -  | -  |
| 58 | SimplEQ Band 1 Frequency |  | -  | -  |
| 59 | SimplEQ Band 1 Gain |  | -  | -  |
| 60 | SimplEQ Band 1 Width |  | -  | -  |
| 61 | SimplEQ Band 1 Reject Depth |  | -  | -  |
| 62 | SimplEQ Band 2 On |  | -  | -  |
| 63 | SimplEQ Band 2 Type |  | -  | -  |
| 64 | SimplEQ Band 2 Frequency |  | -  | -  |
| 65 | SimplEQ Band 2 Gain |  | -  | -  |
| 66 | SimplEQ Band 2 Width |  | -  | -  |
| 67 | SimplEQ Band 2 Reject Depth |  | -  | -  |
| 68 | SimplEQ Band 3 On |  | -  | -  |
| 69 | SimplEQ Band 3 Type |  | -  | -  |
| 70 | SimplEQ Band 3 Frequency |  | -  | -  |
| 71 | SimplEQ Band 3 Gain |  | -  | -  |
| 72 | SimplEQ Band 3 Width |  | -  | -  |
| 73 | SimplEQ Band 3 Reject Depth |  | -  | -  |
| 74 | SimplEQ Band 4 On |  | -  | -  |
| 75 | SimplEQ Band 4 Type |  | -  | -  |
| 76 | SimplEQ Band 4 Frequency |  | -  | -  |
| 77 | SimplEQ Band 4 Gain |  | -  | -  |
| 78 | SimplEQ Band 4 Width |  | -  | -  |
| 79 | SimplEQ Band 4 Reject Depth |  | -  | -  |
| 80 | SimplEQ Band 5 On |  | -  | -  |
| 81 | SimplEQ Band 5 Type |  | -  | -  |
| 82 | SimplEQ Band 5 Frequency |  | -  | -  |
| 83 | SimplEQ Band 5 Gain |  | -  | -  |
| 84 | SimplEQ Band 5 Width |  | -  | -  |
| 85 | SimplEQ Band 5 Reject Depth |  | -  | -  |
| 86 | SimplEQ Band 6 On |  | -  | -  |
| 87 | SimplEQ Band 6 Type |  | -  | -  |
| 88 | SimplEQ Band 6 Frequency |  | -  | -  |
| 89 | SimplEQ Band 6 Gain |  | -  | -  |
| 90 | SimplEQ Band 6 Width |  | -  | -  |
| 91 | SimplEQ Band 6 Reject Depth |  | -  | -  |
| 92 | SimplEQ Band 1 On (R/S) |  | -  | -  |
| 93 | SimplEQ Band 1 Type (R/S) |  | -  | -  |
| 94 | SimplEQ Band 1 Frequency (R/S) |  | -  | -  |
| 95 | SimplEQ Band 1 Gain (R/S) |  | -  | -  |
| 96 | SimplEQ Band 1 Width (R/S) |  | -  | -  |
| 97 | SimplEQ Band 1 Reject Depth (R/S) |  | -  | -  |
| 98 | SimplEQ Band 2 On (R/S) |  | -  | -  |
| 99 | SimplEQ Band 2 Type (R/S) |  | -  | -  |
| 100 | SimplEQ Band 2 Frequency (R/S) |  | -  | -  |
| 101 | SimplEQ Band 2 Gain (R/S) |  | -  | -  |
| 102 | SimplEQ Band 2 Width (R/S) |  | -  | -  |
| 103 | SimplEQ Band 2 Reject Depth (R/S) |  | -  | -  |
| 104 | SimplEQ Band 3 On (R/S) |  | -  | -  |
| 105 | SimplEQ Band 3 Type (R/S) |  | -  | -  |
| 106 | SimplEQ Band 3 Frequency (R/S) |  | -  | -  |
| 107 | SimplEQ Band 3 Gain (R/S) |  | -  | -  |
| 108 | SimplEQ Band 3 Width (R/S) |  | -  | -  |
| 109 | SimplEQ Band 3 Reject Depth (R/S) |  | -  | -  |
| 110 | SimplEQ Band 4 On (R/S) |  | -  | -  |
| 111 | SimplEQ Band 4 Type (R/S) |  | -  | -  |
| 112 | SimplEQ Band 4 Frequency (R/S) |  | -  | -  |
| 113 | SimplEQ Band 4 Gain (R/S) |  | -  | -  |
| 114 | SimplEQ Band 4 Width (R/S) |  | -  | -  |
| 115 | SimplEQ Band 4 Reject Depth (R/S) |  | -  | -  |
| 116 | SimplEQ Band 5 On (R/S) |  | -  | -  |
| 117 | SimplEQ Band 5 Type (R/S) |  | -  | -  |
| 118 | SimplEQ Band 5 Frequency (R/S) |  | -  | -  |
| 119 | SimplEQ Band 5 Gain (R/S) |  | -  | -  |
| 120 | SimplEQ Band 5 Width (R/S) |  | -  | -  |
| 121 | SimplEQ Band 5 Reject Depth (R/S) |  | -  | -  |
| 122 | SimplEQ Band 6 On (R/S) |  | -  | -  |
| 123 | SimplEQ Band 6 Type (R/S) |  | -  | -  |
| 124 | SimplEQ Band 6 Frequency (R/S) |  | -  | -  |
| 125 | SimplEQ Band 6 Gain (R/S) |  | -  | -  |
| 126 | SimplEQ Band 6 Width (R/S) |  | -  | -  |
| 127 | SimplEQ Band 6 Reject Depth (R/S) |  | -  | -  |
| 128 | SimplEQ On |  | -  | -  |
| 129 | SimplEQ Position |  | -  | -  |
| 130 | DualSone Detector |  | -  | -  |
| 131 | DualSone Mode |  | -  | -  |
| 132 | DualSone Threshold |  | -  | -  |
| 133 | DualSone Mix |  | -  | -  |
| 134 | DualSone Output |  | -  | -  |
| 135 | DualSone Slow On |  | -  | -  |
| 136 | DualSone Slow Ratio |  | -  | -  |
| 137 | DualSone Slow Attack |  | -  | -  |
| 138 | DualSone Slow Release |  | -  | -  |
| 139 | DualSone Slow Window |  | -  | -  |
| 140 | DualSone Fast On |  | -  | -  |
| 141 | DualSone Fast Crest |  | -  | -  |
| 142 | DualSone Fast Ratio |  | -  | -  |
| 143 | DualSone Fast Attack |  | -  | -  |
| 144 | DualSone Fast Release |  | -  | -  |
| 145 | DualSone Fast Lookahead |  | -  | -  |
| 146 | DualSone Input |  | -  | -  |
| 147 | DualSone Autogain |  | -  | -  |
| 148 | DualSone Delta |  | -  | -  |
| 149 | DualSone On |  | -  | -  |
| 150 | DualSone Position |  | -  | -  |
| 151 | Clean Peak Input Gain |  | -  | -  |
| 152 | Clean Peak Threshold |  | -  | -  |
| 153 | Clean Peak Attack |  | -  | -  |
| 154 | Clean Peak Release |  | -  | -  |
| 155 | Clean Peak Knee |  | -  | -  |
| 156 | Clean Peak Lift |  | -  | -  |
| 157 | Clean Peak Output Trim |  | -  | -  |
| 158 | Clean Peak Slow Hold |  | -  | -  |
| 159 | Clean Peak Peak Guard |  | -  | -  |
| 160 | Clean Peak True Peak Hold |  | -  | -  |
| 161 | Clean Peak On |  | -  | -  |
| 162 | Clean Peak Position |  | -  | -  |
| 163 | Comp De-ess Input Gain |  | -  | -  |
| 164 | Comp De-ess Output Gain |  | -  | -  |
| 165 | Comp De-ess Limiter Drive |  | -  | -  |
| 166 | Comp De-ess Safety Limiter |  | -  | -  |
| 167 | Comp De-ess Ceiling Type |  | -  | -  |
| 168 | Comp De-ess Band Solo |  | -  | -  |
| 169 | Comp De-ess Channel Mode |  | -  | -  |
| 170 | Comp De-ess Ganged Set |  | -  | -  |
| 171 | Comp De-ess Auto Make-Up |  | -  | -  |
| 172 | Comp De-ess Look-Ahead |  | -  | -  |
| 173 | Comp De-ess Detector |  | -  | -  |
| 174 | Comp De-ess RMS Time |  | -  | -  |
| 175 | Comp De-ess Key Source |  | -  | -  |
| 176 | Comp De-ess Key Link |  | -  | -  |
| 177 | Comp De-ess Key Filter |  | -  | -  |
| 178 | Comp De-ess Parallel |  | -  | -  |
| 179 | Comp De-ess Parallel Mix |  | -  | -  |
| 180 | Comp De-ess Band 1 |  | -  | -  |
| 181 | Comp De-ess Band Width 1 (oct) |  | -  | -  |
| 182 | Comp De-ess Band Frequency 1 |  | -  | -  |
| 183 | Comp De-ess Attack 1 |  | -  | -  |
| 184 | Comp De-ess Release Hold 1 |  | -  | -  |
| 185 | Comp De-ess Release Fast 1 |  | -  | -  |
| 186 | Comp De-ess Release Average 1 |  | -  | -  |
| 187 | Comp De-ess Release Slow 1 |  | -  | -  |
| 188 | Comp De-ess Auto Release 1 |  | -  | -  |
| 189 | Comp De-ess Auto Release Time 1 |  | -  | -  |
| 190 | Comp De-ess Soft Knee 1 |  | -  | -  |
| 191 | Comp De-ess Threshold 1 |  | -  | -  |
| 192 | Comp De-ess Ratio 1 |  | -  | -  |
| 193 | Comp De-ess Make-Up 1 |  | -  | -  |
| 194 | Comp De-ess Band 2 |  | -  | -  |
| 195 | Comp De-ess Band Width 2 (oct) |  | -  | -  |
| 196 | Comp De-ess Band Frequency 2 |  | -  | -  |
| 197 | Comp De-ess Attack 2 |  | -  | -  |
| 198 | Comp De-ess Release Hold 2 |  | -  | -  |
| 199 | Comp De-ess Release Fast 2 |  | -  | -  |
| 200 | Comp De-ess Release Average 2 |  | -  | -  |
| 201 | Comp De-ess Release Slow 2 |  | -  | -  |
| 202 | Comp De-ess Auto Release 2 |  | -  | -  |
| 203 | Comp De-ess Auto Release Time 2 |  | -  | -  |
| 204 | Comp De-ess Soft Knee 2 |  | -  | -  |
| 205 | Comp De-ess Threshold 2 |  | -  | -  |
| 206 | Comp De-ess Ratio 2 |  | -  | -  |
| 207 | Comp De-ess Make-Up 2 |  | -  | -  |
| 208 | Comp De-ess On |  | -  | -  |
| 209 | Comp De-ess Position |  | -  | -  |
| 210 | Final Wall Style |  | -  | -  |
| 211 | Final Wall Drive |  | -  | -  |
| 212 | Final Wall Threshold |  | -  | -  |
| 213 | Final Wall Ceiling |  | -  | -  |
| 214 | Final Wall Auto Release |  | -  | -  |
| 215 | Final Wall Release |  | -  | -  |
| 216 | Final Wall Auto Profile |  | -  | -  |
| 217 | Final Wall Soft Clip |  | -  | -  |
| 218 | Final Wall Soft Clip Threshold |  | -  | -  |
| 219 | Final Wall Soft Clip Curve |  | -  | -  |
| 220 | Final Wall Strict True Peak |  | -  | -  |
| 221 | Final Wall On |  | -  | -  |
| 222 | Final Wall Position |  | -  | -  |
| 223 | Multiband Mode |  | -  | -  |
| 224 | Multiband Reference Level |  | -  | -  |
| 225 | Multiband Look-Ahead |  | -  | -  |
| 226 | Multiband Detector |  | -  | -  |
| 227 | Multiband Parallel Wet Gain |  | -  | -  |
| 228 | Multiband Floor Guard Threshold |  | -  | -  |
| 229 | Multiband Floor Guard Ratio |  | -  | -  |
| 230 | Multiband Split 1 (Low | Low-Mid) |  | -  | -  |
| 231 | Multiband Split 2 (Low-Mid | Mid) |  | -  | -  |
| 232 | Multiband Split 3 (Mid | High-Mid) |  | -  | -  |
| 233 | Multiband Split 4 (High-Mid | High) |  | -  | -  |
| 234 | Multiband Band Limiter |  | -  | -  |
| 235 | Multiband Band Limiter Release |  | -  | -  |
| 236 | Multiband Low Threshold |  | -  | -  |
| 237 | Multiband Low Ratio |  | -  | -  |
| 238 | Multiband Low Attack |  | -  | -  |
| 239 | Multiband Low Release |  | -  | -  |
| 240 | Multiband Low Make-Up |  | -  | -  |
| 241 | Multiband Low Lift Amount |  | -  | -  |
| 242 | Multiband Low Solo |  | -  | -  |
| 243 | Multiband Low Bypass |  | -  | -  |
| 244 | Multiband Low Limiter Ceiling |  | -  | -  |
| 245 | Multiband Low-Mid Threshold |  | -  | -  |
| 246 | Multiband Low-Mid Ratio |  | -  | -  |
| 247 | Multiband Low-Mid Attack |  | -  | -  |
| 248 | Multiband Low-Mid Release |  | -  | -  |
| 249 | Multiband Low-Mid Make-Up |  | -  | -  |
| 250 | Multiband Low-Mid Lift Amount |  | -  | -  |
| 251 | Multiband Low-Mid Solo |  | -  | -  |
| 252 | Multiband Low-Mid Bypass |  | -  | -  |
| 253 | Multiband Low-Mid Limiter Ceiling |  | -  | -  |
| 254 | Multiband Mid Threshold |  | -  | -  |
| 255 | Multiband Mid Ratio |  | -  | -  |
| 256 | Multiband Mid Attack |  | -  | -  |
| 257 | Multiband Mid Release |  | -  | -  |
| 258 | Multiband Mid Make-Up |  | -  | -  |
| 259 | Multiband Mid Lift Amount |  | -  | -  |
| 260 | Multiband Mid Solo |  | -  | -  |
| 261 | Multiband Mid Bypass |  | -  | -  |
| 262 | Multiband Mid Limiter Ceiling |  | -  | -  |
| 263 | Multiband High-Mid Threshold |  | -  | -  |
| 264 | Multiband High-Mid Ratio |  | -  | -  |
| 265 | Multiband High-Mid Attack |  | -  | -  |
| 266 | Multiband High-Mid Release |  | -  | -  |
| 267 | Multiband High-Mid Make-Up |  | -  | -  |
| 268 | Multiband High-Mid Lift Amount |  | -  | -  |
| 269 | Multiband High-Mid Solo |  | -  | -  |
| 270 | Multiband High-Mid Bypass |  | -  | -  |
| 271 | Multiband High-Mid Limiter Ceiling |  | -  | -  |
| 272 | Multiband High Threshold |  | -  | -  |
| 273 | Multiband High Ratio |  | -  | -  |
| 274 | Multiband High Attack |  | -  | -  |
| 275 | Multiband High Release |  | -  | -  |
| 276 | Multiband High Make-Up |  | -  | -  |
| 277 | Multiband High Lift Amount |  | -  | -  |
| 278 | Multiband High Solo |  | -  | -  |
| 279 | Multiband High Bypass |  | -  | -  |
| 280 | Multiband High Limiter Ceiling |  | -  | -  |
| 281 | Multiband Key Source |  | -  | -  |
| 282 | Multiband On |  | -  | -  |
| 283 | Multiband Position |  | -  | -  |
| 284 | PrecisionEQ Band 1 On |  | -  | -  |
| 285 | PrecisionEQ Band 1 Type |  | -  | -  |
| 286 | PrecisionEQ Band 1 Frequency |  | -  | -  |
| 287 | PrecisionEQ Band 1 Gain |  | -  | -  |
| 288 | PrecisionEQ Band 1 Q |  | -  | -  |
| 289 | PrecisionEQ Band 1 Slope |  | -  | -  |
| 290 | PrecisionEQ Band 1 Placement |  | -  | -  |
| 291 | PrecisionEQ Band 1 Pan |  | -  | -  |
| 292 | PrecisionEQ Band 1 Solo |  | -  | -  |
| 293 | PrecisionEQ Band 1 Phase |  | -  | -  |
| 294 | PrecisionEQ Band 1 Split |  | -  | -  |
| 295 | PrecisionEQ Band 1 Split Transient Gain |  | -  | -  |
| 296 | PrecisionEQ Band 1 Split Tail Gain |  | -  | -  |
| 297 | PrecisionEQ Band 2 On |  | -  | -  |
| 298 | PrecisionEQ Band 2 Type |  | -  | -  |
| 299 | PrecisionEQ Band 2 Frequency |  | -  | -  |
| 300 | PrecisionEQ Band 2 Gain |  | -  | -  |
| 301 | PrecisionEQ Band 2 Q |  | -  | -  |
| 302 | PrecisionEQ Band 2 Slope |  | -  | -  |
| 303 | PrecisionEQ Band 2 Placement |  | -  | -  |
| 304 | PrecisionEQ Band 2 Pan |  | -  | -  |
| 305 | PrecisionEQ Band 2 Solo |  | -  | -  |
| 306 | PrecisionEQ Band 2 Phase |  | -  | -  |
| 307 | PrecisionEQ Band 2 Split |  | -  | -  |
| 308 | PrecisionEQ Band 2 Split Transient Gain |  | -  | -  |
| 309 | PrecisionEQ Band 2 Split Tail Gain |  | -  | -  |
| 310 | PrecisionEQ Band 3 On |  | -  | -  |
| 311 | PrecisionEQ Band 3 Type |  | -  | -  |
| 312 | PrecisionEQ Band 3 Frequency |  | -  | -  |
| 313 | PrecisionEQ Band 3 Gain |  | -  | -  |
| 314 | PrecisionEQ Band 3 Q |  | -  | -  |
| 315 | PrecisionEQ Band 3 Slope |  | -  | -  |
| 316 | PrecisionEQ Band 3 Placement |  | -  | -  |
| 317 | PrecisionEQ Band 3 Pan |  | -  | -  |
| 318 | PrecisionEQ Band 3 Solo |  | -  | -  |
| 319 | PrecisionEQ Band 3 Phase |  | -  | -  |
| 320 | PrecisionEQ Band 3 Split |  | -  | -  |
| 321 | PrecisionEQ Band 3 Split Transient Gain |  | -  | -  |
| 322 | PrecisionEQ Band 3 Split Tail Gain |  | -  | -  |
| 323 | PrecisionEQ Band 4 On |  | -  | -  |
| 324 | PrecisionEQ Band 4 Type |  | -  | -  |
| 325 | PrecisionEQ Band 4 Frequency |  | -  | -  |
| 326 | PrecisionEQ Band 4 Gain |  | -  | -  |
| 327 | PrecisionEQ Band 4 Q |  | -  | -  |
| 328 | PrecisionEQ Band 4 Slope |  | -  | -  |
| 329 | PrecisionEQ Band 4 Placement |  | -  | -  |
| 330 | PrecisionEQ Band 4 Pan |  | -  | -  |
| 331 | PrecisionEQ Band 4 Solo |  | -  | -  |
| 332 | PrecisionEQ Band 4 Phase |  | -  | -  |
| 333 | PrecisionEQ Band 4 Split |  | -  | -  |
| 334 | PrecisionEQ Band 4 Split Transient Gain |  | -  | -  |
| 335 | PrecisionEQ Band 4 Split Tail Gain |  | -  | -  |
| 336 | PrecisionEQ Band 5 On |  | -  | -  |
| 337 | PrecisionEQ Band 5 Type |  | -  | -  |
| 338 | PrecisionEQ Band 5 Frequency |  | -  | -  |
| 339 | PrecisionEQ Band 5 Gain |  | -  | -  |
| 340 | PrecisionEQ Band 5 Q |  | -  | -  |
| 341 | PrecisionEQ Band 5 Slope |  | -  | -  |
| 342 | PrecisionEQ Band 5 Placement |  | -  | -  |
| 343 | PrecisionEQ Band 5 Pan |  | -  | -  |
| 344 | PrecisionEQ Band 5 Solo |  | -  | -  |
| 345 | PrecisionEQ Band 5 Phase |  | -  | -  |
| 346 | PrecisionEQ Band 5 Split |  | -  | -  |
| 347 | PrecisionEQ Band 5 Split Transient Gain |  | -  | -  |
| 348 | PrecisionEQ Band 5 Split Tail Gain |  | -  | -  |
| 349 | PrecisionEQ Band 6 On |  | -  | -  |
| 350 | PrecisionEQ Band 6 Type |  | -  | -  |
| 351 | PrecisionEQ Band 6 Frequency |  | -  | -  |
| 352 | PrecisionEQ Band 6 Gain |  | -  | -  |
| 353 | PrecisionEQ Band 6 Q |  | -  | -  |
| 354 | PrecisionEQ Band 6 Slope |  | -  | -  |
| 355 | PrecisionEQ Band 6 Placement |  | -  | -  |
| 356 | PrecisionEQ Band 6 Pan |  | -  | -  |
| 357 | PrecisionEQ Band 6 Solo |  | -  | -  |
| 358 | PrecisionEQ Band 6 Phase |  | -  | -  |
| 359 | PrecisionEQ Band 6 Split |  | -  | -  |
| 360 | PrecisionEQ Band 6 Split Transient Gain |  | -  | -  |
| 361 | PrecisionEQ Band 6 Split Tail Gain |  | -  | -  |
| 362 | PrecisionEQ Band 7 On |  | -  | -  |
| 363 | PrecisionEQ Band 7 Type |  | -  | -  |
| 364 | PrecisionEQ Band 7 Frequency |  | -  | -  |
| 365 | PrecisionEQ Band 7 Gain |  | -  | -  |
| 366 | PrecisionEQ Band 7 Q |  | -  | -  |
| 367 | PrecisionEQ Band 7 Slope |  | -  | -  |
| 368 | PrecisionEQ Band 7 Placement |  | -  | -  |
| 369 | PrecisionEQ Band 7 Pan |  | -  | -  |
| 370 | PrecisionEQ Band 7 Solo |  | -  | -  |
| 371 | PrecisionEQ Band 7 Phase |  | -  | -  |
| 372 | PrecisionEQ Band 7 Split |  | -  | -  |
| 373 | PrecisionEQ Band 7 Split Transient Gain |  | -  | -  |
| 374 | PrecisionEQ Band 7 Split Tail Gain |  | -  | -  |
| 375 | PrecisionEQ Band 8 On |  | -  | -  |
| 376 | PrecisionEQ Band 8 Type |  | -  | -  |
| 377 | PrecisionEQ Band 8 Frequency |  | -  | -  |
| 378 | PrecisionEQ Band 8 Gain |  | -  | -  |
| 379 | PrecisionEQ Band 8 Q |  | -  | -  |
| 380 | PrecisionEQ Band 8 Slope |  | -  | -  |
| 381 | PrecisionEQ Band 8 Placement |  | -  | -  |
| 382 | PrecisionEQ Band 8 Pan |  | -  | -  |
| 383 | PrecisionEQ Band 8 Solo |  | -  | -  |
| 384 | PrecisionEQ Band 8 Phase |  | -  | -  |
| 385 | PrecisionEQ Band 8 Split |  | -  | -  |
| 386 | PrecisionEQ Band 8 Split Transient Gain |  | -  | -  |
| 387 | PrecisionEQ Band 8 Split Tail Gain |  | -  | -  |
| 388 | PrecisionEQ Band 9 On |  | -  | -  |
| 389 | PrecisionEQ Band 9 Type |  | -  | -  |
| 390 | PrecisionEQ Band 9 Frequency |  | -  | -  |
| 391 | PrecisionEQ Band 9 Gain |  | -  | -  |
| 392 | PrecisionEQ Band 9 Q |  | -  | -  |
| 393 | PrecisionEQ Band 9 Slope |  | -  | -  |
| 394 | PrecisionEQ Band 9 Placement |  | -  | -  |
| 395 | PrecisionEQ Band 9 Pan |  | -  | -  |
| 396 | PrecisionEQ Band 9 Solo |  | -  | -  |
| 397 | PrecisionEQ Band 9 Phase |  | -  | -  |
| 398 | PrecisionEQ Band 9 Split |  | -  | -  |
| 399 | PrecisionEQ Band 9 Split Transient Gain |  | -  | -  |
| 400 | PrecisionEQ Band 9 Split Tail Gain |  | -  | -  |
| 401 | PrecisionEQ Band 10 On |  | -  | -  |
| 402 | PrecisionEQ Band 10 Type |  | -  | -  |
| 403 | PrecisionEQ Band 10 Frequency |  | -  | -  |
| 404 | PrecisionEQ Band 10 Gain |  | -  | -  |
| 405 | PrecisionEQ Band 10 Q |  | -  | -  |
| 406 | PrecisionEQ Band 10 Slope |  | -  | -  |
| 407 | PrecisionEQ Band 10 Placement |  | -  | -  |
| 408 | PrecisionEQ Band 10 Pan |  | -  | -  |
| 409 | PrecisionEQ Band 10 Solo |  | -  | -  |
| 410 | PrecisionEQ Band 10 Phase |  | -  | -  |
| 411 | PrecisionEQ Band 10 Split |  | -  | -  |
| 412 | PrecisionEQ Band 10 Split Transient Gain |  | -  | -  |
| 413 | PrecisionEQ Band 10 Split Tail Gain |  | -  | -  |
| 414 | PrecisionEQ Band 11 On |  | -  | -  |
| 415 | PrecisionEQ Band 11 Type |  | -  | -  |
| 416 | PrecisionEQ Band 11 Frequency |  | -  | -  |
| 417 | PrecisionEQ Band 11 Gain |  | -  | -  |
| 418 | PrecisionEQ Band 11 Q |  | -  | -  |
| 419 | PrecisionEQ Band 11 Slope |  | -  | -  |
| 420 | PrecisionEQ Band 11 Placement |  | -  | -  |
| 421 | PrecisionEQ Band 11 Pan |  | -  | -  |
| 422 | PrecisionEQ Band 11 Solo |  | -  | -  |
| 423 | PrecisionEQ Band 11 Phase |  | -  | -  |
| 424 | PrecisionEQ Band 11 Split |  | -  | -  |
| 425 | PrecisionEQ Band 11 Split Transient Gain |  | -  | -  |
| 426 | PrecisionEQ Band 11 Split Tail Gain |  | -  | -  |
| 427 | PrecisionEQ Band 12 On |  | -  | -  |
| 428 | PrecisionEQ Band 12 Type |  | -  | -  |
| 429 | PrecisionEQ Band 12 Frequency |  | -  | -  |
| 430 | PrecisionEQ Band 12 Gain |  | -  | -  |
| 431 | PrecisionEQ Band 12 Q |  | -  | -  |
| 432 | PrecisionEQ Band 12 Slope |  | -  | -  |
| 433 | PrecisionEQ Band 12 Placement |  | -  | -  |
| 434 | PrecisionEQ Band 12 Pan |  | -  | -  |
| 435 | PrecisionEQ Band 12 Solo |  | -  | -  |
| 436 | PrecisionEQ Band 12 Phase |  | -  | -  |
| 437 | PrecisionEQ Band 12 Split |  | -  | -  |
| 438 | PrecisionEQ Band 12 Split Transient Gain |  | -  | -  |
| 439 | PrecisionEQ Band 12 Split Tail Gain |  | -  | -  |
| 440 | PrecisionEQ Band 13 On |  | -  | -  |
| 441 | PrecisionEQ Band 13 Type |  | -  | -  |
| 442 | PrecisionEQ Band 13 Frequency |  | -  | -  |
| 443 | PrecisionEQ Band 13 Gain |  | -  | -  |
| 444 | PrecisionEQ Band 13 Q |  | -  | -  |
| 445 | PrecisionEQ Band 13 Slope |  | -  | -  |
| 446 | PrecisionEQ Band 13 Placement |  | -  | -  |
| 447 | PrecisionEQ Band 13 Pan |  | -  | -  |
| 448 | PrecisionEQ Band 13 Solo |  | -  | -  |
| 449 | PrecisionEQ Band 13 Phase |  | -  | -  |
| 450 | PrecisionEQ Band 13 Split |  | -  | -  |
| 451 | PrecisionEQ Band 13 Split Transient Gain |  | -  | -  |
| 452 | PrecisionEQ Band 13 Split Tail Gain |  | -  | -  |
| 453 | PrecisionEQ Band 14 On |  | -  | -  |
| 454 | PrecisionEQ Band 14 Type |  | -  | -  |
| 455 | PrecisionEQ Band 14 Frequency |  | -  | -  |
| 456 | PrecisionEQ Band 14 Gain |  | -  | -  |
| 457 | PrecisionEQ Band 14 Q |  | -  | -  |
| 458 | PrecisionEQ Band 14 Slope |  | -  | -  |
| 459 | PrecisionEQ Band 14 Placement |  | -  | -  |
| 460 | PrecisionEQ Band 14 Pan |  | -  | -  |
| 461 | PrecisionEQ Band 14 Solo |  | -  | -  |
| 462 | PrecisionEQ Band 14 Phase |  | -  | -  |
| 463 | PrecisionEQ Band 14 Split |  | -  | -  |
| 464 | PrecisionEQ Band 14 Split Transient Gain |  | -  | -  |
| 465 | PrecisionEQ Band 14 Split Tail Gain |  | -  | -  |
| 466 | PrecisionEQ Band 15 On |  | -  | -  |
| 467 | PrecisionEQ Band 15 Type |  | -  | -  |
| 468 | PrecisionEQ Band 15 Frequency |  | -  | -  |
| 469 | PrecisionEQ Band 15 Gain |  | -  | -  |
| 470 | PrecisionEQ Band 15 Q |  | -  | -  |
| 471 | PrecisionEQ Band 15 Slope |  | -  | -  |
| 472 | PrecisionEQ Band 15 Placement |  | -  | -  |
| 473 | PrecisionEQ Band 15 Pan |  | -  | -  |
| 474 | PrecisionEQ Band 15 Solo |  | -  | -  |
| 475 | PrecisionEQ Band 15 Phase |  | -  | -  |
| 476 | PrecisionEQ Band 15 Split |  | -  | -  |
| 477 | PrecisionEQ Band 15 Split Transient Gain |  | -  | -  |
| 478 | PrecisionEQ Band 15 Split Tail Gain |  | -  | -  |
| 479 | PrecisionEQ Band 16 On |  | -  | -  |
| 480 | PrecisionEQ Band 16 Type |  | -  | -  |
| 481 | PrecisionEQ Band 16 Frequency |  | -  | -  |
| 482 | PrecisionEQ Band 16 Gain |  | -  | -  |
| 483 | PrecisionEQ Band 16 Q |  | -  | -  |
| 484 | PrecisionEQ Band 16 Slope |  | -  | -  |
| 485 | PrecisionEQ Band 16 Placement |  | -  | -  |
| 486 | PrecisionEQ Band 16 Pan |  | -  | -  |
| 487 | PrecisionEQ Band 16 Solo |  | -  | -  |
| 488 | PrecisionEQ Band 16 Phase |  | -  | -  |
| 489 | PrecisionEQ Band 16 Split |  | -  | -  |
| 490 | PrecisionEQ Band 16 Split Transient Gain |  | -  | -  |
| 491 | PrecisionEQ Band 16 Split Tail Gain |  | -  | -  |
| 492 | PrecisionEQ Band 17 On |  | -  | -  |
| 493 | PrecisionEQ Band 17 Type |  | -  | -  |
| 494 | PrecisionEQ Band 17 Frequency |  | -  | -  |
| 495 | PrecisionEQ Band 17 Gain |  | -  | -  |
| 496 | PrecisionEQ Band 17 Q |  | -  | -  |
| 497 | PrecisionEQ Band 17 Slope |  | -  | -  |
| 498 | PrecisionEQ Band 17 Placement |  | -  | -  |
| 499 | PrecisionEQ Band 17 Pan |  | -  | -  |
| 500 | PrecisionEQ Band 17 Solo |  | -  | -  |
| 501 | PrecisionEQ Band 17 Phase |  | -  | -  |
| 502 | PrecisionEQ Band 17 Split |  | -  | -  |
| 503 | PrecisionEQ Band 17 Split Transient Gain |  | -  | -  |
| 504 | PrecisionEQ Band 17 Split Tail Gain |  | -  | -  |
| 505 | PrecisionEQ Band 18 On |  | -  | -  |
| 506 | PrecisionEQ Band 18 Type |  | -  | -  |
| 507 | PrecisionEQ Band 18 Frequency |  | -  | -  |
| 508 | PrecisionEQ Band 18 Gain |  | -  | -  |
| 509 | PrecisionEQ Band 18 Q |  | -  | -  |
| 510 | PrecisionEQ Band 18 Slope |  | -  | -  |
| 511 | PrecisionEQ Band 18 Placement |  | -  | -  |
| 512 | PrecisionEQ Band 18 Pan |  | -  | -  |
| 513 | PrecisionEQ Band 18 Solo |  | -  | -  |
| 514 | PrecisionEQ Band 18 Phase |  | -  | -  |
| 515 | PrecisionEQ Band 18 Split |  | -  | -  |
| 516 | PrecisionEQ Band 18 Split Transient Gain |  | -  | -  |
| 517 | PrecisionEQ Band 18 Split Tail Gain |  | -  | -  |
| 518 | PrecisionEQ Band 19 On |  | -  | -  |
| 519 | PrecisionEQ Band 19 Type |  | -  | -  |
| 520 | PrecisionEQ Band 19 Frequency |  | -  | -  |
| 521 | PrecisionEQ Band 19 Gain |  | -  | -  |
| 522 | PrecisionEQ Band 19 Q |  | -  | -  |
| 523 | PrecisionEQ Band 19 Slope |  | -  | -  |
| 524 | PrecisionEQ Band 19 Placement |  | -  | -  |
| 525 | PrecisionEQ Band 19 Pan |  | -  | -  |
| 526 | PrecisionEQ Band 19 Solo |  | -  | -  |
| 527 | PrecisionEQ Band 19 Phase |  | -  | -  |
| 528 | PrecisionEQ Band 19 Split |  | -  | -  |
| 529 | PrecisionEQ Band 19 Split Transient Gain |  | -  | -  |
| 530 | PrecisionEQ Band 19 Split Tail Gain |  | -  | -  |
| 531 | PrecisionEQ Band 20 On |  | -  | -  |
| 532 | PrecisionEQ Band 20 Type |  | -  | -  |
| 533 | PrecisionEQ Band 20 Frequency |  | -  | -  |
| 534 | PrecisionEQ Band 20 Gain |  | -  | -  |
| 535 | PrecisionEQ Band 20 Q |  | -  | -  |
| 536 | PrecisionEQ Band 20 Slope |  | -  | -  |
| 537 | PrecisionEQ Band 20 Placement |  | -  | -  |
| 538 | PrecisionEQ Band 20 Pan |  | -  | -  |
| 539 | PrecisionEQ Band 20 Solo |  | -  | -  |
| 540 | PrecisionEQ Band 20 Phase |  | -  | -  |
| 541 | PrecisionEQ Band 20 Split |  | -  | -  |
| 542 | PrecisionEQ Band 20 Split Transient Gain |  | -  | -  |
| 543 | PrecisionEQ Band 20 Split Tail Gain |  | -  | -  |
| 544 | PrecisionEQ Band 21 On |  | -  | -  |
| 545 | PrecisionEQ Band 21 Type |  | -  | -  |
| 546 | PrecisionEQ Band 21 Frequency |  | -  | -  |
| 547 | PrecisionEQ Band 21 Gain |  | -  | -  |
| 548 | PrecisionEQ Band 21 Q |  | -  | -  |
| 549 | PrecisionEQ Band 21 Slope |  | -  | -  |
| 550 | PrecisionEQ Band 21 Placement |  | -  | -  |
| 551 | PrecisionEQ Band 21 Pan |  | -  | -  |
| 552 | PrecisionEQ Band 21 Solo |  | -  | -  |
| 553 | PrecisionEQ Band 21 Phase |  | -  | -  |
| 554 | PrecisionEQ Band 21 Split |  | -  | -  |
| 555 | PrecisionEQ Band 21 Split Transient Gain |  | -  | -  |
| 556 | PrecisionEQ Band 21 Split Tail Gain |  | -  | -  |
| 557 | PrecisionEQ Band 22 On |  | -  | -  |
| 558 | PrecisionEQ Band 22 Type |  | -  | -  |
| 559 | PrecisionEQ Band 22 Frequency |  | -  | -  |
| 560 | PrecisionEQ Band 22 Gain |  | -  | -  |
| 561 | PrecisionEQ Band 22 Q |  | -  | -  |
| 562 | PrecisionEQ Band 22 Slope |  | -  | -  |
| 563 | PrecisionEQ Band 22 Placement |  | -  | -  |
| 564 | PrecisionEQ Band 22 Pan |  | -  | -  |
| 565 | PrecisionEQ Band 22 Solo |  | -  | -  |
| 566 | PrecisionEQ Band 22 Phase |  | -  | -  |
| 567 | PrecisionEQ Band 22 Split |  | -  | -  |
| 568 | PrecisionEQ Band 22 Split Transient Gain |  | -  | -  |
| 569 | PrecisionEQ Band 22 Split Tail Gain |  | -  | -  |
| 570 | PrecisionEQ Band 23 On |  | -  | -  |
| 571 | PrecisionEQ Band 23 Type |  | -  | -  |
| 572 | PrecisionEQ Band 23 Frequency |  | -  | -  |
| 573 | PrecisionEQ Band 23 Gain |  | -  | -  |
| 574 | PrecisionEQ Band 23 Q |  | -  | -  |
| 575 | PrecisionEQ Band 23 Slope |  | -  | -  |
| 576 | PrecisionEQ Band 23 Placement |  | -  | -  |
| 577 | PrecisionEQ Band 23 Pan |  | -  | -  |
| 578 | PrecisionEQ Band 23 Solo |  | -  | -  |
| 579 | PrecisionEQ Band 23 Phase |  | -  | -  |
| 580 | PrecisionEQ Band 23 Split |  | -  | -  |
| 581 | PrecisionEQ Band 23 Split Transient Gain |  | -  | -  |
| 582 | PrecisionEQ Band 23 Split Tail Gain |  | -  | -  |
| 583 | PrecisionEQ Band 24 On |  | -  | -  |
| 584 | PrecisionEQ Band 24 Type |  | -  | -  |
| 585 | PrecisionEQ Band 24 Frequency |  | -  | -  |
| 586 | PrecisionEQ Band 24 Gain |  | -  | -  |
| 587 | PrecisionEQ Band 24 Q |  | -  | -  |
| 588 | PrecisionEQ Band 24 Slope |  | -  | -  |
| 589 | PrecisionEQ Band 24 Placement |  | -  | -  |
| 590 | PrecisionEQ Band 24 Pan |  | -  | -  |
| 591 | PrecisionEQ Band 24 Solo |  | -  | -  |
| 592 | PrecisionEQ Band 24 Phase |  | -  | -  |
| 593 | PrecisionEQ Band 24 Split |  | -  | -  |
| 594 | PrecisionEQ Band 24 Split Transient Gain |  | -  | -  |
| 595 | PrecisionEQ Band 24 Split Tail Gain |  | -  | -  |
| 596 | PrecisionEQ Band 25 On |  | -  | -  |
| 597 | PrecisionEQ Band 25 Type |  | -  | -  |
| 598 | PrecisionEQ Band 25 Frequency |  | -  | -  |
| 599 | PrecisionEQ Band 25 Gain |  | -  | -  |
| 600 | PrecisionEQ Band 25 Q |  | -  | -  |
| 601 | PrecisionEQ Band 25 Slope |  | -  | -  |
| 602 | PrecisionEQ Band 25 Placement |  | -  | -  |
| 603 | PrecisionEQ Band 25 Pan |  | -  | -  |
| 604 | PrecisionEQ Band 25 Solo |  | -  | -  |
| 605 | PrecisionEQ Band 25 Phase |  | -  | -  |
| 606 | PrecisionEQ Band 25 Split |  | -  | -  |
| 607 | PrecisionEQ Band 25 Split Transient Gain |  | -  | -  |
| 608 | PrecisionEQ Band 25 Split Tail Gain |  | -  | -  |
| 609 | PrecisionEQ Band 26 On |  | -  | -  |
| 610 | PrecisionEQ Band 26 Type |  | -  | -  |
| 611 | PrecisionEQ Band 26 Frequency |  | -  | -  |
| 612 | PrecisionEQ Band 26 Gain |  | -  | -  |
| 613 | PrecisionEQ Band 26 Q |  | -  | -  |
| 614 | PrecisionEQ Band 26 Slope |  | -  | -  |
| 615 | PrecisionEQ Band 26 Placement |  | -  | -  |
| 616 | PrecisionEQ Band 26 Pan |  | -  | -  |
| 617 | PrecisionEQ Band 26 Solo |  | -  | -  |
| 618 | PrecisionEQ Band 26 Phase |  | -  | -  |
| 619 | PrecisionEQ Band 26 Split |  | -  | -  |
| 620 | PrecisionEQ Band 26 Split Transient Gain |  | -  | -  |
| 621 | PrecisionEQ Band 26 Split Tail Gain |  | -  | -  |
| 622 | PrecisionEQ Band 27 On |  | -  | -  |
| 623 | PrecisionEQ Band 27 Type |  | -  | -  |
| 624 | PrecisionEQ Band 27 Frequency |  | -  | -  |
| 625 | PrecisionEQ Band 27 Gain |  | -  | -  |
| 626 | PrecisionEQ Band 27 Q |  | -  | -  |
| 627 | PrecisionEQ Band 27 Slope |  | -  | -  |
| 628 | PrecisionEQ Band 27 Placement |  | -  | -  |
| 629 | PrecisionEQ Band 27 Pan |  | -  | -  |
| 630 | PrecisionEQ Band 27 Solo |  | -  | -  |
| 631 | PrecisionEQ Band 27 Phase |  | -  | -  |
| 632 | PrecisionEQ Band 27 Split |  | -  | -  |
| 633 | PrecisionEQ Band 27 Split Transient Gain |  | -  | -  |
| 634 | PrecisionEQ Band 27 Split Tail Gain |  | -  | -  |
| 635 | PrecisionEQ Band 28 On |  | -  | -  |
| 636 | PrecisionEQ Band 28 Type |  | -  | -  |
| 637 | PrecisionEQ Band 28 Frequency |  | -  | -  |
| 638 | PrecisionEQ Band 28 Gain |  | -  | -  |
| 639 | PrecisionEQ Band 28 Q |  | -  | -  |
| 640 | PrecisionEQ Band 28 Slope |  | -  | -  |
| 641 | PrecisionEQ Band 28 Placement |  | -  | -  |
| 642 | PrecisionEQ Band 28 Pan |  | -  | -  |
| 643 | PrecisionEQ Band 28 Solo |  | -  | -  |
| 644 | PrecisionEQ Band 28 Phase |  | -  | -  |
| 645 | PrecisionEQ Band 28 Split |  | -  | -  |
| 646 | PrecisionEQ Band 28 Split Transient Gain |  | -  | -  |
| 647 | PrecisionEQ Band 28 Split Tail Gain |  | -  | -  |
| 648 | PrecisionEQ Band 29 On |  | -  | -  |
| 649 | PrecisionEQ Band 29 Type |  | -  | -  |
| 650 | PrecisionEQ Band 29 Frequency |  | -  | -  |
| 651 | PrecisionEQ Band 29 Gain |  | -  | -  |
| 652 | PrecisionEQ Band 29 Q |  | -  | -  |
| 653 | PrecisionEQ Band 29 Slope |  | -  | -  |
| 654 | PrecisionEQ Band 29 Placement |  | -  | -  |
| 655 | PrecisionEQ Band 29 Pan |  | -  | -  |
| 656 | PrecisionEQ Band 29 Solo |  | -  | -  |
| 657 | PrecisionEQ Band 29 Phase |  | -  | -  |
| 658 | PrecisionEQ Band 29 Split |  | -  | -  |
| 659 | PrecisionEQ Band 29 Split Transient Gain |  | -  | -  |
| 660 | PrecisionEQ Band 29 Split Tail Gain |  | -  | -  |
| 661 | PrecisionEQ Band 30 On |  | -  | -  |
| 662 | PrecisionEQ Band 30 Type |  | -  | -  |
| 663 | PrecisionEQ Band 30 Frequency |  | -  | -  |
| 664 | PrecisionEQ Band 30 Gain |  | -  | -  |
| 665 | PrecisionEQ Band 30 Q |  | -  | -  |
| 666 | PrecisionEQ Band 30 Slope |  | -  | -  |
| 667 | PrecisionEQ Band 30 Placement |  | -  | -  |
| 668 | PrecisionEQ Band 30 Pan |  | -  | -  |
| 669 | PrecisionEQ Band 30 Solo |  | -  | -  |
| 670 | PrecisionEQ Band 30 Phase |  | -  | -  |
| 671 | PrecisionEQ Band 30 Split |  | -  | -  |
| 672 | PrecisionEQ Band 30 Split Transient Gain |  | -  | -  |
| 673 | PrecisionEQ Band 30 Split Tail Gain |  | -  | -  |
| 674 | PrecisionEQ Band 31 On |  | -  | -  |
| 675 | PrecisionEQ Band 31 Type |  | -  | -  |
| 676 | PrecisionEQ Band 31 Frequency |  | -  | -  |
| 677 | PrecisionEQ Band 31 Gain |  | -  | -  |
| 678 | PrecisionEQ Band 31 Q |  | -  | -  |
| 679 | PrecisionEQ Band 31 Slope |  | -  | -  |
| 680 | PrecisionEQ Band 31 Placement |  | -  | -  |
| 681 | PrecisionEQ Band 31 Pan |  | -  | -  |
| 682 | PrecisionEQ Band 31 Solo |  | -  | -  |
| 683 | PrecisionEQ Band 31 Phase |  | -  | -  |
| 684 | PrecisionEQ Band 31 Split |  | -  | -  |
| 685 | PrecisionEQ Band 31 Split Transient Gain |  | -  | -  |
| 686 | PrecisionEQ Band 31 Split Tail Gain |  | -  | -  |
| 687 | PrecisionEQ Band 32 On |  | -  | -  |
| 688 | PrecisionEQ Band 32 Type |  | -  | -  |
| 689 | PrecisionEQ Band 32 Frequency |  | -  | -  |
| 690 | PrecisionEQ Band 32 Gain |  | -  | -  |
| 691 | PrecisionEQ Band 32 Q |  | -  | -  |
| 692 | PrecisionEQ Band 32 Slope |  | -  | -  |
| 693 | PrecisionEQ Band 32 Placement |  | -  | -  |
| 694 | PrecisionEQ Band 32 Pan |  | -  | -  |
| 695 | PrecisionEQ Band 32 Solo |  | -  | -  |
| 696 | PrecisionEQ Band 32 Phase |  | -  | -  |
| 697 | PrecisionEQ Band 32 Split |  | -  | -  |
| 698 | PrecisionEQ Band 32 Split Transient Gain |  | -  | -  |
| 699 | PrecisionEQ Band 32 Split Tail Gain |  | -  | -  |
| 700 | PrecisionEQ Processing Mode |  | -  | -  |
| 701 | PrecisionEQ Linear Phase Quality |  | -  | -  |
| 702 | PrecisionEQ FIR Window |  | -  | -  |
| 703 | PrecisionEQ FIR Window Tightening |  | -  | -  |
| 704 | PrecisionEQ Mix Crossover |  | -  | -  |
| 705 | PrecisionEQ Digital+ Steps |  | -  | -  |
| 706 | PrecisionEQ 117-bit Precision |  | -  | -  |
| 707 | PrecisionEQ 2x Oversampling |  | -  | -  |
| 708 | PrecisionEQ Input Trim |  | -  | -  |
| 709 | PrecisionEQ Output Gain |  | -  | -  |
| 710 | PrecisionEQ Gain Scale |  | -  | -  |
| 711 | PrecisionEQ Stereo Width |  | -  | -  |
| 712 | PrecisionEQ Side Level |  | -  | -  |
| 713 | PrecisionEQ Balance |  | -  | -  |
| 714 | PrecisionEQ Drive |  | -  | -  |
| 715 | PrecisionEQ Polarity Invert |  | -  | -  |
| 716 | PrecisionEQ Auto Gain |  | -  | -  |
| 717 | PrecisionEQ Bypass |  | -  | -  |
| 718 | PrecisionEQ Split Source |  | -  | -  |
| 719 | PrecisionEQ Transient Separation |  | -  | -  |
| 720 | PrecisionEQ Transient Decay |  | -  | -  |
| 721 | PrecisionEQ Split Smoothing |  | -  | -  |
| 722 | PrecisionEQ Split Solo |  | -  | -  |
| 723 | PrecisionEQ On |  | -  | -  |
| 724 | PrecisionEQ Position |  | -  | -  |
| 725 | DynEQ Band 1 On |  | -  | -  |
| 726 | DynEQ Band 1 Type |  | -  | -  |
| 727 | DynEQ Band 1 Frequency |  | -  | -  |
| 728 | DynEQ Band 1 Gain |  | -  | -  |
| 729 | DynEQ Band 1 Q |  | -  | -  |
| 730 | DynEQ Band 1 Slope |  | -  | -  |
| 731 | DynEQ Band 1 Placement |  | -  | -  |
| 732 | DynEQ Band 1 Pan |  | -  | -  |
| 733 | DynEQ Band 1 Solo |  | -  | -  |
| 734 | DynEQ Band 1 Dynamic |  | -  | -  |
| 735 | DynEQ Band 1 Threshold |  | -  | -  |
| 736 | DynEQ Band 1 Range |  | -  | -  |
| 737 | DynEQ Band 1 Attack |  | -  | -  |
| 738 | DynEQ Band 1 Release |  | -  | -  |
| 739 | DynEQ Band 1 Action |  | -  | -  |
| 740 | DynEQ Band 1 Knee |  | -  | -  |
| 741 | DynEQ Band 1 Detector Source |  | -  | -  |
| 742 | DynEQ Band 1 Relative |  | -  | -  |
| 743 | DynEQ Band 1 Lookahead |  | -  | -  |
| 744 | DynEQ Band 1 Transient |  | -  | -  |
| 745 | DynEQ Band 1 Auto |  | -  | -  |
| 746 | DynEQ Band 1 Detector Link |  | -  | -  |
| 747 | DynEQ Band 1 Detector Frequency |  | -  | -  |
| 748 | DynEQ Band 1 Detector Q |  | -  | -  |
| 749 | DynEQ Band 1 Below On |  | -  | -  |
| 750 | DynEQ Band 1 Below Range |  | -  | -  |
| 751 | DynEQ Band 1 Below Ratio |  | -  | -  |
| 752 | DynEQ Band 1 Above On |  | -  | -  |
| 753 | DynEQ Band 1 Above Range |  | -  | -  |
| 754 | DynEQ Band 1 Above Ratio |  | -  | -  |
| 755 | DynEQ Band 1 Relative Free |  | -  | -  |
| 756 | DynEQ Band 1 Relative Frequency |  | -  | -  |
| 757 | DynEQ Band 1 Relative Q |  | -  | -  |
| 758 | DynEQ Band 1 Relative Source |  | -  | -  |
| 759 | DynEQ Band 2 On |  | -  | -  |
| 760 | DynEQ Band 2 Type |  | -  | -  |
| 761 | DynEQ Band 2 Frequency |  | -  | -  |
| 762 | DynEQ Band 2 Gain |  | -  | -  |
| 763 | DynEQ Band 2 Q |  | -  | -  |
| 764 | DynEQ Band 2 Slope |  | -  | -  |
| 765 | DynEQ Band 2 Placement |  | -  | -  |
| 766 | DynEQ Band 2 Pan |  | -  | -  |
| 767 | DynEQ Band 2 Solo |  | -  | -  |
| 768 | DynEQ Band 2 Dynamic |  | -  | -  |
| 769 | DynEQ Band 2 Threshold |  | -  | -  |
| 770 | DynEQ Band 2 Range |  | -  | -  |
| 771 | DynEQ Band 2 Attack |  | -  | -  |
| 772 | DynEQ Band 2 Release |  | -  | -  |
| 773 | DynEQ Band 2 Action |  | -  | -  |
| 774 | DynEQ Band 2 Knee |  | -  | -  |
| 775 | DynEQ Band 2 Detector Source |  | -  | -  |
| 776 | DynEQ Band 2 Relative |  | -  | -  |
| 777 | DynEQ Band 2 Lookahead |  | -  | -  |
| 778 | DynEQ Band 2 Transient |  | -  | -  |
| 779 | DynEQ Band 2 Auto |  | -  | -  |
| 780 | DynEQ Band 2 Detector Link |  | -  | -  |
| 781 | DynEQ Band 2 Detector Frequency |  | -  | -  |
| 782 | DynEQ Band 2 Detector Q |  | -  | -  |
| 783 | DynEQ Band 2 Below On |  | -  | -  |
| 784 | DynEQ Band 2 Below Range |  | -  | -  |
| 785 | DynEQ Band 2 Below Ratio |  | -  | -  |
| 786 | DynEQ Band 2 Above On |  | -  | -  |
| 787 | DynEQ Band 2 Above Range |  | -  | -  |
| 788 | DynEQ Band 2 Above Ratio |  | -  | -  |
| 789 | DynEQ Band 2 Relative Free |  | -  | -  |
| 790 | DynEQ Band 2 Relative Frequency |  | -  | -  |
| 791 | DynEQ Band 2 Relative Q |  | -  | -  |
| 792 | DynEQ Band 2 Relative Source |  | -  | -  |
| 793 | DynEQ Band 3 On |  | -  | -  |
| 794 | DynEQ Band 3 Type |  | -  | -  |
| 795 | DynEQ Band 3 Frequency |  | -  | -  |
| 796 | DynEQ Band 3 Gain |  | -  | -  |
| 797 | DynEQ Band 3 Q |  | -  | -  |
| 798 | DynEQ Band 3 Slope |  | -  | -  |
| 799 | DynEQ Band 3 Placement |  | -  | -  |
| 800 | DynEQ Band 3 Pan |  | -  | -  |
| 801 | DynEQ Band 3 Solo |  | -  | -  |
| 802 | DynEQ Band 3 Dynamic |  | -  | -  |
| 803 | DynEQ Band 3 Threshold |  | -  | -  |
| 804 | DynEQ Band 3 Range |  | -  | -  |
| 805 | DynEQ Band 3 Attack |  | -  | -  |
| 806 | DynEQ Band 3 Release |  | -  | -  |
| 807 | DynEQ Band 3 Action |  | -  | -  |
| 808 | DynEQ Band 3 Knee |  | -  | -  |
| 809 | DynEQ Band 3 Detector Source |  | -  | -  |
| 810 | DynEQ Band 3 Relative |  | -  | -  |
| 811 | DynEQ Band 3 Lookahead |  | -  | -  |
| 812 | DynEQ Band 3 Transient |  | -  | -  |
| 813 | DynEQ Band 3 Auto |  | -  | -  |
| 814 | DynEQ Band 3 Detector Link |  | -  | -  |
| 815 | DynEQ Band 3 Detector Frequency |  | -  | -  |
| 816 | DynEQ Band 3 Detector Q |  | -  | -  |
| 817 | DynEQ Band 3 Below On |  | -  | -  |
| 818 | DynEQ Band 3 Below Range |  | -  | -  |
| 819 | DynEQ Band 3 Below Ratio |  | -  | -  |
| 820 | DynEQ Band 3 Above On |  | -  | -  |
| 821 | DynEQ Band 3 Above Range |  | -  | -  |
| 822 | DynEQ Band 3 Above Ratio |  | -  | -  |
| 823 | DynEQ Band 3 Relative Free |  | -  | -  |
| 824 | DynEQ Band 3 Relative Frequency |  | -  | -  |
| 825 | DynEQ Band 3 Relative Q |  | -  | -  |
| 826 | DynEQ Band 3 Relative Source |  | -  | -  |
| 827 | DynEQ Band 4 On |  | -  | -  |
| 828 | DynEQ Band 4 Type |  | -  | -  |
| 829 | DynEQ Band 4 Frequency |  | -  | -  |
| 830 | DynEQ Band 4 Gain |  | -  | -  |
| 831 | DynEQ Band 4 Q |  | -  | -  |
| 832 | DynEQ Band 4 Slope |  | -  | -  |
| 833 | DynEQ Band 4 Placement |  | -  | -  |
| 834 | DynEQ Band 4 Pan |  | -  | -  |
| 835 | DynEQ Band 4 Solo |  | -  | -  |
| 836 | DynEQ Band 4 Dynamic |  | -  | -  |
| 837 | DynEQ Band 4 Threshold |  | -  | -  |
| 838 | DynEQ Band 4 Range |  | -  | -  |
| 839 | DynEQ Band 4 Attack |  | -  | -  |
| 840 | DynEQ Band 4 Release |  | -  | -  |
| 841 | DynEQ Band 4 Action |  | -  | -  |
| 842 | DynEQ Band 4 Knee |  | -  | -  |
| 843 | DynEQ Band 4 Detector Source |  | -  | -  |
| 844 | DynEQ Band 4 Relative |  | -  | -  |
| 845 | DynEQ Band 4 Lookahead |  | -  | -  |
| 846 | DynEQ Band 4 Transient |  | -  | -  |
| 847 | DynEQ Band 4 Auto |  | -  | -  |
| 848 | DynEQ Band 4 Detector Link |  | -  | -  |
| 849 | DynEQ Band 4 Detector Frequency |  | -  | -  |
| 850 | DynEQ Band 4 Detector Q |  | -  | -  |
| 851 | DynEQ Band 4 Below On |  | -  | -  |
| 852 | DynEQ Band 4 Below Range |  | -  | -  |
| 853 | DynEQ Band 4 Below Ratio |  | -  | -  |
| 854 | DynEQ Band 4 Above On |  | -  | -  |
| 855 | DynEQ Band 4 Above Range |  | -  | -  |
| 856 | DynEQ Band 4 Above Ratio |  | -  | -  |
| 857 | DynEQ Band 4 Relative Free |  | -  | -  |
| 858 | DynEQ Band 4 Relative Frequency |  | -  | -  |
| 859 | DynEQ Band 4 Relative Q |  | -  | -  |
| 860 | DynEQ Band 4 Relative Source |  | -  | -  |
| 861 | DynEQ Band 5 On |  | -  | -  |
| 862 | DynEQ Band 5 Type |  | -  | -  |
| 863 | DynEQ Band 5 Frequency |  | -  | -  |
| 864 | DynEQ Band 5 Gain |  | -  | -  |
| 865 | DynEQ Band 5 Q |  | -  | -  |
| 866 | DynEQ Band 5 Slope |  | -  | -  |
| 867 | DynEQ Band 5 Placement |  | -  | -  |
| 868 | DynEQ Band 5 Pan |  | -  | -  |
| 869 | DynEQ Band 5 Solo |  | -  | -  |
| 870 | DynEQ Band 5 Dynamic |  | -  | -  |
| 871 | DynEQ Band 5 Threshold |  | -  | -  |
| 872 | DynEQ Band 5 Range |  | -  | -  |
| 873 | DynEQ Band 5 Attack |  | -  | -  |
| 874 | DynEQ Band 5 Release |  | -  | -  |
| 875 | DynEQ Band 5 Action |  | -  | -  |
| 876 | DynEQ Band 5 Knee |  | -  | -  |
| 877 | DynEQ Band 5 Detector Source |  | -  | -  |
| 878 | DynEQ Band 5 Relative |  | -  | -  |
| 879 | DynEQ Band 5 Lookahead |  | -  | -  |
| 880 | DynEQ Band 5 Transient |  | -  | -  |
| 881 | DynEQ Band 5 Auto |  | -  | -  |
| 882 | DynEQ Band 5 Detector Link |  | -  | -  |
| 883 | DynEQ Band 5 Detector Frequency |  | -  | -  |
| 884 | DynEQ Band 5 Detector Q |  | -  | -  |
| 885 | DynEQ Band 5 Below On |  | -  | -  |
| 886 | DynEQ Band 5 Below Range |  | -  | -  |
| 887 | DynEQ Band 5 Below Ratio |  | -  | -  |
| 888 | DynEQ Band 5 Above On |  | -  | -  |
| 889 | DynEQ Band 5 Above Range |  | -  | -  |
| 890 | DynEQ Band 5 Above Ratio |  | -  | -  |
| 891 | DynEQ Band 5 Relative Free |  | -  | -  |
| 892 | DynEQ Band 5 Relative Frequency |  | -  | -  |
| 893 | DynEQ Band 5 Relative Q |  | -  | -  |
| 894 | DynEQ Band 5 Relative Source |  | -  | -  |
| 895 | DynEQ Band 6 On |  | -  | -  |
| 896 | DynEQ Band 6 Type |  | -  | -  |
| 897 | DynEQ Band 6 Frequency |  | -  | -  |
| 898 | DynEQ Band 6 Gain |  | -  | -  |
| 899 | DynEQ Band 6 Q |  | -  | -  |
| 900 | DynEQ Band 6 Slope |  | -  | -  |
| 901 | DynEQ Band 6 Placement |  | -  | -  |
| 902 | DynEQ Band 6 Pan |  | -  | -  |
| 903 | DynEQ Band 6 Solo |  | -  | -  |
| 904 | DynEQ Band 6 Dynamic |  | -  | -  |
| 905 | DynEQ Band 6 Threshold |  | -  | -  |
| 906 | DynEQ Band 6 Range |  | -  | -  |
| 907 | DynEQ Band 6 Attack |  | -  | -  |
| 908 | DynEQ Band 6 Release |  | -  | -  |
| 909 | DynEQ Band 6 Action |  | -  | -  |
| 910 | DynEQ Band 6 Knee |  | -  | -  |
| 911 | DynEQ Band 6 Detector Source |  | -  | -  |
| 912 | DynEQ Band 6 Relative |  | -  | -  |
| 913 | DynEQ Band 6 Lookahead |  | -  | -  |
| 914 | DynEQ Band 6 Transient |  | -  | -  |
| 915 | DynEQ Band 6 Auto |  | -  | -  |
| 916 | DynEQ Band 6 Detector Link |  | -  | -  |
| 917 | DynEQ Band 6 Detector Frequency |  | -  | -  |
| 918 | DynEQ Band 6 Detector Q |  | -  | -  |
| 919 | DynEQ Band 6 Below On |  | -  | -  |
| 920 | DynEQ Band 6 Below Range |  | -  | -  |
| 921 | DynEQ Band 6 Below Ratio |  | -  | -  |
| 922 | DynEQ Band 6 Above On |  | -  | -  |
| 923 | DynEQ Band 6 Above Range |  | -  | -  |
| 924 | DynEQ Band 6 Above Ratio |  | -  | -  |
| 925 | DynEQ Band 6 Relative Free |  | -  | -  |
| 926 | DynEQ Band 6 Relative Frequency |  | -  | -  |
| 927 | DynEQ Band 6 Relative Q |  | -  | -  |
| 928 | DynEQ Band 6 Relative Source |  | -  | -  |
| 929 | DynEQ Band 7 On |  | -  | -  |
| 930 | DynEQ Band 7 Type |  | -  | -  |
| 931 | DynEQ Band 7 Frequency |  | -  | -  |
| 932 | DynEQ Band 7 Gain |  | -  | -  |
| 933 | DynEQ Band 7 Q |  | -  | -  |
| 934 | DynEQ Band 7 Slope |  | -  | -  |
| 935 | DynEQ Band 7 Placement |  | -  | -  |
| 936 | DynEQ Band 7 Pan |  | -  | -  |
| 937 | DynEQ Band 7 Solo |  | -  | -  |
| 938 | DynEQ Band 7 Dynamic |  | -  | -  |
| 939 | DynEQ Band 7 Threshold |  | -  | -  |
| 940 | DynEQ Band 7 Range |  | -  | -  |
| 941 | DynEQ Band 7 Attack |  | -  | -  |
| 942 | DynEQ Band 7 Release |  | -  | -  |
| 943 | DynEQ Band 7 Action |  | -  | -  |
| 944 | DynEQ Band 7 Knee |  | -  | -  |
| 945 | DynEQ Band 7 Detector Source |  | -  | -  |
| 946 | DynEQ Band 7 Relative |  | -  | -  |
| 947 | DynEQ Band 7 Lookahead |  | -  | -  |
| 948 | DynEQ Band 7 Transient |  | -  | -  |
| 949 | DynEQ Band 7 Auto |  | -  | -  |
| 950 | DynEQ Band 7 Detector Link |  | -  | -  |
| 951 | DynEQ Band 7 Detector Frequency |  | -  | -  |
| 952 | DynEQ Band 7 Detector Q |  | -  | -  |
| 953 | DynEQ Band 7 Below On |  | -  | -  |
| 954 | DynEQ Band 7 Below Range |  | -  | -  |
| 955 | DynEQ Band 7 Below Ratio |  | -  | -  |
| 956 | DynEQ Band 7 Above On |  | -  | -  |
| 957 | DynEQ Band 7 Above Range |  | -  | -  |
| 958 | DynEQ Band 7 Above Ratio |  | -  | -  |
| 959 | DynEQ Band 7 Relative Free |  | -  | -  |
| 960 | DynEQ Band 7 Relative Frequency |  | -  | -  |
| 961 | DynEQ Band 7 Relative Q |  | -  | -  |
| 962 | DynEQ Band 7 Relative Source |  | -  | -  |
| 963 | DynEQ Band 8 On |  | -  | -  |
| 964 | DynEQ Band 8 Type |  | -  | -  |
| 965 | DynEQ Band 8 Frequency |  | -  | -  |
| 966 | DynEQ Band 8 Gain |  | -  | -  |
| 967 | DynEQ Band 8 Q |  | -  | -  |
| 968 | DynEQ Band 8 Slope |  | -  | -  |
| 969 | DynEQ Band 8 Placement |  | -  | -  |
| 970 | DynEQ Band 8 Pan |  | -  | -  |
| 971 | DynEQ Band 8 Solo |  | -  | -  |
| 972 | DynEQ Band 8 Dynamic |  | -  | -  |
| 973 | DynEQ Band 8 Threshold |  | -  | -  |
| 974 | DynEQ Band 8 Range |  | -  | -  |
| 975 | DynEQ Band 8 Attack |  | -  | -  |
| 976 | DynEQ Band 8 Release |  | -  | -  |
| 977 | DynEQ Band 8 Action |  | -  | -  |
| 978 | DynEQ Band 8 Knee |  | -  | -  |
| 979 | DynEQ Band 8 Detector Source |  | -  | -  |
| 980 | DynEQ Band 8 Relative |  | -  | -  |
| 981 | DynEQ Band 8 Lookahead |  | -  | -  |
| 982 | DynEQ Band 8 Transient |  | -  | -  |
| 983 | DynEQ Band 8 Auto |  | -  | -  |
| 984 | DynEQ Band 8 Detector Link |  | -  | -  |
| 985 | DynEQ Band 8 Detector Frequency |  | -  | -  |
| 986 | DynEQ Band 8 Detector Q |  | -  | -  |
| 987 | DynEQ Band 8 Below On |  | -  | -  |
| 988 | DynEQ Band 8 Below Range |  | -  | -  |
| 989 | DynEQ Band 8 Below Ratio |  | -  | -  |
| 990 | DynEQ Band 8 Above On |  | -  | -  |
| 991 | DynEQ Band 8 Above Range |  | -  | -  |
| 992 | DynEQ Band 8 Above Ratio |  | -  | -  |
| 993 | DynEQ Band 8 Relative Free |  | -  | -  |
| 994 | DynEQ Band 8 Relative Frequency |  | -  | -  |
| 995 | DynEQ Band 8 Relative Q |  | -  | -  |
| 996 | DynEQ Band 8 Relative Source |  | -  | -  |
| 997 | DynEQ Band 9 On |  | -  | -  |
| 998 | DynEQ Band 9 Type |  | -  | -  |
| 999 | DynEQ Band 9 Frequency |  | -  | -  |
| 1000 | DynEQ Band 9 Gain |  | -  | -  |
| 1001 | DynEQ Band 9 Q |  | -  | -  |
| 1002 | DynEQ Band 9 Slope |  | -  | -  |
| 1003 | DynEQ Band 9 Placement |  | -  | -  |
| 1004 | DynEQ Band 9 Pan |  | -  | -  |
| 1005 | DynEQ Band 9 Solo |  | -  | -  |
| 1006 | DynEQ Band 9 Dynamic |  | -  | -  |
| 1007 | DynEQ Band 9 Threshold |  | -  | -  |
| 1008 | DynEQ Band 9 Range |  | -  | -  |
| 1009 | DynEQ Band 9 Attack |  | -  | -  |
| 1010 | DynEQ Band 9 Release |  | -  | -  |
| 1011 | DynEQ Band 9 Action |  | -  | -  |
| 1012 | DynEQ Band 9 Knee |  | -  | -  |
| 1013 | DynEQ Band 9 Detector Source |  | -  | -  |
| 1014 | DynEQ Band 9 Relative |  | -  | -  |
| 1015 | DynEQ Band 9 Lookahead |  | -  | -  |
| 1016 | DynEQ Band 9 Transient |  | -  | -  |
| 1017 | DynEQ Band 9 Auto |  | -  | -  |
| 1018 | DynEQ Band 9 Detector Link |  | -  | -  |
| 1019 | DynEQ Band 9 Detector Frequency |  | -  | -  |
| 1020 | DynEQ Band 9 Detector Q |  | -  | -  |
| 1021 | DynEQ Band 9 Below On |  | -  | -  |
| 1022 | DynEQ Band 9 Below Range |  | -  | -  |
| 1023 | DynEQ Band 9 Below Ratio |  | -  | -  |
| 1024 | DynEQ Band 9 Above On |  | -  | -  |
| 1025 | DynEQ Band 9 Above Range |  | -  | -  |
| 1026 | DynEQ Band 9 Above Ratio |  | -  | -  |
| 1027 | DynEQ Band 9 Relative Free |  | -  | -  |
| 1028 | DynEQ Band 9 Relative Frequency |  | -  | -  |
| 1029 | DynEQ Band 9 Relative Q |  | -  | -  |
| 1030 | DynEQ Band 9 Relative Source |  | -  | -  |
| 1031 | DynEQ Band 10 On |  | -  | -  |
| 1032 | DynEQ Band 10 Type |  | -  | -  |
| 1033 | DynEQ Band 10 Frequency |  | -  | -  |
| 1034 | DynEQ Band 10 Gain |  | -  | -  |
| 1035 | DynEQ Band 10 Q |  | -  | -  |
| 1036 | DynEQ Band 10 Slope |  | -  | -  |
| 1037 | DynEQ Band 10 Placement |  | -  | -  |
| 1038 | DynEQ Band 10 Pan |  | -  | -  |
| 1039 | DynEQ Band 10 Solo |  | -  | -  |
| 1040 | DynEQ Band 10 Dynamic |  | -  | -  |
| 1041 | DynEQ Band 10 Threshold |  | -  | -  |
| 1042 | DynEQ Band 10 Range |  | -  | -  |
| 1043 | DynEQ Band 10 Attack |  | -  | -  |
| 1044 | DynEQ Band 10 Release |  | -  | -  |
| 1045 | DynEQ Band 10 Action |  | -  | -  |
| 1046 | DynEQ Band 10 Knee |  | -  | -  |
| 1047 | DynEQ Band 10 Detector Source |  | -  | -  |
| 1048 | DynEQ Band 10 Relative |  | -  | -  |
| 1049 | DynEQ Band 10 Lookahead |  | -  | -  |
| 1050 | DynEQ Band 10 Transient |  | -  | -  |
| 1051 | DynEQ Band 10 Auto |  | -  | -  |
| 1052 | DynEQ Band 10 Detector Link |  | -  | -  |
| 1053 | DynEQ Band 10 Detector Frequency |  | -  | -  |
| 1054 | DynEQ Band 10 Detector Q |  | -  | -  |
| 1055 | DynEQ Band 10 Below On |  | -  | -  |
| 1056 | DynEQ Band 10 Below Range |  | -  | -  |
| 1057 | DynEQ Band 10 Below Ratio |  | -  | -  |
| 1058 | DynEQ Band 10 Above On |  | -  | -  |
| 1059 | DynEQ Band 10 Above Range |  | -  | -  |
| 1060 | DynEQ Band 10 Above Ratio |  | -  | -  |
| 1061 | DynEQ Band 10 Relative Free |  | -  | -  |
| 1062 | DynEQ Band 10 Relative Frequency |  | -  | -  |
| 1063 | DynEQ Band 10 Relative Q |  | -  | -  |
| 1064 | DynEQ Band 10 Relative Source |  | -  | -  |
| 1065 | DynEQ Band 11 On |  | -  | -  |
| 1066 | DynEQ Band 11 Type |  | -  | -  |
| 1067 | DynEQ Band 11 Frequency |  | -  | -  |
| 1068 | DynEQ Band 11 Gain |  | -  | -  |
| 1069 | DynEQ Band 11 Q |  | -  | -  |
| 1070 | DynEQ Band 11 Slope |  | -  | -  |
| 1071 | DynEQ Band 11 Placement |  | -  | -  |
| 1072 | DynEQ Band 11 Pan |  | -  | -  |
| 1073 | DynEQ Band 11 Solo |  | -  | -  |
| 1074 | DynEQ Band 11 Dynamic |  | -  | -  |
| 1075 | DynEQ Band 11 Threshold |  | -  | -  |
| 1076 | DynEQ Band 11 Range |  | -  | -  |
| 1077 | DynEQ Band 11 Attack |  | -  | -  |
| 1078 | DynEQ Band 11 Release |  | -  | -  |
| 1079 | DynEQ Band 11 Action |  | -  | -  |
| 1080 | DynEQ Band 11 Knee |  | -  | -  |
| 1081 | DynEQ Band 11 Detector Source |  | -  | -  |
| 1082 | DynEQ Band 11 Relative |  | -  | -  |
| 1083 | DynEQ Band 11 Lookahead |  | -  | -  |
| 1084 | DynEQ Band 11 Transient |  | -  | -  |
| 1085 | DynEQ Band 11 Auto |  | -  | -  |
| 1086 | DynEQ Band 11 Detector Link |  | -  | -  |
| 1087 | DynEQ Band 11 Detector Frequency |  | -  | -  |
| 1088 | DynEQ Band 11 Detector Q |  | -  | -  |
| 1089 | DynEQ Band 11 Below On |  | -  | -  |
| 1090 | DynEQ Band 11 Below Range |  | -  | -  |
| 1091 | DynEQ Band 11 Below Ratio |  | -  | -  |
| 1092 | DynEQ Band 11 Above On |  | -  | -  |
| 1093 | DynEQ Band 11 Above Range |  | -  | -  |
| 1094 | DynEQ Band 11 Above Ratio |  | -  | -  |
| 1095 | DynEQ Band 11 Relative Free |  | -  | -  |
| 1096 | DynEQ Band 11 Relative Frequency |  | -  | -  |
| 1097 | DynEQ Band 11 Relative Q |  | -  | -  |
| 1098 | DynEQ Band 11 Relative Source |  | -  | -  |
| 1099 | DynEQ Band 12 On |  | -  | -  |
| 1100 | DynEQ Band 12 Type |  | -  | -  |
| 1101 | DynEQ Band 12 Frequency |  | -  | -  |
| 1102 | DynEQ Band 12 Gain |  | -  | -  |
| 1103 | DynEQ Band 12 Q |  | -  | -  |
| 1104 | DynEQ Band 12 Slope |  | -  | -  |
| 1105 | DynEQ Band 12 Placement |  | -  | -  |
| 1106 | DynEQ Band 12 Pan |  | -  | -  |
| 1107 | DynEQ Band 12 Solo |  | -  | -  |
| 1108 | DynEQ Band 12 Dynamic |  | -  | -  |
| 1109 | DynEQ Band 12 Threshold |  | -  | -  |
| 1110 | DynEQ Band 12 Range |  | -  | -  |
| 1111 | DynEQ Band 12 Attack |  | -  | -  |
| 1112 | DynEQ Band 12 Release |  | -  | -  |
| 1113 | DynEQ Band 12 Action |  | -  | -  |
| 1114 | DynEQ Band 12 Knee |  | -  | -  |
| 1115 | DynEQ Band 12 Detector Source |  | -  | -  |
| 1116 | DynEQ Band 12 Relative |  | -  | -  |
| 1117 | DynEQ Band 12 Lookahead |  | -  | -  |
| 1118 | DynEQ Band 12 Transient |  | -  | -  |
| 1119 | DynEQ Band 12 Auto |  | -  | -  |
| 1120 | DynEQ Band 12 Detector Link |  | -  | -  |
| 1121 | DynEQ Band 12 Detector Frequency |  | -  | -  |
| 1122 | DynEQ Band 12 Detector Q |  | -  | -  |
| 1123 | DynEQ Band 12 Below On |  | -  | -  |
| 1124 | DynEQ Band 12 Below Range |  | -  | -  |
| 1125 | DynEQ Band 12 Below Ratio |  | -  | -  |
| 1126 | DynEQ Band 12 Above On |  | -  | -  |
| 1127 | DynEQ Band 12 Above Range |  | -  | -  |
| 1128 | DynEQ Band 12 Above Ratio |  | -  | -  |
| 1129 | DynEQ Band 12 Relative Free |  | -  | -  |
| 1130 | DynEQ Band 12 Relative Frequency |  | -  | -  |
| 1131 | DynEQ Band 12 Relative Q |  | -  | -  |
| 1132 | DynEQ Band 12 Relative Source |  | -  | -  |
| 1133 | DynEQ Band 13 On |  | -  | -  |
| 1134 | DynEQ Band 13 Type |  | -  | -  |
| 1135 | DynEQ Band 13 Frequency |  | -  | -  |
| 1136 | DynEQ Band 13 Gain |  | -  | -  |
| 1137 | DynEQ Band 13 Q |  | -  | -  |
| 1138 | DynEQ Band 13 Slope |  | -  | -  |
| 1139 | DynEQ Band 13 Placement |  | -  | -  |
| 1140 | DynEQ Band 13 Pan |  | -  | -  |
| 1141 | DynEQ Band 13 Solo |  | -  | -  |
| 1142 | DynEQ Band 13 Dynamic |  | -  | -  |
| 1143 | DynEQ Band 13 Threshold |  | -  | -  |
| 1144 | DynEQ Band 13 Range |  | -  | -  |
| 1145 | DynEQ Band 13 Attack |  | -  | -  |
| 1146 | DynEQ Band 13 Release |  | -  | -  |
| 1147 | DynEQ Band 13 Action |  | -  | -  |
| 1148 | DynEQ Band 13 Knee |  | -  | -  |
| 1149 | DynEQ Band 13 Detector Source |  | -  | -  |
| 1150 | DynEQ Band 13 Relative |  | -  | -  |
| 1151 | DynEQ Band 13 Lookahead |  | -  | -  |
| 1152 | DynEQ Band 13 Transient |  | -  | -  |
| 1153 | DynEQ Band 13 Auto |  | -  | -  |
| 1154 | DynEQ Band 13 Detector Link |  | -  | -  |
| 1155 | DynEQ Band 13 Detector Frequency |  | -  | -  |
| 1156 | DynEQ Band 13 Detector Q |  | -  | -  |
| 1157 | DynEQ Band 13 Below On |  | -  | -  |
| 1158 | DynEQ Band 13 Below Range |  | -  | -  |
| 1159 | DynEQ Band 13 Below Ratio |  | -  | -  |
| 1160 | DynEQ Band 13 Above On |  | -  | -  |
| 1161 | DynEQ Band 13 Above Range |  | -  | -  |
| 1162 | DynEQ Band 13 Above Ratio |  | -  | -  |
| 1163 | DynEQ Band 13 Relative Free |  | -  | -  |
| 1164 | DynEQ Band 13 Relative Frequency |  | -  | -  |
| 1165 | DynEQ Band 13 Relative Q |  | -  | -  |
| 1166 | DynEQ Band 13 Relative Source |  | -  | -  |
| 1167 | DynEQ Band 14 On |  | -  | -  |
| 1168 | DynEQ Band 14 Type |  | -  | -  |
| 1169 | DynEQ Band 14 Frequency |  | -  | -  |
| 1170 | DynEQ Band 14 Gain |  | -  | -  |
| 1171 | DynEQ Band 14 Q |  | -  | -  |
| 1172 | DynEQ Band 14 Slope |  | -  | -  |
| 1173 | DynEQ Band 14 Placement |  | -  | -  |
| 1174 | DynEQ Band 14 Pan |  | -  | -  |
| 1175 | DynEQ Band 14 Solo |  | -  | -  |
| 1176 | DynEQ Band 14 Dynamic |  | -  | -  |
| 1177 | DynEQ Band 14 Threshold |  | -  | -  |
| 1178 | DynEQ Band 14 Range |  | -  | -  |
| 1179 | DynEQ Band 14 Attack |  | -  | -  |
| 1180 | DynEQ Band 14 Release |  | -  | -  |
| 1181 | DynEQ Band 14 Action |  | -  | -  |
| 1182 | DynEQ Band 14 Knee |  | -  | -  |
| 1183 | DynEQ Band 14 Detector Source |  | -  | -  |
| 1184 | DynEQ Band 14 Relative |  | -  | -  |
| 1185 | DynEQ Band 14 Lookahead |  | -  | -  |
| 1186 | DynEQ Band 14 Transient |  | -  | -  |
| 1187 | DynEQ Band 14 Auto |  | -  | -  |
| 1188 | DynEQ Band 14 Detector Link |  | -  | -  |
| 1189 | DynEQ Band 14 Detector Frequency |  | -  | -  |
| 1190 | DynEQ Band 14 Detector Q |  | -  | -  |
| 1191 | DynEQ Band 14 Below On |  | -  | -  |
| 1192 | DynEQ Band 14 Below Range |  | -  | -  |
| 1193 | DynEQ Band 14 Below Ratio |  | -  | -  |
| 1194 | DynEQ Band 14 Above On |  | -  | -  |
| 1195 | DynEQ Band 14 Above Range |  | -  | -  |
| 1196 | DynEQ Band 14 Above Ratio |  | -  | -  |
| 1197 | DynEQ Band 14 Relative Free |  | -  | -  |
| 1198 | DynEQ Band 14 Relative Frequency |  | -  | -  |
| 1199 | DynEQ Band 14 Relative Q |  | -  | -  |
| 1200 | DynEQ Band 14 Relative Source |  | -  | -  |
| 1201 | DynEQ Band 15 On |  | -  | -  |
| 1202 | DynEQ Band 15 Type |  | -  | -  |
| 1203 | DynEQ Band 15 Frequency |  | -  | -  |
| 1204 | DynEQ Band 15 Gain |  | -  | -  |
| 1205 | DynEQ Band 15 Q |  | -  | -  |
| 1206 | DynEQ Band 15 Slope |  | -  | -  |
| 1207 | DynEQ Band 15 Placement |  | -  | -  |
| 1208 | DynEQ Band 15 Pan |  | -  | -  |
| 1209 | DynEQ Band 15 Solo |  | -  | -  |
| 1210 | DynEQ Band 15 Dynamic |  | -  | -  |
| 1211 | DynEQ Band 15 Threshold |  | -  | -  |
| 1212 | DynEQ Band 15 Range |  | -  | -  |
| 1213 | DynEQ Band 15 Attack |  | -  | -  |
| 1214 | DynEQ Band 15 Release |  | -  | -  |
| 1215 | DynEQ Band 15 Action |  | -  | -  |
| 1216 | DynEQ Band 15 Knee |  | -  | -  |
| 1217 | DynEQ Band 15 Detector Source |  | -  | -  |
| 1218 | DynEQ Band 15 Relative |  | -  | -  |
| 1219 | DynEQ Band 15 Lookahead |  | -  | -  |
| 1220 | DynEQ Band 15 Transient |  | -  | -  |
| 1221 | DynEQ Band 15 Auto |  | -  | -  |
| 1222 | DynEQ Band 15 Detector Link |  | -  | -  |
| 1223 | DynEQ Band 15 Detector Frequency |  | -  | -  |
| 1224 | DynEQ Band 15 Detector Q |  | -  | -  |
| 1225 | DynEQ Band 15 Below On |  | -  | -  |
| 1226 | DynEQ Band 15 Below Range |  | -  | -  |
| 1227 | DynEQ Band 15 Below Ratio |  | -  | -  |
| 1228 | DynEQ Band 15 Above On |  | -  | -  |
| 1229 | DynEQ Band 15 Above Range |  | -  | -  |
| 1230 | DynEQ Band 15 Above Ratio |  | -  | -  |
| 1231 | DynEQ Band 15 Relative Free |  | -  | -  |
| 1232 | DynEQ Band 15 Relative Frequency |  | -  | -  |
| 1233 | DynEQ Band 15 Relative Q |  | -  | -  |
| 1234 | DynEQ Band 15 Relative Source |  | -  | -  |
| 1235 | DynEQ Band 16 On |  | -  | -  |
| 1236 | DynEQ Band 16 Type |  | -  | -  |
| 1237 | DynEQ Band 16 Frequency |  | -  | -  |
| 1238 | DynEQ Band 16 Gain |  | -  | -  |
| 1239 | DynEQ Band 16 Q |  | -  | -  |
| 1240 | DynEQ Band 16 Slope |  | -  | -  |
| 1241 | DynEQ Band 16 Placement |  | -  | -  |
| 1242 | DynEQ Band 16 Pan |  | -  | -  |
| 1243 | DynEQ Band 16 Solo |  | -  | -  |
| 1244 | DynEQ Band 16 Dynamic |  | -  | -  |
| 1245 | DynEQ Band 16 Threshold |  | -  | -  |
| 1246 | DynEQ Band 16 Range |  | -  | -  |
| 1247 | DynEQ Band 16 Attack |  | -  | -  |
| 1248 | DynEQ Band 16 Release |  | -  | -  |
| 1249 | DynEQ Band 16 Action |  | -  | -  |
| 1250 | DynEQ Band 16 Knee |  | -  | -  |
| 1251 | DynEQ Band 16 Detector Source |  | -  | -  |
| 1252 | DynEQ Band 16 Relative |  | -  | -  |
| 1253 | DynEQ Band 16 Lookahead |  | -  | -  |
| 1254 | DynEQ Band 16 Transient |  | -  | -  |
| 1255 | DynEQ Band 16 Auto |  | -  | -  |
| 1256 | DynEQ Band 16 Detector Link |  | -  | -  |
| 1257 | DynEQ Band 16 Detector Frequency |  | -  | -  |
| 1258 | DynEQ Band 16 Detector Q |  | -  | -  |
| 1259 | DynEQ Band 16 Below On |  | -  | -  |
| 1260 | DynEQ Band 16 Below Range |  | -  | -  |
| 1261 | DynEQ Band 16 Below Ratio |  | -  | -  |
| 1262 | DynEQ Band 16 Above On |  | -  | -  |
| 1263 | DynEQ Band 16 Above Range |  | -  | -  |
| 1264 | DynEQ Band 16 Above Ratio |  | -  | -  |
| 1265 | DynEQ Band 16 Relative Free |  | -  | -  |
| 1266 | DynEQ Band 16 Relative Frequency |  | -  | -  |
| 1267 | DynEQ Band 16 Relative Q |  | -  | -  |
| 1268 | DynEQ Band 16 Relative Source |  | -  | -  |
| 1269 | DynEQ Band 17 On |  | -  | -  |
| 1270 | DynEQ Band 17 Type |  | -  | -  |
| 1271 | DynEQ Band 17 Frequency |  | -  | -  |
| 1272 | DynEQ Band 17 Gain |  | -  | -  |
| 1273 | DynEQ Band 17 Q |  | -  | -  |
| 1274 | DynEQ Band 17 Slope |  | -  | -  |
| 1275 | DynEQ Band 17 Placement |  | -  | -  |
| 1276 | DynEQ Band 17 Pan |  | -  | -  |
| 1277 | DynEQ Band 17 Solo |  | -  | -  |
| 1278 | DynEQ Band 17 Dynamic |  | -  | -  |
| 1279 | DynEQ Band 17 Threshold |  | -  | -  |
| 1280 | DynEQ Band 17 Range |  | -  | -  |
| 1281 | DynEQ Band 17 Attack |  | -  | -  |
| 1282 | DynEQ Band 17 Release |  | -  | -  |
| 1283 | DynEQ Band 17 Action |  | -  | -  |
| 1284 | DynEQ Band 17 Knee |  | -  | -  |
| 1285 | DynEQ Band 17 Detector Source |  | -  | -  |
| 1286 | DynEQ Band 17 Relative |  | -  | -  |
| 1287 | DynEQ Band 17 Lookahead |  | -  | -  |
| 1288 | DynEQ Band 17 Transient |  | -  | -  |
| 1289 | DynEQ Band 17 Auto |  | -  | -  |
| 1290 | DynEQ Band 17 Detector Link |  | -  | -  |
| 1291 | DynEQ Band 17 Detector Frequency |  | -  | -  |
| 1292 | DynEQ Band 17 Detector Q |  | -  | -  |
| 1293 | DynEQ Band 17 Below On |  | -  | -  |
| 1294 | DynEQ Band 17 Below Range |  | -  | -  |
| 1295 | DynEQ Band 17 Below Ratio |  | -  | -  |
| 1296 | DynEQ Band 17 Above On |  | -  | -  |
| 1297 | DynEQ Band 17 Above Range |  | -  | -  |
| 1298 | DynEQ Band 17 Above Ratio |  | -  | -  |
| 1299 | DynEQ Band 17 Relative Free |  | -  | -  |
| 1300 | DynEQ Band 17 Relative Frequency |  | -  | -  |
| 1301 | DynEQ Band 17 Relative Q |  | -  | -  |
| 1302 | DynEQ Band 17 Relative Source |  | -  | -  |
| 1303 | DynEQ Band 18 On |  | -  | -  |
| 1304 | DynEQ Band 18 Type |  | -  | -  |
| 1305 | DynEQ Band 18 Frequency |  | -  | -  |
| 1306 | DynEQ Band 18 Gain |  | -  | -  |
| 1307 | DynEQ Band 18 Q |  | -  | -  |
| 1308 | DynEQ Band 18 Slope |  | -  | -  |
| 1309 | DynEQ Band 18 Placement |  | -  | -  |
| 1310 | DynEQ Band 18 Pan |  | -  | -  |
| 1311 | DynEQ Band 18 Solo |  | -  | -  |
| 1312 | DynEQ Band 18 Dynamic |  | -  | -  |
| 1313 | DynEQ Band 18 Threshold |  | -  | -  |
| 1314 | DynEQ Band 18 Range |  | -  | -  |
| 1315 | DynEQ Band 18 Attack |  | -  | -  |
| 1316 | DynEQ Band 18 Release |  | -  | -  |
| 1317 | DynEQ Band 18 Action |  | -  | -  |
| 1318 | DynEQ Band 18 Knee |  | -  | -  |
| 1319 | DynEQ Band 18 Detector Source |  | -  | -  |
| 1320 | DynEQ Band 18 Relative |  | -  | -  |
| 1321 | DynEQ Band 18 Lookahead |  | -  | -  |
| 1322 | DynEQ Band 18 Transient |  | -  | -  |
| 1323 | DynEQ Band 18 Auto |  | -  | -  |
| 1324 | DynEQ Band 18 Detector Link |  | -  | -  |
| 1325 | DynEQ Band 18 Detector Frequency |  | -  | -  |
| 1326 | DynEQ Band 18 Detector Q |  | -  | -  |
| 1327 | DynEQ Band 18 Below On |  | -  | -  |
| 1328 | DynEQ Band 18 Below Range |  | -  | -  |
| 1329 | DynEQ Band 18 Below Ratio |  | -  | -  |
| 1330 | DynEQ Band 18 Above On |  | -  | -  |
| 1331 | DynEQ Band 18 Above Range |  | -  | -  |
| 1332 | DynEQ Band 18 Above Ratio |  | -  | -  |
| 1333 | DynEQ Band 18 Relative Free |  | -  | -  |
| 1334 | DynEQ Band 18 Relative Frequency |  | -  | -  |
| 1335 | DynEQ Band 18 Relative Q |  | -  | -  |
| 1336 | DynEQ Band 18 Relative Source |  | -  | -  |
| 1337 | DynEQ Band 19 On |  | -  | -  |
| 1338 | DynEQ Band 19 Type |  | -  | -  |
| 1339 | DynEQ Band 19 Frequency |  | -  | -  |
| 1340 | DynEQ Band 19 Gain |  | -  | -  |
| 1341 | DynEQ Band 19 Q |  | -  | -  |
| 1342 | DynEQ Band 19 Slope |  | -  | -  |
| 1343 | DynEQ Band 19 Placement |  | -  | -  |
| 1344 | DynEQ Band 19 Pan |  | -  | -  |
| 1345 | DynEQ Band 19 Solo |  | -  | -  |
| 1346 | DynEQ Band 19 Dynamic |  | -  | -  |
| 1347 | DynEQ Band 19 Threshold |  | -  | -  |
| 1348 | DynEQ Band 19 Range |  | -  | -  |
| 1349 | DynEQ Band 19 Attack |  | -  | -  |
| 1350 | DynEQ Band 19 Release |  | -  | -  |
| 1351 | DynEQ Band 19 Action |  | -  | -  |
| 1352 | DynEQ Band 19 Knee |  | -  | -  |
| 1353 | DynEQ Band 19 Detector Source |  | -  | -  |
| 1354 | DynEQ Band 19 Relative |  | -  | -  |
| 1355 | DynEQ Band 19 Lookahead |  | -  | -  |
| 1356 | DynEQ Band 19 Transient |  | -  | -  |
| 1357 | DynEQ Band 19 Auto |  | -  | -  |
| 1358 | DynEQ Band 19 Detector Link |  | -  | -  |
| 1359 | DynEQ Band 19 Detector Frequency |  | -  | -  |
| 1360 | DynEQ Band 19 Detector Q |  | -  | -  |
| 1361 | DynEQ Band 19 Below On |  | -  | -  |
| 1362 | DynEQ Band 19 Below Range |  | -  | -  |
| 1363 | DynEQ Band 19 Below Ratio |  | -  | -  |
| 1364 | DynEQ Band 19 Above On |  | -  | -  |
| 1365 | DynEQ Band 19 Above Range |  | -  | -  |
| 1366 | DynEQ Band 19 Above Ratio |  | -  | -  |
| 1367 | DynEQ Band 19 Relative Free |  | -  | -  |
| 1368 | DynEQ Band 19 Relative Frequency |  | -  | -  |
| 1369 | DynEQ Band 19 Relative Q |  | -  | -  |
| 1370 | DynEQ Band 19 Relative Source |  | -  | -  |
| 1371 | DynEQ Band 20 On |  | -  | -  |
| 1372 | DynEQ Band 20 Type |  | -  | -  |
| 1373 | DynEQ Band 20 Frequency |  | -  | -  |
| 1374 | DynEQ Band 20 Gain |  | -  | -  |
| 1375 | DynEQ Band 20 Q |  | -  | -  |
| 1376 | DynEQ Band 20 Slope |  | -  | -  |
| 1377 | DynEQ Band 20 Placement |  | -  | -  |
| 1378 | DynEQ Band 20 Pan |  | -  | -  |
| 1379 | DynEQ Band 20 Solo |  | -  | -  |
| 1380 | DynEQ Band 20 Dynamic |  | -  | -  |
| 1381 | DynEQ Band 20 Threshold |  | -  | -  |
| 1382 | DynEQ Band 20 Range |  | -  | -  |
| 1383 | DynEQ Band 20 Attack |  | -  | -  |
| 1384 | DynEQ Band 20 Release |  | -  | -  |
| 1385 | DynEQ Band 20 Action |  | -  | -  |
| 1386 | DynEQ Band 20 Knee |  | -  | -  |
| 1387 | DynEQ Band 20 Detector Source |  | -  | -  |
| 1388 | DynEQ Band 20 Relative |  | -  | -  |
| 1389 | DynEQ Band 20 Lookahead |  | -  | -  |
| 1390 | DynEQ Band 20 Transient |  | -  | -  |
| 1391 | DynEQ Band 20 Auto |  | -  | -  |
| 1392 | DynEQ Band 20 Detector Link |  | -  | -  |
| 1393 | DynEQ Band 20 Detector Frequency |  | -  | -  |
| 1394 | DynEQ Band 20 Detector Q |  | -  | -  |
| 1395 | DynEQ Band 20 Below On |  | -  | -  |
| 1396 | DynEQ Band 20 Below Range |  | -  | -  |
| 1397 | DynEQ Band 20 Below Ratio |  | -  | -  |
| 1398 | DynEQ Band 20 Above On |  | -  | -  |
| 1399 | DynEQ Band 20 Above Range |  | -  | -  |
| 1400 | DynEQ Band 20 Above Ratio |  | -  | -  |
| 1401 | DynEQ Band 20 Relative Free |  | -  | -  |
| 1402 | DynEQ Band 20 Relative Frequency |  | -  | -  |
| 1403 | DynEQ Band 20 Relative Q |  | -  | -  |
| 1404 | DynEQ Band 20 Relative Source |  | -  | -  |
| 1405 | DynEQ Band 21 On |  | -  | -  |
| 1406 | DynEQ Band 21 Type |  | -  | -  |
| 1407 | DynEQ Band 21 Frequency |  | -  | -  |
| 1408 | DynEQ Band 21 Gain |  | -  | -  |
| 1409 | DynEQ Band 21 Q |  | -  | -  |
| 1410 | DynEQ Band 21 Slope |  | -  | -  |
| 1411 | DynEQ Band 21 Placement |  | -  | -  |
| 1412 | DynEQ Band 21 Pan |  | -  | -  |
| 1413 | DynEQ Band 21 Solo |  | -  | -  |
| 1414 | DynEQ Band 21 Dynamic |  | -  | -  |
| 1415 | DynEQ Band 21 Threshold |  | -  | -  |
| 1416 | DynEQ Band 21 Range |  | -  | -  |
| 1417 | DynEQ Band 21 Attack |  | -  | -  |
| 1418 | DynEQ Band 21 Release |  | -  | -  |
| 1419 | DynEQ Band 21 Action |  | -  | -  |
| 1420 | DynEQ Band 21 Knee |  | -  | -  |
| 1421 | DynEQ Band 21 Detector Source |  | -  | -  |
| 1422 | DynEQ Band 21 Relative |  | -  | -  |
| 1423 | DynEQ Band 21 Lookahead |  | -  | -  |
| 1424 | DynEQ Band 21 Transient |  | -  | -  |
| 1425 | DynEQ Band 21 Auto |  | -  | -  |
| 1426 | DynEQ Band 21 Detector Link |  | -  | -  |
| 1427 | DynEQ Band 21 Detector Frequency |  | -  | -  |
| 1428 | DynEQ Band 21 Detector Q |  | -  | -  |
| 1429 | DynEQ Band 21 Below On |  | -  | -  |
| 1430 | DynEQ Band 21 Below Range |  | -  | -  |
| 1431 | DynEQ Band 21 Below Ratio |  | -  | -  |
| 1432 | DynEQ Band 21 Above On |  | -  | -  |
| 1433 | DynEQ Band 21 Above Range |  | -  | -  |
| 1434 | DynEQ Band 21 Above Ratio |  | -  | -  |
| 1435 | DynEQ Band 21 Relative Free |  | -  | -  |
| 1436 | DynEQ Band 21 Relative Frequency |  | -  | -  |
| 1437 | DynEQ Band 21 Relative Q |  | -  | -  |
| 1438 | DynEQ Band 21 Relative Source |  | -  | -  |
| 1439 | DynEQ Band 22 On |  | -  | -  |
| 1440 | DynEQ Band 22 Type |  | -  | -  |
| 1441 | DynEQ Band 22 Frequency |  | -  | -  |
| 1442 | DynEQ Band 22 Gain |  | -  | -  |
| 1443 | DynEQ Band 22 Q |  | -  | -  |
| 1444 | DynEQ Band 22 Slope |  | -  | -  |
| 1445 | DynEQ Band 22 Placement |  | -  | -  |
| 1446 | DynEQ Band 22 Pan |  | -  | -  |
| 1447 | DynEQ Band 22 Solo |  | -  | -  |
| 1448 | DynEQ Band 22 Dynamic |  | -  | -  |
| 1449 | DynEQ Band 22 Threshold |  | -  | -  |
| 1450 | DynEQ Band 22 Range |  | -  | -  |
| 1451 | DynEQ Band 22 Attack |  | -  | -  |
| 1452 | DynEQ Band 22 Release |  | -  | -  |
| 1453 | DynEQ Band 22 Action |  | -  | -  |
| 1454 | DynEQ Band 22 Knee |  | -  | -  |
| 1455 | DynEQ Band 22 Detector Source |  | -  | -  |
| 1456 | DynEQ Band 22 Relative |  | -  | -  |
| 1457 | DynEQ Band 22 Lookahead |  | -  | -  |
| 1458 | DynEQ Band 22 Transient |  | -  | -  |
| 1459 | DynEQ Band 22 Auto |  | -  | -  |
| 1460 | DynEQ Band 22 Detector Link |  | -  | -  |
| 1461 | DynEQ Band 22 Detector Frequency |  | -  | -  |
| 1462 | DynEQ Band 22 Detector Q |  | -  | -  |
| 1463 | DynEQ Band 22 Below On |  | -  | -  |
| 1464 | DynEQ Band 22 Below Range |  | -  | -  |
| 1465 | DynEQ Band 22 Below Ratio |  | -  | -  |
| 1466 | DynEQ Band 22 Above On |  | -  | -  |
| 1467 | DynEQ Band 22 Above Range |  | -  | -  |
| 1468 | DynEQ Band 22 Above Ratio |  | -  | -  |
| 1469 | DynEQ Band 22 Relative Free |  | -  | -  |
| 1470 | DynEQ Band 22 Relative Frequency |  | -  | -  |
| 1471 | DynEQ Band 22 Relative Q |  | -  | -  |
| 1472 | DynEQ Band 22 Relative Source |  | -  | -  |
| 1473 | DynEQ Band 23 On |  | -  | -  |
| 1474 | DynEQ Band 23 Type |  | -  | -  |
| 1475 | DynEQ Band 23 Frequency |  | -  | -  |
| 1476 | DynEQ Band 23 Gain |  | -  | -  |
| 1477 | DynEQ Band 23 Q |  | -  | -  |
| 1478 | DynEQ Band 23 Slope |  | -  | -  |
| 1479 | DynEQ Band 23 Placement |  | -  | -  |
| 1480 | DynEQ Band 23 Pan |  | -  | -  |
| 1481 | DynEQ Band 23 Solo |  | -  | -  |
| 1482 | DynEQ Band 23 Dynamic |  | -  | -  |
| 1483 | DynEQ Band 23 Threshold |  | -  | -  |
| 1484 | DynEQ Band 23 Range |  | -  | -  |
| 1485 | DynEQ Band 23 Attack |  | -  | -  |
| 1486 | DynEQ Band 23 Release |  | -  | -  |
| 1487 | DynEQ Band 23 Action |  | -  | -  |
| 1488 | DynEQ Band 23 Knee |  | -  | -  |
| 1489 | DynEQ Band 23 Detector Source |  | -  | -  |
| 1490 | DynEQ Band 23 Relative |  | -  | -  |
| 1491 | DynEQ Band 23 Lookahead |  | -  | -  |
| 1492 | DynEQ Band 23 Transient |  | -  | -  |
| 1493 | DynEQ Band 23 Auto |  | -  | -  |
| 1494 | DynEQ Band 23 Detector Link |  | -  | -  |
| 1495 | DynEQ Band 23 Detector Frequency |  | -  | -  |
| 1496 | DynEQ Band 23 Detector Q |  | -  | -  |
| 1497 | DynEQ Band 23 Below On |  | -  | -  |
| 1498 | DynEQ Band 23 Below Range |  | -  | -  |
| 1499 | DynEQ Band 23 Below Ratio |  | -  | -  |
| 1500 | DynEQ Band 23 Above On |  | -  | -  |
| 1501 | DynEQ Band 23 Above Range |  | -  | -  |
| 1502 | DynEQ Band 23 Above Ratio |  | -  | -  |
| 1503 | DynEQ Band 23 Relative Free |  | -  | -  |
| 1504 | DynEQ Band 23 Relative Frequency |  | -  | -  |
| 1505 | DynEQ Band 23 Relative Q |  | -  | -  |
| 1506 | DynEQ Band 23 Relative Source |  | -  | -  |
| 1507 | DynEQ Band 24 On |  | -  | -  |
| 1508 | DynEQ Band 24 Type |  | -  | -  |
| 1509 | DynEQ Band 24 Frequency |  | -  | -  |
| 1510 | DynEQ Band 24 Gain |  | -  | -  |
| 1511 | DynEQ Band 24 Q |  | -  | -  |
| 1512 | DynEQ Band 24 Slope |  | -  | -  |
| 1513 | DynEQ Band 24 Placement |  | -  | -  |
| 1514 | DynEQ Band 24 Pan |  | -  | -  |
| 1515 | DynEQ Band 24 Solo |  | -  | -  |
| 1516 | DynEQ Band 24 Dynamic |  | -  | -  |
| 1517 | DynEQ Band 24 Threshold |  | -  | -  |
| 1518 | DynEQ Band 24 Range |  | -  | -  |
| 1519 | DynEQ Band 24 Attack |  | -  | -  |
| 1520 | DynEQ Band 24 Release |  | -  | -  |
| 1521 | DynEQ Band 24 Action |  | -  | -  |
| 1522 | DynEQ Band 24 Knee |  | -  | -  |
| 1523 | DynEQ Band 24 Detector Source |  | -  | -  |
| 1524 | DynEQ Band 24 Relative |  | -  | -  |
| 1525 | DynEQ Band 24 Lookahead |  | -  | -  |
| 1526 | DynEQ Band 24 Transient |  | -  | -  |
| 1527 | DynEQ Band 24 Auto |  | -  | -  |
| 1528 | DynEQ Band 24 Detector Link |  | -  | -  |
| 1529 | DynEQ Band 24 Detector Frequency |  | -  | -  |
| 1530 | DynEQ Band 24 Detector Q |  | -  | -  |
| 1531 | DynEQ Band 24 Below On |  | -  | -  |
| 1532 | DynEQ Band 24 Below Range |  | -  | -  |
| 1533 | DynEQ Band 24 Below Ratio |  | -  | -  |
| 1534 | DynEQ Band 24 Above On |  | -  | -  |
| 1535 | DynEQ Band 24 Above Range |  | -  | -  |
| 1536 | DynEQ Band 24 Above Ratio |  | -  | -  |
| 1537 | DynEQ Band 24 Relative Free |  | -  | -  |
| 1538 | DynEQ Band 24 Relative Frequency |  | -  | -  |
| 1539 | DynEQ Band 24 Relative Q |  | -  | -  |
| 1540 | DynEQ Band 24 Relative Source |  | -  | -  |
| 1541 | DynEQ Band 25 On |  | -  | -  |
| 1542 | DynEQ Band 25 Type |  | -  | -  |
| 1543 | DynEQ Band 25 Frequency |  | -  | -  |
| 1544 | DynEQ Band 25 Gain |  | -  | -  |
| 1545 | DynEQ Band 25 Q |  | -  | -  |
| 1546 | DynEQ Band 25 Slope |  | -  | -  |
| 1547 | DynEQ Band 25 Placement |  | -  | -  |
| 1548 | DynEQ Band 25 Pan |  | -  | -  |
| 1549 | DynEQ Band 25 Solo |  | -  | -  |
| 1550 | DynEQ Band 25 Dynamic |  | -  | -  |
| 1551 | DynEQ Band 25 Threshold |  | -  | -  |
| 1552 | DynEQ Band 25 Range |  | -  | -  |
| 1553 | DynEQ Band 25 Attack |  | -  | -  |
| 1554 | DynEQ Band 25 Release |  | -  | -  |
| 1555 | DynEQ Band 25 Action |  | -  | -  |
| 1556 | DynEQ Band 25 Knee |  | -  | -  |
| 1557 | DynEQ Band 25 Detector Source |  | -  | -  |
| 1558 | DynEQ Band 25 Relative |  | -  | -  |
| 1559 | DynEQ Band 25 Lookahead |  | -  | -  |
| 1560 | DynEQ Band 25 Transient |  | -  | -  |
| 1561 | DynEQ Band 25 Auto |  | -  | -  |
| 1562 | DynEQ Band 25 Detector Link |  | -  | -  |
| 1563 | DynEQ Band 25 Detector Frequency |  | -  | -  |
| 1564 | DynEQ Band 25 Detector Q |  | -  | -  |
| 1565 | DynEQ Band 25 Below On |  | -  | -  |
| 1566 | DynEQ Band 25 Below Range |  | -  | -  |
| 1567 | DynEQ Band 25 Below Ratio |  | -  | -  |
| 1568 | DynEQ Band 25 Above On |  | -  | -  |
| 1569 | DynEQ Band 25 Above Range |  | -  | -  |
| 1570 | DynEQ Band 25 Above Ratio |  | -  | -  |
| 1571 | DynEQ Band 25 Relative Free |  | -  | -  |
| 1572 | DynEQ Band 25 Relative Frequency |  | -  | -  |
| 1573 | DynEQ Band 25 Relative Q |  | -  | -  |
| 1574 | DynEQ Band 25 Relative Source |  | -  | -  |
| 1575 | DynEQ Band 26 On |  | -  | -  |
| 1576 | DynEQ Band 26 Type |  | -  | -  |
| 1577 | DynEQ Band 26 Frequency |  | -  | -  |
| 1578 | DynEQ Band 26 Gain |  | -  | -  |
| 1579 | DynEQ Band 26 Q |  | -  | -  |
| 1580 | DynEQ Band 26 Slope |  | -  | -  |
| 1581 | DynEQ Band 26 Placement |  | -  | -  |
| 1582 | DynEQ Band 26 Pan |  | -  | -  |
| 1583 | DynEQ Band 26 Solo |  | -  | -  |
| 1584 | DynEQ Band 26 Dynamic |  | -  | -  |
| 1585 | DynEQ Band 26 Threshold |  | -  | -  |
| 1586 | DynEQ Band 26 Range |  | -  | -  |
| 1587 | DynEQ Band 26 Attack |  | -  | -  |
| 1588 | DynEQ Band 26 Release |  | -  | -  |
| 1589 | DynEQ Band 26 Action |  | -  | -  |
| 1590 | DynEQ Band 26 Knee |  | -  | -  |
| 1591 | DynEQ Band 26 Detector Source |  | -  | -  |
| 1592 | DynEQ Band 26 Relative |  | -  | -  |
| 1593 | DynEQ Band 26 Lookahead |  | -  | -  |
| 1594 | DynEQ Band 26 Transient |  | -  | -  |
| 1595 | DynEQ Band 26 Auto |  | -  | -  |
| 1596 | DynEQ Band 26 Detector Link |  | -  | -  |
| 1597 | DynEQ Band 26 Detector Frequency |  | -  | -  |
| 1598 | DynEQ Band 26 Detector Q |  | -  | -  |
| 1599 | DynEQ Band 26 Below On |  | -  | -  |
| 1600 | DynEQ Band 26 Below Range |  | -  | -  |
| 1601 | DynEQ Band 26 Below Ratio |  | -  | -  |
| 1602 | DynEQ Band 26 Above On |  | -  | -  |
| 1603 | DynEQ Band 26 Above Range |  | -  | -  |
| 1604 | DynEQ Band 26 Above Ratio |  | -  | -  |
| 1605 | DynEQ Band 26 Relative Free |  | -  | -  |
| 1606 | DynEQ Band 26 Relative Frequency |  | -  | -  |
| 1607 | DynEQ Band 26 Relative Q |  | -  | -  |
| 1608 | DynEQ Band 26 Relative Source |  | -  | -  |
| 1609 | DynEQ Band 27 On |  | -  | -  |
| 1610 | DynEQ Band 27 Type |  | -  | -  |
| 1611 | DynEQ Band 27 Frequency |  | -  | -  |
| 1612 | DynEQ Band 27 Gain |  | -  | -  |
| 1613 | DynEQ Band 27 Q |  | -  | -  |
| 1614 | DynEQ Band 27 Slope |  | -  | -  |
| 1615 | DynEQ Band 27 Placement |  | -  | -  |
| 1616 | DynEQ Band 27 Pan |  | -  | -  |
| 1617 | DynEQ Band 27 Solo |  | -  | -  |
| 1618 | DynEQ Band 27 Dynamic |  | -  | -  |
| 1619 | DynEQ Band 27 Threshold |  | -  | -  |
| 1620 | DynEQ Band 27 Range |  | -  | -  |
| 1621 | DynEQ Band 27 Attack |  | -  | -  |
| 1622 | DynEQ Band 27 Release |  | -  | -  |
| 1623 | DynEQ Band 27 Action |  | -  | -  |
| 1624 | DynEQ Band 27 Knee |  | -  | -  |
| 1625 | DynEQ Band 27 Detector Source |  | -  | -  |
| 1626 | DynEQ Band 27 Relative |  | -  | -  |
| 1627 | DynEQ Band 27 Lookahead |  | -  | -  |
| 1628 | DynEQ Band 27 Transient |  | -  | -  |
| 1629 | DynEQ Band 27 Auto |  | -  | -  |
| 1630 | DynEQ Band 27 Detector Link |  | -  | -  |
| 1631 | DynEQ Band 27 Detector Frequency |  | -  | -  |
| 1632 | DynEQ Band 27 Detector Q |  | -  | -  |
| 1633 | DynEQ Band 27 Below On |  | -  | -  |
| 1634 | DynEQ Band 27 Below Range |  | -  | -  |
| 1635 | DynEQ Band 27 Below Ratio |  | -  | -  |
| 1636 | DynEQ Band 27 Above On |  | -  | -  |
| 1637 | DynEQ Band 27 Above Range |  | -  | -  |
| 1638 | DynEQ Band 27 Above Ratio |  | -  | -  |
| 1639 | DynEQ Band 27 Relative Free |  | -  | -  |
| 1640 | DynEQ Band 27 Relative Frequency |  | -  | -  |
| 1641 | DynEQ Band 27 Relative Q |  | -  | -  |
| 1642 | DynEQ Band 27 Relative Source |  | -  | -  |
| 1643 | DynEQ Band 28 On |  | -  | -  |
| 1644 | DynEQ Band 28 Type |  | -  | -  |
| 1645 | DynEQ Band 28 Frequency |  | -  | -  |
| 1646 | DynEQ Band 28 Gain |  | -  | -  |
| 1647 | DynEQ Band 28 Q |  | -  | -  |
| 1648 | DynEQ Band 28 Slope |  | -  | -  |
| 1649 | DynEQ Band 28 Placement |  | -  | -  |
| 1650 | DynEQ Band 28 Pan |  | -  | -  |
| 1651 | DynEQ Band 28 Solo |  | -  | -  |
| 1652 | DynEQ Band 28 Dynamic |  | -  | -  |
| 1653 | DynEQ Band 28 Threshold |  | -  | -  |
| 1654 | DynEQ Band 28 Range |  | -  | -  |
| 1655 | DynEQ Band 28 Attack |  | -  | -  |
| 1656 | DynEQ Band 28 Release |  | -  | -  |
| 1657 | DynEQ Band 28 Action |  | -  | -  |
| 1658 | DynEQ Band 28 Knee |  | -  | -  |
| 1659 | DynEQ Band 28 Detector Source |  | -  | -  |
| 1660 | DynEQ Band 28 Relative |  | -  | -  |
| 1661 | DynEQ Band 28 Lookahead |  | -  | -  |
| 1662 | DynEQ Band 28 Transient |  | -  | -  |
| 1663 | DynEQ Band 28 Auto |  | -  | -  |
| 1664 | DynEQ Band 28 Detector Link |  | -  | -  |
| 1665 | DynEQ Band 28 Detector Frequency |  | -  | -  |
| 1666 | DynEQ Band 28 Detector Q |  | -  | -  |
| 1667 | DynEQ Band 28 Below On |  | -  | -  |
| 1668 | DynEQ Band 28 Below Range |  | -  | -  |
| 1669 | DynEQ Band 28 Below Ratio |  | -  | -  |
| 1670 | DynEQ Band 28 Above On |  | -  | -  |
| 1671 | DynEQ Band 28 Above Range |  | -  | -  |
| 1672 | DynEQ Band 28 Above Ratio |  | -  | -  |
| 1673 | DynEQ Band 28 Relative Free |  | -  | -  |
| 1674 | DynEQ Band 28 Relative Frequency |  | -  | -  |
| 1675 | DynEQ Band 28 Relative Q |  | -  | -  |
| 1676 | DynEQ Band 28 Relative Source |  | -  | -  |
| 1677 | DynEQ Band 29 On |  | -  | -  |
| 1678 | DynEQ Band 29 Type |  | -  | -  |
| 1679 | DynEQ Band 29 Frequency |  | -  | -  |
| 1680 | DynEQ Band 29 Gain |  | -  | -  |
| 1681 | DynEQ Band 29 Q |  | -  | -  |
| 1682 | DynEQ Band 29 Slope |  | -  | -  |
| 1683 | DynEQ Band 29 Placement |  | -  | -  |
| 1684 | DynEQ Band 29 Pan |  | -  | -  |
| 1685 | DynEQ Band 29 Solo |  | -  | -  |
| 1686 | DynEQ Band 29 Dynamic |  | -  | -  |
| 1687 | DynEQ Band 29 Threshold |  | -  | -  |
| 1688 | DynEQ Band 29 Range |  | -  | -  |
| 1689 | DynEQ Band 29 Attack |  | -  | -  |
| 1690 | DynEQ Band 29 Release |  | -  | -  |
| 1691 | DynEQ Band 29 Action |  | -  | -  |
| 1692 | DynEQ Band 29 Knee |  | -  | -  |
| 1693 | DynEQ Band 29 Detector Source |  | -  | -  |
| 1694 | DynEQ Band 29 Relative |  | -  | -  |
| 1695 | DynEQ Band 29 Lookahead |  | -  | -  |
| 1696 | DynEQ Band 29 Transient |  | -  | -  |
| 1697 | DynEQ Band 29 Auto |  | -  | -  |
| 1698 | DynEQ Band 29 Detector Link |  | -  | -  |
| 1699 | DynEQ Band 29 Detector Frequency |  | -  | -  |
| 1700 | DynEQ Band 29 Detector Q |  | -  | -  |
| 1701 | DynEQ Band 29 Below On |  | -  | -  |
| 1702 | DynEQ Band 29 Below Range |  | -  | -  |
| 1703 | DynEQ Band 29 Below Ratio |  | -  | -  |
| 1704 | DynEQ Band 29 Above On |  | -  | -  |
| 1705 | DynEQ Band 29 Above Range |  | -  | -  |
| 1706 | DynEQ Band 29 Above Ratio |  | -  | -  |
| 1707 | DynEQ Band 29 Relative Free |  | -  | -  |
| 1708 | DynEQ Band 29 Relative Frequency |  | -  | -  |
| 1709 | DynEQ Band 29 Relative Q |  | -  | -  |
| 1710 | DynEQ Band 29 Relative Source |  | -  | -  |
| 1711 | DynEQ Band 30 On |  | -  | -  |
| 1712 | DynEQ Band 30 Type |  | -  | -  |
| 1713 | DynEQ Band 30 Frequency |  | -  | -  |
| 1714 | DynEQ Band 30 Gain |  | -  | -  |
| 1715 | DynEQ Band 30 Q |  | -  | -  |
| 1716 | DynEQ Band 30 Slope |  | -  | -  |
| 1717 | DynEQ Band 30 Placement |  | -  | -  |
| 1718 | DynEQ Band 30 Pan |  | -  | -  |
| 1719 | DynEQ Band 30 Solo |  | -  | -  |
| 1720 | DynEQ Band 30 Dynamic |  | -  | -  |
| 1721 | DynEQ Band 30 Threshold |  | -  | -  |
| 1722 | DynEQ Band 30 Range |  | -  | -  |
| 1723 | DynEQ Band 30 Attack |  | -  | -  |
| 1724 | DynEQ Band 30 Release |  | -  | -  |
| 1725 | DynEQ Band 30 Action |  | -  | -  |
| 1726 | DynEQ Band 30 Knee |  | -  | -  |
| 1727 | DynEQ Band 30 Detector Source |  | -  | -  |
| 1728 | DynEQ Band 30 Relative |  | -  | -  |
| 1729 | DynEQ Band 30 Lookahead |  | -  | -  |
| 1730 | DynEQ Band 30 Transient |  | -  | -  |
| 1731 | DynEQ Band 30 Auto |  | -  | -  |
| 1732 | DynEQ Band 30 Detector Link |  | -  | -  |
| 1733 | DynEQ Band 30 Detector Frequency |  | -  | -  |
| 1734 | DynEQ Band 30 Detector Q |  | -  | -  |
| 1735 | DynEQ Band 30 Below On |  | -  | -  |
| 1736 | DynEQ Band 30 Below Range |  | -  | -  |
| 1737 | DynEQ Band 30 Below Ratio |  | -  | -  |
| 1738 | DynEQ Band 30 Above On |  | -  | -  |
| 1739 | DynEQ Band 30 Above Range |  | -  | -  |
| 1740 | DynEQ Band 30 Above Ratio |  | -  | -  |
| 1741 | DynEQ Band 30 Relative Free |  | -  | -  |
| 1742 | DynEQ Band 30 Relative Frequency |  | -  | -  |
| 1743 | DynEQ Band 30 Relative Q |  | -  | -  |
| 1744 | DynEQ Band 30 Relative Source |  | -  | -  |
| 1745 | DynEQ Band 31 On |  | -  | -  |
| 1746 | DynEQ Band 31 Type |  | -  | -  |
| 1747 | DynEQ Band 31 Frequency |  | -  | -  |
| 1748 | DynEQ Band 31 Gain |  | -  | -  |
| 1749 | DynEQ Band 31 Q |  | -  | -  |
| 1750 | DynEQ Band 31 Slope |  | -  | -  |
| 1751 | DynEQ Band 31 Placement |  | -  | -  |
| 1752 | DynEQ Band 31 Pan |  | -  | -  |
| 1753 | DynEQ Band 31 Solo |  | -  | -  |
| 1754 | DynEQ Band 31 Dynamic |  | -  | -  |
| 1755 | DynEQ Band 31 Threshold |  | -  | -  |
| 1756 | DynEQ Band 31 Range |  | -  | -  |
| 1757 | DynEQ Band 31 Attack |  | -  | -  |
| 1758 | DynEQ Band 31 Release |  | -  | -  |
| 1759 | DynEQ Band 31 Action |  | -  | -  |
| 1760 | DynEQ Band 31 Knee |  | -  | -  |
| 1761 | DynEQ Band 31 Detector Source |  | -  | -  |
| 1762 | DynEQ Band 31 Relative |  | -  | -  |
| 1763 | DynEQ Band 31 Lookahead |  | -  | -  |
| 1764 | DynEQ Band 31 Transient |  | -  | -  |
| 1765 | DynEQ Band 31 Auto |  | -  | -  |
| 1766 | DynEQ Band 31 Detector Link |  | -  | -  |
| 1767 | DynEQ Band 31 Detector Frequency |  | -  | -  |
| 1768 | DynEQ Band 31 Detector Q |  | -  | -  |
| 1769 | DynEQ Band 31 Below On |  | -  | -  |
| 1770 | DynEQ Band 31 Below Range |  | -  | -  |
| 1771 | DynEQ Band 31 Below Ratio |  | -  | -  |
| 1772 | DynEQ Band 31 Above On |  | -  | -  |
| 1773 | DynEQ Band 31 Above Range |  | -  | -  |
| 1774 | DynEQ Band 31 Above Ratio |  | -  | -  |
| 1775 | DynEQ Band 31 Relative Free |  | -  | -  |
| 1776 | DynEQ Band 31 Relative Frequency |  | -  | -  |
| 1777 | DynEQ Band 31 Relative Q |  | -  | -  |
| 1778 | DynEQ Band 31 Relative Source |  | -  | -  |
| 1779 | DynEQ Band 32 On |  | -  | -  |
| 1780 | DynEQ Band 32 Type |  | -  | -  |
| 1781 | DynEQ Band 32 Frequency |  | -  | -  |
| 1782 | DynEQ Band 32 Gain |  | -  | -  |
| 1783 | DynEQ Band 32 Q |  | -  | -  |
| 1784 | DynEQ Band 32 Slope |  | -  | -  |
| 1785 | DynEQ Band 32 Placement |  | -  | -  |
| 1786 | DynEQ Band 32 Pan |  | -  | -  |
| 1787 | DynEQ Band 32 Solo |  | -  | -  |
| 1788 | DynEQ Band 32 Dynamic |  | -  | -  |
| 1789 | DynEQ Band 32 Threshold |  | -  | -  |
| 1790 | DynEQ Band 32 Range |  | -  | -  |
| 1791 | DynEQ Band 32 Attack |  | -  | -  |
| 1792 | DynEQ Band 32 Release |  | -  | -  |
| 1793 | DynEQ Band 32 Action |  | -  | -  |
| 1794 | DynEQ Band 32 Knee |  | -  | -  |
| 1795 | DynEQ Band 32 Detector Source |  | -  | -  |
| 1796 | DynEQ Band 32 Relative |  | -  | -  |
| 1797 | DynEQ Band 32 Lookahead |  | -  | -  |
| 1798 | DynEQ Band 32 Transient |  | -  | -  |
| 1799 | DynEQ Band 32 Auto |  | -  | -  |
| 1800 | DynEQ Band 32 Detector Link |  | -  | -  |
| 1801 | DynEQ Band 32 Detector Frequency |  | -  | -  |
| 1802 | DynEQ Band 32 Detector Q |  | -  | -  |
| 1803 | DynEQ Band 32 Below On |  | -  | -  |
| 1804 | DynEQ Band 32 Below Range |  | -  | -  |
| 1805 | DynEQ Band 32 Below Ratio |  | -  | -  |
| 1806 | DynEQ Band 32 Above On |  | -  | -  |
| 1807 | DynEQ Band 32 Above Range |  | -  | -  |
| 1808 | DynEQ Band 32 Above Ratio |  | -  | -  |
| 1809 | DynEQ Band 32 Relative Free |  | -  | -  |
| 1810 | DynEQ Band 32 Relative Frequency |  | -  | -  |
| 1811 | DynEQ Band 32 Relative Q |  | -  | -  |
| 1812 | DynEQ Band 32 Relative Source |  | -  | -  |
| 1813 | DynEQ Global Lookahead |  | -  | -  |
| 1814 | DynEQ Global Lookahead Time |  | -  | -  |
| 1815 | DynEQ On |  | -  | -  |
| 1816 | DynEQ Position |  | -  | -  |
| 1817 | Suppressor Depth |  | -  | -  |
| 1818 | Suppressor Sharpness |  | -  | -  |
| 1819 | Suppressor Selectivity |  | -  | -  |
| 1820 | Suppressor Attack |  | -  | -  |
| 1821 | Suppressor Release |  | -  | -  |
| 1822 | Suppressor Floor |  | -  | -  |
| 1823 | Suppressor Region Centre |  | -  | -  |
| 1824 | Suppressor Region Width (octaves) |  | -  | -  |
| 1825 | Suppressor Mix |  | -  | -  |
| 1826 | Suppressor Stereo Link |  | -  | -  |
| 1827 | Suppressor Hard Mode |  | -  | -  |
| 1828 | Suppressor Delta Listen |  | -  | -  |
| 1829 | Suppressor Mid/Side |  | -  | -  |
| 1830 | Suppressor Sidechain |  | -  | -  |
| 1831 | Suppressor Focus 1 Amount |  | -  | -  |
| 1832 | Suppressor Focus 1 Frequency |  | -  | -  |
| 1833 | Suppressor Focus 1 Q |  | -  | -  |
| 1834 | Suppressor Focus 2 Amount |  | -  | -  |
| 1835 | Suppressor Focus 2 Frequency |  | -  | -  |
| 1836 | Suppressor Focus 2 Q |  | -  | -  |
| 1837 | Suppressor Focus 3 Amount |  | -  | -  |
| 1838 | Suppressor Focus 3 Frequency |  | -  | -  |
| 1839 | Suppressor Focus 3 Q |  | -  | -  |
| 1840 | Suppressor Focus 4 Amount |  | -  | -  |
| 1841 | Suppressor Focus 4 Frequency |  | -  | -  |
| 1842 | Suppressor Focus 4 Q |  | -  | -  |
| 1843 | Suppressor On |  | -  | -  |
| 1844 | Suppressor Position |  | -  | -  |
| 1845 | Harmonic Comp Mode |  | -  | -  |
| 1846 | Harmonic Comp Threshold |  | -  | -  |
| 1847 | Harmonic Comp Ratio |  | -  | -  |
| 1848 | Harmonic Comp Attack |  | -  | -  |
| 1849 | Harmonic Comp Release |  | -  | -  |
| 1850 | Harmonic Comp Knee |  | -  | -  |
| 1851 | Harmonic Comp Makeup Gain |  | -  | -  |
| 1852 | Harmonic Comp Mix |  | -  | -  |
| 1853 | Harmonic Comp 2nd Harmonic |  | -  | -  |
| 1854 | Harmonic Comp 3rd Harmonic |  | -  | -  |
| 1855 | Harmonic Comp 4th Harmonic |  | -  | -  |
| 1856 | Harmonic Comp 5th Harmonic |  | -  | -  |
| 1857 | Harmonic Comp Sidechain Enable |  | -  | -  |
| 1858 | Harmonic Comp Sidechain Listen |  | -  | -  |
| 1859 | Harmonic Comp Sidechain HP Freq |  | -  | -  |
| 1860 | Harmonic Comp Auto Release |  | -  | -  |
| 1861 | Harmonic Comp Auto Attack |  | -  | -  |
| 1862 | Harmonic Comp Input Gain |  | -  | -  |
| 1863 | Harmonic Comp Output Gain |  | -  | -  |
| 1864 | Harmonic Comp Oversample |  | -  | -  |
| 1865 | Harmonic Comp Oversample Filter |  | -  | -  |
| 1866 | Harmonic Comp Transient Enable |  | -  | -  |
| 1867 | Harmonic Comp Transient Attack |  | -  | -  |
| 1868 | Harmonic Comp Transient Sustain |  | -  | -  |
| 1869 | Harmonic Comp Transient Speed |  | -  | -  |
| 1870 | Harmonic Comp Auto Gain |  | -  | -  |
| 1871 | Harmonic Comp Delta Monitor |  | -  | -  |
| 1872 | Harmonic Comp Key Source |  | -  | -  |
| 1873 | Harmonic Comp On |  | -  | -  |
| 1874 | Harmonic Comp Position |  | -  | -  |
| 1875 | Dynamics Restore Threshold |  | -  | -  |
| 1876 | Dynamics Restore Ratio |  | -  | -  |
| 1877 | Dynamics Restore Range |  | -  | -  |
| 1878 | Dynamics Restore Knee |  | -  | -  |
| 1879 | Dynamics Restore Attack |  | -  | -  |
| 1880 | Dynamics Restore Release |  | -  | -  |
| 1881 | Dynamics Restore Detector |  | -  | -  |
| 1882 | Dynamics Restore RMS Window |  | -  | -  |
| 1883 | Dynamics Restore Transient Crest |  | -  | -  |
| 1884 | Dynamics Restore Look-Ahead |  | -  | -  |
| 1885 | Dynamics Restore Stereo Link |  | -  | -  |
| 1886 | Dynamics Restore Key Source |  | -  | -  |
| 1887 | Dynamics Restore Key High-Pass |  | -  | -  |
| 1888 | Dynamics Restore Key Low-Pass |  | -  | -  |
| 1889 | Dynamics Restore Mix |  | -  | -  |
| 1890 | Dynamics Restore Ceiling |  | -  | -  |
| 1891 | Dynamics Restore Ceiling Level |  | -  | -  |
| 1892 | Dynamics Restore Ceiling Type |  | -  | -  |
| 1893 | Dynamics Restore Output Trim |  | -  | -  |
| 1894 | Dynamics Restore Match |  | -  | -  |
| 1895 | Dynamics Restore Match Target Crest |  | -  | -  |
| 1896 | Dynamics Restore On |  | -  | -  |
| 1897 | Dynamics Restore Position |  | -  | -  |
| 1898 | Floor Lifter Threshold |  | -  | -  |
| 1899 | Floor Lifter Ratio |  | -  | -  |
| 1900 | Floor Lifter Range |  | -  | -  |
| 1901 | Floor Lifter Knee |  | -  | -  |
| 1902 | Floor Lifter Floor |  | -  | -  |
| 1903 | Floor Lifter Attack |  | -  | -  |
| 1904 | Floor Lifter Hold |  | -  | -  |
| 1905 | Floor Lifter Release |  | -  | -  |
| 1906 | Floor Lifter Detector |  | -  | -  |
| 1907 | Floor Lifter RMS Window |  | -  | -  |
| 1908 | Floor Lifter Look-Ahead |  | -  | -  |
| 1909 | Floor Lifter Stereo Link |  | -  | -  |
| 1910 | Floor Lifter Key Source |  | -  | -  |
| 1911 | Floor Lifter Key High-Pass |  | -  | -  |
| 1912 | Floor Lifter Key Low-Pass |  | -  | -  |
| 1913 | Floor Lifter Mix |  | -  | -  |
| 1914 | Floor Lifter On |  | -  | -  |
| 1915 | Floor Lifter Position |  | -  | -  |
| 1916 | Overtone Generator Curve |  | -  | -  |
| 1917 | Overtone Generator 2nd harmonic |  | -  | -  |
| 1918 | Overtone Generator 3rd harmonic |  | -  | -  |
| 1919 | Overtone Generator 4th harmonic |  | -  | -  |
| 1920 | Overtone Generator 5th harmonic |  | -  | -  |
| 1921 | Overtone Generator Drive |  | -  | -  |
| 1922 | Overtone Generator Bias |  | -  | -  |
| 1923 | Overtone Generator Source low cut |  | -  | -  |
| 1924 | Overtone Generator Source high cut |  | -  | -  |
| 1925 | Overtone Generator Harmonics low cut |  | -  | -  |
| 1926 | Overtone Generator Harmonics high cut |  | -  | -  |
| 1927 | Overtone Generator Mix |  | -  | -  |
| 1928 | Overtone Generator Harmonics only |  | -  | -  |
| 1929 | Overtone Generator Auto gain |  | -  | -  |
| 1930 | Overtone Generator Output trim |  | -  | -  |
| 1931 | Overtone Generator Channels |  | -  | -  |
| 1932 | Overtone Generator Anti-alias |  | -  | -  |
| 1933 | Overtone Generator On |  | -  | -  |
| 1934 | Overtone Generator Position |  | -  | -  |
| 1935 | Smart Limiter Engine |  | -  | -  |
| 1936 | Smart Limiter Drive |  | -  | -  |
| 1937 | Smart Limiter Ceiling |  | -  | -  |
| 1938 | Smart Limiter Release |  | -  | -  |
| 1939 | Smart Limiter Lookahead |  | -  | -  |
| 1940 | Smart Limiter Knee |  | -  | -  |
| 1941 | Smart Limiter Channel Mode |  | -  | -  |
| 1942 | Smart Limiter Transient Link |  | -  | -  |
| 1943 | Smart Limiter Release Link |  | -  | -  |
| 1944 | Smart Limiter True Peak |  | -  | -  |
| 1945 | Smart Limiter Auto Release |  | -  | -  |
| 1946 | Smart Limiter Gain Match |  | -  | -  |
| 1947 | Smart Limiter Delta |  | -  | -  |
| 1948 | Smart Limiter Body Share |  | -  | -  |
| 1949 | Smart Limiter Clip Headroom |  | -  | -  |
| 1950 | Smart Limiter Clip Knee |  | -  | -  |
| 1951 | Smart Limiter Band Focus |  | -  | -  |
| 1952 | Smart Limiter Crossover Mode |  | -  | -  |
| 1953 | Smart Limiter Slow Mode |  | -  | -  |
| 1954 | Smart Limiter Crest Headroom |  | -  | -  |
| 1955 | Smart Limiter Slow Window |  | -  | -  |
| 1956 | Smart Limiter Bass Hold Max |  | -  | -  |
| 1957 | Smart Limiter Pause Hold |  | -  | -  |
| 1958 | Smart Limiter Join Width |  | -  | -  |
| 1959 | Smart Limiter Oversampling |  | -  | -  |
| 1960 | Smart Limiter Oversampling Offline |  | -  | -  |
| 1961 | Smart Limiter K-Weighting |  | -  | -  |
| 1962 | Smart Limiter Split 1 |  | -  | -  |
| 1963 | Smart Limiter Split 2 |  | -  | -  |
| 1964 | Smart Limiter Split 3 |  | -  | -  |
| 1965 | Smart Limiter On |  | -  | -  |
| 1966 | Smart Limiter Position |  | -  | -  |
| 1967 | Requantise Word Length |  | -  | -  |
| 1968 | Requantise Dither Amount |  | -  | -  |
| 1969 | Requantise Noise Shaping |  | -  | -  |
| 1970 | Requantise Shaping Depth |  | -  | -  |
| 1971 | Requantise Auto-Blank |  | -  | -  |
| 1972 | Requantise Noise Peak Limit (steps, 0 = off) |  | -  | -  |
| 1973 | Requantise DC Filter |  | -  | -  |
| 1974 | Requantise Silence Stays Silent |  | -  | -  |
| 1975 | Input Gain L |  | -  | -  |
| 1976 | Input Gain R |  | -  | -  |
| 1977 | Input Link |  | -  | -  |
| 1978 | Rack Modules |  | -  | -  |
| 1979 | Autogain |  | -  | -  |
| 1980 | Delta |  | -  | -  |
| 1981 | OMB Input Gain |  | -  | -  |
| 1982 | OMB Output Gain |  | -  | -  |
| 1983 | OMB Zero Latency |  | -  | -  |
| 1984 | OMB Bands |  | -  | -  |
| 1985 | OMB Crossover Slope |  | -  | -  |
| 1986 | OMB Crossover 1 |  | -  | -  |
| 1987 | OMB Crossover 2 |  | -  | -  |
| 1988 | OMB Crossover 3 |  | -  | -  |
| 1989 | OMB Crossover 4 |  | -  | -  |
| 1990 | OMB Crossover 5 |  | -  | -  |
| 1991 | OMB Limiter On |  | -  | -  |
| 1992 | OMB Limiter Threshold |  | -  | -  |
| 1993 | OMB Limiter Ceiling |  | -  | -  |
| 1994 | OMB Limiter Attack |  | -  | -  |
| 1995 | OMB Limiter Release |  | -  | -  |
| 1996 | OMB Limiter Stereo Link |  | -  | -  |
| 1997 | OMB Limiter Clean |  | -  | -  |
| 1998 | OMB Limiter Bass Hold |  | -  | -  |
| 1999 | OMB Limiter Auto Attack |  | -  | -  |
| 2000 | OMB Limiter Auto Release |  | -  | -  |
| 2001 | OMB Band 1 Gain |  | -  | -  |
| 2002 | OMB Band 1 Solo |  | -  | -  |
| 2003 | OMB Band 1 Mute |  | -  | -  |
| 2004 | OMB Band 1 Bypass |  | -  | -  |
| 2005 | OMB B1 Gate On |  | -  | -  |
| 2006 | OMB B1 Gate Mode |  | -  | -  |
| 2007 | OMB B1 Gate Threshold |  | -  | -  |
| 2008 | OMB B1 Gate Ratio |  | -  | -  |
| 2009 | OMB B1 Gate Range |  | -  | -  |
| 2010 | OMB B1 Gate Knee |  | -  | -  |
| 2011 | OMB B1 Gate Hysteresis |  | -  | -  |
| 2012 | OMB B1 Gate Attack |  | -  | -  |
| 2013 | OMB B1 Gate Hold |  | -  | -  |
| 2014 | OMB B1 Gate Release |  | -  | -  |
| 2015 | OMB B1 Gate Detector |  | -  | -  |
| 2016 | OMB B1 Gate RMS Window |  | -  | -  |
| 2017 | OMB B1 Gate Look-Ahead |  | -  | -  |
| 2018 | OMB B1 Gate Stereo Link |  | -  | -  |
| 2019 | OMB B1 Gate Key Source |  | -  | -  |
| 2020 | OMB B1 Gate Key High-Pass |  | -  | -  |
| 2021 | OMB B1 Gate Key Low-Pass |  | -  | -  |
| 2022 | OMB B1 Gate Auto Attack |  | -  | -  |
| 2023 | OMB B1 Gate Auto Release |  | -  | -  |
| 2024 | OMB B1 Gate Key Boost Freq |  | -  | -  |
| 2025 | OMB B1 Gate Key Boost |  | -  | -  |
| 2026 | OMB B1 Gate Key Boost Q |  | -  | -  |
| 2027 | OMB B1 Comp On |  | -  | -  |
| 2028 | OMB B1 Comp Threshold |  | -  | -  |
| 2029 | OMB B1 Comp Ratio |  | -  | -  |
| 2030 | OMB B1 Comp Knee |  | -  | -  |
| 2031 | OMB B1 Comp Attack |  | -  | -  |
| 2032 | OMB B1 Comp Release |  | -  | -  |
| 2033 | OMB B1 Comp Detector |  | -  | -  |
| 2034 | OMB B1 Comp RMS Window |  | -  | -  |
| 2035 | OMB B1 Comp Look-Ahead |  | -  | -  |
| 2036 | OMB B1 Comp Stereo Link |  | -  | -  |
| 2037 | OMB B1 Comp Key Source |  | -  | -  |
| 2038 | OMB B1 Comp Key High-Pass |  | -  | -  |
| 2039 | OMB B1 Comp Key Low-Pass |  | -  | -  |
| 2040 | OMB B1 Comp Make-Up |  | -  | -  |
| 2041 | OMB B1 Comp Mix |  | -  | -  |
| 2042 | OMB B1 Comp Auto Attack |  | -  | -  |
| 2043 | OMB B1 Comp Auto Release |  | -  | -  |
| 2044 | OMB B1 Comp Key Boost Freq |  | -  | -  |
| 2045 | OMB B1 Comp Key Boost |  | -  | -  |
| 2046 | OMB B1 Comp Key Boost Q |  | -  | -  |
| 2047 | OMB B1 DeExp On |  | -  | -  |
| 2048 | OMB B1 DeExp Threshold |  | -  | -  |
| 2049 | OMB B1 DeExp Ratio |  | -  | -  |
| 2050 | OMB B1 DeExp Range |  | -  | -  |
| 2051 | OMB B1 DeExp Knee |  | -  | -  |
| 2052 | OMB B1 DeExp Floor |  | -  | -  |
| 2053 | OMB B1 DeExp Attack |  | -  | -  |
| 2054 | OMB B1 DeExp Hold |  | -  | -  |
| 2055 | OMB B1 DeExp Release |  | -  | -  |
| 2056 | OMB B1 DeExp Detector |  | -  | -  |
| 2057 | OMB B1 DeExp RMS Window |  | -  | -  |
| 2058 | OMB B1 DeExp Look-Ahead |  | -  | -  |
| 2059 | OMB B1 DeExp Stereo Link |  | -  | -  |
| 2060 | OMB B1 DeExp Key Source |  | -  | -  |
| 2061 | OMB B1 DeExp Key High-Pass |  | -  | -  |
| 2062 | OMB B1 DeExp Key Low-Pass |  | -  | -  |
| 2063 | OMB B1 DeExp Mix |  | -  | -  |
| 2064 | OMB B1 DeExp Auto Attack |  | -  | -  |
| 2065 | OMB B1 DeExp Auto Release |  | -  | -  |
| 2066 | OMB B1 DeExp Key Boost Freq |  | -  | -  |
| 2067 | OMB B1 DeExp Key Boost |  | -  | -  |
| 2068 | OMB B1 DeExp Key Boost Q |  | -  | -  |
| 2069 | OMB B1 DeComp On |  | -  | -  |
| 2070 | OMB B1 DeComp Threshold |  | -  | -  |
| 2071 | OMB B1 DeComp Ratio |  | -  | -  |
| 2072 | OMB B1 DeComp Range |  | -  | -  |
| 2073 | OMB B1 DeComp Knee |  | -  | -  |
| 2074 | OMB B1 DeComp Attack |  | -  | -  |
| 2075 | OMB B1 DeComp Release |  | -  | -  |
| 2076 | OMB B1 DeComp Detector |  | -  | -  |
| 2077 | OMB B1 DeComp RMS Window |  | -  | -  |
| 2078 | OMB B1 DeComp Transient Crest |  | -  | -  |
| 2079 | OMB B1 DeComp Look-Ahead |  | -  | -  |
| 2080 | OMB B1 DeComp Stereo Link |  | -  | -  |
| 2081 | OMB B1 DeComp Key Source |  | -  | -  |
| 2082 | OMB B1 DeComp Key High-Pass |  | -  | -  |
| 2083 | OMB B1 DeComp Key Low-Pass |  | -  | -  |
| 2084 | OMB B1 DeComp Mix |  | -  | -  |
| 2085 | OMB B1 DeComp Ceiling |  | -  | -  |
| 2086 | OMB B1 DeComp Ceiling Level |  | -  | -  |
| 2087 | OMB B1 DeComp Ceiling Type |  | -  | -  |
| 2088 | OMB B1 DeComp Output Trim |  | -  | -  |
| 2089 | OMB B1 DeComp Match |  | -  | -  |
| 2090 | OMB B1 DeComp Match Target Crest |  | -  | -  |
| 2091 | OMB B1 DeComp Auto Attack |  | -  | -  |
| 2092 | OMB B1 DeComp Auto Release |  | -  | -  |
| 2093 | OMB B1 DeComp Key Boost Freq |  | -  | -  |
| 2094 | OMB B1 DeComp Key Boost |  | -  | -  |
| 2095 | OMB B1 DeComp Key Boost Q |  | -  | -  |
| 2096 | OMB Band 2 Gain |  | -  | -  |
| 2097 | OMB Band 2 Solo |  | -  | -  |
| 2098 | OMB Band 2 Mute |  | -  | -  |
| 2099 | OMB Band 2 Bypass |  | -  | -  |
| 2100 | OMB B2 Gate On |  | -  | -  |
| 2101 | OMB B2 Gate Mode |  | -  | -  |
| 2102 | OMB B2 Gate Threshold |  | -  | -  |
| 2103 | OMB B2 Gate Ratio |  | -  | -  |
| 2104 | OMB B2 Gate Range |  | -  | -  |
| 2105 | OMB B2 Gate Knee |  | -  | -  |
| 2106 | OMB B2 Gate Hysteresis |  | -  | -  |
| 2107 | OMB B2 Gate Attack |  | -  | -  |
| 2108 | OMB B2 Gate Hold |  | -  | -  |
| 2109 | OMB B2 Gate Release |  | -  | -  |
| 2110 | OMB B2 Gate Detector |  | -  | -  |
| 2111 | OMB B2 Gate RMS Window |  | -  | -  |
| 2112 | OMB B2 Gate Look-Ahead |  | -  | -  |
| 2113 | OMB B2 Gate Stereo Link |  | -  | -  |
| 2114 | OMB B2 Gate Key Source |  | -  | -  |
| 2115 | OMB B2 Gate Key High-Pass |  | -  | -  |
| 2116 | OMB B2 Gate Key Low-Pass |  | -  | -  |
| 2117 | OMB B2 Gate Auto Attack |  | -  | -  |
| 2118 | OMB B2 Gate Auto Release |  | -  | -  |
| 2119 | OMB B2 Gate Key Boost Freq |  | -  | -  |
| 2120 | OMB B2 Gate Key Boost |  | -  | -  |
| 2121 | OMB B2 Gate Key Boost Q |  | -  | -  |
| 2122 | OMB B2 Comp On |  | -  | -  |
| 2123 | OMB B2 Comp Threshold |  | -  | -  |
| 2124 | OMB B2 Comp Ratio |  | -  | -  |
| 2125 | OMB B2 Comp Knee |  | -  | -  |
| 2126 | OMB B2 Comp Attack |  | -  | -  |
| 2127 | OMB B2 Comp Release |  | -  | -  |
| 2128 | OMB B2 Comp Detector |  | -  | -  |
| 2129 | OMB B2 Comp RMS Window |  | -  | -  |
| 2130 | OMB B2 Comp Look-Ahead |  | -  | -  |
| 2131 | OMB B2 Comp Stereo Link |  | -  | -  |
| 2132 | OMB B2 Comp Key Source |  | -  | -  |
| 2133 | OMB B2 Comp Key High-Pass |  | -  | -  |
| 2134 | OMB B2 Comp Key Low-Pass |  | -  | -  |
| 2135 | OMB B2 Comp Make-Up |  | -  | -  |
| 2136 | OMB B2 Comp Mix |  | -  | -  |
| 2137 | OMB B2 Comp Auto Attack |  | -  | -  |
| 2138 | OMB B2 Comp Auto Release |  | -  | -  |
| 2139 | OMB B2 Comp Key Boost Freq |  | -  | -  |
| 2140 | OMB B2 Comp Key Boost |  | -  | -  |
| 2141 | OMB B2 Comp Key Boost Q |  | -  | -  |
| 2142 | OMB B2 DeExp On |  | -  | -  |
| 2143 | OMB B2 DeExp Threshold |  | -  | -  |
| 2144 | OMB B2 DeExp Ratio |  | -  | -  |
| 2145 | OMB B2 DeExp Range |  | -  | -  |
| 2146 | OMB B2 DeExp Knee |  | -  | -  |
| 2147 | OMB B2 DeExp Floor |  | -  | -  |
| 2148 | OMB B2 DeExp Attack |  | -  | -  |
| 2149 | OMB B2 DeExp Hold |  | -  | -  |
| 2150 | OMB B2 DeExp Release |  | -  | -  |
| 2151 | OMB B2 DeExp Detector |  | -  | -  |
| 2152 | OMB B2 DeExp RMS Window |  | -  | -  |
| 2153 | OMB B2 DeExp Look-Ahead |  | -  | -  |
| 2154 | OMB B2 DeExp Stereo Link |  | -  | -  |
| 2155 | OMB B2 DeExp Key Source |  | -  | -  |
| 2156 | OMB B2 DeExp Key High-Pass |  | -  | -  |
| 2157 | OMB B2 DeExp Key Low-Pass |  | -  | -  |
| 2158 | OMB B2 DeExp Mix |  | -  | -  |
| 2159 | OMB B2 DeExp Auto Attack |  | -  | -  |
| 2160 | OMB B2 DeExp Auto Release |  | -  | -  |
| 2161 | OMB B2 DeExp Key Boost Freq |  | -  | -  |
| 2162 | OMB B2 DeExp Key Boost |  | -  | -  |
| 2163 | OMB B2 DeExp Key Boost Q |  | -  | -  |
| 2164 | OMB B2 DeComp On |  | -  | -  |
| 2165 | OMB B2 DeComp Threshold |  | -  | -  |
| 2166 | OMB B2 DeComp Ratio |  | -  | -  |
| 2167 | OMB B2 DeComp Range |  | -  | -  |
| 2168 | OMB B2 DeComp Knee |  | -  | -  |
| 2169 | OMB B2 DeComp Attack |  | -  | -  |
| 2170 | OMB B2 DeComp Release |  | -  | -  |
| 2171 | OMB B2 DeComp Detector |  | -  | -  |
| 2172 | OMB B2 DeComp RMS Window |  | -  | -  |
| 2173 | OMB B2 DeComp Transient Crest |  | -  | -  |
| 2174 | OMB B2 DeComp Look-Ahead |  | -  | -  |
| 2175 | OMB B2 DeComp Stereo Link |  | -  | -  |
| 2176 | OMB B2 DeComp Key Source |  | -  | -  |
| 2177 | OMB B2 DeComp Key High-Pass |  | -  | -  |
| 2178 | OMB B2 DeComp Key Low-Pass |  | -  | -  |
| 2179 | OMB B2 DeComp Mix |  | -  | -  |
| 2180 | OMB B2 DeComp Ceiling |  | -  | -  |
| 2181 | OMB B2 DeComp Ceiling Level |  | -  | -  |
| 2182 | OMB B2 DeComp Ceiling Type |  | -  | -  |
| 2183 | OMB B2 DeComp Output Trim |  | -  | -  |
| 2184 | OMB B2 DeComp Match |  | -  | -  |
| 2185 | OMB B2 DeComp Match Target Crest |  | -  | -  |
| 2186 | OMB B2 DeComp Auto Attack |  | -  | -  |
| 2187 | OMB B2 DeComp Auto Release |  | -  | -  |
| 2188 | OMB B2 DeComp Key Boost Freq |  | -  | -  |
| 2189 | OMB B2 DeComp Key Boost |  | -  | -  |
| 2190 | OMB B2 DeComp Key Boost Q |  | -  | -  |
| 2191 | OMB Band 3 Gain |  | -  | -  |
| 2192 | OMB Band 3 Solo |  | -  | -  |
| 2193 | OMB Band 3 Mute |  | -  | -  |
| 2194 | OMB Band 3 Bypass |  | -  | -  |
| 2195 | OMB B3 Gate On |  | -  | -  |
| 2196 | OMB B3 Gate Mode |  | -  | -  |
| 2197 | OMB B3 Gate Threshold |  | -  | -  |
| 2198 | OMB B3 Gate Ratio |  | -  | -  |
| 2199 | OMB B3 Gate Range |  | -  | -  |
| 2200 | OMB B3 Gate Knee |  | -  | -  |
| 2201 | OMB B3 Gate Hysteresis |  | -  | -  |
| 2202 | OMB B3 Gate Attack |  | -  | -  |
| 2203 | OMB B3 Gate Hold |  | -  | -  |
| 2204 | OMB B3 Gate Release |  | -  | -  |
| 2205 | OMB B3 Gate Detector |  | -  | -  |
| 2206 | OMB B3 Gate RMS Window |  | -  | -  |
| 2207 | OMB B3 Gate Look-Ahead |  | -  | -  |
| 2208 | OMB B3 Gate Stereo Link |  | -  | -  |
| 2209 | OMB B3 Gate Key Source |  | -  | -  |
| 2210 | OMB B3 Gate Key High-Pass |  | -  | -  |
| 2211 | OMB B3 Gate Key Low-Pass |  | -  | -  |
| 2212 | OMB B3 Gate Auto Attack |  | -  | -  |
| 2213 | OMB B3 Gate Auto Release |  | -  | -  |
| 2214 | OMB B3 Gate Key Boost Freq |  | -  | -  |
| 2215 | OMB B3 Gate Key Boost |  | -  | -  |
| 2216 | OMB B3 Gate Key Boost Q |  | -  | -  |
| 2217 | OMB B3 Comp On |  | -  | -  |
| 2218 | OMB B3 Comp Threshold |  | -  | -  |
| 2219 | OMB B3 Comp Ratio |  | -  | -  |
| 2220 | OMB B3 Comp Knee |  | -  | -  |
| 2221 | OMB B3 Comp Attack |  | -  | -  |
| 2222 | OMB B3 Comp Release |  | -  | -  |
| 2223 | OMB B3 Comp Detector |  | -  | -  |
| 2224 | OMB B3 Comp RMS Window |  | -  | -  |
| 2225 | OMB B3 Comp Look-Ahead |  | -  | -  |
| 2226 | OMB B3 Comp Stereo Link |  | -  | -  |
| 2227 | OMB B3 Comp Key Source |  | -  | -  |
| 2228 | OMB B3 Comp Key High-Pass |  | -  | -  |
| 2229 | OMB B3 Comp Key Low-Pass |  | -  | -  |
| 2230 | OMB B3 Comp Make-Up |  | -  | -  |
| 2231 | OMB B3 Comp Mix |  | -  | -  |
| 2232 | OMB B3 Comp Auto Attack |  | -  | -  |
| 2233 | OMB B3 Comp Auto Release |  | -  | -  |
| 2234 | OMB B3 Comp Key Boost Freq |  | -  | -  |
| 2235 | OMB B3 Comp Key Boost |  | -  | -  |
| 2236 | OMB B3 Comp Key Boost Q |  | -  | -  |
| 2237 | OMB B3 DeExp On |  | -  | -  |
| 2238 | OMB B3 DeExp Threshold |  | -  | -  |
| 2239 | OMB B3 DeExp Ratio |  | -  | -  |
| 2240 | OMB B3 DeExp Range |  | -  | -  |
| 2241 | OMB B3 DeExp Knee |  | -  | -  |
| 2242 | OMB B3 DeExp Floor |  | -  | -  |
| 2243 | OMB B3 DeExp Attack |  | -  | -  |
| 2244 | OMB B3 DeExp Hold |  | -  | -  |
| 2245 | OMB B3 DeExp Release |  | -  | -  |
| 2246 | OMB B3 DeExp Detector |  | -  | -  |
| 2247 | OMB B3 DeExp RMS Window |  | -  | -  |
| 2248 | OMB B3 DeExp Look-Ahead |  | -  | -  |
| 2249 | OMB B3 DeExp Stereo Link |  | -  | -  |
| 2250 | OMB B3 DeExp Key Source |  | -  | -  |
| 2251 | OMB B3 DeExp Key High-Pass |  | -  | -  |
| 2252 | OMB B3 DeExp Key Low-Pass |  | -  | -  |
| 2253 | OMB B3 DeExp Mix |  | -  | -  |
| 2254 | OMB B3 DeExp Auto Attack |  | -  | -  |
| 2255 | OMB B3 DeExp Auto Release |  | -  | -  |
| 2256 | OMB B3 DeExp Key Boost Freq |  | -  | -  |
| 2257 | OMB B3 DeExp Key Boost |  | -  | -  |
| 2258 | OMB B3 DeExp Key Boost Q |  | -  | -  |
| 2259 | OMB B3 DeComp On |  | -  | -  |
| 2260 | OMB B3 DeComp Threshold |  | -  | -  |
| 2261 | OMB B3 DeComp Ratio |  | -  | -  |
| 2262 | OMB B3 DeComp Range |  | -  | -  |
| 2263 | OMB B3 DeComp Knee |  | -  | -  |
| 2264 | OMB B3 DeComp Attack |  | -  | -  |
| 2265 | OMB B3 DeComp Release |  | -  | -  |
| 2266 | OMB B3 DeComp Detector |  | -  | -  |
| 2267 | OMB B3 DeComp RMS Window |  | -  | -  |
| 2268 | OMB B3 DeComp Transient Crest |  | -  | -  |
| 2269 | OMB B3 DeComp Look-Ahead |  | -  | -  |
| 2270 | OMB B3 DeComp Stereo Link |  | -  | -  |
| 2271 | OMB B3 DeComp Key Source |  | -  | -  |
| 2272 | OMB B3 DeComp Key High-Pass |  | -  | -  |
| 2273 | OMB B3 DeComp Key Low-Pass |  | -  | -  |
| 2274 | OMB B3 DeComp Mix |  | -  | -  |
| 2275 | OMB B3 DeComp Ceiling |  | -  | -  |
| 2276 | OMB B3 DeComp Ceiling Level |  | -  | -  |
| 2277 | OMB B3 DeComp Ceiling Type |  | -  | -  |
| 2278 | OMB B3 DeComp Output Trim |  | -  | -  |
| 2279 | OMB B3 DeComp Match |  | -  | -  |
| 2280 | OMB B3 DeComp Match Target Crest |  | -  | -  |
| 2281 | OMB B3 DeComp Auto Attack |  | -  | -  |
| 2282 | OMB B3 DeComp Auto Release |  | -  | -  |
| 2283 | OMB B3 DeComp Key Boost Freq |  | -  | -  |
| 2284 | OMB B3 DeComp Key Boost |  | -  | -  |
| 2285 | OMB B3 DeComp Key Boost Q |  | -  | -  |
| 2286 | OMB Band 4 Gain |  | -  | -  |
| 2287 | OMB Band 4 Solo |  | -  | -  |
| 2288 | OMB Band 4 Mute |  | -  | -  |
| 2289 | OMB Band 4 Bypass |  | -  | -  |
| 2290 | OMB B4 Gate On |  | -  | -  |
| 2291 | OMB B4 Gate Mode |  | -  | -  |
| 2292 | OMB B4 Gate Threshold |  | -  | -  |
| 2293 | OMB B4 Gate Ratio |  | -  | -  |
| 2294 | OMB B4 Gate Range |  | -  | -  |
| 2295 | OMB B4 Gate Knee |  | -  | -  |
| 2296 | OMB B4 Gate Hysteresis |  | -  | -  |
| 2297 | OMB B4 Gate Attack |  | -  | -  |
| 2298 | OMB B4 Gate Hold |  | -  | -  |
| 2299 | OMB B4 Gate Release |  | -  | -  |
| 2300 | OMB B4 Gate Detector |  | -  | -  |
| 2301 | OMB B4 Gate RMS Window |  | -  | -  |
| 2302 | OMB B4 Gate Look-Ahead |  | -  | -  |
| 2303 | OMB B4 Gate Stereo Link |  | -  | -  |
| 2304 | OMB B4 Gate Key Source |  | -  | -  |
| 2305 | OMB B4 Gate Key High-Pass |  | -  | -  |
| 2306 | OMB B4 Gate Key Low-Pass |  | -  | -  |
| 2307 | OMB B4 Gate Auto Attack |  | -  | -  |
| 2308 | OMB B4 Gate Auto Release |  | -  | -  |
| 2309 | OMB B4 Gate Key Boost Freq |  | -  | -  |
| 2310 | OMB B4 Gate Key Boost |  | -  | -  |
| 2311 | OMB B4 Gate Key Boost Q |  | -  | -  |
| 2312 | OMB B4 Comp On |  | -  | -  |
| 2313 | OMB B4 Comp Threshold |  | -  | -  |
| 2314 | OMB B4 Comp Ratio |  | -  | -  |
| 2315 | OMB B4 Comp Knee |  | -  | -  |
| 2316 | OMB B4 Comp Attack |  | -  | -  |
| 2317 | OMB B4 Comp Release |  | -  | -  |
| 2318 | OMB B4 Comp Detector |  | -  | -  |
| 2319 | OMB B4 Comp RMS Window |  | -  | -  |
| 2320 | OMB B4 Comp Look-Ahead |  | -  | -  |
| 2321 | OMB B4 Comp Stereo Link |  | -  | -  |
| 2322 | OMB B4 Comp Key Source |  | -  | -  |
| 2323 | OMB B4 Comp Key High-Pass |  | -  | -  |
| 2324 | OMB B4 Comp Key Low-Pass |  | -  | -  |
| 2325 | OMB B4 Comp Make-Up |  | -  | -  |
| 2326 | OMB B4 Comp Mix |  | -  | -  |
| 2327 | OMB B4 Comp Auto Attack |  | -  | -  |
| 2328 | OMB B4 Comp Auto Release |  | -  | -  |
| 2329 | OMB B4 Comp Key Boost Freq |  | -  | -  |
| 2330 | OMB B4 Comp Key Boost |  | -  | -  |
| 2331 | OMB B4 Comp Key Boost Q |  | -  | -  |
| 2332 | OMB B4 DeExp On |  | -  | -  |
| 2333 | OMB B4 DeExp Threshold |  | -  | -  |
| 2334 | OMB B4 DeExp Ratio |  | -  | -  |
| 2335 | OMB B4 DeExp Range |  | -  | -  |
| 2336 | OMB B4 DeExp Knee |  | -  | -  |
| 2337 | OMB B4 DeExp Floor |  | -  | -  |
| 2338 | OMB B4 DeExp Attack |  | -  | -  |
| 2339 | OMB B4 DeExp Hold |  | -  | -  |
| 2340 | OMB B4 DeExp Release |  | -  | -  |
| 2341 | OMB B4 DeExp Detector |  | -  | -  |
| 2342 | OMB B4 DeExp RMS Window |  | -  | -  |
| 2343 | OMB B4 DeExp Look-Ahead |  | -  | -  |
| 2344 | OMB B4 DeExp Stereo Link |  | -  | -  |
| 2345 | OMB B4 DeExp Key Source |  | -  | -  |
| 2346 | OMB B4 DeExp Key High-Pass |  | -  | -  |
| 2347 | OMB B4 DeExp Key Low-Pass |  | -  | -  |
| 2348 | OMB B4 DeExp Mix |  | -  | -  |
| 2349 | OMB B4 DeExp Auto Attack |  | -  | -  |
| 2350 | OMB B4 DeExp Auto Release |  | -  | -  |
| 2351 | OMB B4 DeExp Key Boost Freq |  | -  | -  |
| 2352 | OMB B4 DeExp Key Boost |  | -  | -  |
| 2353 | OMB B4 DeExp Key Boost Q |  | -  | -  |
| 2354 | OMB B4 DeComp On |  | -  | -  |
| 2355 | OMB B4 DeComp Threshold |  | -  | -  |
| 2356 | OMB B4 DeComp Ratio |  | -  | -  |
| 2357 | OMB B4 DeComp Range |  | -  | -  |
| 2358 | OMB B4 DeComp Knee |  | -  | -  |
| 2359 | OMB B4 DeComp Attack |  | -  | -  |
| 2360 | OMB B4 DeComp Release |  | -  | -  |
| 2361 | OMB B4 DeComp Detector |  | -  | -  |
| 2362 | OMB B4 DeComp RMS Window |  | -  | -  |
| 2363 | OMB B4 DeComp Transient Crest |  | -  | -  |
| 2364 | OMB B4 DeComp Look-Ahead |  | -  | -  |
| 2365 | OMB B4 DeComp Stereo Link |  | -  | -  |
| 2366 | OMB B4 DeComp Key Source |  | -  | -  |
| 2367 | OMB B4 DeComp Key High-Pass |  | -  | -  |
| 2368 | OMB B4 DeComp Key Low-Pass |  | -  | -  |
| 2369 | OMB B4 DeComp Mix |  | -  | -  |
| 2370 | OMB B4 DeComp Ceiling |  | -  | -  |
| 2371 | OMB B4 DeComp Ceiling Level |  | -  | -  |
| 2372 | OMB B4 DeComp Ceiling Type |  | -  | -  |
| 2373 | OMB B4 DeComp Output Trim |  | -  | -  |
| 2374 | OMB B4 DeComp Match |  | -  | -  |
| 2375 | OMB B4 DeComp Match Target Crest |  | -  | -  |
| 2376 | OMB B4 DeComp Auto Attack |  | -  | -  |
| 2377 | OMB B4 DeComp Auto Release |  | -  | -  |
| 2378 | OMB B4 DeComp Key Boost Freq |  | -  | -  |
| 2379 | OMB B4 DeComp Key Boost |  | -  | -  |
| 2380 | OMB B4 DeComp Key Boost Q |  | -  | -  |
| 2381 | OMB Band 5 Gain |  | -  | -  |
| 2382 | OMB Band 5 Solo |  | -  | -  |
| 2383 | OMB Band 5 Mute |  | -  | -  |
| 2384 | OMB Band 5 Bypass |  | -  | -  |
| 2385 | OMB B5 Gate On |  | -  | -  |
| 2386 | OMB B5 Gate Mode |  | -  | -  |
| 2387 | OMB B5 Gate Threshold |  | -  | -  |
| 2388 | OMB B5 Gate Ratio |  | -  | -  |
| 2389 | OMB B5 Gate Range |  | -  | -  |
| 2390 | OMB B5 Gate Knee |  | -  | -  |
| 2391 | OMB B5 Gate Hysteresis |  | -  | -  |
| 2392 | OMB B5 Gate Attack |  | -  | -  |
| 2393 | OMB B5 Gate Hold |  | -  | -  |
| 2394 | OMB B5 Gate Release |  | -  | -  |
| 2395 | OMB B5 Gate Detector |  | -  | -  |
| 2396 | OMB B5 Gate RMS Window |  | -  | -  |
| 2397 | OMB B5 Gate Look-Ahead |  | -  | -  |
| 2398 | OMB B5 Gate Stereo Link |  | -  | -  |
| 2399 | OMB B5 Gate Key Source |  | -  | -  |
| 2400 | OMB B5 Gate Key High-Pass |  | -  | -  |
| 2401 | OMB B5 Gate Key Low-Pass |  | -  | -  |
| 2402 | OMB B5 Gate Auto Attack |  | -  | -  |
| 2403 | OMB B5 Gate Auto Release |  | -  | -  |
| 2404 | OMB B5 Gate Key Boost Freq |  | -  | -  |
| 2405 | OMB B5 Gate Key Boost |  | -  | -  |
| 2406 | OMB B5 Gate Key Boost Q |  | -  | -  |
| 2407 | OMB B5 Comp On |  | -  | -  |
| 2408 | OMB B5 Comp Threshold |  | -  | -  |
| 2409 | OMB B5 Comp Ratio |  | -  | -  |
| 2410 | OMB B5 Comp Knee |  | -  | -  |
| 2411 | OMB B5 Comp Attack |  | -  | -  |
| 2412 | OMB B5 Comp Release |  | -  | -  |
| 2413 | OMB B5 Comp Detector |  | -  | -  |
| 2414 | OMB B5 Comp RMS Window |  | -  | -  |
| 2415 | OMB B5 Comp Look-Ahead |  | -  | -  |
| 2416 | OMB B5 Comp Stereo Link |  | -  | -  |
| 2417 | OMB B5 Comp Key Source |  | -  | -  |
| 2418 | OMB B5 Comp Key High-Pass |  | -  | -  |
| 2419 | OMB B5 Comp Key Low-Pass |  | -  | -  |
| 2420 | OMB B5 Comp Make-Up |  | -  | -  |
| 2421 | OMB B5 Comp Mix |  | -  | -  |
| 2422 | OMB B5 Comp Auto Attack |  | -  | -  |
| 2423 | OMB B5 Comp Auto Release |  | -  | -  |
| 2424 | OMB B5 Comp Key Boost Freq |  | -  | -  |
| 2425 | OMB B5 Comp Key Boost |  | -  | -  |
| 2426 | OMB B5 Comp Key Boost Q |  | -  | -  |
| 2427 | OMB B5 DeExp On |  | -  | -  |
| 2428 | OMB B5 DeExp Threshold |  | -  | -  |
| 2429 | OMB B5 DeExp Ratio |  | -  | -  |
| 2430 | OMB B5 DeExp Range |  | -  | -  |
| 2431 | OMB B5 DeExp Knee |  | -  | -  |
| 2432 | OMB B5 DeExp Floor |  | -  | -  |
| 2433 | OMB B5 DeExp Attack |  | -  | -  |
| 2434 | OMB B5 DeExp Hold |  | -  | -  |
| 2435 | OMB B5 DeExp Release |  | -  | -  |
| 2436 | OMB B5 DeExp Detector |  | -  | -  |
| 2437 | OMB B5 DeExp RMS Window |  | -  | -  |
| 2438 | OMB B5 DeExp Look-Ahead |  | -  | -  |
| 2439 | OMB B5 DeExp Stereo Link |  | -  | -  |
| 2440 | OMB B5 DeExp Key Source |  | -  | -  |
| 2441 | OMB B5 DeExp Key High-Pass |  | -  | -  |
| 2442 | OMB B5 DeExp Key Low-Pass |  | -  | -  |
| 2443 | OMB B5 DeExp Mix |  | -  | -  |
| 2444 | OMB B5 DeExp Auto Attack |  | -  | -  |
| 2445 | OMB B5 DeExp Auto Release |  | -  | -  |
| 2446 | OMB B5 DeExp Key Boost Freq |  | -  | -  |
| 2447 | OMB B5 DeExp Key Boost |  | -  | -  |
| 2448 | OMB B5 DeExp Key Boost Q |  | -  | -  |
| 2449 | OMB B5 DeComp On |  | -  | -  |
| 2450 | OMB B5 DeComp Threshold |  | -  | -  |
| 2451 | OMB B5 DeComp Ratio |  | -  | -  |
| 2452 | OMB B5 DeComp Range |  | -  | -  |
| 2453 | OMB B5 DeComp Knee |  | -  | -  |
| 2454 | OMB B5 DeComp Attack |  | -  | -  |
| 2455 | OMB B5 DeComp Release |  | -  | -  |
| 2456 | OMB B5 DeComp Detector |  | -  | -  |
| 2457 | OMB B5 DeComp RMS Window |  | -  | -  |
| 2458 | OMB B5 DeComp Transient Crest |  | -  | -  |
| 2459 | OMB B5 DeComp Look-Ahead |  | -  | -  |
| 2460 | OMB B5 DeComp Stereo Link |  | -  | -  |
| 2461 | OMB B5 DeComp Key Source |  | -  | -  |
| 2462 | OMB B5 DeComp Key High-Pass |  | -  | -  |
| 2463 | OMB B5 DeComp Key Low-Pass |  | -  | -  |
| 2464 | OMB B5 DeComp Mix |  | -  | -  |
| 2465 | OMB B5 DeComp Ceiling |  | -  | -  |
| 2466 | OMB B5 DeComp Ceiling Level |  | -  | -  |
| 2467 | OMB B5 DeComp Ceiling Type |  | -  | -  |
| 2468 | OMB B5 DeComp Output Trim |  | -  | -  |
| 2469 | OMB B5 DeComp Match |  | -  | -  |
| 2470 | OMB B5 DeComp Match Target Crest |  | -  | -  |
| 2471 | OMB B5 DeComp Auto Attack |  | -  | -  |
| 2472 | OMB B5 DeComp Auto Release |  | -  | -  |
| 2473 | OMB B5 DeComp Key Boost Freq |  | -  | -  |
| 2474 | OMB B5 DeComp Key Boost |  | -  | -  |
| 2475 | OMB B5 DeComp Key Boost Q |  | -  | -  |
| 2476 | OMB Band 6 Gain |  | -  | -  |
| 2477 | OMB Band 6 Solo |  | -  | -  |
| 2478 | OMB Band 6 Mute |  | -  | -  |
| 2479 | OMB Band 6 Bypass |  | -  | -  |
| 2480 | OMB B6 Gate On |  | -  | -  |
| 2481 | OMB B6 Gate Mode |  | -  | -  |
| 2482 | OMB B6 Gate Threshold |  | -  | -  |
| 2483 | OMB B6 Gate Ratio |  | -  | -  |
| 2484 | OMB B6 Gate Range |  | -  | -  |
| 2485 | OMB B6 Gate Knee |  | -  | -  |
| 2486 | OMB B6 Gate Hysteresis |  | -  | -  |
| 2487 | OMB B6 Gate Attack |  | -  | -  |
| 2488 | OMB B6 Gate Hold |  | -  | -  |
| 2489 | OMB B6 Gate Release |  | -  | -  |
| 2490 | OMB B6 Gate Detector |  | -  | -  |
| 2491 | OMB B6 Gate RMS Window |  | -  | -  |
| 2492 | OMB B6 Gate Look-Ahead |  | -  | -  |
| 2493 | OMB B6 Gate Stereo Link |  | -  | -  |
| 2494 | OMB B6 Gate Key Source |  | -  | -  |
| 2495 | OMB B6 Gate Key High-Pass |  | -  | -  |
| 2496 | OMB B6 Gate Key Low-Pass |  | -  | -  |
| 2497 | OMB B6 Gate Auto Attack |  | -  | -  |
| 2498 | OMB B6 Gate Auto Release |  | -  | -  |
| 2499 | OMB B6 Gate Key Boost Freq |  | -  | -  |
| 2500 | OMB B6 Gate Key Boost |  | -  | -  |
| 2501 | OMB B6 Gate Key Boost Q |  | -  | -  |
| 2502 | OMB B6 Comp On |  | -  | -  |
| 2503 | OMB B6 Comp Threshold |  | -  | -  |
| 2504 | OMB B6 Comp Ratio |  | -  | -  |
| 2505 | OMB B6 Comp Knee |  | -  | -  |
| 2506 | OMB B6 Comp Attack |  | -  | -  |
| 2507 | OMB B6 Comp Release |  | -  | -  |
| 2508 | OMB B6 Comp Detector |  | -  | -  |
| 2509 | OMB B6 Comp RMS Window |  | -  | -  |
| 2510 | OMB B6 Comp Look-Ahead |  | -  | -  |
| 2511 | OMB B6 Comp Stereo Link |  | -  | -  |
| 2512 | OMB B6 Comp Key Source |  | -  | -  |
| 2513 | OMB B6 Comp Key High-Pass |  | -  | -  |
| 2514 | OMB B6 Comp Key Low-Pass |  | -  | -  |
| 2515 | OMB B6 Comp Make-Up |  | -  | -  |
| 2516 | OMB B6 Comp Mix |  | -  | -  |
| 2517 | OMB B6 Comp Auto Attack |  | -  | -  |
| 2518 | OMB B6 Comp Auto Release |  | -  | -  |
| 2519 | OMB B6 Comp Key Boost Freq |  | -  | -  |
| 2520 | OMB B6 Comp Key Boost |  | -  | -  |
| 2521 | OMB B6 Comp Key Boost Q |  | -  | -  |
| 2522 | OMB B6 DeExp On |  | -  | -  |
| 2523 | OMB B6 DeExp Threshold |  | -  | -  |
| 2524 | OMB B6 DeExp Ratio |  | -  | -  |
| 2525 | OMB B6 DeExp Range |  | -  | -  |
| 2526 | OMB B6 DeExp Knee |  | -  | -  |
| 2527 | OMB B6 DeExp Floor |  | -  | -  |
| 2528 | OMB B6 DeExp Attack |  | -  | -  |
| 2529 | OMB B6 DeExp Hold |  | -  | -  |
| 2530 | OMB B6 DeExp Release |  | -  | -  |
| 2531 | OMB B6 DeExp Detector |  | -  | -  |
| 2532 | OMB B6 DeExp RMS Window |  | -  | -  |
| 2533 | OMB B6 DeExp Look-Ahead |  | -  | -  |
| 2534 | OMB B6 DeExp Stereo Link |  | -  | -  |
| 2535 | OMB B6 DeExp Key Source |  | -  | -  |
| 2536 | OMB B6 DeExp Key High-Pass |  | -  | -  |
| 2537 | OMB B6 DeExp Key Low-Pass |  | -  | -  |
| 2538 | OMB B6 DeExp Mix |  | -  | -  |
| 2539 | OMB B6 DeExp Auto Attack |  | -  | -  |
| 2540 | OMB B6 DeExp Auto Release |  | -  | -  |
| 2541 | OMB B6 DeExp Key Boost Freq |  | -  | -  |
| 2542 | OMB B6 DeExp Key Boost |  | -  | -  |
| 2543 | OMB B6 DeExp Key Boost Q |  | -  | -  |
| 2544 | OMB B6 DeComp On |  | -  | -  |
| 2545 | OMB B6 DeComp Threshold |  | -  | -  |
| 2546 | OMB B6 DeComp Ratio |  | -  | -  |
| 2547 | OMB B6 DeComp Range |  | -  | -  |
| 2548 | OMB B6 DeComp Knee |  | -  | -  |
| 2549 | OMB B6 DeComp Attack |  | -  | -  |
| 2550 | OMB B6 DeComp Release |  | -  | -  |
| 2551 | OMB B6 DeComp Detector |  | -  | -  |
| 2552 | OMB B6 DeComp RMS Window |  | -  | -  |
| 2553 | OMB B6 DeComp Transient Crest |  | -  | -  |
| 2554 | OMB B6 DeComp Look-Ahead |  | -  | -  |
| 2555 | OMB B6 DeComp Stereo Link |  | -  | -  |
| 2556 | OMB B6 DeComp Key Source |  | -  | -  |
| 2557 | OMB B6 DeComp Key High-Pass |  | -  | -  |
| 2558 | OMB B6 DeComp Key Low-Pass |  | -  | -  |
| 2559 | OMB B6 DeComp Mix |  | -  | -  |
| 2560 | OMB B6 DeComp Ceiling |  | -  | -  |
| 2561 | OMB B6 DeComp Ceiling Level |  | -  | -  |
| 2562 | OMB B6 DeComp Ceiling Type |  | -  | -  |
| 2563 | OMB B6 DeComp Output Trim |  | -  | -  |
| 2564 | OMB B6 DeComp Match |  | -  | -  |
| 2565 | OMB B6 DeComp Match Target Crest |  | -  | -  |
| 2566 | OMB B6 DeComp Auto Attack |  | -  | -  |
| 2567 | OMB B6 DeComp Auto Release |  | -  | -  |
| 2568 | OMB B6 DeComp Key Boost Freq |  | -  | -  |
| 2569 | OMB B6 DeComp Key Boost |  | -  | -  |
| 2570 | OMB B6 DeComp Key Boost Q |  | -  | -  |
| 2571 | OMB On |  | -  | -  |
| 2572 | OMB Position |  | -  | -  |
| 2573 | OpenClip Input Gain |  | -  | -  |
| 2574 | OpenClip Output Gain |  | -  | -  |
| 2575 | OpenClip Zero Latency |  | -  | -  |
| 2576 | OpenClip Bands |  | -  | -  |
| 2577 | OpenClip Crossover Slope |  | -  | -  |
| 2578 | OpenClip Crossover 1 |  | -  | -  |
| 2579 | OpenClip Crossover 2 |  | -  | -  |
| 2580 | OpenClip Crossover 3 |  | -  | -  |
| 2581 | OpenClip Crossover 4 |  | -  | -  |
| 2582 | OpenClip Crossover 5 |  | -  | -  |
| 2583 | OpenClip Algorithm |  | -  | -  |
| 2584 | OpenClip Shape |  | -  | -  |
| 2585 | OpenClip Character |  | -  | -  |
| 2586 | OpenClip Single/Multi Blend |  | -  | -  |
| 2587 | OpenClip Dry/Wet Mix |  | -  | -  |
| 2588 | OpenClip Single Drive |  | -  | -  |
| 2589 | OpenClip Single Ceiling |  | -  | -  |
| 2590 | OpenClip Output Ceiling On |  | -  | -  |
| 2591 | OpenClip Output Ceiling |  | -  | -  |
| 2592 | OpenClip Anti-Alias |  | -  | -  |
| 2593 | OpenClip Oversampling |  | -  | -  |
| 2594 | OpenClip Drawn Curve |  | -  | -  |
| 2595 | OpenClip Curve Point 1 |  | -  | -  |
| 2596 | OpenClip Curve Point 2 |  | -  | -  |
| 2597 | OpenClip Curve Point 3 |  | -  | -  |
| 2598 | OpenClip Curve Point 4 |  | -  | -  |
| 2599 | OpenClip Curve Point 5 |  | -  | -  |
| 2600 | OpenClip Curve Point 6 |  | -  | -  |
| 2601 | OpenClip Curve Point 7 |  | -  | -  |
| 2602 | OpenClip Curve Point 8 |  | -  | -  |
| 2603 | OpenClip Curve Point 9 |  | -  | -  |
| 2604 | OpenClip Curve Point 10 |  | -  | -  |
| 2605 | OpenClip Curve Point 11 |  | -  | -  |
| 2606 | OpenClip Curve Point 12 |  | -  | -  |
| 2607 | OpenClip Curve Point 13 |  | -  | -  |
| 2608 | OpenClip Curve Point 14 |  | -  | -  |
| 2609 | OpenClip Curve Point 15 |  | -  | -  |
| 2610 | OpenClip Curve Point 16 |  | -  | -  |
| 2611 | OpenClip All Bands Drive |  | -  | -  |
| 2612 | OpenClip All Bands Ceiling |  | -  | -  |
| 2613 | OpenClip All Bands Gain |  | -  | -  |
| 2614 | OpenClip Band 1 Drive |  | -  | -  |
| 2615 | OpenClip Band 1 Ceiling |  | -  | -  |
| 2616 | OpenClip Band 1 Gain |  | -  | -  |
| 2617 | OpenClip Band 1 Solo |  | -  | -  |
| 2618 | OpenClip Band 1 Mute |  | -  | -  |
| 2619 | OpenClip Band 1 Bypass |  | -  | -  |
| 2620 | OpenClip Band 2 Drive |  | -  | -  |
| 2621 | OpenClip Band 2 Ceiling |  | -  | -  |
| 2622 | OpenClip Band 2 Gain |  | -  | -  |
| 2623 | OpenClip Band 2 Solo |  | -  | -  |
| 2624 | OpenClip Band 2 Mute |  | -  | -  |
| 2625 | OpenClip Band 2 Bypass |  | -  | -  |
| 2626 | OpenClip Band 3 Drive |  | -  | -  |
| 2627 | OpenClip Band 3 Ceiling |  | -  | -  |
| 2628 | OpenClip Band 3 Gain |  | -  | -  |
| 2629 | OpenClip Band 3 Solo |  | -  | -  |
| 2630 | OpenClip Band 3 Mute |  | -  | -  |
| 2631 | OpenClip Band 3 Bypass |  | -  | -  |
| 2632 | OpenClip Band 4 Drive |  | -  | -  |
| 2633 | OpenClip Band 4 Ceiling |  | -  | -  |
| 2634 | OpenClip Band 4 Gain |  | -  | -  |
| 2635 | OpenClip Band 4 Solo |  | -  | -  |
| 2636 | OpenClip Band 4 Mute |  | -  | -  |
| 2637 | OpenClip Band 4 Bypass |  | -  | -  |
| 2638 | OpenClip Band 5 Drive |  | -  | -  |
| 2639 | OpenClip Band 5 Ceiling |  | -  | -  |
| 2640 | OpenClip Band 5 Gain |  | -  | -  |
| 2641 | OpenClip Band 5 Solo |  | -  | -  |
| 2642 | OpenClip Band 5 Mute |  | -  | -  |
| 2643 | OpenClip Band 5 Bypass |  | -  | -  |
| 2644 | OpenClip Band 6 Drive |  | -  | -  |
| 2645 | OpenClip Band 6 Ceiling |  | -  | -  |
| 2646 | OpenClip Band 6 Gain |  | -  | -  |
| 2647 | OpenClip Band 6 Solo |  | -  | -  |
| 2648 | OpenClip Band 6 Mute |  | -  | -  |
| 2649 | OpenClip Band 6 Bypass |  | -  | -  |
| 2650 | OpenClip On |  | -  | -  |
| 2651 | OpenClip Position |  | -  | -  |
| 2652 | Codec Preview Codec |  | -  | -  |
| 2653 | Codec Preview Bitrate |  | -  | -  |
| 2654 | Codec Preview Monitor |  | -  | -  |
| 2655 | Codec Preview On |  | -  | -  |
| 2656 | Codec Preview Position |  | -  | -  |
| 2657 | Stems Vocals Level |  | -  | -  |
| 2658 | Stems Vocals Solo |  | -  | -  |
| 2659 | Stems Vocals Mute |  | -  | -  |
| 2660 | Stems Drums Level |  | -  | -  |
| 2661 | Stems Drums Solo |  | -  | -  |
| 2662 | Stems Drums Mute |  | -  | -  |
| 2663 | Stems Bass Level |  | -  | -  |
| 2664 | Stems Bass Solo |  | -  | -  |
| 2665 | Stems Bass Mute |  | -  | -  |
| 2666 | Stems Other Level |  | -  | -  |
| 2667 | Stems Other Solo |  | -  | -  |
| 2668 | Stems Other Mute |  | -  | -  |
| 2669 | Stems VComp On |  | -  | -  |
| 2670 | Stems VComp Input Gain |  | -  | -  |
| 2671 | Stems VComp Output Gain |  | -  | -  |
| 2672 | Stems VComp Limiter Drive |  | -  | -  |
| 2673 | Stems VComp Safety Limiter |  | -  | -  |
| 2674 | Stems VComp Ceiling Type |  | -  | -  |
| 2675 | Stems VComp Band Solo |  | -  | -  |
| 2676 | Stems VComp Channel Mode |  | -  | -  |
| 2677 | Stems VComp Ganged Set |  | -  | -  |
| 2678 | Stems VComp Auto Make-Up |  | -  | -  |
| 2679 | Stems VComp Look-Ahead |  | -  | -  |
| 2680 | Stems VComp Detector |  | -  | -  |
| 2681 | Stems VComp RMS Time |  | -  | -  |
| 2682 | Stems VComp Key Source |  | -  | -  |
| 2683 | Stems VComp Key Link |  | -  | -  |
| 2684 | Stems VComp Key Filter |  | -  | -  |
| 2685 | Stems VComp Parallel |  | -  | -  |
| 2686 | Stems VComp Parallel Mix |  | -  | -  |
| 2687 | Stems VComp Band 1 |  | -  | -  |
| 2688 | Stems VComp Band Width 1 (oct) |  | -  | -  |
| 2689 | Stems VComp Band Frequency 1 |  | -  | -  |
| 2690 | Stems VComp Attack 1 |  | -  | -  |
| 2691 | Stems VComp Release Hold 1 |  | -  | -  |
| 2692 | Stems VComp Release Fast 1 |  | -  | -  |
| 2693 | Stems VComp Release Average 1 |  | -  | -  |
| 2694 | Stems VComp Release Slow 1 |  | -  | -  |
| 2695 | Stems VComp Auto Release 1 |  | -  | -  |
| 2696 | Stems VComp Auto Release Time 1 |  | -  | -  |
| 2697 | Stems VComp Soft Knee 1 |  | -  | -  |
| 2698 | Stems VComp Threshold 1 |  | -  | -  |
| 2699 | Stems VComp Ratio 1 |  | -  | -  |
| 2700 | Stems VComp Make-Up 1 |  | -  | -  |
| 2701 | Stems VComp Band 2 |  | -  | -  |
| 2702 | Stems VComp Band Width 2 (oct) |  | -  | -  |
| 2703 | Stems VComp Band Frequency 2 |  | -  | -  |
| 2704 | Stems VComp Attack 2 |  | -  | -  |
| 2705 | Stems VComp Release Hold 2 |  | -  | -  |
| 2706 | Stems VComp Release Fast 2 |  | -  | -  |
| 2707 | Stems VComp Release Average 2 |  | -  | -  |
| 2708 | Stems VComp Release Slow 2 |  | -  | -  |
| 2709 | Stems VComp Auto Release 2 |  | -  | -  |
| 2710 | Stems VComp Auto Release Time 2 |  | -  | -  |
| 2711 | Stems VComp Soft Knee 2 |  | -  | -  |
| 2712 | Stems VComp Threshold 2 |  | -  | -  |
| 2713 | Stems VComp Ratio 2 |  | -  | -  |
| 2714 | Stems VComp Make-Up 2 |  | -  | -  |
| 2715 | Stems VSone On |  | -  | -  |
| 2716 | Stems VSone Detector |  | -  | -  |
| 2717 | Stems VSone Mode |  | -  | -  |
| 2718 | Stems VSone Threshold |  | -  | -  |
| 2719 | Stems VSone Mix |  | -  | -  |
| 2720 | Stems VSone Output |  | -  | -  |
| 2721 | Stems VSone Slow On |  | -  | -  |
| 2722 | Stems VSone Slow Ratio |  | -  | -  |
| 2723 | Stems VSone Slow Attack |  | -  | -  |
| 2724 | Stems VSone Slow Release |  | -  | -  |
| 2725 | Stems VSone Slow Window |  | -  | -  |
| 2726 | Stems VSone Fast On |  | -  | -  |
| 2727 | Stems VSone Fast Crest |  | -  | -  |
| 2728 | Stems VSone Fast Ratio |  | -  | -  |
| 2729 | Stems VSone Fast Attack |  | -  | -  |
| 2730 | Stems VSone Fast Release |  | -  | -  |
| 2731 | Stems VSone Fast Lookahead |  | -  | -  |
| 2732 | Stems VSone Input |  | -  | -  |
| 2733 | Stems VSone Autogain |  | -  | -  |
| 2734 | Stems VSone Delta |  | -  | -  |
| 2735 | Stems DSone On |  | -  | -  |
| 2736 | Stems DSone Detector |  | -  | -  |
| 2737 | Stems DSone Mode |  | -  | -  |
| 2738 | Stems DSone Threshold |  | -  | -  |
| 2739 | Stems DSone Mix |  | -  | -  |
| 2740 | Stems DSone Output |  | -  | -  |
| 2741 | Stems DSone Slow On |  | -  | -  |
| 2742 | Stems DSone Slow Ratio |  | -  | -  |
| 2743 | Stems DSone Slow Attack |  | -  | -  |
| 2744 | Stems DSone Slow Release |  | -  | -  |
| 2745 | Stems DSone Slow Window |  | -  | -  |
| 2746 | Stems DSone Fast On |  | -  | -  |
| 2747 | Stems DSone Fast Crest |  | -  | -  |
| 2748 | Stems DSone Fast Ratio |  | -  | -  |
| 2749 | Stems DSone Fast Attack |  | -  | -  |
| 2750 | Stems DSone Fast Release |  | -  | -  |
| 2751 | Stems DSone Fast Lookahead |  | -  | -  |
| 2752 | Stems DSone Input |  | -  | -  |
| 2753 | Stems DSone Autogain |  | -  | -  |
| 2754 | Stems DSone Delta |  | -  | -  |
| 2755 | Stems DRest On |  | -  | -  |
| 2756 | Stems DRest Threshold |  | -  | -  |
| 2757 | Stems DRest Ratio |  | -  | -  |
| 2758 | Stems DRest Range |  | -  | -  |
| 2759 | Stems DRest Knee |  | -  | -  |
| 2760 | Stems DRest Attack |  | -  | -  |
| 2761 | Stems DRest Release |  | -  | -  |
| 2762 | Stems DRest Detector |  | -  | -  |
| 2763 | Stems DRest RMS Window |  | -  | -  |
| 2764 | Stems DRest Transient Crest |  | -  | -  |
| 2765 | Stems DRest Look-Ahead |  | -  | -  |
| 2766 | Stems DRest Stereo Link |  | -  | -  |
| 2767 | Stems DRest Key Source |  | -  | -  |
| 2768 | Stems DRest Key High-Pass |  | -  | -  |
| 2769 | Stems DRest Key Low-Pass |  | -  | -  |
| 2770 | Stems DRest Mix |  | -  | -  |
| 2771 | Stems DRest Ceiling |  | -  | -  |
| 2772 | Stems DRest Ceiling Level |  | -  | -  |
| 2773 | Stems DRest Ceiling Type |  | -  | -  |
| 2774 | Stems DRest Output Trim |  | -  | -  |
| 2775 | Stems DRest Match |  | -  | -  |
| 2776 | Stems DRest Match Target Crest |  | -  | -  |
| 2777 | Stems MB On |  | -  | -  |
| 2778 | Stems MB Stem |  | -  | -  |
| 2779 | Stems MB Input Gain |  | -  | -  |
| 2780 | Stems MB Output Gain |  | -  | -  |
| 2781 | Stems MB Zero Latency |  | -  | -  |
| 2782 | Stems MB Bands |  | -  | -  |
| 2783 | Stems MB Crossover Slope |  | -  | -  |
| 2784 | Stems MB Crossover 1 |  | -  | -  |
| 2785 | Stems MB Crossover 2 |  | -  | -  |
| 2786 | Stems MB Crossover 3 |  | -  | -  |
| 2787 | Stems MB Crossover 4 |  | -  | -  |
| 2788 | Stems MB Crossover 5 |  | -  | -  |
| 2789 | Stems MB Limiter On |  | -  | -  |
| 2790 | Stems MB Limiter Threshold |  | -  | -  |
| 2791 | Stems MB Limiter Ceiling |  | -  | -  |
| 2792 | Stems MB Limiter Attack |  | -  | -  |
| 2793 | Stems MB Limiter Release |  | -  | -  |
| 2794 | Stems MB Limiter Stereo Link |  | -  | -  |
| 2795 | Stems MB Limiter Clean |  | -  | -  |
| 2796 | Stems MB Limiter Bass Hold |  | -  | -  |
| 2797 | Stems MB Limiter Auto Attack |  | -  | -  |
| 2798 | Stems MB Limiter Auto Release |  | -  | -  |
| 2799 | Stems MB Band 1 Gain |  | -  | -  |
| 2800 | Stems MB Band 1 Solo |  | -  | -  |
| 2801 | Stems MB Band 1 Mute |  | -  | -  |
| 2802 | Stems MB Band 1 Bypass |  | -  | -  |
| 2803 | Stems MB B1 Gate On |  | -  | -  |
| 2804 | Stems MB B1 Gate Mode |  | -  | -  |
| 2805 | Stems MB B1 Gate Threshold |  | -  | -  |
| 2806 | Stems MB B1 Gate Ratio |  | -  | -  |
| 2807 | Stems MB B1 Gate Range |  | -  | -  |
| 2808 | Stems MB B1 Gate Knee |  | -  | -  |
| 2809 | Stems MB B1 Gate Hysteresis |  | -  | -  |
| 2810 | Stems MB B1 Gate Attack |  | -  | -  |
| 2811 | Stems MB B1 Gate Hold |  | -  | -  |
| 2812 | Stems MB B1 Gate Release |  | -  | -  |
| 2813 | Stems MB B1 Gate Detector |  | -  | -  |
| 2814 | Stems MB B1 Gate RMS Window |  | -  | -  |
| 2815 | Stems MB B1 Gate Look-Ahead |  | -  | -  |
| 2816 | Stems MB B1 Gate Stereo Link |  | -  | -  |
| 2817 | Stems MB B1 Gate Key Source |  | -  | -  |
| 2818 | Stems MB B1 Gate Key High-Pass |  | -  | -  |
| 2819 | Stems MB B1 Gate Key Low-Pass |  | -  | -  |
| 2820 | Stems MB B1 Gate Auto Attack |  | -  | -  |
| 2821 | Stems MB B1 Gate Auto Release |  | -  | -  |
| 2822 | Stems MB B1 Gate Key Boost Freq |  | -  | -  |
| 2823 | Stems MB B1 Gate Key Boost |  | -  | -  |
| 2824 | Stems MB B1 Gate Key Boost Q |  | -  | -  |
| 2825 | Stems MB B1 Comp On |  | -  | -  |
| 2826 | Stems MB B1 Comp Threshold |  | -  | -  |
| 2827 | Stems MB B1 Comp Ratio |  | -  | -  |
| 2828 | Stems MB B1 Comp Knee |  | -  | -  |
| 2829 | Stems MB B1 Comp Attack |  | -  | -  |
| 2830 | Stems MB B1 Comp Release |  | -  | -  |
| 2831 | Stems MB B1 Comp Detector |  | -  | -  |
| 2832 | Stems MB B1 Comp RMS Window |  | -  | -  |
| 2833 | Stems MB B1 Comp Look-Ahead |  | -  | -  |
| 2834 | Stems MB B1 Comp Stereo Link |  | -  | -  |
| 2835 | Stems MB B1 Comp Key Source |  | -  | -  |
| 2836 | Stems MB B1 Comp Key High-Pass |  | -  | -  |
| 2837 | Stems MB B1 Comp Key Low-Pass |  | -  | -  |
| 2838 | Stems MB B1 Comp Make-Up |  | -  | -  |
| 2839 | Stems MB B1 Comp Mix |  | -  | -  |
| 2840 | Stems MB B1 Comp Auto Attack |  | -  | -  |
| 2841 | Stems MB B1 Comp Auto Release |  | -  | -  |
| 2842 | Stems MB B1 Comp Key Boost Freq |  | -  | -  |
| 2843 | Stems MB B1 Comp Key Boost |  | -  | -  |
| 2844 | Stems MB B1 Comp Key Boost Q |  | -  | -  |
| 2845 | Stems MB B1 DeExp On |  | -  | -  |
| 2846 | Stems MB B1 DeExp Threshold |  | -  | -  |
| 2847 | Stems MB B1 DeExp Ratio |  | -  | -  |
| 2848 | Stems MB B1 DeExp Range |  | -  | -  |
| 2849 | Stems MB B1 DeExp Knee |  | -  | -  |
| 2850 | Stems MB B1 DeExp Floor |  | -  | -  |
| 2851 | Stems MB B1 DeExp Attack |  | -  | -  |
| 2852 | Stems MB B1 DeExp Hold |  | -  | -  |
| 2853 | Stems MB B1 DeExp Release |  | -  | -  |
| 2854 | Stems MB B1 DeExp Detector |  | -  | -  |
| 2855 | Stems MB B1 DeExp RMS Window |  | -  | -  |
| 2856 | Stems MB B1 DeExp Look-Ahead |  | -  | -  |
| 2857 | Stems MB B1 DeExp Stereo Link |  | -  | -  |
| 2858 | Stems MB B1 DeExp Key Source |  | -  | -  |
| 2859 | Stems MB B1 DeExp Key High-Pass |  | -  | -  |
| 2860 | Stems MB B1 DeExp Key Low-Pass |  | -  | -  |
| 2861 | Stems MB B1 DeExp Mix |  | -  | -  |
| 2862 | Stems MB B1 DeExp Auto Attack |  | -  | -  |
| 2863 | Stems MB B1 DeExp Auto Release |  | -  | -  |
| 2864 | Stems MB B1 DeExp Key Boost Freq |  | -  | -  |
| 2865 | Stems MB B1 DeExp Key Boost |  | -  | -  |
| 2866 | Stems MB B1 DeExp Key Boost Q |  | -  | -  |
| 2867 | Stems MB B1 DeComp On |  | -  | -  |
| 2868 | Stems MB B1 DeComp Threshold |  | -  | -  |
| 2869 | Stems MB B1 DeComp Ratio |  | -  | -  |
| 2870 | Stems MB B1 DeComp Range |  | -  | -  |
| 2871 | Stems MB B1 DeComp Knee |  | -  | -  |
| 2872 | Stems MB B1 DeComp Attack |  | -  | -  |
| 2873 | Stems MB B1 DeComp Release |  | -  | -  |
| 2874 | Stems MB B1 DeComp Detector |  | -  | -  |
| 2875 | Stems MB B1 DeComp RMS Window |  | -  | -  |
| 2876 | Stems MB B1 DeComp Transient Crest |  | -  | -  |
| 2877 | Stems MB B1 DeComp Look-Ahead |  | -  | -  |
| 2878 | Stems MB B1 DeComp Stereo Link |  | -  | -  |
| 2879 | Stems MB B1 DeComp Key Source |  | -  | -  |
| 2880 | Stems MB B1 DeComp Key High-Pass |  | -  | -  |
| 2881 | Stems MB B1 DeComp Key Low-Pass |  | -  | -  |
| 2882 | Stems MB B1 DeComp Mix |  | -  | -  |
| 2883 | Stems MB B1 DeComp Ceiling |  | -  | -  |
| 2884 | Stems MB B1 DeComp Ceiling Level |  | -  | -  |
| 2885 | Stems MB B1 DeComp Ceiling Type |  | -  | -  |
| 2886 | Stems MB B1 DeComp Output Trim |  | -  | -  |
| 2887 | Stems MB B1 DeComp Match |  | -  | -  |
| 2888 | Stems MB B1 DeComp Match Target Crest |  | -  | -  |
| 2889 | Stems MB B1 DeComp Auto Attack |  | -  | -  |
| 2890 | Stems MB B1 DeComp Auto Release |  | -  | -  |
| 2891 | Stems MB B1 DeComp Key Boost Freq |  | -  | -  |
| 2892 | Stems MB B1 DeComp Key Boost |  | -  | -  |
| 2893 | Stems MB B1 DeComp Key Boost Q |  | -  | -  |
| 2894 | Stems MB Band 2 Gain |  | -  | -  |
| 2895 | Stems MB Band 2 Solo |  | -  | -  |
| 2896 | Stems MB Band 2 Mute |  | -  | -  |
| 2897 | Stems MB Band 2 Bypass |  | -  | -  |
| 2898 | Stems MB B2 Gate On |  | -  | -  |
| 2899 | Stems MB B2 Gate Mode |  | -  | -  |
| 2900 | Stems MB B2 Gate Threshold |  | -  | -  |
| 2901 | Stems MB B2 Gate Ratio |  | -  | -  |
| 2902 | Stems MB B2 Gate Range |  | -  | -  |
| 2903 | Stems MB B2 Gate Knee |  | -  | -  |
| 2904 | Stems MB B2 Gate Hysteresis |  | -  | -  |
| 2905 | Stems MB B2 Gate Attack |  | -  | -  |
| 2906 | Stems MB B2 Gate Hold |  | -  | -  |
| 2907 | Stems MB B2 Gate Release |  | -  | -  |
| 2908 | Stems MB B2 Gate Detector |  | -  | -  |
| 2909 | Stems MB B2 Gate RMS Window |  | -  | -  |
| 2910 | Stems MB B2 Gate Look-Ahead |  | -  | -  |
| 2911 | Stems MB B2 Gate Stereo Link |  | -  | -  |
| 2912 | Stems MB B2 Gate Key Source |  | -  | -  |
| 2913 | Stems MB B2 Gate Key High-Pass |  | -  | -  |
| 2914 | Stems MB B2 Gate Key Low-Pass |  | -  | -  |
| 2915 | Stems MB B2 Gate Auto Attack |  | -  | -  |
| 2916 | Stems MB B2 Gate Auto Release |  | -  | -  |
| 2917 | Stems MB B2 Gate Key Boost Freq |  | -  | -  |
| 2918 | Stems MB B2 Gate Key Boost |  | -  | -  |
| 2919 | Stems MB B2 Gate Key Boost Q |  | -  | -  |
| 2920 | Stems MB B2 Comp On |  | -  | -  |
| 2921 | Stems MB B2 Comp Threshold |  | -  | -  |
| 2922 | Stems MB B2 Comp Ratio |  | -  | -  |
| 2923 | Stems MB B2 Comp Knee |  | -  | -  |
| 2924 | Stems MB B2 Comp Attack |  | -  | -  |
| 2925 | Stems MB B2 Comp Release |  | -  | -  |
| 2926 | Stems MB B2 Comp Detector |  | -  | -  |
| 2927 | Stems MB B2 Comp RMS Window |  | -  | -  |
| 2928 | Stems MB B2 Comp Look-Ahead |  | -  | -  |
| 2929 | Stems MB B2 Comp Stereo Link |  | -  | -  |
| 2930 | Stems MB B2 Comp Key Source |  | -  | -  |
| 2931 | Stems MB B2 Comp Key High-Pass |  | -  | -  |
| 2932 | Stems MB B2 Comp Key Low-Pass |  | -  | -  |
| 2933 | Stems MB B2 Comp Make-Up |  | -  | -  |
| 2934 | Stems MB B2 Comp Mix |  | -  | -  |
| 2935 | Stems MB B2 Comp Auto Attack |  | -  | -  |
| 2936 | Stems MB B2 Comp Auto Release |  | -  | -  |
| 2937 | Stems MB B2 Comp Key Boost Freq |  | -  | -  |
| 2938 | Stems MB B2 Comp Key Boost |  | -  | -  |
| 2939 | Stems MB B2 Comp Key Boost Q |  | -  | -  |
| 2940 | Stems MB B2 DeExp On |  | -  | -  |
| 2941 | Stems MB B2 DeExp Threshold |  | -  | -  |
| 2942 | Stems MB B2 DeExp Ratio |  | -  | -  |
| 2943 | Stems MB B2 DeExp Range |  | -  | -  |
| 2944 | Stems MB B2 DeExp Knee |  | -  | -  |
| 2945 | Stems MB B2 DeExp Floor |  | -  | -  |
| 2946 | Stems MB B2 DeExp Attack |  | -  | -  |
| 2947 | Stems MB B2 DeExp Hold |  | -  | -  |
| 2948 | Stems MB B2 DeExp Release |  | -  | -  |
| 2949 | Stems MB B2 DeExp Detector |  | -  | -  |
| 2950 | Stems MB B2 DeExp RMS Window |  | -  | -  |
| 2951 | Stems MB B2 DeExp Look-Ahead |  | -  | -  |
| 2952 | Stems MB B2 DeExp Stereo Link |  | -  | -  |
| 2953 | Stems MB B2 DeExp Key Source |  | -  | -  |
| 2954 | Stems MB B2 DeExp Key High-Pass |  | -  | -  |
| 2955 | Stems MB B2 DeExp Key Low-Pass |  | -  | -  |
| 2956 | Stems MB B2 DeExp Mix |  | -  | -  |
| 2957 | Stems MB B2 DeExp Auto Attack |  | -  | -  |
| 2958 | Stems MB B2 DeExp Auto Release |  | -  | -  |
| 2959 | Stems MB B2 DeExp Key Boost Freq |  | -  | -  |
| 2960 | Stems MB B2 DeExp Key Boost |  | -  | -  |
| 2961 | Stems MB B2 DeExp Key Boost Q |  | -  | -  |
| 2962 | Stems MB B2 DeComp On |  | -  | -  |
| 2963 | Stems MB B2 DeComp Threshold |  | -  | -  |
| 2964 | Stems MB B2 DeComp Ratio |  | -  | -  |
| 2965 | Stems MB B2 DeComp Range |  | -  | -  |
| 2966 | Stems MB B2 DeComp Knee |  | -  | -  |
| 2967 | Stems MB B2 DeComp Attack |  | -  | -  |
| 2968 | Stems MB B2 DeComp Release |  | -  | -  |
| 2969 | Stems MB B2 DeComp Detector |  | -  | -  |
| 2970 | Stems MB B2 DeComp RMS Window |  | -  | -  |
| 2971 | Stems MB B2 DeComp Transient Crest |  | -  | -  |
| 2972 | Stems MB B2 DeComp Look-Ahead |  | -  | -  |
| 2973 | Stems MB B2 DeComp Stereo Link |  | -  | -  |
| 2974 | Stems MB B2 DeComp Key Source |  | -  | -  |
| 2975 | Stems MB B2 DeComp Key High-Pass |  | -  | -  |
| 2976 | Stems MB B2 DeComp Key Low-Pass |  | -  | -  |
| 2977 | Stems MB B2 DeComp Mix |  | -  | -  |
| 2978 | Stems MB B2 DeComp Ceiling |  | -  | -  |
| 2979 | Stems MB B2 DeComp Ceiling Level |  | -  | -  |
| 2980 | Stems MB B2 DeComp Ceiling Type |  | -  | -  |
| 2981 | Stems MB B2 DeComp Output Trim |  | -  | -  |
| 2982 | Stems MB B2 DeComp Match |  | -  | -  |
| 2983 | Stems MB B2 DeComp Match Target Crest |  | -  | -  |
| 2984 | Stems MB B2 DeComp Auto Attack |  | -  | -  |
| 2985 | Stems MB B2 DeComp Auto Release |  | -  | -  |
| 2986 | Stems MB B2 DeComp Key Boost Freq |  | -  | -  |
| 2987 | Stems MB B2 DeComp Key Boost |  | -  | -  |
| 2988 | Stems MB B2 DeComp Key Boost Q |  | -  | -  |
| 2989 | Stems MB Band 3 Gain |  | -  | -  |
| 2990 | Stems MB Band 3 Solo |  | -  | -  |
| 2991 | Stems MB Band 3 Mute |  | -  | -  |
| 2992 | Stems MB Band 3 Bypass |  | -  | -  |
| 2993 | Stems MB B3 Gate On |  | -  | -  |
| 2994 | Stems MB B3 Gate Mode |  | -  | -  |
| 2995 | Stems MB B3 Gate Threshold |  | -  | -  |
| 2996 | Stems MB B3 Gate Ratio |  | -  | -  |
| 2997 | Stems MB B3 Gate Range |  | -  | -  |
| 2998 | Stems MB B3 Gate Knee |  | -  | -  |
| 2999 | Stems MB B3 Gate Hysteresis |  | -  | -  |
| 3000 | Stems MB B3 Gate Attack |  | -  | -  |
| 3001 | Stems MB B3 Gate Hold |  | -  | -  |
| 3002 | Stems MB B3 Gate Release |  | -  | -  |
| 3003 | Stems MB B3 Gate Detector |  | -  | -  |
| 3004 | Stems MB B3 Gate RMS Window |  | -  | -  |
| 3005 | Stems MB B3 Gate Look-Ahead |  | -  | -  |
| 3006 | Stems MB B3 Gate Stereo Link |  | -  | -  |
| 3007 | Stems MB B3 Gate Key Source |  | -  | -  |
| 3008 | Stems MB B3 Gate Key High-Pass |  | -  | -  |
| 3009 | Stems MB B3 Gate Key Low-Pass |  | -  | -  |
| 3010 | Stems MB B3 Gate Auto Attack |  | -  | -  |
| 3011 | Stems MB B3 Gate Auto Release |  | -  | -  |
| 3012 | Stems MB B3 Gate Key Boost Freq |  | -  | -  |
| 3013 | Stems MB B3 Gate Key Boost |  | -  | -  |
| 3014 | Stems MB B3 Gate Key Boost Q |  | -  | -  |
| 3015 | Stems MB B3 Comp On |  | -  | -  |
| 3016 | Stems MB B3 Comp Threshold |  | -  | -  |
| 3017 | Stems MB B3 Comp Ratio |  | -  | -  |
| 3018 | Stems MB B3 Comp Knee |  | -  | -  |
| 3019 | Stems MB B3 Comp Attack |  | -  | -  |
| 3020 | Stems MB B3 Comp Release |  | -  | -  |
| 3021 | Stems MB B3 Comp Detector |  | -  | -  |
| 3022 | Stems MB B3 Comp RMS Window |  | -  | -  |
| 3023 | Stems MB B3 Comp Look-Ahead |  | -  | -  |
| 3024 | Stems MB B3 Comp Stereo Link |  | -  | -  |
| 3025 | Stems MB B3 Comp Key Source |  | -  | -  |
| 3026 | Stems MB B3 Comp Key High-Pass |  | -  | -  |
| 3027 | Stems MB B3 Comp Key Low-Pass |  | -  | -  |
| 3028 | Stems MB B3 Comp Make-Up |  | -  | -  |
| 3029 | Stems MB B3 Comp Mix |  | -  | -  |
| 3030 | Stems MB B3 Comp Auto Attack |  | -  | -  |
| 3031 | Stems MB B3 Comp Auto Release |  | -  | -  |
| 3032 | Stems MB B3 Comp Key Boost Freq |  | -  | -  |
| 3033 | Stems MB B3 Comp Key Boost |  | -  | -  |
| 3034 | Stems MB B3 Comp Key Boost Q |  | -  | -  |
| 3035 | Stems MB B3 DeExp On |  | -  | -  |
| 3036 | Stems MB B3 DeExp Threshold |  | -  | -  |
| 3037 | Stems MB B3 DeExp Ratio |  | -  | -  |
| 3038 | Stems MB B3 DeExp Range |  | -  | -  |
| 3039 | Stems MB B3 DeExp Knee |  | -  | -  |
| 3040 | Stems MB B3 DeExp Floor |  | -  | -  |
| 3041 | Stems MB B3 DeExp Attack |  | -  | -  |
| 3042 | Stems MB B3 DeExp Hold |  | -  | -  |
| 3043 | Stems MB B3 DeExp Release |  | -  | -  |
| 3044 | Stems MB B3 DeExp Detector |  | -  | -  |
| 3045 | Stems MB B3 DeExp RMS Window |  | -  | -  |
| 3046 | Stems MB B3 DeExp Look-Ahead |  | -  | -  |
| 3047 | Stems MB B3 DeExp Stereo Link |  | -  | -  |
| 3048 | Stems MB B3 DeExp Key Source |  | -  | -  |
| 3049 | Stems MB B3 DeExp Key High-Pass |  | -  | -  |
| 3050 | Stems MB B3 DeExp Key Low-Pass |  | -  | -  |
| 3051 | Stems MB B3 DeExp Mix |  | -  | -  |
| 3052 | Stems MB B3 DeExp Auto Attack |  | -  | -  |
| 3053 | Stems MB B3 DeExp Auto Release |  | -  | -  |
| 3054 | Stems MB B3 DeExp Key Boost Freq |  | -  | -  |
| 3055 | Stems MB B3 DeExp Key Boost |  | -  | -  |
| 3056 | Stems MB B3 DeExp Key Boost Q |  | -  | -  |
| 3057 | Stems MB B3 DeComp On |  | -  | -  |
| 3058 | Stems MB B3 DeComp Threshold |  | -  | -  |
| 3059 | Stems MB B3 DeComp Ratio |  | -  | -  |
| 3060 | Stems MB B3 DeComp Range |  | -  | -  |
| 3061 | Stems MB B3 DeComp Knee |  | -  | -  |
| 3062 | Stems MB B3 DeComp Attack |  | -  | -  |
| 3063 | Stems MB B3 DeComp Release |  | -  | -  |
| 3064 | Stems MB B3 DeComp Detector |  | -  | -  |
| 3065 | Stems MB B3 DeComp RMS Window |  | -  | -  |
| 3066 | Stems MB B3 DeComp Transient Crest |  | -  | -  |
| 3067 | Stems MB B3 DeComp Look-Ahead |  | -  | -  |
| 3068 | Stems MB B3 DeComp Stereo Link |  | -  | -  |
| 3069 | Stems MB B3 DeComp Key Source |  | -  | -  |
| 3070 | Stems MB B3 DeComp Key High-Pass |  | -  | -  |
| 3071 | Stems MB B3 DeComp Key Low-Pass |  | -  | -  |
| 3072 | Stems MB B3 DeComp Mix |  | -  | -  |
| 3073 | Stems MB B3 DeComp Ceiling |  | -  | -  |
| 3074 | Stems MB B3 DeComp Ceiling Level |  | -  | -  |
| 3075 | Stems MB B3 DeComp Ceiling Type |  | -  | -  |
| 3076 | Stems MB B3 DeComp Output Trim |  | -  | -  |
| 3077 | Stems MB B3 DeComp Match |  | -  | -  |
| 3078 | Stems MB B3 DeComp Match Target Crest |  | -  | -  |
| 3079 | Stems MB B3 DeComp Auto Attack |  | -  | -  |
| 3080 | Stems MB B3 DeComp Auto Release |  | -  | -  |
| 3081 | Stems MB B3 DeComp Key Boost Freq |  | -  | -  |
| 3082 | Stems MB B3 DeComp Key Boost |  | -  | -  |
| 3083 | Stems MB B3 DeComp Key Boost Q |  | -  | -  |
| 3084 | Stems MB Band 4 Gain |  | -  | -  |
| 3085 | Stems MB Band 4 Solo |  | -  | -  |
| 3086 | Stems MB Band 4 Mute |  | -  | -  |
| 3087 | Stems MB Band 4 Bypass |  | -  | -  |
| 3088 | Stems MB B4 Gate On |  | -  | -  |
| 3089 | Stems MB B4 Gate Mode |  | -  | -  |
| 3090 | Stems MB B4 Gate Threshold |  | -  | -  |
| 3091 | Stems MB B4 Gate Ratio |  | -  | -  |
| 3092 | Stems MB B4 Gate Range |  | -  | -  |
| 3093 | Stems MB B4 Gate Knee |  | -  | -  |
| 3094 | Stems MB B4 Gate Hysteresis |  | -  | -  |
| 3095 | Stems MB B4 Gate Attack |  | -  | -  |
| 3096 | Stems MB B4 Gate Hold |  | -  | -  |
| 3097 | Stems MB B4 Gate Release |  | -  | -  |
| 3098 | Stems MB B4 Gate Detector |  | -  | -  |
| 3099 | Stems MB B4 Gate RMS Window |  | -  | -  |
| 3100 | Stems MB B4 Gate Look-Ahead |  | -  | -  |
| 3101 | Stems MB B4 Gate Stereo Link |  | -  | -  |
| 3102 | Stems MB B4 Gate Key Source |  | -  | -  |
| 3103 | Stems MB B4 Gate Key High-Pass |  | -  | -  |
| 3104 | Stems MB B4 Gate Key Low-Pass |  | -  | -  |
| 3105 | Stems MB B4 Gate Auto Attack |  | -  | -  |
| 3106 | Stems MB B4 Gate Auto Release |  | -  | -  |
| 3107 | Stems MB B4 Gate Key Boost Freq |  | -  | -  |
| 3108 | Stems MB B4 Gate Key Boost |  | -  | -  |
| 3109 | Stems MB B4 Gate Key Boost Q |  | -  | -  |
| 3110 | Stems MB B4 Comp On |  | -  | -  |
| 3111 | Stems MB B4 Comp Threshold |  | -  | -  |
| 3112 | Stems MB B4 Comp Ratio |  | -  | -  |
| 3113 | Stems MB B4 Comp Knee |  | -  | -  |
| 3114 | Stems MB B4 Comp Attack |  | -  | -  |
| 3115 | Stems MB B4 Comp Release |  | -  | -  |
| 3116 | Stems MB B4 Comp Detector |  | -  | -  |
| 3117 | Stems MB B4 Comp RMS Window |  | -  | -  |
| 3118 | Stems MB B4 Comp Look-Ahead |  | -  | -  |
| 3119 | Stems MB B4 Comp Stereo Link |  | -  | -  |
| 3120 | Stems MB B4 Comp Key Source |  | -  | -  |
| 3121 | Stems MB B4 Comp Key High-Pass |  | -  | -  |
| 3122 | Stems MB B4 Comp Key Low-Pass |  | -  | -  |
| 3123 | Stems MB B4 Comp Make-Up |  | -  | -  |
| 3124 | Stems MB B4 Comp Mix |  | -  | -  |
| 3125 | Stems MB B4 Comp Auto Attack |  | -  | -  |
| 3126 | Stems MB B4 Comp Auto Release |  | -  | -  |
| 3127 | Stems MB B4 Comp Key Boost Freq |  | -  | -  |
| 3128 | Stems MB B4 Comp Key Boost |  | -  | -  |
| 3129 | Stems MB B4 Comp Key Boost Q |  | -  | -  |
| 3130 | Stems MB B4 DeExp On |  | -  | -  |
| 3131 | Stems MB B4 DeExp Threshold |  | -  | -  |
| 3132 | Stems MB B4 DeExp Ratio |  | -  | -  |
| 3133 | Stems MB B4 DeExp Range |  | -  | -  |
| 3134 | Stems MB B4 DeExp Knee |  | -  | -  |
| 3135 | Stems MB B4 DeExp Floor |  | -  | -  |
| 3136 | Stems MB B4 DeExp Attack |  | -  | -  |
| 3137 | Stems MB B4 DeExp Hold |  | -  | -  |
| 3138 | Stems MB B4 DeExp Release |  | -  | -  |
| 3139 | Stems MB B4 DeExp Detector |  | -  | -  |
| 3140 | Stems MB B4 DeExp RMS Window |  | -  | -  |
| 3141 | Stems MB B4 DeExp Look-Ahead |  | -  | -  |
| 3142 | Stems MB B4 DeExp Stereo Link |  | -  | -  |
| 3143 | Stems MB B4 DeExp Key Source |  | -  | -  |
| 3144 | Stems MB B4 DeExp Key High-Pass |  | -  | -  |
| 3145 | Stems MB B4 DeExp Key Low-Pass |  | -  | -  |
| 3146 | Stems MB B4 DeExp Mix |  | -  | -  |
| 3147 | Stems MB B4 DeExp Auto Attack |  | -  | -  |
| 3148 | Stems MB B4 DeExp Auto Release |  | -  | -  |
| 3149 | Stems MB B4 DeExp Key Boost Freq |  | -  | -  |
| 3150 | Stems MB B4 DeExp Key Boost |  | -  | -  |
| 3151 | Stems MB B4 DeExp Key Boost Q |  | -  | -  |
| 3152 | Stems MB B4 DeComp On |  | -  | -  |
| 3153 | Stems MB B4 DeComp Threshold |  | -  | -  |
| 3154 | Stems MB B4 DeComp Ratio |  | -  | -  |
| 3155 | Stems MB B4 DeComp Range |  | -  | -  |
| 3156 | Stems MB B4 DeComp Knee |  | -  | -  |
| 3157 | Stems MB B4 DeComp Attack |  | -  | -  |
| 3158 | Stems MB B4 DeComp Release |  | -  | -  |
| 3159 | Stems MB B4 DeComp Detector |  | -  | -  |
| 3160 | Stems MB B4 DeComp RMS Window |  | -  | -  |
| 3161 | Stems MB B4 DeComp Transient Crest |  | -  | -  |
| 3162 | Stems MB B4 DeComp Look-Ahead |  | -  | -  |
| 3163 | Stems MB B4 DeComp Stereo Link |  | -  | -  |
| 3164 | Stems MB B4 DeComp Key Source |  | -  | -  |
| 3165 | Stems MB B4 DeComp Key High-Pass |  | -  | -  |
| 3166 | Stems MB B4 DeComp Key Low-Pass |  | -  | -  |
| 3167 | Stems MB B4 DeComp Mix |  | -  | -  |
| 3168 | Stems MB B4 DeComp Ceiling |  | -  | -  |
| 3169 | Stems MB B4 DeComp Ceiling Level |  | -  | -  |
| 3170 | Stems MB B4 DeComp Ceiling Type |  | -  | -  |
| 3171 | Stems MB B4 DeComp Output Trim |  | -  | -  |
| 3172 | Stems MB B4 DeComp Match |  | -  | -  |
| 3173 | Stems MB B4 DeComp Match Target Crest |  | -  | -  |
| 3174 | Stems MB B4 DeComp Auto Attack |  | -  | -  |
| 3175 | Stems MB B4 DeComp Auto Release |  | -  | -  |
| 3176 | Stems MB B4 DeComp Key Boost Freq |  | -  | -  |
| 3177 | Stems MB B4 DeComp Key Boost |  | -  | -  |
| 3178 | Stems MB B4 DeComp Key Boost Q |  | -  | -  |
| 3179 | Stems MB Band 5 Gain |  | -  | -  |
| 3180 | Stems MB Band 5 Solo |  | -  | -  |
| 3181 | Stems MB Band 5 Mute |  | -  | -  |
| 3182 | Stems MB Band 5 Bypass |  | -  | -  |
| 3183 | Stems MB B5 Gate On |  | -  | -  |
| 3184 | Stems MB B5 Gate Mode |  | -  | -  |
| 3185 | Stems MB B5 Gate Threshold |  | -  | -  |
| 3186 | Stems MB B5 Gate Ratio |  | -  | -  |
| 3187 | Stems MB B5 Gate Range |  | -  | -  |
| 3188 | Stems MB B5 Gate Knee |  | -  | -  |
| 3189 | Stems MB B5 Gate Hysteresis |  | -  | -  |
| 3190 | Stems MB B5 Gate Attack |  | -  | -  |
| 3191 | Stems MB B5 Gate Hold |  | -  | -  |
| 3192 | Stems MB B5 Gate Release |  | -  | -  |
| 3193 | Stems MB B5 Gate Detector |  | -  | -  |
| 3194 | Stems MB B5 Gate RMS Window |  | -  | -  |
| 3195 | Stems MB B5 Gate Look-Ahead |  | -  | -  |
| 3196 | Stems MB B5 Gate Stereo Link |  | -  | -  |
| 3197 | Stems MB B5 Gate Key Source |  | -  | -  |
| 3198 | Stems MB B5 Gate Key High-Pass |  | -  | -  |
| 3199 | Stems MB B5 Gate Key Low-Pass |  | -  | -  |
| 3200 | Stems MB B5 Gate Auto Attack |  | -  | -  |
| 3201 | Stems MB B5 Gate Auto Release |  | -  | -  |
| 3202 | Stems MB B5 Gate Key Boost Freq |  | -  | -  |
| 3203 | Stems MB B5 Gate Key Boost |  | -  | -  |
| 3204 | Stems MB B5 Gate Key Boost Q |  | -  | -  |
| 3205 | Stems MB B5 Comp On |  | -  | -  |
| 3206 | Stems MB B5 Comp Threshold |  | -  | -  |
| 3207 | Stems MB B5 Comp Ratio |  | -  | -  |
| 3208 | Stems MB B5 Comp Knee |  | -  | -  |
| 3209 | Stems MB B5 Comp Attack |  | -  | -  |
| 3210 | Stems MB B5 Comp Release |  | -  | -  |
| 3211 | Stems MB B5 Comp Detector |  | -  | -  |
| 3212 | Stems MB B5 Comp RMS Window |  | -  | -  |
| 3213 | Stems MB B5 Comp Look-Ahead |  | -  | -  |
| 3214 | Stems MB B5 Comp Stereo Link |  | -  | -  |
| 3215 | Stems MB B5 Comp Key Source |  | -  | -  |
| 3216 | Stems MB B5 Comp Key High-Pass |  | -  | -  |
| 3217 | Stems MB B5 Comp Key Low-Pass |  | -  | -  |
| 3218 | Stems MB B5 Comp Make-Up |  | -  | -  |
| 3219 | Stems MB B5 Comp Mix |  | -  | -  |
| 3220 | Stems MB B5 Comp Auto Attack |  | -  | -  |
| 3221 | Stems MB B5 Comp Auto Release |  | -  | -  |
| 3222 | Stems MB B5 Comp Key Boost Freq |  | -  | -  |
| 3223 | Stems MB B5 Comp Key Boost |  | -  | -  |
| 3224 | Stems MB B5 Comp Key Boost Q |  | -  | -  |
| 3225 | Stems MB B5 DeExp On |  | -  | -  |
| 3226 | Stems MB B5 DeExp Threshold |  | -  | -  |
| 3227 | Stems MB B5 DeExp Ratio |  | -  | -  |
| 3228 | Stems MB B5 DeExp Range |  | -  | -  |
| 3229 | Stems MB B5 DeExp Knee |  | -  | -  |
| 3230 | Stems MB B5 DeExp Floor |  | -  | -  |
| 3231 | Stems MB B5 DeExp Attack |  | -  | -  |
| 3232 | Stems MB B5 DeExp Hold |  | -  | -  |
| 3233 | Stems MB B5 DeExp Release |  | -  | -  |
| 3234 | Stems MB B5 DeExp Detector |  | -  | -  |
| 3235 | Stems MB B5 DeExp RMS Window |  | -  | -  |
| 3236 | Stems MB B5 DeExp Look-Ahead |  | -  | -  |
| 3237 | Stems MB B5 DeExp Stereo Link |  | -  | -  |
| 3238 | Stems MB B5 DeExp Key Source |  | -  | -  |
| 3239 | Stems MB B5 DeExp Key High-Pass |  | -  | -  |
| 3240 | Stems MB B5 DeExp Key Low-Pass |  | -  | -  |
| 3241 | Stems MB B5 DeExp Mix |  | -  | -  |
| 3242 | Stems MB B5 DeExp Auto Attack |  | -  | -  |
| 3243 | Stems MB B5 DeExp Auto Release |  | -  | -  |
| 3244 | Stems MB B5 DeExp Key Boost Freq |  | -  | -  |
| 3245 | Stems MB B5 DeExp Key Boost |  | -  | -  |
| 3246 | Stems MB B5 DeExp Key Boost Q |  | -  | -  |
| 3247 | Stems MB B5 DeComp On |  | -  | -  |
| 3248 | Stems MB B5 DeComp Threshold |  | -  | -  |
| 3249 | Stems MB B5 DeComp Ratio |  | -  | -  |
| 3250 | Stems MB B5 DeComp Range |  | -  | -  |
| 3251 | Stems MB B5 DeComp Knee |  | -  | -  |
| 3252 | Stems MB B5 DeComp Attack |  | -  | -  |
| 3253 | Stems MB B5 DeComp Release |  | -  | -  |
| 3254 | Stems MB B5 DeComp Detector |  | -  | -  |
| 3255 | Stems MB B5 DeComp RMS Window |  | -  | -  |
| 3256 | Stems MB B5 DeComp Transient Crest |  | -  | -  |
| 3257 | Stems MB B5 DeComp Look-Ahead |  | -  | -  |
| 3258 | Stems MB B5 DeComp Stereo Link |  | -  | -  |
| 3259 | Stems MB B5 DeComp Key Source |  | -  | -  |
| 3260 | Stems MB B5 DeComp Key High-Pass |  | -  | -  |
| 3261 | Stems MB B5 DeComp Key Low-Pass |  | -  | -  |
| 3262 | Stems MB B5 DeComp Mix |  | -  | -  |
| 3263 | Stems MB B5 DeComp Ceiling |  | -  | -  |
| 3264 | Stems MB B5 DeComp Ceiling Level |  | -  | -  |
| 3265 | Stems MB B5 DeComp Ceiling Type |  | -  | -  |
| 3266 | Stems MB B5 DeComp Output Trim |  | -  | -  |
| 3267 | Stems MB B5 DeComp Match |  | -  | -  |
| 3268 | Stems MB B5 DeComp Match Target Crest |  | -  | -  |
| 3269 | Stems MB B5 DeComp Auto Attack |  | -  | -  |
| 3270 | Stems MB B5 DeComp Auto Release |  | -  | -  |
| 3271 | Stems MB B5 DeComp Key Boost Freq |  | -  | -  |
| 3272 | Stems MB B5 DeComp Key Boost |  | -  | -  |
| 3273 | Stems MB B5 DeComp Key Boost Q |  | -  | -  |
| 3274 | Stems MB Band 6 Gain |  | -  | -  |
| 3275 | Stems MB Band 6 Solo |  | -  | -  |
| 3276 | Stems MB Band 6 Mute |  | -  | -  |
| 3277 | Stems MB Band 6 Bypass |  | -  | -  |
| 3278 | Stems MB B6 Gate On |  | -  | -  |
| 3279 | Stems MB B6 Gate Mode |  | -  | -  |
| 3280 | Stems MB B6 Gate Threshold |  | -  | -  |
| 3281 | Stems MB B6 Gate Ratio |  | -  | -  |
| 3282 | Stems MB B6 Gate Range |  | -  | -  |
| 3283 | Stems MB B6 Gate Knee |  | -  | -  |
| 3284 | Stems MB B6 Gate Hysteresis |  | -  | -  |
| 3285 | Stems MB B6 Gate Attack |  | -  | -  |
| 3286 | Stems MB B6 Gate Hold |  | -  | -  |
| 3287 | Stems MB B6 Gate Release |  | -  | -  |
| 3288 | Stems MB B6 Gate Detector |  | -  | -  |
| 3289 | Stems MB B6 Gate RMS Window |  | -  | -  |
| 3290 | Stems MB B6 Gate Look-Ahead |  | -  | -  |
| 3291 | Stems MB B6 Gate Stereo Link |  | -  | -  |
| 3292 | Stems MB B6 Gate Key Source |  | -  | -  |
| 3293 | Stems MB B6 Gate Key High-Pass |  | -  | -  |
| 3294 | Stems MB B6 Gate Key Low-Pass |  | -  | -  |
| 3295 | Stems MB B6 Gate Auto Attack |  | -  | -  |
| 3296 | Stems MB B6 Gate Auto Release |  | -  | -  |
| 3297 | Stems MB B6 Gate Key Boost Freq |  | -  | -  |
| 3298 | Stems MB B6 Gate Key Boost |  | -  | -  |
| 3299 | Stems MB B6 Gate Key Boost Q |  | -  | -  |
| 3300 | Stems MB B6 Comp On |  | -  | -  |
| 3301 | Stems MB B6 Comp Threshold |  | -  | -  |
| 3302 | Stems MB B6 Comp Ratio |  | -  | -  |
| 3303 | Stems MB B6 Comp Knee |  | -  | -  |
| 3304 | Stems MB B6 Comp Attack |  | -  | -  |
| 3305 | Stems MB B6 Comp Release |  | -  | -  |
| 3306 | Stems MB B6 Comp Detector |  | -  | -  |
| 3307 | Stems MB B6 Comp RMS Window |  | -  | -  |
| 3308 | Stems MB B6 Comp Look-Ahead |  | -  | -  |
| 3309 | Stems MB B6 Comp Stereo Link |  | -  | -  |
| 3310 | Stems MB B6 Comp Key Source |  | -  | -  |
| 3311 | Stems MB B6 Comp Key High-Pass |  | -  | -  |
| 3312 | Stems MB B6 Comp Key Low-Pass |  | -  | -  |
| 3313 | Stems MB B6 Comp Make-Up |  | -  | -  |
| 3314 | Stems MB B6 Comp Mix |  | -  | -  |
| 3315 | Stems MB B6 Comp Auto Attack |  | -  | -  |
| 3316 | Stems MB B6 Comp Auto Release |  | -  | -  |
| 3317 | Stems MB B6 Comp Key Boost Freq |  | -  | -  |
| 3318 | Stems MB B6 Comp Key Boost |  | -  | -  |
| 3319 | Stems MB B6 Comp Key Boost Q |  | -  | -  |
| 3320 | Stems MB B6 DeExp On |  | -  | -  |
| 3321 | Stems MB B6 DeExp Threshold |  | -  | -  |
| 3322 | Stems MB B6 DeExp Ratio |  | -  | -  |
| 3323 | Stems MB B6 DeExp Range |  | -  | -  |
| 3324 | Stems MB B6 DeExp Knee |  | -  | -  |
| 3325 | Stems MB B6 DeExp Floor |  | -  | -  |
| 3326 | Stems MB B6 DeExp Attack |  | -  | -  |
| 3327 | Stems MB B6 DeExp Hold |  | -  | -  |
| 3328 | Stems MB B6 DeExp Release |  | -  | -  |
| 3329 | Stems MB B6 DeExp Detector |  | -  | -  |
| 3330 | Stems MB B6 DeExp RMS Window |  | -  | -  |
| 3331 | Stems MB B6 DeExp Look-Ahead |  | -  | -  |
| 3332 | Stems MB B6 DeExp Stereo Link |  | -  | -  |
| 3333 | Stems MB B6 DeExp Key Source |  | -  | -  |
| 3334 | Stems MB B6 DeExp Key High-Pass |  | -  | -  |
| 3335 | Stems MB B6 DeExp Key Low-Pass |  | -  | -  |
| 3336 | Stems MB B6 DeExp Mix |  | -  | -  |
| 3337 | Stems MB B6 DeExp Auto Attack |  | -  | -  |
| 3338 | Stems MB B6 DeExp Auto Release |  | -  | -  |
| 3339 | Stems MB B6 DeExp Key Boost Freq |  | -  | -  |
| 3340 | Stems MB B6 DeExp Key Boost |  | -  | -  |
| 3341 | Stems MB B6 DeExp Key Boost Q |  | -  | -  |
| 3342 | Stems MB B6 DeComp On |  | -  | -  |
| 3343 | Stems MB B6 DeComp Threshold |  | -  | -  |
| 3344 | Stems MB B6 DeComp Ratio |  | -  | -  |
| 3345 | Stems MB B6 DeComp Range |  | -  | -  |
| 3346 | Stems MB B6 DeComp Knee |  | -  | -  |
| 3347 | Stems MB B6 DeComp Attack |  | -  | -  |
| 3348 | Stems MB B6 DeComp Release |  | -  | -  |
| 3349 | Stems MB B6 DeComp Detector |  | -  | -  |
| 3350 | Stems MB B6 DeComp RMS Window |  | -  | -  |
| 3351 | Stems MB B6 DeComp Transient Crest |  | -  | -  |
| 3352 | Stems MB B6 DeComp Look-Ahead |  | -  | -  |
| 3353 | Stems MB B6 DeComp Stereo Link |  | -  | -  |
| 3354 | Stems MB B6 DeComp Key Source |  | -  | -  |
| 3355 | Stems MB B6 DeComp Key High-Pass |  | -  | -  |
| 3356 | Stems MB B6 DeComp Key Low-Pass |  | -  | -  |
| 3357 | Stems MB B6 DeComp Mix |  | -  | -  |
| 3358 | Stems MB B6 DeComp Ceiling |  | -  | -  |
| 3359 | Stems MB B6 DeComp Ceiling Level |  | -  | -  |
| 3360 | Stems MB B6 DeComp Ceiling Type |  | -  | -  |
| 3361 | Stems MB B6 DeComp Output Trim |  | -  | -  |
| 3362 | Stems MB B6 DeComp Match |  | -  | -  |
| 3363 | Stems MB B6 DeComp Match Target Crest |  | -  | -  |
| 3364 | Stems MB B6 DeComp Auto Attack |  | -  | -  |
| 3365 | Stems MB B6 DeComp Auto Release |  | -  | -  |
| 3366 | Stems MB B6 DeComp Key Boost Freq |  | -  | -  |
| 3367 | Stems MB B6 DeComp Key Boost |  | -  | -  |
| 3368 | Stems MB B6 DeComp Key Boost Q |  | -  | -  |
| 3369 | Stems On |  | -  | -  |
| 3370 | Stems Position |  | -  | -  |
| 3371 | Bypass |  | -  | -  |
| 3372 | Bypass |  | -  | -  |
| 3373 | Wet |  | -  | -  |
| 3374 | Delta |  | -  | -  |
