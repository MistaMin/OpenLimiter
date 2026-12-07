#!/opt/homebrew/bin/python3.14
"""Acceptance of a corrected release under a load of its own: the released and the corrected VST3 bounce the same song in
turns of 20 renders (full speed, 32-bit float, song peaking +20 dBFS, limiter on, ceiling 0.00 dBFS), 200 each against the
build's own first render; then 50 renders of the corrected CLAP. The load is BUSY (default 40) busy loops of this script,
each of which ends by itself after 90 minutes even if the script dies.

  OPENLIMITER_STEMS_DIR=<folder> hotfix_series.py

The bundles: release104/VST3 (released) and hotfix105/ (corrected). Quiet-machine reference: host/rt-vst3-104h/offtmp.wav
(released build, 12-05, load 5 to 8, 24-bit). A render of the corrected build that differs is kept in host/hf-keep/.
"""
import atexit
import os
import re
import shutil
import signal
import subprocess
import sys
import time

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import hostlib2 as hl  # noqa: E402

QA = hl.QA
BUSY = int(os.environ.get("BUSY", "40"))
TOTAL, TURN = int(os.environ.get("TOTAL", "200")), int(os.environ.get("TURN", "20"))
SONG = QA + "/host/songs/songA_hot20.wav"
QUIET = QA + "/host/rt-vst3-104h/offtmp.wav"
KEEP = QA + "/host/hf-keep"
LOG = open(QA + "/logs/hotfix-105-series.txt", "a")
os.environ["RENDER_FORMAT"] = "ZXZhdyAAAAAAAAAA"
os.environ["OPENLIMITER_STEMS_DIR"]
SPINNERS = []


def say(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    LOG.write(s + "\n")
    LOG.flush()


def stop_load():
    for p in SPINNERS:
        p.kill()
    for p in SPINNERS:
        p.wait()
    SPINNERS.clear()


def ini(key, folder):
    path = QA + "/host/cfg/reaper.ini"
    s = open(path, encoding="utf-8", errors="surrogateescape").read()
    s, n = re.subn(r"(?m)^%s=.*$" % key, "%s=%s" % (key, folder), s)
    assert n == 1, (key, n)
    open(path, "w", encoding="utf-8", errors="surrogateescape").write(s)


def stretches(mask, gap=512):
    idx = np.flatnonzero(mask)
    if not idx.size:
        return []
    cut = np.flatnonzero(np.diff(idx) > gap)
    return [(int(a), int(b) + 1) for a, b in zip(idx[np.r_[0, cut + 1]], idx[np.r_[cut, idx.size - 1]])]


class Build:
    def __init__(self, label, key, folder, fmt, binary):
        self.label, self.key, self.folder, self.fmt = label, key, QA + "/" + folder, fmt
        self.binary = self.folder + "/" + binary
        self.name = "hf-" + label
        self.ref, self.rows, self.rejected = None, [], 0

    def host(self):
        ini(self.key, self.folder)
        h = hl.Host(self.name)
        return h

    def setup(self):
        h = self.host()
        h.new_track(path=SONG, fx=hl.FORMATS[self.fmt], name="hot")
        h.call("select", track=0, fx=0)
        at = {p["name"]: p for p in h.params()}
        if "Stems On" in at:
            h.call("set_param", index=at["Stems On"]["index"], value=0.0)
        loaded = [q for q in h.lsof() if "Contents/MacOS" in q]
        assert loaded == [self.binary], (loaded, self.binary)
        sha = subprocess.run(["shasum", self.binary], capture_output=True, text=True).stdout[:40]
        say("   %s: %d parameters; Classic Limiter On %s, Threshold %s, Output %s; host holds %s sha1 %s" % (
            self.label, len(at), at["Classic Limiter On"]["text"], at["Threshold"]["text"], at["Output"]["text"], loaded[0][len(QA) + 1:], sha))
        h.call("save_project", path="%s/proj/%s.rpp" % (QA, self.name))
        h.quit()

    def turn(self, n):
        h = self.host()
        h.call("open2", path="%s/proj/%s.rpp" % (QA, self.name), track=0, fx=0, timeout=600)
        assert [q for q in h.lsof() if "Contents/MacOS" in q] == [self.binary]
        if self.ref is None:
            self.take_ref(h)
        for _ in range(n):
            self.compare(h, self.render(h))
        h.quit()

    def render(self, h):
        if shutil.disk_usage(QA).free < 300e6:
            raise SystemExit("less than 300 MB free on the drive: stopped")
        x, _ = h.render("r", 24.0)
        return x

    def take_ref(self, h):
        """The first render that is shown clean: no sample over the ceiling and equal to the quiet-machine render. One that is not
        clean is the control's own fault on the released build; on a corrected build it is a failed render and is counted."""
        q, _ = hl.read(QUIET)
        for attempt in range(1, 31):
            x = self.render(h)
            n = min(len(q), len(x))
            d = float(np.abs(x[:n] - q[:n]).max())
            over = int((np.abs(x) > 1.0).sum())
            clean = over == 0 and d <= 2.0 ** -23 and len(x) == len(q)
            say("   %s reference candidate %d (load %.1f): %d frames, peak %+.6f dBFS, samples over 1.0: %d; against the quiet-machine render: largest difference %.2g (one 24-bit step is %.2g): %s" % (
                self.label, attempt, os.getloadavg()[0], len(x), hl.peak(x), over, d, 2.0 ** -23, "clean, taken as the reference" if clean else "NOT clean"))
            if clean:
                self.ref = x
                shutil.copy(os.path.join(h.dir, "r.wav"), "%s/%s-reference.wav" % (KEEP, self.label))
                return
            self.rejected += 1
            if self.label != "released":
                self.rows.append({"load": os.getloadavg()[0], "differs": True, "over": over, "peak": hl.peak(x), "stretch": 0, "loud": 0})
                shutil.copy(os.path.join(h.dir, "r.wav"), "%s/%s-notclean%02d.wav" % (KEEP, self.label, attempt))
        raise SystemExit("no clean render of the %s build in 30" % self.label)

    def compare(self, h, x):
        k = len(self.rows) + 1
        load = os.getloadavg()[0]
        n = min(len(x), len(self.ref))
        diff = np.abs(x[:n] - self.ref[:n]).max(axis=1) > 0
        over = np.abs(x[:n]).max(axis=1) > 1.0
        row = {"load": load, "differs": bool(diff.any()) or len(x) != len(self.ref), "over": int((np.abs(x) > 1.0).sum()),
               "peak": hl.peak(x), "stretch": max([b - a for a, b in stretches(diff)] or [0]),
               "loud": max([b - a for a, b in stretches(over)] or [0])}
        self.rows.append(row)
        if not row["differs"]:
            say("   %s %3d load %5.1f: equal" % (self.label, k, load))
            return
        say("   %s %3d load %5.1f: DIFFERS in %s; samples over the ceiling %d, peak %+.2f dBFS, longest stretch %d frames, longest over the ceiling %d" % (
            self.label, k, load, stretches(diff)[:4], row["over"], row["peak"], row["stretch"], row["loud"]))
        shutil.copy(os.path.join(h.dir, "r.wav"), "%s/%s-%03d.wav" % (KEEP, self.label, k))
        if self.label == "released":  # the control: keep its three loudest (disk space); every one of the corrected build is kept
            kept = sorted((r["peak"], i + 1) for i, r in enumerate(self.rows) if r["differs"])
            for _, i in kept[:-3]:
                try:
                    os.remove("%s/released-%03d.wav" % (KEEP, i))
                except OSError:
                    pass

    def summary(self):
        r = self.rows
        bad = [q for q in r if q["differs"]]
        loads = [q["load"] for q in r]
        say("SUMMARY %s: %d of %d renders differ from the reference; samples over the ceiling in %d renders, most %d; highest peak %+.2f dBFS (ceiling 0.00); longest differing stretch %d frames, longest stretch over the ceiling %d frames; load %.1f to %.1f, median %.1f; renders rejected as reference %d" % (
            self.label, len(bad), len(r), sum(q["over"] > 0 for q in r), max([q["over"] for q in r] or [0]), max(q["peak"] for q in r),
            max([q["stretch"] for q in bad] or [0]), max([q["loud"] for q in bad] or [0]), min(loads), max(loads), float(np.median(loads)), self.rejected))


def main():
    os.makedirs(KEEP, exist_ok=True)
    released = Build("released", "vstpath_arm64", "release104/VST3", "vst3", "OpenLimiter.vst3/Contents/MacOS/OpenLimiter")
    fixed = Build("corrected", "vstpath_arm64", "hotfix105", "vst3", "OpenLimiter.vst3/Contents/MacOS/OpenLimiter")
    clap = Build("clap", "clap_path_macos-aarch64", "hotfix105", "clap", "OpenLimiter.clap/Contents/MacOS/OpenLimiter")
    say("== corrected release, acceptance under load", time.strftime("%Y-%m-%d %H:%M:%S"), "load before", round(os.getloadavg()[0], 1))
    atexit.register(stop_load)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    for b in (released, fixed, clap):
        b.setup()
    SPINNERS.extend(subprocess.Popen(["/usr/bin/perl", "-e", "alarm shift; 1 while 1", "5400"]) for _ in range(BUSY))
    say("   load made by this script: %d processes `perl -e 'alarm shift; 1 while 1' 5400` on %d cores" % (BUSY, os.cpu_count()))
    time.sleep(90)
    say("   load after 90 s: %.1f" % os.getloadavg()[0])
    for t in range(TOTAL // TURN):
        for b in (released, fixed):
            say("-- turn %d, %s" % (t + 1, b.label), time.strftime("%H:%M:%S"))
            b.turn(TURN)
        released.summary()
        fixed.summary()
    say("-- corrected CLAP", time.strftime("%H:%M:%S"))
    clap.turn(int(os.environ.get("CLAP_N", "50")))
    stop_load()
    for b in (released, fixed, clap):
        b.summary()
    a, b, c = released.ref, fixed.ref, clap.ref
    say("   references: released against corrected VST3 bit equal %s; corrected VST3 against CLAP bit equal %s" % (np.array_equal(a, b), np.array_equal(b, c)))
    say("   load processes stopped", time.strftime("%H:%M:%S"))


main()
