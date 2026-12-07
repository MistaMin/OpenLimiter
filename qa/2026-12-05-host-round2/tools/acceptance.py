#!/opt/homebrew/bin/python3.14
"""Acceptance series of a render-hole fix: tools/rt_gate.py as it is (setup, 200 full-speed float renders, quit) for the +20 and
the +6 dBFS song, with the load sampled every 5 s and the peak and the samples over 0 dBFS read from a render afterwards; then
the recorded real-time run (tools/rt_record.py: 100 s of play with saves, renames, colours, undo points, plus two controls).
  acceptance.py TAG        the plug-in is whatever host/cfg/reaper.ini names (vstpath_arm64)
"""
import os
import subprocess
import sys
import threading
import time

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import hostlib2 as hl  # noqa: E402

tag = sys.argv[1]
LOG = open("%s/logs/acceptance-%s.txt" % (hl.QA, tag), "a")


def say(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    LOG.write(s + "\n")
    LOG.flush()


def holder():
    n = 0
    for lock in ("heavy.lock", "heavy.2.lock"):  # the slot has two places
        try:
            os.kill(int(open("/Volumes/Developer/tmp/" + lock).read().strip()), 0)
            n += 1
        except (OSError, ValueError):
            pass
    return n


def run(args, env):
    loads, held, stop = [], [], threading.Event()

    def sample():
        while True:
            loads.append(os.getloadavg()[0])
            held.append(holder())
            if stop.wait(5.0):
                return

    t = threading.Thread(target=sample)
    t.start()
    t0 = time.time()
    code = subprocess.run([hl.PY, "-I"] + args, env=env).returncode
    stop.set()
    t.join()
    say("   %s: exit %d, %.0f s; load (1 min) %.1f to %.1f, median %.1f; heavy slot places held: median %.0f of 2, both in %d of %d samples" % (
        os.path.basename(args[0]), code, time.time() - t0, min(loads), max(loads), float(np.median(loads)), float(np.median(held)), held.count(2), len(held)))
    if code:
        raise SystemExit(code)


base = dict(os.environ, OPENLIMITER_STEMS_DIR="%s/host/stems-dir-%s" % (hl.QA, tag), RENDER_FORMAT="ZXZhdyAAAAAAAAAA")
os.makedirs(base["OPENLIMITER_STEMS_DIR"], exist_ok=True)
for peak in ("20", "6"):
    name = "-%s%s" % (tag, peak)
    say("== bounce series, song peaking +%s dBFS" % peak, hl.now())
    run([HERE + "/rt_gate.py", "setup", "offline", "finish"], dict(base, RUN=name, PEAK_DB=peak, N="200"))
    out = open("%s/logs/rt-gate%s.txt" % (hl.QA, name)).read()
    keys = ("have a hole", "loaded from", "inside each hole", "render 0:", "frames differing from render 0")
    say("   " + "\n   ".join(q.strip() for q in out.splitlines() if any(k in q for k in keys)))
    last = "%s/host/rt-vst3%s/offtmp.wav" % (hl.QA, name)  # gone when the last render had a hole (kept as holeN.wav)
    if os.path.exists(last):
        x, _ = hl.read(last)
        say("   the last render read back: %d frames, peak %+.6f dBFS, samples over 1.0: %d" % (len(x), hl.peak(x), int((np.abs(x) > 1.0).sum())))
say("== real time, output recorded", hl.now())
run([HERE + "/rt_record.py"], dict(base, RUN="-%s6" % tag))
say("   " + "\n   ".join(q.strip() for q in open("%s/logs/rt-record-%s6.txt" % (hl.QA, tag)).read().splitlines()[1:]))
