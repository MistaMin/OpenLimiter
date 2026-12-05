# OpenLimiter host sweep, one module at a time

CLAP: OpenLimiter (OpenGrid), 4 workers, 2 s renders, 22.6 min, 3374 host parameters

| Module | Result counts |
|---|---|
| mband | CONDITIONAL 178, DEAD 285, ok 128 |
| clip | CONDITIONAL 40, ok 38 |
| codec | ok 4 |

## Not ok

| # | Parameter | Module | Result | Detail |
|---|---|---|---|---|
| 1989 | mband.xover4 | mband | CONDITIONAL | state 3, -32.9 dB |
| 1990 | mband.xover5 | mband | DEAD |  |
| 1994 | mband.limit.attack | mband | DEAD |  |
| 1995 | mband.limit.release | mband | DEAD |  |
| 1996 | mband.limit.stereoLink | mband | DEAD |  |
| 1997 | mband.limit.clean | mband | DEAD |  |
| 1998 | mband.limit.bassHold | mband | DEAD |  |
| 1999 | mband.limit.autoAttack | mband | DEAD |  |
| 2000 | mband.limit.autoRelease | mband | DEAD |  |
| 2006 | mband.b1.gate.mode | mband | DEAD |  |
| 2007 | mband.b1.gate.threshold | mband | DEAD |  |
| 2008 | mband.b1.gate.ratio | mband | DEAD |  |
| 2009 | mband.b1.gate.range | mband | DEAD |  |
| 2010 | mband.b1.gate.knee | mband | DEAD |  |
| 2011 | mband.b1.gate.hysteresis | mband | DEAD |  |
| 2012 | mband.b1.gate.attack | mband | DEAD |  |
| 2013 | mband.b1.gate.hold | mband | DEAD |  |
| 2014 | mband.b1.gate.release | mband | DEAD |  |
| 2015 | mband.b1.gate.detector | mband | DEAD |  |
| 2016 | mband.b1.gate.rmsWindow | mband | DEAD |  |
| 2017 | mband.b1.gate.lookahead | mband | DEAD |  |
| 2018 | mband.b1.gate.stereoLink | mband | DEAD |  |
| 2019 | mband.b1.gate.keySource | mband | DEAD |  |
| 2020 | mband.b1.gate.keyHighPass | mband | DEAD |  |
| 2021 | mband.b1.gate.keyLowPass | mband | DEAD |  |
| 2022 | mband.b1.gate.autoAttack | mband | DEAD |  |
| 2023 | mband.b1.gate.autoRelease | mband | DEAD |  |
| 2024 | mband.b1.gate.keyBoostFreq | mband | DEAD |  |
| 2025 | mband.b1.gate.keyBoost | mband | DEAD |  |
| 2026 | mband.b1.gate.keyBoostQ | mband | DEAD |  |
| 2034 | mband.b1.comp.rmsWindow | mband | CONDITIONAL | state 2, -50.1 dB |
| 2037 | mband.b1.comp.keySource | mband | DEAD |  |
| 2044 | mband.b1.comp.keyBoostFreq | mband | CONDITIONAL | state 4, -95.1 dB |
| 2046 | mband.b1.comp.keyBoostQ | mband | CONDITIONAL | state 2, -74.7 dB |
| 2048 | mband.b1.deexp.threshold | mband | CONDITIONAL | state 2, -3.0 dB |
| 2049 | mband.b1.deexp.ratio | mband | CONDITIONAL | state 2, -13.4 dB |
| 2050 | mband.b1.deexp.range | mband | CONDITIONAL | state 2, -13.4 dB |
| 2051 | mband.b1.deexp.knee | mband | CONDITIONAL | state 2, -48.5 dB |
| 2052 | mband.b1.deexp.floor | mband | CONDITIONAL | state 2, -8.7 dB |
| 2053 | mband.b1.deexp.attack | mband | CONDITIONAL | state 2, -13.4 dB |
| 2054 | mband.b1.deexp.hold | mband | CONDITIONAL | state 2, -49.3 dB |
| 2055 | mband.b1.deexp.release | mband | CONDITIONAL | state 2, -16.1 dB |
| 2056 | mband.b1.deexp.detector | mband | CONDITIONAL | state 2, -14.5 dB |
| 2057 | mband.b1.deexp.detectorWindow | mband | DEAD |  |
| 2058 | mband.b1.deexp.lookahead | mband | CONDITIONAL | state 4, -27.9 dB |
| 2059 | mband.b1.deexp.stereoLink | mband | CONDITIONAL | state 2, -27.1 dB |
| 2060 | mband.b1.deexp.keySource | mband | DEAD |  |
| 2061 | mband.b1.deexp.keyHighPass | mband | CONDITIONAL | state 2, -17.8 dB |
| 2062 | mband.b1.deexp.keyLowPass | mband | CONDITIONAL | state 2, -46.1 dB |
| 2063 | mband.b1.deexp.mix | mband | CONDITIONAL | state 2, -17.8 dB |
| 2064 | mband.b1.deexp.autoAttack | mband | CONDITIONAL | state 2, -25.1 dB |
| 2065 | mband.b1.deexp.autoRelease | mband | DEAD |  |
| 2066 | mband.b1.deexp.keyBoostFreq | mband | CONDITIONAL | state 2, -72.7 dB |
| 2067 | mband.b1.deexp.keyBoost | mband | CONDITIONAL | state 2, -56.8 dB |
| 2068 | mband.b1.deexp.keyBoostQ | mband | CONDITIONAL | state 2, -55.0 dB |
| 2070 | mband.b1.decomp.threshold | mband | CONDITIONAL | state 1, -53.8 dB |
| 2071 | mband.b1.decomp.ratio | mband | DEAD |  |
| 2072 | mband.b1.decomp.range | mband | DEAD |  |
| 2073 | mband.b1.decomp.knee | mband | DEAD |  |
| 2074 | mband.b1.decomp.attack | mband | DEAD |  |
| 2075 | mband.b1.decomp.release | mband | DEAD |  |
| 2076 | mband.b1.decomp.detector | mband | DEAD |  |
| 2077 | mband.b1.decomp.detectorWindow | mband | DEAD |  |
| 2078 | mband.b1.decomp.transientCrest | mband | DEAD |  |
| 2079 | mband.b1.decomp.lookahead | mband | CONDITIONAL | state 4, -72.8 dB |
| 2080 | mband.b1.decomp.stereoLink | mband | DEAD |  |
| 2081 | mband.b1.decomp.keySource | mband | DEAD |  |
| 2082 | mband.b1.decomp.keyHighPass | mband | DEAD |  |
| 2083 | mband.b1.decomp.keyLowPass | mband | DEAD |  |
| 2084 | mband.b1.decomp.mix | mband | DEAD |  |
| 2085 | mband.b1.decomp.ceilingOn | mband | CONDITIONAL | state 1, -17.7 dB |
| 2086 | mband.b1.decomp.ceiling | mband | DEAD |  |
| 2087 | mband.b1.decomp.ceilingType | mband | DEAD |  |
| 2088 | mband.b1.decomp.trim | mband | CONDITIONAL | state 1, -15.3 dB |
| 2089 | mband.b1.decomp.match | mband | DEAD |  |
| 2090 | mband.b1.decomp.matchTarget | mband | DEAD |  |
| 2091 | mband.b1.decomp.autoAttack | mband | DEAD |  |
| 2092 | mband.b1.decomp.autoRelease | mband | DEAD |  |
| 2093 | mband.b1.decomp.keyBoostFreq | mband | DEAD |  |
| 2094 | mband.b1.decomp.keyBoost | mband | DEAD |  |
| 2095 | mband.b1.decomp.keyBoostQ | mband | DEAD |  |
| 2141 | mband.b2.comp.keyBoostQ | mband | DEAD |  |
| 2143 | mband.b2.deexp.threshold | mband | CONDITIONAL | state 2, -21.9 dB |
| 2144 | mband.b2.deexp.ratio | mband | CONDITIONAL | state 2, -28.8 dB |
| 2145 | mband.b2.deexp.range | mband | CONDITIONAL | state 2, -27.6 dB |
| 2146 | mband.b2.deexp.knee | mband | CONDITIONAL | state 2, -39.3 dB |
| 2147 | mband.b2.deexp.floor | mband | CONDITIONAL | state 2, -28.8 dB |
| 2148 | mband.b2.deexp.attack | mband | CONDITIONAL | state 2, -30.5 dB |
| 2149 | mband.b2.deexp.hold | mband | CONDITIONAL | state 2, -81.5 dB |
| 2150 | mband.b2.deexp.release | mband | CONDITIONAL | state 2, -74.1 dB |
| 2151 | mband.b2.deexp.detector | mband | CONDITIONAL | state 2, -28.9 dB |
| 2152 | mband.b2.deexp.detectorWindow | mband | CONDITIONAL | state 2, -29.8 dB |
| 2153 | mband.b2.deexp.lookahead | mband | CONDITIONAL | state 2, -56.6 dB |
| 2154 | mband.b2.deexp.stereoLink | mband | CONDITIONAL | state 2, -49.8 dB |
| 2155 | mband.b2.deexp.keySource | mband | DEAD |  |
| 2156 | mband.b2.deexp.keyHighPass | mband | CONDITIONAL | state 2, -21.9 dB |
| 2157 | mband.b2.deexp.keyLowPass | mband | CONDITIONAL | state 2, -48.6 dB |
| 2158 | mband.b2.deexp.mix | mband | CONDITIONAL | state 2, -22.6 dB |
| 2159 | mband.b2.deexp.autoAttack | mband | CONDITIONAL | state 2, -44.1 dB |
| 2160 | mband.b2.deexp.autoRelease | mband | CONDITIONAL | state 2, -93.3 dB |
| 2161 | mband.b2.deexp.keyBoostFreq | mband | CONDITIONAL | state 2, -82.7 dB |
| 2162 | mband.b2.deexp.keyBoost | mband | CONDITIONAL | state 5, -88.3 dB |
| 2163 | mband.b2.deexp.keyBoostQ | mband | CONDITIONAL | state 2, -84.3 dB |
| 2165 | mband.b2.decomp.threshold | mband | CONDITIONAL | state 2, -16.1 dB |
| 2166 | mband.b2.decomp.ratio | mband | CONDITIONAL | state 1, -29.9 dB |
| 2167 | mband.b2.decomp.range | mband | CONDITIONAL | state 2, -18.6 dB |
| 2168 | mband.b2.decomp.knee | mband | CONDITIONAL | state 2, -26.2 dB |
| 2169 | mband.b2.decomp.attack | mband | CONDITIONAL | state 2, -25.5 dB |
| 2170 | mband.b2.decomp.release | mband | CONDITIONAL | state 2, -24.8 dB |
| 2171 | mband.b2.decomp.detector | mband | CONDITIONAL | state 2, -22.3 dB |
| 2172 | mband.b2.decomp.detectorWindow | mband | CONDITIONAL | state 5, -28.3 dB |
| 2173 | mband.b2.decomp.transientCrest | mband | CONDITIONAL | state 5, -16.0 dB |
| 2174 | mband.b2.decomp.lookahead | mband | CONDITIONAL | state 2, -42.0 dB |
| 2175 | mband.b2.decomp.stereoLink | mband | CONDITIONAL | state 2, -43.1 dB |
| 2176 | mband.b2.decomp.keySource | mband | DEAD |  |
| 2177 | mband.b2.decomp.keyHighPass | mband | CONDITIONAL | state 2, -16.4 dB |
| 2178 | mband.b2.decomp.keyLowPass | mband | CONDITIONAL | state 2, -21.4 dB |
| 2179 | mband.b2.decomp.mix | mband | CONDITIONAL | state 2, -18.6 dB |
| 2180 | mband.b2.decomp.ceilingOn | mband | CONDITIONAL | state 2, -13.8 dB |
| 2181 | mband.b2.decomp.ceiling | mband | CONDITIONAL | state 2, -32.8 dB |
| 2182 | mband.b2.decomp.ceilingType | mband | DEAD |  |
| 2183 | mband.b2.decomp.trim | mband | CONDITIONAL | state 2, -23.6 dB |
| 2184 | mband.b2.decomp.match | mband | CONDITIONAL | state 2, -26.5 dB |
| 2185 | mband.b2.decomp.matchTarget | mband | CONDITIONAL | state 2, -38.4 dB |
| 2186 | mband.b2.decomp.autoAttack | mband | DEAD |  |
| 2187 | mband.b2.decomp.autoRelease | mband | DEAD |  |
| 2188 | mband.b2.decomp.keyBoostFreq | mband | DEAD |  |
| 2189 | mband.b2.decomp.keyBoost | mband | DEAD |  |
| 2190 | mband.b2.decomp.keyBoostQ | mband | DEAD |  |
| 2196 | mband.b3.gate.mode | mband | CONDITIONAL | state 1, -81.0 dB |
| 2197 | mband.b3.gate.threshold | mband | CONDITIONAL | state 1, -1.0 dB |
| 2198 | mband.b3.gate.ratio | mband | CONDITIONAL | state 4, -30.2 dB |
| 2199 | mband.b3.gate.range | mband | CONDITIONAL | state 1, -0.6 dB |
| 2200 | mband.b3.gate.knee | mband | CONDITIONAL | state 4, -37.3 dB |
| 2201 | mband.b3.gate.hysteresis | mband | CONDITIONAL | state 3, -34.8 dB |
| 2202 | mband.b3.gate.attack | mband | CONDITIONAL | state 1, -0.6 dB |
| 2203 | mband.b3.gate.hold | mband | CONDITIONAL | state 2, -21.2 dB |
| 2204 | mband.b3.gate.release | mband | CONDITIONAL | state 3, -52.8 dB |
| 2205 | mband.b3.gate.detector | mband | CONDITIONAL | state 1, -12.3 dB |
| 2206 | mband.b3.gate.rmsWindow | mband | CONDITIONAL | state 1, -12.9 dB |
| 2207 | mband.b3.gate.lookahead | mband | CONDITIONAL | state 1, -43.9 dB |
| 2208 | mband.b3.gate.stereoLink | mband | CONDITIONAL | state 2, -80.4 dB |
| 2209 | mband.b3.gate.keySource | mband | DEAD |  |
| 2210 | mband.b3.gate.keyHighPass | mband | CONDITIONAL | state 1, -69.7 dB |
| 2211 | mband.b3.gate.keyLowPass | mband | CONDITIONAL | state 1, -43.3 dB |
| 2212 | mband.b3.gate.autoAttack | mband | CONDITIONAL | state 1, -19.8 dB |
| 2213 | mband.b3.gate.autoRelease | mband | CONDITIONAL | state 3, -64.1 dB |
| 2214 | mband.b3.gate.keyBoostFreq | mband | CONDITIONAL | state 1, -83.7 dB |
| 2215 | mband.b3.gate.keyBoost | mband | CONDITIONAL | state 1, -83.7 dB |
| 2216 | mband.b3.gate.keyBoostQ | mband | CONDITIONAL | state 1, -62.9 dB |
| 2224 | mband.b3.comp.rmsWindow | mband | CONDITIONAL | state 4, -37.1 dB |
| 2227 | mband.b3.comp.keySource | mband | DEAD |  |
| 2234 | mband.b3.comp.keyBoostFreq | mband | CONDITIONAL | state 3, -35.2 dB |
| 2236 | mband.b3.comp.keyBoostQ | mband | CONDITIONAL | state 3, -35.1 dB |
| 2238 | mband.b3.deexp.threshold | mband | CONDITIONAL | state 3, -42.5 dB |
| 2239 | mband.b3.deexp.ratio | mband | CONDITIONAL | state 4, -40.9 dB |
| 2240 | mband.b3.deexp.range | mband | CONDITIONAL | state 4, -40.9 dB |
| 2241 | mband.b3.deexp.knee | mband | CONDITIONAL | state 4, -47.2 dB |
| 2242 | mband.b3.deexp.floor | mband | CONDITIONAL | state 3, -88.7 dB |
| 2243 | mband.b3.deexp.attack | mband | CONDITIONAL | state 4, -41.6 dB |
| 2244 | mband.b3.deexp.hold | mband | CONDITIONAL | state 4, -84.3 dB |
| 2245 | mband.b3.deexp.release | mband | CONDITIONAL | state 4, -78.5 dB |
| 2246 | mband.b3.deexp.detector | mband | CONDITIONAL | state 4, -40.9 dB |
| 2247 | mband.b3.deexp.detectorWindow | mband | CONDITIONAL | state 4, -40.9 dB |
| 2248 | mband.b3.deexp.lookahead | mband | CONDITIONAL | state 2, -90.1 dB |
| 2249 | mband.b3.deexp.stereoLink | mband | CONDITIONAL | state 4, -57.9 dB |
| 2250 | mband.b3.deexp.keySource | mband | DEAD |  |
| 2251 | mband.b3.deexp.keyHighPass | mband | CONDITIONAL | state 4, -37.2 dB |
| 2252 | mband.b3.deexp.keyLowPass | mband | CONDITIONAL | state 4, -35.9 dB |
| 2253 | mband.b3.deexp.mix | mband | CONDITIONAL | state 4, -40.9 dB |
| 2254 | mband.b3.deexp.autoAttack | mband | CONDITIONAL | state 4, -49.9 dB |
| 2255 | mband.b3.deexp.autoRelease | mband | CONDITIONAL | state 4, -95.7 dB |
| 2256 | mband.b3.deexp.keyBoostFreq | mband | CONDITIONAL | state 4, -89.6 dB |
| 2257 | mband.b3.deexp.keyBoost | mband | CONDITIONAL | state 4, -77.7 dB |
| 2258 | mband.b3.deexp.keyBoostQ | mband | CONDITIONAL | state 4, -43.2 dB |
| 2260 | mband.b3.decomp.threshold | mband | CONDITIONAL | state 3, -46.9 dB |
| 2261 | mband.b3.decomp.ratio | mband | CONDITIONAL | state 5, -40.2 dB |
| 2262 | mband.b3.decomp.range | mband | CONDITIONAL | state 5, -49.2 dB |
| 2263 | mband.b3.decomp.knee | mband | CONDITIONAL | state 5, -49.2 dB |
| 2264 | mband.b3.decomp.attack | mband | CONDITIONAL | state 5, -62.2 dB |
| 2265 | mband.b3.decomp.release | mband | CONDITIONAL | state 5, -84.1 dB |
| 2266 | mband.b3.decomp.detector | mband | CONDITIONAL | state 5, -37.7 dB |
| 2267 | mband.b3.decomp.detectorWindow | mband | CONDITIONAL | state 5, -45.0 dB |
| 2268 | mband.b3.decomp.transientCrest | mband | DEAD |  |
| 2269 | mband.b3.decomp.lookahead | mband | CONDITIONAL | state 2, -64.1 dB |
| 2270 | mband.b3.decomp.stereoLink | mband | CONDITIONAL | state 5, -75.8 dB |
| 2271 | mband.b3.decomp.keySource | mband | DEAD |  |
| 2272 | mband.b3.decomp.keyHighPass | mband | CONDITIONAL | state 5, -43.0 dB |
| 2273 | mband.b3.decomp.keyLowPass | mband | CONDITIONAL | state 5, -49.2 dB |
| 2274 | mband.b3.decomp.mix | mband | CONDITIONAL | state 5, -47.1 dB |
| 2275 | mband.b3.decomp.ceilingOn | mband | CONDITIONAL | state 3, -31.7 dB |
| 2276 | mband.b3.decomp.ceiling | mband | CONDITIONAL | state 5, -36.8 dB |
| 2277 | mband.b3.decomp.ceilingType | mband | DEAD |  |
| 2278 | mband.b3.decomp.trim | mband | CONDITIONAL | state 3, -19.2 dB |
| 2279 | mband.b3.decomp.match | mband | CONDITIONAL | state 3, -10.3 dB |
| 2280 | mband.b3.decomp.matchTarget | mband | CONDITIONAL | state 3, -33.7 dB |
| 2281 | mband.b3.decomp.autoAttack | mband | CONDITIONAL | state 5, -78.2 dB |
| 2282 | mband.b3.decomp.autoRelease | mband | DEAD |  |
| 2283 | mband.b3.decomp.keyBoostFreq | mband | DEAD |  |
| 2284 | mband.b3.decomp.keyBoost | mband | CONDITIONAL | state 5, -97.3 dB |
| 2285 | mband.b3.decomp.keyBoostQ | mband | CONDITIONAL | state 5, -77.3 dB |
| 2291 | mband.b4.gate.mode | mband | CONDITIONAL | state 2, -84.4 dB |
| 2292 | mband.b4.gate.threshold | mband | CONDITIONAL | state 2, -17.7 dB |
| 2293 | mband.b4.gate.ratio | mband | CONDITIONAL | state 2, -41.2 dB |
| 2294 | mband.b4.gate.range | mband | CONDITIONAL | state 2, 3.1 dB |
| 2295 | mband.b4.gate.knee | mband | CONDITIONAL | state 2, -84.4 dB |
| 2296 | mband.b4.gate.hysteresis | mband | CONDITIONAL | state 2, -84.3 dB |
| 2297 | mband.b4.gate.attack | mband | CONDITIONAL | state 2, -23.0 dB |
| 2298 | mband.b4.gate.hold | mband | CONDITIONAL | state 2, -26.2 dB |
| 2299 | mband.b4.gate.release | mband | CONDITIONAL | state 2, -17.1 dB |
| 2300 | mband.b4.gate.detector | mband | CONDITIONAL | state 2, -41.7 dB |
| 2301 | mband.b4.gate.rmsWindow | mband | DEAD |  |
| 2302 | mband.b4.gate.lookahead | mband | CONDITIONAL | state 4, -56.3 dB |
| 2303 | mband.b4.gate.stereoLink | mband | DEAD |  |
| 2304 | mband.b4.gate.keySource | mband | DEAD |  |
| 2305 | mband.b4.gate.keyHighPass | mband | DEAD |  |
| 2306 | mband.b4.gate.keyLowPass | mband | DEAD |  |
| 2307 | mband.b4.gate.autoAttack | mband | DEAD |  |
| 2308 | mband.b4.gate.autoRelease | mband | DEAD |  |
| 2309 | mband.b4.gate.keyBoostFreq | mband | DEAD |  |
| 2310 | mband.b4.gate.keyBoost | mband | DEAD |  |
| 2311 | mband.b4.gate.keyBoostQ | mband | DEAD |  |
| 2319 | mband.b4.comp.rmsWindow | mband | DEAD |  |
| 2322 | mband.b4.comp.keySource | mband | DEAD |  |
| 2329 | mband.b4.comp.keyBoostFreq | mband | DEAD |  |
| 2331 | mband.b4.comp.keyBoostQ | mband | DEAD |  |
| 2333 | mband.b4.deexp.threshold | mband | CONDITIONAL | state 1, -30.4 dB |
| 2334 | mband.b4.deexp.ratio | mband | CONDITIONAL | state 1, -30.4 dB |
| 2335 | mband.b4.deexp.range | mband | CONDITIONAL | state 1, -19.1 dB |
| 2336 | mband.b4.deexp.knee | mband | CONDITIONAL | state 1, -36.1 dB |
| 2337 | mband.b4.deexp.floor | mband | CONDITIONAL | state 1, -30.4 dB |
| 2338 | mband.b4.deexp.attack | mband | CONDITIONAL | state 1, -32.3 dB |
| 2339 | mband.b4.deexp.hold | mband | CONDITIONAL | state 1, -54.3 dB |
| 2340 | mband.b4.deexp.release | mband | CONDITIONAL | state 1, -32.7 dB |
| 2341 | mband.b4.deexp.detector | mband | CONDITIONAL | state 3, -17.9 dB |
| 2342 | mband.b4.deexp.detectorWindow | mband | CONDITIONAL | state 3, -17.9 dB |
| 2343 | mband.b4.deexp.lookahead | mband | CONDITIONAL | state 3, -18.4 dB |
| 2344 | mband.b4.deexp.stereoLink | mband | CONDITIONAL | state 3, -26.7 dB |
| 2345 | mband.b4.deexp.keySource | mband | DEAD |  |
| 2346 | mband.b4.deexp.keyHighPass | mband | CONDITIONAL | state 3, -59.8 dB |
| 2347 | mband.b4.deexp.keyLowPass | mband | CONDITIONAL | state 3, -18.3 dB |
| 2348 | mband.b4.deexp.mix | mband | CONDITIONAL | state 3, -11.1 dB |
| 2349 | mband.b4.deexp.autoAttack | mband | CONDITIONAL | state 3, -20.4 dB |
| 2350 | mband.b4.deexp.autoRelease | mband | DEAD |  |
| 2351 | mband.b4.deexp.keyBoostFreq | mband | CONDITIONAL | state 3, -20.4 dB |
| 2352 | mband.b4.deexp.keyBoost | mband | CONDITIONAL | state 3, -18.8 dB |
| 2353 | mband.b4.deexp.keyBoostQ | mband | CONDITIONAL | state 3, -20.4 dB |
| 2355 | mband.b4.decomp.threshold | mband | CONDITIONAL | state 3, -13.3 dB |
| 2356 | mband.b4.decomp.ratio | mband | CONDITIONAL | state 3, -13.3 dB |
| 2357 | mband.b4.decomp.range | mband | CONDITIONAL | state 3, -13.3 dB |
| 2358 | mband.b4.decomp.knee | mband | CONDITIONAL | state 3, -55.8 dB |
| 2359 | mband.b4.decomp.attack | mband | CONDITIONAL | state 3, -16.7 dB |
| 2360 | mband.b4.decomp.release | mband | CONDITIONAL | state 3, -25.2 dB |
| 2361 | mband.b4.decomp.detector | mband | CONDITIONAL | state 3, -13.5 dB |
| 2362 | mband.b4.decomp.detectorWindow | mband | DEAD |  |
| 2363 | mband.b4.decomp.transientCrest | mband | DEAD |  |
| 2364 | mband.b4.decomp.lookahead | mband | CONDITIONAL | state 3, -16.8 dB |
| 2365 | mband.b4.decomp.stereoLink | mband | CONDITIONAL | state 3, -28.3 dB |
| 2366 | mband.b4.decomp.keySource | mband | DEAD |  |
| 2367 | mband.b4.decomp.keyHighPass | mband | CONDITIONAL | state 3, -36.7 dB |
| 2368 | mband.b4.decomp.keyLowPass | mband | CONDITIONAL | state 3, -13.3 dB |
| 2369 | mband.b4.decomp.mix | mband | CONDITIONAL | state 3, -13.3 dB |
| 2370 | mband.b4.decomp.ceilingOn | mband | CONDITIONAL | state 3, -43.4 dB |
| 2371 | mband.b4.decomp.ceiling | mband | DEAD |  |
| 2372 | mband.b4.decomp.ceilingType | mband | DEAD |  |
| 2373 | mband.b4.decomp.trim | mband | CONDITIONAL | state 3, -1.2 dB |
| 2374 | mband.b4.decomp.match | mband | CONDITIONAL | state 3, -13.3 dB |
| 2375 | mband.b4.decomp.matchTarget | mband | DEAD |  |
| 2376 | mband.b4.decomp.autoAttack | mband | CONDITIONAL | state 3, -15.7 dB |
| 2377 | mband.b4.decomp.autoRelease | mband | DEAD |  |
| 2378 | mband.b4.decomp.keyBoostFreq | mband | CONDITIONAL | state 3, -17.6 dB |
| 2379 | mband.b4.decomp.keyBoost | mband | CONDITIONAL | state 3, -14.9 dB |
| 2380 | mband.b4.decomp.keyBoostQ | mband | CONDITIONAL | state 3, -16.7 dB |
| 2381 | mband.b5.gain | mband | DEAD |  |
| 2382 | mband.b5.solo | mband | DEAD |  |
| 2383 | mband.b5.mute | mband | DEAD |  |
| 2384 | mband.b5.bypass | mband | DEAD |  |
| 2385 | mband.b5.gate.on | mband | DEAD |  |
| 2386 | mband.b5.gate.mode | mband | DEAD |  |
| 2387 | mband.b5.gate.threshold | mband | DEAD |  |
| 2388 | mband.b5.gate.ratio | mband | DEAD |  |
| 2389 | mband.b5.gate.range | mband | DEAD |  |
| 2390 | mband.b5.gate.knee | mband | DEAD |  |
| 2391 | mband.b5.gate.hysteresis | mband | DEAD |  |
| 2392 | mband.b5.gate.attack | mband | DEAD |  |
| 2393 | mband.b5.gate.hold | mband | DEAD |  |
| 2394 | mband.b5.gate.release | mband | DEAD |  |
| 2395 | mband.b5.gate.detector | mband | DEAD |  |
| 2396 | mband.b5.gate.rmsWindow | mband | DEAD |  |
| 2397 | mband.b5.gate.lookahead | mband | DEAD |  |
| 2398 | mband.b5.gate.stereoLink | mband | DEAD |  |
| 2399 | mband.b5.gate.keySource | mband | DEAD |  |
| 2400 | mband.b5.gate.keyHighPass | mband | DEAD |  |
| 2401 | mband.b5.gate.keyLowPass | mband | DEAD |  |
| 2402 | mband.b5.gate.autoAttack | mband | DEAD |  |
| 2403 | mband.b5.gate.autoRelease | mband | DEAD |  |
| 2404 | mband.b5.gate.keyBoostFreq | mband | DEAD |  |
| 2405 | mband.b5.gate.keyBoost | mband | DEAD |  |
| 2406 | mband.b5.gate.keyBoostQ | mband | DEAD |  |
| 2407 | mband.b5.comp.on | mband | DEAD |  |
| 2408 | mband.b5.comp.threshold | mband | DEAD |  |
| 2409 | mband.b5.comp.ratio | mband | DEAD |  |
| 2410 | mband.b5.comp.knee | mband | DEAD |  |
| 2411 | mband.b5.comp.attack | mband | DEAD |  |
| 2412 | mband.b5.comp.release | mband | DEAD |  |
| 2413 | mband.b5.comp.detector | mband | DEAD |  |
| 2414 | mband.b5.comp.rmsWindow | mband | DEAD |  |
| 2415 | mband.b5.comp.lookahead | mband | DEAD |  |
| 2416 | mband.b5.comp.stereoLink | mband | DEAD |  |
| 2417 | mband.b5.comp.keySource | mband | DEAD |  |
| 2418 | mband.b5.comp.keyHighPass | mband | DEAD |  |
| 2419 | mband.b5.comp.keyLowPass | mband | DEAD |  |
| 2420 | mband.b5.comp.makeup | mband | DEAD |  |
| 2421 | mband.b5.comp.mix | mband | DEAD |  |
| 2422 | mband.b5.comp.autoAttack | mband | DEAD |  |
| 2423 | mband.b5.comp.autoRelease | mband | DEAD |  |
| 2424 | mband.b5.comp.keyBoostFreq | mband | DEAD |  |
| 2425 | mband.b5.comp.keyBoost | mband | DEAD |  |
| 2426 | mband.b5.comp.keyBoostQ | mband | DEAD |  |
| 2427 | mband.b5.deexp.on | mband | DEAD |  |
| 2428 | mband.b5.deexp.threshold | mband | DEAD |  |
| 2429 | mband.b5.deexp.ratio | mband | DEAD |  |
| 2430 | mband.b5.deexp.range | mband | DEAD |  |
| 2431 | mband.b5.deexp.knee | mband | DEAD |  |
| 2432 | mband.b5.deexp.floor | mband | DEAD |  |
| 2433 | mband.b5.deexp.attack | mband | DEAD |  |
| 2434 | mband.b5.deexp.hold | mband | DEAD |  |
| 2435 | mband.b5.deexp.release | mband | DEAD |  |
| 2436 | mband.b5.deexp.detector | mband | DEAD |  |
| 2437 | mband.b5.deexp.detectorWindow | mband | DEAD |  |
| 2438 | mband.b5.deexp.lookahead | mband | DEAD |  |
| 2439 | mband.b5.deexp.stereoLink | mband | DEAD |  |
| 2440 | mband.b5.deexp.keySource | mband | DEAD |  |
| 2441 | mband.b5.deexp.keyHighPass | mband | DEAD |  |
| 2442 | mband.b5.deexp.keyLowPass | mband | DEAD |  |
| 2443 | mband.b5.deexp.mix | mband | DEAD |  |
| 2444 | mband.b5.deexp.autoAttack | mband | DEAD |  |
| 2445 | mband.b5.deexp.autoRelease | mband | DEAD |  |
| 2446 | mband.b5.deexp.keyBoostFreq | mband | DEAD |  |
| 2447 | mband.b5.deexp.keyBoost | mband | DEAD |  |
| 2448 | mband.b5.deexp.keyBoostQ | mband | DEAD |  |
| 2449 | mband.b5.decomp.on | mband | DEAD |  |
| 2450 | mband.b5.decomp.threshold | mband | DEAD |  |
| 2451 | mband.b5.decomp.ratio | mband | DEAD |  |
| 2452 | mband.b5.decomp.range | mband | DEAD |  |
| 2453 | mband.b5.decomp.knee | mband | DEAD |  |
| 2454 | mband.b5.decomp.attack | mband | DEAD |  |
| 2455 | mband.b5.decomp.release | mband | DEAD |  |
| 2456 | mband.b5.decomp.detector | mband | DEAD |  |
| 2457 | mband.b5.decomp.detectorWindow | mband | DEAD |  |
| 2458 | mband.b5.decomp.transientCrest | mband | DEAD |  |
| 2459 | mband.b5.decomp.lookahead | mband | DEAD |  |
| 2460 | mband.b5.decomp.stereoLink | mband | DEAD |  |
| 2461 | mband.b5.decomp.keySource | mband | DEAD |  |
| 2462 | mband.b5.decomp.keyHighPass | mband | DEAD |  |
| 2463 | mband.b5.decomp.keyLowPass | mband | DEAD |  |
| 2464 | mband.b5.decomp.mix | mband | DEAD |  |
| 2465 | mband.b5.decomp.ceilingOn | mband | DEAD |  |
| 2466 | mband.b5.decomp.ceiling | mband | DEAD |  |
| 2467 | mband.b5.decomp.ceilingType | mband | DEAD |  |
| 2468 | mband.b5.decomp.trim | mband | DEAD |  |
| 2469 | mband.b5.decomp.match | mband | DEAD |  |
| 2470 | mband.b5.decomp.matchTarget | mband | DEAD |  |
| 2471 | mband.b5.decomp.autoAttack | mband | DEAD |  |
| 2472 | mband.b5.decomp.autoRelease | mband | DEAD |  |
| 2473 | mband.b5.decomp.keyBoostFreq | mband | DEAD |  |
| 2474 | mband.b5.decomp.keyBoost | mband | DEAD |  |
| 2475 | mband.b5.decomp.keyBoostQ | mband | DEAD |  |
| 2476 | mband.b6.gain | mband | DEAD |  |
| 2477 | mband.b6.solo | mband | DEAD |  |
| 2478 | mband.b6.mute | mband | DEAD |  |
| 2479 | mband.b6.bypass | mband | DEAD |  |
| 2480 | mband.b6.gate.on | mband | DEAD |  |
| 2481 | mband.b6.gate.mode | mband | DEAD |  |
| 2482 | mband.b6.gate.threshold | mband | DEAD |  |
| 2483 | mband.b6.gate.ratio | mband | DEAD |  |
| 2484 | mband.b6.gate.range | mband | DEAD |  |
| 2485 | mband.b6.gate.knee | mband | DEAD |  |
| 2486 | mband.b6.gate.hysteresis | mband | DEAD |  |
| 2487 | mband.b6.gate.attack | mband | DEAD |  |
| 2488 | mband.b6.gate.hold | mband | DEAD |  |
| 2489 | mband.b6.gate.release | mband | DEAD |  |
| 2490 | mband.b6.gate.detector | mband | DEAD |  |
| 2491 | mband.b6.gate.rmsWindow | mband | DEAD |  |
| 2492 | mband.b6.gate.lookahead | mband | DEAD |  |
| 2493 | mband.b6.gate.stereoLink | mband | DEAD |  |
| 2494 | mband.b6.gate.keySource | mband | DEAD |  |
| 2495 | mband.b6.gate.keyHighPass | mband | DEAD |  |
| 2496 | mband.b6.gate.keyLowPass | mband | DEAD |  |
| 2497 | mband.b6.gate.autoAttack | mband | DEAD |  |
| 2498 | mband.b6.gate.autoRelease | mband | DEAD |  |
| 2499 | mband.b6.gate.keyBoostFreq | mband | DEAD |  |
| 2500 | mband.b6.gate.keyBoost | mband | DEAD |  |
| 2501 | mband.b6.gate.keyBoostQ | mband | DEAD |  |
| 2502 | mband.b6.comp.on | mband | DEAD |  |
| 2503 | mband.b6.comp.threshold | mband | DEAD |  |
| 2504 | mband.b6.comp.ratio | mband | DEAD |  |
| 2505 | mband.b6.comp.knee | mband | DEAD |  |
| 2506 | mband.b6.comp.attack | mband | DEAD |  |
| 2507 | mband.b6.comp.release | mband | DEAD |  |
| 2508 | mband.b6.comp.detector | mband | DEAD |  |
| 2509 | mband.b6.comp.rmsWindow | mband | DEAD |  |
| 2510 | mband.b6.comp.lookahead | mband | DEAD |  |
| 2511 | mband.b6.comp.stereoLink | mband | DEAD |  |
| 2512 | mband.b6.comp.keySource | mband | DEAD |  |
| 2513 | mband.b6.comp.keyHighPass | mband | DEAD |  |
| 2514 | mband.b6.comp.keyLowPass | mband | DEAD |  |
| 2515 | mband.b6.comp.makeup | mband | DEAD |  |
| 2516 | mband.b6.comp.mix | mband | DEAD |  |
| 2517 | mband.b6.comp.autoAttack | mband | DEAD |  |
| 2518 | mband.b6.comp.autoRelease | mband | DEAD |  |
| 2519 | mband.b6.comp.keyBoostFreq | mband | DEAD |  |
| 2520 | mband.b6.comp.keyBoost | mband | DEAD |  |
| 2521 | mband.b6.comp.keyBoostQ | mband | DEAD |  |
| 2522 | mband.b6.deexp.on | mband | DEAD |  |
| 2523 | mband.b6.deexp.threshold | mband | DEAD |  |
| 2524 | mband.b6.deexp.ratio | mband | DEAD |  |
| 2525 | mband.b6.deexp.range | mband | DEAD |  |
| 2526 | mband.b6.deexp.knee | mband | DEAD |  |
| 2527 | mband.b6.deexp.floor | mband | DEAD |  |
| 2528 | mband.b6.deexp.attack | mband | DEAD |  |
| 2529 | mband.b6.deexp.hold | mband | DEAD |  |
| 2530 | mband.b6.deexp.release | mband | DEAD |  |
| 2531 | mband.b6.deexp.detector | mband | DEAD |  |
| 2532 | mband.b6.deexp.detectorWindow | mband | DEAD |  |
| 2533 | mband.b6.deexp.lookahead | mband | DEAD |  |
| 2534 | mband.b6.deexp.stereoLink | mband | DEAD |  |
| 2535 | mband.b6.deexp.keySource | mband | DEAD |  |
| 2536 | mband.b6.deexp.keyHighPass | mband | DEAD |  |
| 2537 | mband.b6.deexp.keyLowPass | mband | DEAD |  |
| 2538 | mband.b6.deexp.mix | mband | DEAD |  |
| 2539 | mband.b6.deexp.autoAttack | mband | DEAD |  |
| 2540 | mband.b6.deexp.autoRelease | mband | DEAD |  |
| 2541 | mband.b6.deexp.keyBoostFreq | mband | DEAD |  |
| 2542 | mband.b6.deexp.keyBoost | mband | DEAD |  |
| 2543 | mband.b6.deexp.keyBoostQ | mband | DEAD |  |
| 2544 | mband.b6.decomp.on | mband | DEAD |  |
| 2545 | mband.b6.decomp.threshold | mband | DEAD |  |
| 2546 | mband.b6.decomp.ratio | mband | DEAD |  |
| 2547 | mband.b6.decomp.range | mband | DEAD |  |
| 2548 | mband.b6.decomp.knee | mband | DEAD |  |
| 2549 | mband.b6.decomp.attack | mband | DEAD |  |
| 2550 | mband.b6.decomp.release | mband | DEAD |  |
| 2551 | mband.b6.decomp.detector | mband | DEAD |  |
| 2552 | mband.b6.decomp.detectorWindow | mband | DEAD |  |
| 2553 | mband.b6.decomp.transientCrest | mband | DEAD |  |
| 2554 | mband.b6.decomp.lookahead | mband | DEAD |  |
| 2555 | mband.b6.decomp.stereoLink | mband | DEAD |  |
| 2556 | mband.b6.decomp.keySource | mband | DEAD |  |
| 2557 | mband.b6.decomp.keyHighPass | mband | DEAD |  |
| 2558 | mband.b6.decomp.keyLowPass | mband | DEAD |  |
| 2559 | mband.b6.decomp.mix | mband | DEAD |  |
| 2560 | mband.b6.decomp.ceilingOn | mband | DEAD |  |
| 2561 | mband.b6.decomp.ceiling | mband | DEAD |  |
| 2562 | mband.b6.decomp.ceilingType | mband | DEAD |  |
| 2563 | mband.b6.decomp.trim | mband | DEAD |  |
| 2564 | mband.b6.decomp.match | mband | DEAD |  |
| 2565 | mband.b6.decomp.matchTarget | mband | DEAD |  |
| 2566 | mband.b6.decomp.autoAttack | mband | DEAD |  |
| 2567 | mband.b6.decomp.autoRelease | mband | DEAD |  |
| 2568 | mband.b6.decomp.keyBoostFreq | mband | DEAD |  |
| 2569 | mband.b6.decomp.keyBoost | mband | DEAD |  |
| 2570 | mband.b6.decomp.keyBoostQ | mband | DEAD |  |
| 2581 | clip.xover4 | clip | CONDITIONAL | state 2, -11.6 dB |
| 2582 | clip.xover5 | clip | CONDITIONAL | state 2, -11.6 dB |
| 2585 | clip.character | clip | CONDITIONAL | state 5, -49.8 dB |
| 2586 | clip.blend | clip | CONDITIONAL | state 1, -38.6 dB |
| 2587 | clip.mix | clip | CONDITIONAL | state 1, -28.0 dB |
| 2588 | clip.singleDrive | clip | CONDITIONAL | state 1, -32.5 dB |
| 2589 | clip.singleCeiling | clip | CONDITIONAL | state 1, -36.8 dB |
| 2592 | clip.aa | clip | CONDITIONAL | state 3, -52.2 dB |
| 2595 | clip.curve1 | clip | CONDITIONAL | state 2, -17.3 dB |
| 2596 | clip.curve2 | clip | CONDITIONAL | state 2, -19.8 dB |
| 2597 | clip.curve3 | clip | CONDITIONAL | state 2, -19.6 dB |
| 2598 | clip.curve4 | clip | CONDITIONAL | state 2, -19.6 dB |
| 2599 | clip.curve5 | clip | CONDITIONAL | state 2, -19.3 dB |
| 2600 | clip.curve6 | clip | CONDITIONAL | state 2, -18.8 dB |
| 2601 | clip.curve7 | clip | CONDITIONAL | state 2, -20.7 dB |
| 2602 | clip.curve8 | clip | CONDITIONAL | state 2, -21.7 dB |
| 2603 | clip.curve9 | clip | CONDITIONAL | state 2, -22.2 dB |
| 2604 | clip.curve10 | clip | CONDITIONAL | state 2, -22.4 dB |
| 2605 | clip.curve11 | clip | CONDITIONAL | state 2, -21.9 dB |
| 2606 | clip.curve12 | clip | CONDITIONAL | state 2, -20.9 dB |
| 2607 | clip.curve13 | clip | CONDITIONAL | state 2, -25.2 dB |
| 2608 | clip.curve14 | clip | CONDITIONAL | state 2, -20.2 dB |
| 2609 | clip.curve15 | clip | CONDITIONAL | state 2, -22.9 dB |
| 2610 | clip.curve16 | clip | CONDITIONAL | state 2, -18.5 dB |
| 2619 | clip.b1.bypass | clip | CONDITIONAL | state 1, -41.0 dB |
| 2625 | clip.b2.bypass | clip | CONDITIONAL | state 2, -21.3 dB |
| 2631 | clip.b3.bypass | clip | CONDITIONAL | state 2, -18.9 dB |
| 2637 | clip.b4.bypass | clip | CONDITIONAL | state 2, -22.4 dB |
| 2638 | clip.b5.drive | clip | CONDITIONAL | state 2, -32.7 dB |
| 2639 | clip.b5.ceiling | clip | CONDITIONAL | state 2, -21.8 dB |
| 2640 | clip.b5.gain | clip | CONDITIONAL | state 2, -14.4 dB |
| 2641 | clip.b5.solo | clip | CONDITIONAL | state 2, -16.8 dB |
| 2642 | clip.b5.mute | clip | CONDITIONAL | state 2, -31.2 dB |
| 2643 | clip.b5.bypass | clip | CONDITIONAL | state 2, -31.6 dB |
| 2644 | clip.b6.drive | clip | CONDITIONAL | state 2, -20.1 dB |
| 2645 | clip.b6.ceiling | clip | CONDITIONAL | state 2, -16.9 dB |
| 2646 | clip.b6.gain | clip | CONDITIONAL | state 2, -14.3 dB |
| 2647 | clip.b6.solo | clip | CONDITIONAL | state 2, -16.3 dB |
| 2648 | clip.b6.mute | clip | CONDITIONAL | state 2, -16.8 dB |
| 2649 | clip.b6.bypass | clip | CONDITIONAL | state 2, -17.4 dB |
