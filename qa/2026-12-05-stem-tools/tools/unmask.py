#!/usr/bin/env python3
"""Reads h3unmask's raw outputs and says where the Suppressor cut: per frequency bin the output
against the same stem with the tool off, at the key's partials and between them; per time and
frequency for a stem key; and whether the stem's own level changes anything.
  unmask.py OUTDIR"""
import sys

import numpy as np

D = sys.argv[1]
PARTIALS = [344.0, 750.0, 1219.0, 1688.0, 2250.0, 2906.0, 3750.0, 4875.0]
RATE, SIZE, HOP = 48_000, 8192, 2048
WIN = np.hanning(SIZE)


def load(name):
    raw = open(f"{D}/{name}.f32", "rb").read()
    latency = int(np.frombuffer(raw[:4], "<u4")[0])
    data = np.frombuffer(raw[4:], "<f4").reshape(2, -1).astype(float)
    return latency, data


def aligned(out, ref, skip=RATE // 5):
    lo, o = out
    lr, r = ref
    n = o.shape[1] - max(lo, lr)
    return o[:, lo + skip: lo + n], r[:, lr + skip: lr + n]


def stft(x):
    frames = [x[:, k:k + SIZE] * WIN for k in range(0, x.shape[1] - SIZE, HOP)]
    return np.fft.rfft(np.array(frames), axis=2)  # frames, channels, bins


def gain_per_bin(y, x):
    Y, X = stft(y), stft(x)
    return 10 * np.log10((np.abs(Y) ** 2).sum((0, 1)) / np.maximum((np.abs(X) ** 2).sum((0, 1)), 1e-30) + 1e-30)


def at(g, f, w=1):
    k = int(round(f * SIZE / RATE))
    return float(np.mean(g[k - w:k + w + 1]))


def level_db(X):
    return 20 * np.log10(np.abs(X) * 2 / WIN.sum() + 1e-12)


mids = [(a + b) / 2 for a, b in zip(PARTIALS, PARTIALS[1:])]
for target in ("other", "vocals"):
    off = load(f"{target}-off")
    for name in ("partials", "silent-key"):
        g = gain_per_bin(*aligned(load(f"{target}-{name}"), off))
        print(f"module, Suppressor on {target}, key {name}: gain at the key's partials "
              + ", ".join(f"{at(g, f):+.1f}" for f in PARTIALS)
              + " dB; midway between them " + ", ".join(f"{at(g, f):+.2f}" for f in mids) + " dB")

# Keyed by the vocal stem, on the other stem: where in time and frequency it cuts.
off = load("other-off")
y, x = aligned(load("other-keyed-by-vocals"), off)
voc = load("stem-vocals")[1]
latency = load("other-keyed-by-vocals")[0]
skip = RATE // 5
v = voc[:, skip: skip + x.shape[1]]
Y, X, V = stft(y), stft(x), stft(v)
cut = 20 * np.log10(np.abs(Y) / np.maximum(np.abs(X), 1e-12) + 1e-12)
audible = level_db(X) > -80
vl = level_db(V)
for lo, hi in ((-40, 200), (-60, -40), (-80, -60), (-300, -90)):
    sel = audible & (vl >= lo) & (vl < hi)
    if sel.sum():
        c = np.minimum(cut[sel], 0)
        print(f"keyed by vocals: bins where the vocal stem is {lo}..{hi} dBFS: {sel.sum()} bins, median gain {np.median(cut[sel]):+.1f} dB, "
              f"cut by more than 6 dB in {100 * np.mean(c < -6):.0f} %")

# The crate alone: the same key, the same stem at two levels, and two different stems.
maps = {}
for name in ("crate-other", "crate-other-20dB", "crate-vocals"):
    y, x = aligned(load(name), load(f"{name}-in"))
    maps[name] = (stft(y), stft(x))
    g = gain_per_bin(y, x)
    print(f"{name}: gain at the partials " + ", ".join(f"{at(g, f):+.1f}" for f in PARTIALS) + "; midway " + ", ".join(f"{at(g, f):+.2f}" for f in mids))
(Ya, Xa), (Yb, Xb) = maps["crate-other"], maps["crate-other-20dB"]
use = (level_db(Xa) > -90)
ga = 20 * np.log10(np.abs(Ya) / np.maximum(np.abs(Xa), 1e-12) + 1e-12)
gb = 20 * np.log10(np.abs(Yb) / np.maximum(np.abs(Xb), 1e-12) + 1e-12)
d = np.abs(ga - gb)[use]
print(f"the same stem 20 dB quieter: gain in every time and frequency bin above -90 dBFS differs by {np.max(d):.3f} dB at most, "
      f"99.9th percentile {np.percentile(d, 99.9):.4f} dB ({use.sum()} bins)")
