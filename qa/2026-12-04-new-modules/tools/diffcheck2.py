#!/usr/bin/env python3
"""Where Difference and codec-dry disagree: is the codec render clipped at full scale there?"""
import numpy as np

import hostlib as H

D = H.QA + "/host/codec/"
dry = H.read(D + "dry.wav")[0]
for name in ("Opus", "Vorbis", "MP3", "AAC"):
    out = H.read(D + name + ".wav")[0]
    diff = H.read(D + name + "-difference.wav")[0]
    n = min(len(dry), len(out), len(diff))
    x, c, d = dry[:n], out[:n], diff[:n]
    bad = np.any(np.abs(d - (c - x)) > 10 ** (-100 / 20), axis=1)
    full = np.any(np.abs(c) >= 1 - 2 ** -22, axis=1)
    print("%-6s dry peak %5.1f, codec render peak %5.1f dBFS | samples that disagree %d, of them with the codec "
          "render at full scale %d | codec samples at full scale %d | disagreement outside full scale: peak %6.1f dBFS"
          % (name, H.peak(x), H.peak(c), bad.sum(), (bad & full).sum(), full.sum(),
             H.peak((d - (c - x))[~full])))
