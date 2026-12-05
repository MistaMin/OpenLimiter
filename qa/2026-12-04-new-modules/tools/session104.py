#!/usr/bin/env python3
"""A 1.0.4 session with all 17 older modules on (legacy/seed.json), reopened by this build.

  session104.py make    1.0.4's CLAP in the user folder: set the seeded values, render (CLAP applies
                        changes only while processing), save legacy/session104.rpp, render twice
  session104.py check   build 2's CLAP in the user folder: reopen, compare every parameter text,
                        render twice, null against the 1.0.4 renders
"""
import json
import os
import sys

import hostlib as H

# A copy of the 1.0.4 release round's test signal (REAPER writes peak files next to the source).
SIGNAL = H.QA + "/legacy/testsignal104.wav"
SESSION = H.QA + "/legacy/session104.rpp"
OUT = H.QA + "/legacy"


def texts(h):
    # 0..1980: every parameter 1.0.4 has (the older slots and the 14 shell parameters).
    return {p["index"]: p["text"] for p in h.b.call("params", timeout=600)["params"] if p["index"] < 1981}


def main(mode):
    h = H.Host("session104-" + mode)
    try:
        h.open(SIGNAL)
        print("lsof:", h.lsof())
        if mode == "make":
            values = json.load(open(OUT + "/seed.json"))["host"]
            for index, value in values.items():
                h.set(int(index), value)
            h.render("warm", 4.0)
            h.b.call("save_project", path=SESSION)
            json.dump(texts(h), open(OUT + "/session104-texts.json", "w"))
        # The bridge reopens at the track and slot of the add_fx above: one track, slot 0.
        h.b.call("open_project", path=SESSION, timeout=600)
        now = texts(h)
        if mode == "check":
            then = {int(k): v for k, v in json.load(open(OUT + "/session104-texts.json")).items()}
            changed = [(i, H.IDS[i], then[i], now.get(i)) for i in then if then[i] != now.get(i)]
            print("%d of %d older parameter texts differ after reopen" % (len(changed), len(then)))
            for c in changed[:20]:
                print("   ", c)
        renders = []
        for k in (1, 2):
            x = h.render("%s-%d" % (mode, k), 4.0)
            H.write(OUT + "/session104-%s-%d.wav" % (mode, k), x)
            renders.append(x)
        dry, _ = H.read(SIGNAL)
        print("%s: peak %.1f dBFS, repeat difference %.1f dBFS, difference to the dry signal %.1f dBFS, latency %s" % (
            mode, H.peak(renders[0]), H.diff(*renders), H.diff(renders[0], dry), h.latency()))
        if mode == "check":
            for k in (1, 2):
                # The host files themselves: re-saving through hostlib.write rounds by one 24-bit step.
                ref, _ = H.read(H.QA + "/host/session104-make/make-%d.wav" % k)
                print("1.0.4 render %d against build 2: difference %.1f dBFS" % (k, H.diff(ref, renders[k - 1])))
    finally:
        h.quit()


if __name__ == "__main__":
    main(sys.argv[1])
