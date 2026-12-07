#!/usr/bin/env python3
"""Picks the listening passage of a song (the singer silent, leftover only, then the singer singing) from
floor_analyze.py's classes, and cuts an excerpt with pre-roll from the song for the module run.
  pick_passage.py CLASSES.npy SONG48.wav EXCERPT.wav      (prints START_S and LEN_S inside the excerpt)"""
import sys

import numpy as np

CLASSES, SONG, OUT = sys.argv[1:4]
FR, RATE = 4096, 48000
LEFT_S, SING_S, PRE_S, POST_S = 6.0, 8.0, 8.0, 2.0
cls = np.load(CLASSES)
a, b = int(LEFT_S * RATE / FR), int(SING_S * RATE / FR)
best, at = -1.0, None
for t in range(a, len(cls) - b):
    score = (cls[t - a:t] == 0).mean() + (cls[t:t + b] == 2).mean()
    if score > best:
        best, at = score, t
start_s = at * FR / RATE - LEFT_S  # passage start in the song
print(f"passage in the song: {start_s:.1f} s to {start_s + LEFT_S + SING_S:.1f} s (score {best:.2f} of 2: share of the first {LEFT_S:.0f} s with the singer silent + share of the next {SING_S:.0f} s singing)")


def read_pcm24(path):
    raw = open(path, "rb").read()
    pos, fmt, data = 12, None, None
    while pos < len(raw):
        cid, size = raw[pos:pos + 4], int.from_bytes(raw[pos + 4:pos + 8], "little")
        if cid == b"fmt ":
            fmt = raw[pos + 8:pos + 8 + size]
        if cid == b"data":
            data = raw[pos + 8:pos + 8 + size]
            break
        pos += 8 + size + (size & 1)
    ch, bits = int.from_bytes(fmt[2:4], "little"), int.from_bytes(fmt[14:16], "little")
    assert bits == 24, f"{path}: {bits} bits"
    return data, ch


data, ch = read_pcm24(SONG)
frame = 3 * ch
lo = max(0, int((start_s - PRE_S) * RATE))
hi = min(len(data) // frame, int((start_s + LEFT_S + SING_S + POST_S) * RATE))
pre = (start_s - lo / RATE)
import wave

with wave.open(OUT, "wb") as w:
    w.setnchannels(ch)
    w.setsampwidth(3)
    w.setframerate(RATE)
    w.writeframes(data[lo * frame:hi * frame])
print(f"excerpt {OUT}: {(hi - lo) / RATE:.1f} s from song second {lo / RATE:.1f}")
print(f"H3LISTEN_START_S={pre:.2f} H3LISTEN_LEN_S={LEFT_S + SING_S:.2f}")
