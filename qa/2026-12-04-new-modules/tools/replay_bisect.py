#!/usr/bin/env python3
"""Which parameter of one slot silences it: each of its parameters back to default, slot alone."""
import subprocess, sys, os
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hostlib as H
import replay_state as R

work = H.QA + "/legacy/replay"
state, signal = work + "/state.bin", work + "/signal.f32"
values = np.frombuffer(open(state, "rb").read()[8:], "<f4")
# plain defaults of every parameter, from a state of all defaults the plugin itself decodes: gain104 holds them
defaults = np.frombuffer(R.clap_state(H.QA + "/legacy/legacy104-clap.rpp")[8:], "<f4")
old = [s for s in H.LAYOUT["slots"] if s["base"] < 1967]
for key in sys.argv[1:]:
    s = H.SLOT[key]
    over = {"i%d" % t["on"]: 0.0 for t in old if t is not s}
    base = R.run(state, signal, **over)[0]
    rows = []
    for i in range(s["base"], s["base"] + s["count"]):
        if abs(values[i] - defaults[i]) > 1e-6:
            p = R.run(state, signal, **dict(over, **{"i%d" % i: float(defaults[i])}))[0]
            rows.append((p, H.IDS[i], values[i], defaults[i]))
    rows.sort(reverse=True)
    print("%s alone: %.1f dBFS. Largest recoveries:" % (key, base))
    for p, ident, v, d in rows[:5]:
        print("   %-28s seeded %10.3f -> default %10.3f: peak %7.1f" % (ident, v, d, p))
