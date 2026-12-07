#!/opt/homebrew/bin/python3.14
"""Part C: a module's page in the host, screenshots taken WHILE the transport plays (master muted).
The editor opens on the first module of the rack, so only the module under test is on and "Rack Modules" is 0.
Parameters are looked up by name.

  c_pages.py f3            the clipper's meter: music at -6 dBFS peak, then noise bursts at -30 dBFS (nothing to clip)
Environment: OPENLIMITER_STEMS_DIR (required), HOSTNAME_ the host folder name (default c-vst3), FMT (vst3).
"""
import os
import sys
import time

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analysis as an  # noqa: E402
import hostlib2 as hl  # noqa: E402
from f3_meter_lib import bursts, write_f32  # noqa: E402

RUN = os.environ.get("RUN", "")  # keeps the host folders and projects of another build
NAME = os.environ.get("HOSTNAME_", "c-vst3" + RUN)
FX = hl.FORMATS[os.environ.get("FMT", "vst3")]
LOG = open("%s/logs/c-pages.txt" % hl.QA, "a")


def say(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    LOG.write(s + "\n")
    LOG.flush()


def load():
    held = "%d of 2 held" % sum(os.path.exists("/Volumes/Developer/tmp/" + n) for n in ("heavy.lock", "heavy.2.lock"))
    return "load %s, heavy slot %s" % (hl.uptime().split("load averages:")[-1].strip(), held)


class Page:
    def __init__(self, audio, module_on, label, env=None, name=NAME):
        self.h = h = hl.Host.get(name, env=env if env is not None else {"OPENLIMITER_STEM_MODEL": hl.MODEL})
        h.call("open2", path=hl.QA + "/proj/empty.rpp")  # "noprompt:": "new project" asks to save, a modal box
        h.new_track(path=audio, fx=FX, name=label)
        h.call("show", open="0")
        self.by = {p["name"]: p["index"] for p in h.params()}
        self.set("Classic Limiter On", 0.0)
        self.set("Rack Modules", 0.0)
        if module_on:
            self.set(module_on, 1.0)
        say("   plug-in from", [q.split("/OpenLimiter/")[-1] for q in h.lsof() if "Contents/MacOS" in q][:1], load())

    def set(self, name, norm):
        r = self.h.call("set_param", index=self.by[name], value=norm)
        say("   %s -> %s" % (name, r["text"]))
        return r["text"]

    def open(self):
        self.h.render("settle", 2.0)  # the host hands the changes to the plug-in
        self.h.call("show", open="1")
        time.sleep(2.0)

    def shot(self, name):
        win = hl.rq.editor_window(self.h.dir, self.h.pid, "OpenLimiter")
        if not win:
            say("   no editor window for", name)
            return None
        path = os.path.join(self.h.dir, name + ".png")
        hl.rq.capture(win["id"], path)
        say("   shot %s (%dx%d) at %s" % (name, win["width"], win["height"], hl.now()))
        return path

    def play_shots(self, label, times, pos=0.0):
        self.h.call("master_mute", on=1)
        self.h.call("play", pos=pos)
        t0 = time.time()
        for i, t in enumerate(times):
            time.sleep(max(0.0, t - (time.time() - t0)))
            at = self.h.call("playinfo")
            self.shot("%s-%d" % (label, i))
            say("      play state %s, position %.2f s" % (at["state"], at["pos"]))
        self.h.call("stop")
        self.h.call("master_mute", on=0)

    def done(self, label):
        self.h.call("show", open="0")
        self.h.call("save_project", path="%s/proj/c-%s.rpp" % (hl.QA, label))


def f3():
    say("== F3: the clipper's gain-reduction meter", hl.now(), load())
    x = an.song("A")
    g = 10 ** ((-6.0 - hl.db(float(np.abs(x).max()))) / 20)
    music = "%s/host/songs/songA_m6.wav" % hl.QA
    write_f32(music, x * g)
    quiet = "%s/host/songs/bursts_m30.wav" % hl.QA
    write_f32(quiet, bursts())
    for label, audio, times in (("f3-music", music, (3.0, 6.0, 9.0, 14.0)), ("f3-bursts", quiet, (1.9, 3.6, 6.4, 9.6)),
                                 ("f3-hot", hl.QA + "/host/songs/songA_hot6.wav", (6.0, 14.0))):
        if sys.argv[2:] and label != "f3-" + sys.argv[2]:
            continue
        p = Page(audio, "OpenClip On", label)
        p.open()
        p.play_shots(label, times)
        r, _ = p.h.render(label + "-render", 24.0)
        say("   render: input peak %.2f dBFS, output peak %.2f dBFS, rms in %.2f out %.2f" % (
            hl.peak(hl.read(audio)[0]), hl.peak(r), hl.rms(hl.read(audio)[0]), hl.rms(r)))
        p.done(label)


def g1():
    """The Stem Mastering page in its states. Each state gets its own REAPER: the model variable and the stems folder are read there."""
    say("== G1: the Stem Mastering page", hl.now(), load())
    os.environ.pop("OPENLIMITER_STEM_MODEL", None)  # "no model" is the variable unset (a missing file hangs an offline render)
    stems = os.environ["OPENLIMITER_STEMS_DIR"]
    song = an.SONGS["A"]
    if "nomodel" in sys.argv[2:]:
        p = Page(song, "Stems On", "g1-nomodel", env={}, name="g1-nomodel" + RUN)
        p.open()
        p.shot("g1-nomodel-idle")
        p.play_shots("g1-nomodel-play", (4.0,))
        time.sleep(6.0)
        p.shot("g1-nomodel-after")
        p.done("g1-nomodel")
        p.h.quit()
    if "model" in sys.argv[2:]:
        p = Page(song, "Stems On", "g1", name="g1" + RUN)
        p.open()
        say("   stems folder %s: %s" % (stems, hl.holding_summary()))
        p.shot("g1-idle")
        p.play_shots("g1-play", (3.0, 12.0, 23.0))
        t0 = time.time()
        for i, t in enumerate((1.0, 4.0, 9.0, 16.0, 30.0)):
            time.sleep(max(0.0, t - (time.time() - t0)))
            p.shot("g1-after-%d" % i)
            h = hl.holding_summary()
            say("      %.0f s after the stop: lists %s, stem files %d (%d bytes)" % (t, [e for _, _, e in h["lists"]], h["stem_files"], h["stem_bytes"]))
        p.h.call("show", open="0")
        p.h.call("save_project", path=hl.QA + "/proj/g1%s.rpp" % RUN)
        p.h.quit()
    if "restored" in sys.argv[2:]:
        h = hl.Host.get("g1-restored" + RUN, env={"OPENLIMITER_STEM_MODEL": hl.MODEL})
        r = h.call("open2", path=hl.QA + "/proj/g1%s.rpp" % RUN, track=0, fx=0)
        say("   project with stems to restore opened in %.2f s, %s" % (r["seconds"], load()))
        h.call("show", open="1")
        p = Page.__new__(Page)
        p.h = h
        time.sleep(2.0)
        p.shot("g1-restored-idle")
        p.play_shots("g1-restored-play", (3.0, 10.0))
        h.call("show", open="0")
        h.call("open2", path=hl.QA + "/proj/empty.rpp")
        h.quit()


if __name__ == "__main__":
    os.environ["OPENLIMITER_STEMS_DIR"]
    {"f3": f3, "g1": g1}[sys.argv[1]]()
