#!/opt/homebrew/bin/python3.14
"""Real time, without a probe: records the plug-in track's output while it plays and the host script loop changes the track.
A block passed dry shows as samples over the 0 dBFS ceiling (the input peaks at PEAK_DB) and as a difference from the
offline render of the same project. First a positive control: the host bypasses the plug-in once for one loop run.
Needs the project of `rt_gate.py setup` for the same RUN (its speed2 copy is copied again: the saves write the copy).

  RUN=-fix6 rt_record.py        Environment: RENDER_FORMAT = the float blob (also used for the recording)
"""
import json
import os
import shutil
import sys
import time

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hostlib2 as hl  # noqa: E402

RUN = os.environ.get("RUN", "")
NAME = "rec" + RUN
GAIN = 10 ** (-24 / 20)
LOG = open("%s/logs/rt-record%s.txt" % (hl.QA, RUN), "a")
CHANGES = (("quiet", 0, 0), ("blip", 0, 0), ("save", 12, 60), ("name", 300, 2), ("color", 300, 2), ("undo", 150, 4))


def say(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    LOG.write(s + "\n")
    LOG.flush()


def load():
    return hl.uptime().split("load averages:")[-1].strip()


def heavy():
    held = []
    for lock in ("heavy.lock", "heavy.2.lock"):  # the slot has two places
        try:
            held.append(open("/Volumes/Developer/tmp/" + lock).read().strip())
        except OSError:
            pass
    return "held by pid " + " and ".join(held) if held else "free"


def stretches(mask, gap=512):
    idx = np.flatnonzero(mask)
    if not idx.size:
        return []
    cut = np.flatnonzero(np.diff(idx) > gap)
    return [(int(a), int(b) + 1) for a, b in zip(idx[np.r_[0, cut + 1]], idx[np.r_[cut, idx.size - 1]])]


def analyse(path, ref):
    """The take against the reference, aligned by the lag found at 10 s (the host places a recorded take a little early)."""
    x = hl.read(path)[0] / GAIN
    a = ref[480000:528000, 0]
    lag = int(np.argmax(np.abs(np.correlate(x[470000:538000, 0], a, "valid")))) - 10000
    r, y = ref[max(-lag, 0):], x[max(lag, 0):]
    m = min(len(r), len(y))
    over = np.abs(y[:m]).max(axis=1) > 10 ** (0.001 / 20)
    diff = np.abs(y[:m] - r[:m]).max(axis=1)
    far = stretches(diff > 10 ** (-60 / 20))
    return ("lag %d; %d frames compared; peak %.2f dBFS; samples over the ceiling %d; largest difference from the reference %.1f dBFS; "
            "frames above -60 dBFS %d in %d stretches %s") % (lag, m, hl.peak(y[:m]), int(over.sum()), hl.db(float(diff.max())),
                                                           int((diff > 10 ** (-60 / 20)).sum()), len(far), far[:6])


def main():
    state = json.load(open("%s/host/rt-vst3%s-state.json" % (hl.QA, RUN)))
    proj = "%s/proj/%s.rpp" % (hl.QA, NAME)
    shutil.copy(state["speed2"], proj)
    h = hl.Host.get(NAME, env={"OPENLIMITER_STEM_MODEL": hl.MODEL})
    say("== real-time recording of the output", hl.now(), "load", load(), "heavy slot", heavy())
    h.call("open2", path=state["proj"], track=0, fx=0, timeout=300)
    say("   plug-in loaded from:", [q for q in h.lsof() if "OpenLimiter.vst3" in q][:1])
    h.render("ref0", 24.0)
    ref, _ = h.render("ref", 24.0)  # the second render: the first after a load may differ (findings E3)
    say("   reference (offline, full speed): peak %.2f dBFS" % hl.peak(ref))
    h.call("open2", path=proj, track=0, fx=0, timeout=300)
    rec = h.call("rec_setup", dir=h.dir + "/takes", format=os.environ["RENDER_FORMAT"], gain=GAIN)["index"]
    h.call("save_project", path=proj)
    for mode, n, every in CHANGES:
        h.call("master_mute", on=1)
        if n:
            h.call("hammer", mode=mode, n=n, every=every)
        if mode == "blip":
            h.call("blip", after=14.0)
        h.call("record")
        time.sleep(25.0)
        r = h.call("rec_stop", track=rec)
        done = h.call("hammer_status")["done"] if n else 0
        h.call("hammer_stop")
        h.call("master_mute", on=0)
        os.replace(r["file"], "%s/%s.wav" % (h.dir, mode))
        say("   %-5s changes %3d of %3d; recorded from %.3f s; %s; load %s; heavy slot %s" % (
            mode, done, n, r["start"], analyse("%s/%s.wav" % (h.dir, mode), ref), load(), heavy()))
    h.quit()


if sys.argv[1:] == ["again"]:  # the takes already on disk, no host
    ref = hl.read("%s/host/%s/ref.wav" % (hl.QA, NAME))[0]
    say("-- the same takes read again, aligned", hl.now())
    for mode, _, _ in CHANGES:
        say("   %-5s %s" % (mode, analyse("%s/host/%s/%s.wav" % (hl.QA, NAME, mode), ref)))
else:
    os.environ["RENDER_FORMAT"]  # fail before a host starts, not after
    main()
