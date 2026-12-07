#!/usr/bin/env python3
"""Sets the keyed tools' outputs of two builds side by side (tools/h7probe h7regress: 3769584 = results/keys-h6, dc2a558 = results/keys-h7):
bit equal, or how far apart (largest sample difference in dBFS, after the reported latencies; a latency that differs is told)."""
import glob
import os
import struct
import sys

import numpy as np

CASES = ["compressor on vocals", "compressor behind a Suppressor", "Dynamics Restore on drums", "Dynamics Restore behind PrecisionEQ",
         "Multiband on drums", "Multiband behind PrecisionEQ", "DynEQ on bass", "DynEQ on vocals behind a Suppressor", "Suppressor on vocals (Floor -80 set)"]
SCEN = ["internal", "off", "none", "silent", "noise", "stem0", "stem1", "stem2", "stem3", "stem0-noise", "internal-noise"]
FROM = 12_000  # 0.25 s: a render with a PrecisionEQ in it cannot start from a reset


def load(path):
    raw = open(path, "rb").read()
    latency = struct.unpack("<I", raw[:4])[0]
    return latency, np.frombuffer(raw[4:], dtype="<f4")


def main():
    print("== the keyed tools in every key scenario, 3769584 against dc2a558 (bit equal, or the largest sample difference in dBFS; PrecisionEQ cases from 0.25 s)")
    print(f"{'case':40} " + " ".join(f"{s:>14}" for s in SCEN))
    for k, name in enumerate(CASES):
        cells = []
        for s in SCEN:
            a, b = f"results/keys-h6/case{k}-{s}.f32", f"results/keys-h7/case{k}-{s}.f32"
            if not (os.path.exists(a) and os.path.exists(b)):
                cells.append("missing")
                continue
            (la, da), (lb, db) = load(a), load(b)
            if la != lb:
                cells.append(f"lat {la}/{lb}")
                continue
            if "PrecisionEQ" in name:
                n = len(da) // 2
                skip = FROM
                da2 = np.concatenate([da[:n][skip:], da[n:][skip:]])
                db2 = np.concatenate([db[:n][skip:], db[n:][skip:]])
            else:
                da2, db2 = da, db
            if np.array_equal(da2.view(np.uint32), db2.view(np.uint32)):
                cells.append("bit equal")
            else:
                d = float(np.abs(da2.astype(np.float64) - db2.astype(np.float64)).max())
                cells.append(f"{20 * np.log10(max(d, 1e-12)):7.1f} dB")
        print(f"{name:40} " + " ".join(f"{c:>14}" for c in cells))


if __name__ == "__main__":
    main()
