#!/usr/bin/env python3
"""What the listening examples contain, in numbers: for each song and for Other alone and the full mix, the level
of each Unmask state against the same passage with the tool off, in the first 6 s (singer silent) and the last 8 s
(singer singing), as rms change and as the deepest 85 ms window.
  listen_numbers.py LISTEN_DIR"""
import glob
import os
import sys

import numpy as np

D = sys.argv[1]
RATE = 48000


def read24(path):
    raw = open(path, "rb").read()
    pos, ch = 12, 2
    while pos < len(raw):
        cid, size = raw[pos:pos + 4], int.from_bytes(raw[pos + 4:pos + 8], "little")
        if cid == b"fmt ":
            ch = int.from_bytes(raw[pos + 10:pos + 12], "little")
        if cid == b"data":
            b = np.frombuffer(raw[pos + 8:pos + 8 + size], np.uint8).reshape(-1, 3)
            v = b[:, 0].astype(np.int32) | (b[:, 1].astype(np.int32) << 8) | (b[:, 2].astype(np.int32) << 16)
            return (np.where(v >= 1 << 23, v - (1 << 24), v) / 8388608.0).reshape(-1, ch).T
        pos += 8 + size + (size & 1)


def db_rms(x):
    return 10 * np.log10(max(float((x ** 2).mean()), 1e-20))


for song in sorted({os.path.basename(p).split("_")[0] for p in glob.glob(f"{D}/*.wav")}):
    for variant in ("other", "mix"):
        base = read24(f"{D}/{song}_{variant}_0_tool-off.wav")
        n = base.shape[1]
        parts = {"first 6 s (singer silent)": (0, 6 * RATE), "last 8 s (singer sings)": (6 * RATE, n)}
        print(f"{song} {variant}: tool off level " + ", ".join(f"{k} {db_rms(base[:, a:b]):.1f} dBFS" for k, (a, b) in parts.items()))
        for path in sorted(glob.glob(f"{D}/{song}_{variant}_[1-9]_*.wav")):
            y = read24(path)
            row = []
            for k, (a, b) in parts.items():
                change = db_rms(y[:, a:b]) - db_rms(base[:, a:b])
                win = 4096
                w = [db_rms(y[:, i:i + win]) - db_rms(base[:, i:i + win]) for i in range(a, b - win, win) if db_rms(base[:, i:i + win]) > -80]
                row.append(f"{k}: {change:+.2f} dB (deepest 85 ms {min(w):+.1f})")
            print(f"   {os.path.basename(path)[len(song) + len(variant) + 2:-4]:32} " + " | ".join(row))
