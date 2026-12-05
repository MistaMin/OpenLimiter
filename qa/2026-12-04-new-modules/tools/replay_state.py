#!/usr/bin/env python3
"""Runs the state saved in a REAPER CLAP session through the plugin code (tools/replay), offline.
  replay_state.py SESSION.rpp            the state, then each older slot switched off, then each alone
"""
import base64, json, os, subprocess, sys
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hostlib as H

SIGNAL = H.PROJECT + "/qa/2026-11-29-release-1.0.4-beta/reaper-vst3/testsignal.wav"
BIN = H.QA + "/tools/replay/target/release/replay"


def clap_state(rpp):
    lines = open(rpp).read().split("\n")
    i = next(k for k, l in enumerate(lines) if l.strip() == "<STATE")
    body = []
    for l in lines[i + 1:]:
        if l.strip() == ">":
            break
        body.append(l.strip())
    return base64.b64decode("".join(body))


def run(state, signal, **over):
    out = subprocess.run([BIN, state, signal] + ["%d=%r" % (int(k[1:]), v) for k, v in over.items()],
                         capture_output=True, text=True, check=True).stdout.split()
    return float(out[1]), float(out[3])


if __name__ == "__main__":
    work = H.QA + "/legacy/replay"
    os.makedirs(work, exist_ok=True)
    state = os.path.join(work, "state.bin")
    blob = clap_state(sys.argv[1])
    open(state, "wb").write(blob)
    x, sr = H.read(SIGNAL)
    signal = os.path.join(work, "signal.f32")
    x.astype("<f4").tofile(signal)
    values = np.frombuffer(blob[8:], "<f4")
    old = [s for s in H.LAYOUT["slots"] if s["base"] < 1967]
    on = [s for s in old if values[s["on"]] >= 0.5]
    print("%d values, %d of %d older slots on; signal peak %.1f dBFS" % (len(values), len(on), len(old), H.peak(x)))
    print("as saved: peak %.1f dBFS, rms %.1f" % run(state, signal))
    print("-- one slot switched off at a time")
    for s in on:
        print("   without %-8s peak %7.1f  rms %7.1f" % ((s["key"] or "classic",) + run(state, signal, **{"i%d" % s["on"]: 0.0})))
    print("-- one slot alone (its saved settings)")
    for s in on:
        over = {"i%d" % t["on"]: 0.0 for t in on if t is not s}
        print("   only %-8s peak %7.1f  rms %7.1f" % ((s["key"] or "classic",) + run(state, signal, **over)))
