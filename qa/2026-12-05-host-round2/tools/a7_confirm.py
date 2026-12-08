#!/opt/homebrew/bin/python3.14
"""A.7 again, to the point: two instances on two songs. Does each song get its stems in an offline render?
The two songs' expected changes are nearly uncorrelated, so in the mix of both tracks the share of each can be read apart:
no muting, no soloing. Then each track alone, then song D played again by itself.
  OPENLIMITER_STEMS_DIR=<empty folder> a7_confirm.py
"""
import os
import sys
import time

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analysis as an  # noqa: E402
import hostlib2 as hl  # noqa: E402

LOG = open("%s/logs/a7-confirm%s.txt" % (hl.QA, os.environ.get("RUN", "")), "a")
SR = hl.RATE
S = 20.0
E = {s: an.expected_diff(s, "other", -6.0)[:int(S) * SR] for s in "AD"}
FULL = {s: len(an.song(s)) // 4096 for s in "AD"}


def say(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    LOG.write(s + "\n")
    LOG.flush()


def share(d, e):
    return float(np.sum(d * e) / np.sum(e ** 2))


def lists():
    return sorted(e or 0 for _, _, e in hl.holding_summary()["lists"])


def main():
    os.environ["OPENLIMITER_STEMS_DIR"]
    h = hl.Host.get("a7c" + os.environ.get("RUN", ""), env={"OPENLIMITER_STEM_MODEL": hl.MODEL})
    h.new_track(path=an.SONGS["A"], fx=hl.FORMATS["vst3"], name="songA")
    h.new_track(path=an.SONGS["D"], fx=hl.FORMATS["vst3"], name="songD")
    h.call("select", track=0, fx=0)
    by = {p["name"]: p["index"] for p in h.params()}
    say("== A.7 confirmation", hl.now(), hl.uptime())
    say("   plug-in from", [q for q in h.lsof() if "Contents/MacOS" in q][:1])

    def put(track, name, v):
        h.call("select", track=track, fx=0)
        h.call("set_param", index=by[name], value=v)

    def mute(a, d):
        h.call("set_track", track=0, key="B_MUTE", value=a)
        h.call("set_track", track=1, key="B_MUTE", value=d)

    def render(name):
        x, _ = h.render(name, S)
        return x

    def play(a_muted):
        mute(a_muted, 0)
        h.call("master_mute", on=1)
        h.play_realtime(25.5)
        h.call("master_mute", on=0)
        t0 = time.time()
        while time.time() - t0 < 120 and sum(e >= FULL["D"] for e in lists()) < (1 if a_muted else 2):
            time.sleep(1.0)
        time.sleep(15.0)
        mute(0, 0)

    off = {}
    for t in (0, 1):
        put(t, "Classic Limiter On", 0.0)
        put(t, "Stems Other Level", (-6 + 24) / 36.0)
        put(t, "Stems On", 0.0)
    for label, m in (("both", (0, 0)), ("A", (0, 1)), ("D", (1, 0))):
        mute(*m)
        render("settle")
        off[label] = render("off-" + label)
    for t in (0, 1):
        put(t, "Stems On", 1.0)
    play(0)
    say("   played both tracks once; lists (pages):", lists())

    def report(label):
        mute(0, 0)
        for k in (1, 2, 3):
            d = render("%s-both%d" % (label, k)) - off["both"]
            say("   %s, mix of both tracks, render %d: share of A's change %.3f, of D's %.3f" % (label, k, share(d, E["A"]), share(d, E["D"])))
        for song, m in (("A", (0, 1)), ("D", (1, 0))):
            mute(*m)
            x = render("%s-%s" % (label, song))
            say("   %s, track %s alone: share %.3f; bit equal to module-off: %s" % (label, song, share(x - off[song], E[song]), bool(np.array_equal(x, off[song]))))
        mute(0, 0)

    report("after-both")
    play(1)
    say("   played song D again by itself; lists (pages):", lists())
    report("after-D-again")
    say("   load", hl.uptime().split("load averages:")[-1].strip())
    h.call("open2", path=hl.QA + "/proj/empty.rpp")
    h.quit()


main()
