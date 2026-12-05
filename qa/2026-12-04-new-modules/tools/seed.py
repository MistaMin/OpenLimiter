#!/usr/bin/env python3
"""The 1.0.4 session of this round: every older module on, its continuous settings moved moderately
from default (toggles and choices kept; no solo, mute, bypass or listen), checked offline through the
plugin code so that each module acts and the whole chain stays audible.
  seed.py                 writes legacy/seed.json {index: normalised} and prints the offline check
"""
import json, os, random, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hostlib as H
import replay_state as R

BIN = R.BIN
WORK = H.QA + "/legacy/replay"
SPREAD = 0.08
SKIP = ("solo", "mute", "bypass", "listen", "monitor", "position", "audition", "delta")


def params():
    out = subprocess.run([BIN, "dump"], capture_output=True, text=True, check=True).stdout.split("\n")
    return [(int(i), ident, float(d), unit, int(s), float(lo), float(hi)) for i, ident, d, unit, s, lo, hi in (l.split() for l in out if l)]


def seed(rng_seed):
    rng = random.Random(rng_seed)
    ons = {s["on"] for s in H.LAYOUT["slots"] if s["base"] < 1967}
    values = {}
    for i, ident, d, unit, steps, lo, hi in params():
        if i >= 1967:
            break
        if i in ons:
            values[i] = 1.0
        elif unit not in ("Choice", "Toggle") and not any(k in ident.lower() for k in SKIP):
            values[i] = min(1.0, max(0.0, d + rng.uniform(-SPREAD, SPREAD)))
    # These two do nothing near their defaults on this signal: pushed until they act.
    ids = {ident: i for i, ident, *_ in params()}
    for ident, value in (("wall.threshold", 0.7), ("deexp.threshold", 0.8), ("deexp.range", 0.7), ("deexp.floor", 0.2)):
        values[ids[ident]] = value
    return values


def plain_values(values, state):
    out = subprocess.run([BIN, "plain", state] + ["%d~%r" % kv for kv in sorted(values.items())],
                         capture_output=True, text=True, check=True).stdout.split()
    return {i: float(v) for i, v in enumerate(out)}


def run(values, state, signal):
    out = subprocess.run([BIN, state, signal] + ["%d~%r" % kv for kv in sorted(values.items())],
                         capture_output=True, text=True, check=True).stdout.split()
    return {out[k]: float(out[k + 1]) for k in range(0, len(out), 2)}


if __name__ == "__main__":
    os.makedirs(WORK, exist_ok=True)
    state = WORK + "/defaults.bin"
    open(state, "wb").write(R.clap_state(H.QA + "/legacy/legacy104-clap.rpp"))
    signal = WORK + "/signal.f32"
    x, _ = H.read(R.SIGNAL)
    x.astype("<f4").tofile(signal)
    print("defaults:", run({}, state, signal))
    values = seed(1204)
    print("%d settings; whole chain: %s" % (len(values), run(values, state, signal)))
    old = [s for s in H.LAYOUT["slots"] if s["base"] < 1967]
    for s in old:
        alone = {i: v for i, v in values.items() if i not in {t["on"] for t in old if t is not s}}
        for t in old:
            if t is not s:
                alone[t["on"]] = 0.0
        r = run(alone, state, signal)
        print("   only %-8s peak %6.1f  rms %6.1f  difference to input %6.1f dBFS" % (s["key"] or "classic", r["peak"], r["rms"], r["diff"]))
    # Per index: the taper-normalised value checked here, and REAPER's value for the CLAP parameter,
    # which is linear over its plain range (the plain value comes from the plugin's own mapping).
    table = {i: (ident, lo, hi) for i, ident, d, unit, steps, lo, hi in params()}
    plain = plain_values(values, state)
    host = {i: (plain[i] - table[i][1]) / (table[i][2] - table[i][1]) for i in values}
    json.dump({"normalised": values, "plain": {i: plain[i] for i in values}, "host": host},
              open(H.QA + "/legacy/seed.json", "w"))
    print("seed.json written")
