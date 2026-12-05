#!/usr/bin/env python3
"""The 1.0.4 session check, in a REAPER this QA run launched (reaper_qa.py launch).

  legacy.py make  --qa-dir D --out DIR   # with 1.0.4 loaded: every older module on, seeded values,
                                         # save DIR/legacy104.rpp, render DIR/<tag>-legacy.wav twice
  legacy.py check --qa-dir D --out DIR --tag T  # reopen DIR/legacy104.rpp and the 1.0.4 suite's
                                         # roundtrip.rpp, render each to DIR/<tag>-*.wav
  legacy.py null  A.wav B.wav            # peak difference, dBFS
"""
import argparse
import os
import random
import sys
import time

sys.path.insert(0, os.environ["DAW_TEST_SCRIPTS"])  # the folder holding reaper_qa.py
import reaper_qa as rq  # noqa: E402
import numpy as np  # noqa: E402

FX = "VST3: OpenLimiter (OpenGrid)"
SIGNAL = "/Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-11-29-release-1.0.4-beta/reaper-vst3/testsignal.wav"
ROUNDTRIP = "/Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-11-29-release-1.0.4-beta/reaper-vst3/roundtrip.rpp"
# Left at their defaults: monitoring aids, the editor's own state and the dither (noise).
KEEP = ("host", "rackShown", "autogain", "delta", "dither", "inputLink", "headroom", "delayUnit")
SECONDS = 4.0


def read(path):
    import wave
    with wave.open(path) as w:
        n, ch, width = w.getnframes(), w.getnchannels(), w.getsampwidth()
        raw = w.readframes(n)
    if width == 3:
        b = np.frombuffer(raw, np.uint8).reshape(-1, 3)
        v = (b[:, 0].astype(np.int32) | (b[:, 1].astype(np.int32) << 8) | (b[:, 2].astype(np.int32) << 16))
        v = np.where(v >= 1 << 23, v - (1 << 24), v) / float(1 << 23)
    elif width == 2:
        v = np.frombuffer(raw, np.int16) / 32768.0
    else:
        v = np.frombuffer(raw, np.float32).astype(np.float64)
    return v.reshape(-1, ch)


def null_db(a, b):
    x, y = read(a), read(b)
    n = min(len(x), len(y))
    d = np.max(np.abs(x[:n] - y[:n]))
    return (20 * np.log10(d) if d > 0 else -999.0), 20 * np.log10(max(np.max(np.abs(x)), 1e-12))


def make(br, out, fx, tag):
    t = time.time()
    br.call("add_fx", name=fx, timeout=600)
    load_s = time.time() - t
    br.call("add_audio", path=SIGNAL)
    params = br.call("params", timeout=300)["params"]
    import json
    ids = json.load(open("/Volumes/Developer/OpenGrid/OpenLimiter/build/layout.json"))["ids"][:1967]
    # 1.0.4's own tail (src/lib.rs at v1.0.4-Beta): the dither, the input gains, the editor and monitor switches.
    ids += ["dither.wordLength", "dither.ditherAmount", "dither.shaping", "dither.shapingDepth", "dither.autoBlank",
            "dither.peakLimit", "dither.dcFilter", "dither.keepExact", "inputGainL", "inputGainR", "inputLink",
            "rackShown", "autogain", "delta"]
    ids += ["host%d" % i for i in range(len(ids), 4000)]  # the host's own (bypass, wet, delta)
    rng = random.Random(104)
    changed = 0
    for p in params:
        ident = ids[p["index"]]
        if any(k in ident for k in KEEP):
            continue
        # Every slot on; solo switches off so no module silences the rest; other values seeded.
        if ident.endswith(".on") or ident.endswith("On") and "." not in ident:
            v = 1.0
        elif "solo" in ident.lower() or "mute" in ident.lower() or "bypass" in ident.lower():
            v = 0.0
        else:
            v = rng.uniform(0.25, 0.75)
        br.call("set_param", index=p["index"], value=v)
        changed += 1
    # CLAP and AU hosts hand parameter changes to the plugin while processing: render once so they land
    # in the plugin before its state is saved (a save straight after setting keeps the old values).
    br.call("render", name="warm-%s" % tag, outdir=out, seconds=SECONDS, timeout=600)
    br.call("save_project", path=os.path.join(out, "legacy104-%s.rpp" % tag))
    for k in (1, 2):
        br.call("render", name="v104-%s-legacy-%d" % (tag, k), outdir=out, seconds=SECONDS, timeout=600)
    print("1.0.4 %s: %d parameters, add_fx %.1f s, %d values set" % (fx, len(params), load_s, changed))


def check(br, out, fx, fmt, tag):
    # The bridge reopens a project at the track and slot of its last add_fx: one track, slot 0.
    t = time.time()
    br.call("add_fx", name=fx, timeout=600)
    print("%s %s: add_fx %.1f s" % (tag, fx, time.time() - t))
    for name, path in (("%s-legacy" % fmt, os.path.join(out, "legacy104-%s.rpp" % fmt)),):
        t = time.time()
        br.call("open_project", path=path, timeout=600)
        print("%s: open %s %.1f s" % (tag, name, time.time() - t))
        br.call("render", name="%s-%s" % (tag, name), outdir=out, seconds=SECONDS, timeout=600)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("action", choices=["make", "check", "null"])
    ap.add_argument("files", nargs="*")
    ap.add_argument("--qa-dir")
    ap.add_argument("--out")
    ap.add_argument("--tag", default="new")
    ap.add_argument("--fx", default=FX)
    ap.add_argument("--fmt", default="vst3")
    a = ap.parse_args()
    if a.action == "null":
        d, peak = null_db(*a.files)
        print("peak %.1f dBFS, difference %.1f dBFS" % (peak, d))
        return
    br = rq.Bridge(a.qa_dir)
    a.out = os.path.abspath(a.out)
    os.makedirs(a.out, exist_ok=True)
    if a.action == "make":
        make(br, a.out, a.fx, a.fmt)
    else:
        check(br, a.out, a.fx, a.fmt, a.tag)


if __name__ == "__main__":
    main()
