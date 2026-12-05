#!/usr/bin/env python3
"""Latency compensation per new module: only that module on, rendered by REAPER (which compensates
the reported latency), compared with the dry render of the same project.

Judged on the test signal's impulse (0.25 s): the first sample above 1 % of the response's peak and
the peak itself, against the impulse's position in the dry render. Also printed: the lag by
cross-correlation of the whole file (phase of a minimum-phase crossover moves it) and, for settings
that are a pure delay, the null against dry. Every render is a settled one (hostlib.Host.render).

  latency.py [sample rate] [module ...]
"""
import os
import sys

import numpy as np

from hostlib import IDS, SLOT, Host, QA, diff, lag, peak, read, test_signal

OFF, ON = 0.0, 1.0


def section_ids(prefix):
    return [i for i in IDS if i.startswith(prefix) and i.endswith(".on")]


def impulse(x, rate):
    """(first sample above 1 % of the peak, peak sample) relative to 0.25 s, searched -50..+200 ms."""
    at = rate // 4
    a = at - rate // 20
    w = np.max(np.abs(x[a: at + rate // 5]), axis=1)
    top = int(np.argmax(w))
    first = int(np.argmax(w > 0.01 * w[top]))
    return first + a - at, top + a - at


CASES = [
    # (name, module, settings, pure delay)
    ("mband default", "mband", [], False),
    ("mband zero latency", "mband", [("mband.zeroLatency", ON)], False),
    ("mband 1 band, all off", "mband", [("mband.bandCount", OFF), ("mband.limit.on", OFF)]
     + [(i, OFF) for i in section_ids("mband.b")], True),
    ("clip default", "clip", [], False),
    ("clip oversampling max", "clip", [("clip.oversampling", ON)], False),
    ("clip zero latency", "clip", [("clip.zeroLatency", ON)], False),
    ("codec Opus", "codec", [("codec.codec", 0.0)], False),
    ("codec Vorbis", "codec", [("codec.codec", 1 / 3)], False),
    ("codec MP3", "codec", [("codec.codec", 2 / 3)], False),
    ("codec AAC", "codec", [("codec.codec", 1.0)], False),
    # Without a model no stems exist, so every tool setting is a pure delay of the input.
    ("stems no model, tools off", "stems", [], True),
    ("stems no model, voxComp on", "stems", [("stems.voxCompOn", ON)], True),
    ("stems no model, mband on", "stems", [("stems.mbandOn", ON)], True),
    ("stems no model, all tools", "stems", [("stems.%sOn" % t, ON) for t in ("voxComp", "voxSone", "drumSone", "drumRestore", "mband")], True),
]

if __name__ == "__main__":
    args = sys.argv[1:]
    rate = int(args.pop(0)) if args and args[0].isdigit() else 48_000
    os.makedirs(QA + "/logs", exist_ok=True)
    signal = test_signal(QA + "/host-signal.wav")
    h = Host("latency-%d" % rate)
    try:
        h.open(signal)
        h.only(None)
        dry = h.render("dry", samplerate=rate)
        print("lsof:", h.lsof()[:1])
        print("rate %d, dry peak %.1f dBFS, impulse in dry %s, reported latency with every module off %s" % (
            rate, peak(dry), impulse(dry, rate), h.latency()))
        if rate == 48_000:
            print("dry render against the source file: %.1f dBFS" % diff(dry, read(signal)[0]))
        for name, module, settings, pure in CASES:
            if args and module not in args:
                continue
            h.only(module)
            for i, v in settings:
                h.set(i, v)
            out = h.render(name.replace(" ", "_").replace(",", ""), samplerate=rate)
            pdc = h.latency()
            first, top = impulse(out, rate)
            line = "%-28s reported %6s samples | impulse first %5d, peak %5d | xcorr lag %5d | peak %6.1f dBFS" % (
                name, pdc, first, top, lag(dry, out), peak(out))
            if pure:
                line += " | difference to dry %6.1f dBFS" % diff(out, dry)
            print(line, flush=True)
    finally:
        h.quit()
