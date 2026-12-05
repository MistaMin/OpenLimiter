"""Shared helpers for this QA round: drive OpenLimiter (CLAP) in a REAPER this run launched.

Parameters by id from build/layout.json. REAPER with CLAP applies parameter changes only while it
processes, so every measurement renders after setting values.
"""
import json
import os
import subprocess
import sys
import time
import wave

import numpy as np

SKILL = os.environ["DAW_TEST_SCRIPTS"]  # the folder holding reaper_qa.py
sys.path.insert(0, SKILL)
import reaper_qa as rq  # noqa: E402

PROJECT = "/Volumes/Developer/OpenGrid/OpenLimiter"
QA = PROJECT + "/qa/2026-12-04-new-modules"
FX = "CLAP: OpenLimiter (OpenGrid)"
PY = "/opt/homebrew/bin/python3.14"
LAYOUT = json.load(open(PROJECT + "/build/layout.json"))
IDS = LAYOUT["ids"]
SLOT = {s["key"] or "classic": s for s in LAYOUT["slots"]}


def read(path):
    with wave.open(path) as w:
        ch, wd, sr, raw = w.getnchannels(), w.getsampwidth(), w.getframerate(), w.readframes(w.getnframes())
    if wd == 3:
        b = np.frombuffer(raw, np.uint8).reshape(-1, 3)
        v = b[:, 0].astype(np.int32) | (b[:, 1].astype(np.int32) << 8) | (b[:, 2].astype(np.int32) << 16)
        v = np.where(v >= 1 << 23, v - (1 << 24), v) / float(1 << 23)
    elif wd == 2:
        v = np.frombuffer(raw, np.int16) / 32768.0
    else:
        v = np.frombuffer(raw, np.float32).astype(float)
    return v.reshape(-1, ch), sr


def write(path, x, sr=48_000):
    v = (np.clip(x, -1, 1) * (2 ** 23 - 1)).astype(np.int32).reshape(-1)
    b = np.stack([v & 255, (v >> 8) & 255, (v >> 16) & 255], 1).astype(np.uint8)
    with wave.open(path, "w") as w:
        w.setnchannels(x.shape[1])
        w.setsampwidth(3)
        w.setframerate(sr)
        w.writeframes(b.tobytes())


def db(x):
    return float(20 * np.log10(x)) if x > 0 else -999.0


def peak(x):
    return db(float(np.max(np.abs(x)))) if len(x) else -999.0


def rms(x):
    return db(float(np.sqrt(np.mean(x ** 2)))) if len(x) else -999.0


def diff(a, b):
    n = min(len(a), len(b))
    return peak(a[:n] - b[:n])


def lag(dry, out, max_lag=20_000):
    """Lag of `out` against `dry` by cross-correlation of the left channels, samples."""
    a, b = dry[:, 0], out[:, 0]
    n = 1 << int(np.ceil(np.log2(len(a) + len(b))))
    c = np.fft.irfft(np.fft.rfft(b, n) * np.conj(np.fft.rfft(a, n)), n)
    c = np.concatenate([c[-max_lag:], c[: max_lag + 1]])
    return int(np.argmax(np.abs(c))) - max_lag


def zero_run(x, start=0):
    """Longest run of exactly zero frames from `start` on."""
    z = np.all(x[start:] == 0, axis=1)
    best = run = 0
    for v in z:
        run = run + 1 if v else 0
        best = max(best, run)
    return best


class Host:
    """A hidden REAPER of this run, with OpenLimiter on one track."""

    def __init__(self, name, env=None):
        self.dir = os.path.join(QA, "host", name)
        os.makedirs(self.dir, exist_ok=True)
        e = dict(os.environ, **(env or {}))
        subprocess.run([PY, os.path.join(SKILL, "reaper_qa.py"), "launch", "--qa-dir", self.dir], check=True,
                       env=e, capture_output=True, text=True)
        self.b = rq.Bridge(self.dir)
        self.count = 0

    def open(self, audio):
        self.info = self.b.call("add_fx", name=FX, timeout=600)
        self.b.call("add_audio", path=audio)
        self.defaults = {p["index"]: p["value"] for p in self.b.call("params", timeout=300)["params"]}
        self.cur = dict(self.defaults)

    def lsof(self):
        pid = open(os.path.join(self.dir, "reaper.pid")).read().strip()
        out = subprocess.run(["lsof", "-p", pid], capture_output=True, text=True).stdout
        return sorted({line.split()[-1] for line in out.splitlines() if "OpenLimiter" in line})

    def set(self, ident, value):
        index = ident if isinstance(ident, int) else IDS.index(ident)
        r = self.b.call("set_param", index=index, value=value)
        self.cur[index] = value
        return r.get("text")

    def restore(self):
        for i, v in list(self.cur.items()):
            if abs(v - self.defaults[i]) > 1e-9:
                self.set(i, self.defaults[i])

    def only(self, module):
        """Defaults, then only `module` on."""
        self.restore()
        self.set(SLOT["classic"]["on"], 0.0)
        if module:
            self.set(SLOT[module]["on"], 1.0)

    def render(self, name=None, seconds=4.0, samplerate=48_000, settle=True):
        """Audio of a settled render. REAPER hands a CLAP plugin its parameter changes during the next
        render, so that one has a transition (or the old delay compensation) and is thrown away
        (probe.py, logs/probe.txt)."""
        if settle:
            self.render(name, seconds, samplerate, settle=False)
        self.count += 1
        name = name or "r%d" % self.count
        path = os.path.join(self.dir, name + ".wav")
        if os.path.exists(path):
            os.remove(path)
        self.b.call("render", name=name, seconds=seconds, samplerate=samplerate, timeout=900)
        for _ in range(200):
            if os.path.exists(path) and os.path.getsize(path) > 44:
                break
            time.sleep(0.05)
        return read(path)[0]

    def latency(self):
        return self.b.call("info", timeout=60).get("latency")

    def quit(self):
        subprocess.run([PY, os.path.join(SKILL, "reaper_qa.py"), "quit", "--qa-dir", self.dir], capture_output=True)


def test_signal(path, seconds=4.0):
    """48 kHz: one impulse at 0.25 s, a noise burst 0.5-1.5 s at -24 dBFS rms, tones from 2 s."""
    sr = 48_000
    rng = np.random.default_rng(7)
    n = int(seconds * sr)
    t = np.arange(n) / sr
    x = np.zeros((n, 2))
    x[sr // 4] = 0.5
    burst = (t >= 0.5) & (t < 1.5)
    x[burst] = rng.standard_normal((burst.sum(), 2)) * 10 ** (-24 / 20)
    tail = t >= 2.0
    x[tail, 0] = 0.1 * np.sin(2 * np.pi * 220 * t[tail]) + 0.05 * np.sin(2 * np.pi * 3100 * t[tail])
    x[tail, 1] = 0.1 * np.sin(2 * np.pi * 330 * t[tail]) + 0.05 * np.sin(2 * np.pi * 5100 * t[tail])
    write(path, x, sr)
    return path
