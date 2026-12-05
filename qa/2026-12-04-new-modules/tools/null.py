#!/usr/bin/env python3
"""null.py A.wav B.wav [...pairs]: peak level of A and peak difference A-B, dBFS."""
import sys, wave
import numpy as np

def read(p):
    with wave.open(p) as w:
        ch, wd, raw = w.getnchannels(), w.getsampwidth(), w.readframes(w.getnframes())
    if wd == 3:
        b = np.frombuffer(raw, np.uint8).reshape(-1, 3)
        v = b[:, 0].astype(np.int32) | (b[:, 1].astype(np.int32) << 8) | (b[:, 2].astype(np.int32) << 16)
        v = np.where(v >= 1 << 23, v - (1 << 24), v) / float(1 << 23)
    elif wd == 2:
        v = np.frombuffer(raw, np.int16) / 32768.0
    else:
        v = np.frombuffer(raw, np.float32).astype(float)
    return v.reshape(-1, ch)

def db(x):
    return 20 * np.log10(x) if x > 0 else -999.0

if __name__ == "__main__":
    for a, b in zip(sys.argv[1::2], sys.argv[2::2]):
        x, y = read(a), read(b)
        n = min(len(x), len(y))
        print("%-32s vs %-32s peak %7.1f / %7.1f  diff %7.1f dBFS" % (a, b, db(np.max(np.abs(x))), db(np.max(np.abs(y))), db(np.max(np.abs(x[:n] - y[:n])))))
