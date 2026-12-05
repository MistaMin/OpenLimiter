#!/usr/bin/env python3
"""Small helpers for driving OpenLimiter in a REAPER this QA run launched.

Parameters by id (from build/layout.json, regenerated for this build); values normalised 0..1.
  ctl.py signal OUT.wav                  # 4 s stereo test signal: noise burst 0.5-1.5 s at -18 dBFS, tones after
  ctl.py lag SOURCE.wav RENDER.wav       # lag of RENDER against SOURCE by cross-correlation, samples
"""
import json
import os
import sys
import wave

import numpy as np

sys.path.insert(0, os.environ["DAW_TEST_SCRIPTS"])  # the folder holding reaper_qa.py
import reaper_qa as rq  # noqa: E402

LAYOUT = "/Volumes/Developer/OpenGrid/OpenLimiter/build/layout.json"
FX = "VST3: OpenLimiter (OpenGrid)"
SR = 48_000


def layout():
    return json.load(open(LAYOUT))


def index_of(ids, ident):
    return ids.index(ident)


def write(path, x):
    x = np.clip(x, -1, 1)
    with wave.open(path, "w") as w:
        w.setnchannels(2)
        w.setsampwidth(3)
        w.setframerate(SR)
        v = (x * (2 ** 23 - 1)).astype(np.int32).reshape(-1)
        b = np.stack([v & 255, (v >> 8) & 255, (v >> 16) & 255], 1).astype(np.uint8)
        w.writeframes(b.tobytes())


def read(path):
    with wave.open(path) as w:
        n, ch, width = w.getnframes(), w.getnchannels(), w.getsampwidth()
        raw = w.readframes(n)
    if width == 3:
        b = np.frombuffer(raw, np.uint8).reshape(-1, 3)
        v = b[:, 0].astype(np.int32) | (b[:, 1].astype(np.int32) << 8) | (b[:, 2].astype(np.int32) << 16)
        v = np.where(v >= 1 << 23, v - (1 << 24), v) / float(1 << 23)
    elif width == 2:
        v = np.frombuffer(raw, np.int16) / 32768.0
    else:
        v = np.frombuffer(raw, np.float32).astype(np.float64)
    return v.reshape(-1, ch)


def signal(path):
    rng = np.random.default_rng(7)
    n = 4 * SR
    t = np.arange(n) / SR
    x = np.zeros((n, 2))
    burst = (t >= 0.5) & (t < 1.5)
    x[burst] = rng.standard_normal((burst.sum(), 2)) * 10 ** (-24 / 20)
    tail = t >= 2.0
    x[tail, 0] = 0.1 * np.sin(2 * np.pi * 220 * t[tail]) + 0.05 * np.sin(2 * np.pi * 3100 * t[tail])
    x[tail, 1] = 0.1 * np.sin(2 * np.pi * 330 * t[tail]) + 0.05 * np.sin(2 * np.pi * 5100 * t[tail])
    write(path, x)


def lag(src, out, max_lag=20_000):
    a = read(src)[: 2 * SR, 0]
    b = read(out)[: 2 * SR, 0]
    n = 1 << int(np.ceil(np.log2(len(a) + len(b))))
    c = np.fft.irfft(np.fft.rfft(b, n) * np.conj(np.fft.rfft(a, n)), n)
    c = np.concatenate([c[-max_lag:], c[: max_lag + 1]])
    k = int(np.argmax(np.abs(c))) - max_lag
    return k, float(np.max(np.abs(b)))


if __name__ == "__main__":
    if sys.argv[1] == "signal":
        signal(sys.argv[2])
    elif sys.argv[1] == "lag":
        k, peak = lag(sys.argv[2], sys.argv[3])
        print("lag %d samples, render peak %.3f" % (k, peak))
