#!/opt/homebrew/bin/python3.14
"""Host round 2, part C, F3: the clipper's gain-reduction meter on this build must read nothing where nothing is clipped.
OpenClip only (Classic Limiter off), music at -6 dBFS peak (the output ceiling is -1.0), then bursts of noise at -30 dBFS
(round 1: the meter read up to 170 dB at each onset). Real-time play with the editor open, screenshots of its window.

  f3_meter.py [music|bursts|both]       RUN=-x names the run
"""
import os
import struct
import sys
import time

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analysis as an  # noqa: E402
import hostlib2 as hl  # noqa: E402

RUN = os.environ.get("RUN", "")
NAME = "f3-vst3" + RUN
FX = hl.FORMATS["vst3"]
CLASSIC, CLIP_ON = 20, 2650
LOG = open("%s/logs/f3%s.txt" % (hl.QA, RUN), "a")


def say(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    LOG.write(s + "\n")
    LOG.flush()


def write_f32(path, x, rate=hl.RATE):
    x = np.ascontiguousarray(x, dtype="<f4")
    data = x.tobytes()
    ch = x.shape[1]
    head = b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVE" + b"fmt " + struct.pack("<IHHIIHH", 16, 3, ch, rate, rate * ch * 4, ch * 4, 32)
    open(path, "wb").write(head + b"data" + struct.pack("<I", len(data)) + data)


def bursts(seconds=24.0, level_db=-30.0):
    """Noise bursts of 0.5 s at level_db every 1.5 s (stereo, 48 kHz): onsets with nothing to clip."""
    rng = np.random.default_rng(7)
    n = int(seconds * hl.RATE)
    x = np.zeros((n, 2))
    amp = 10 ** (level_db / 20) / 3.0
    for start in np.arange(0.25, seconds - 0.5, 1.5):
        a, b = int(start * hl.RATE), int((start + 0.5) * hl.RATE)
        x[a:b] = np.clip(rng.standard_normal((b - a, 2)) * amp, -10 ** (level_db / 20), 10 ** (level_db / 20))
    return x


def shot(h, name):
    win = hl.rq.editor_window(h.dir, h.pid, "OpenLimiter")
    if not win:
        say("   no editor window for", name)
        return None
    path = os.path.join(h.dir, name + ".png")
    hl.rq.capture(win["id"], path)
    say("   shot %s: %dx%d" % (path, win["width"], win["height"]))
    return path


def run(label, audio):
    h = hl.Host.get(NAME, env={"OPENLIMITER_STEM_MODEL": hl.MODEL}, timeout=120)
    say("== F3,", label, hl.now(), hl.uptime())
    h.call("new_project")
    h.new_track(path=audio, fx=FX, name=label)
    h.call("select", track=0, fx=0)
    h.call("show", open="0")  # a fresh editor opens on the module that is on (src/ui/mod.rs), so close the one made at insertion
    say("   plug-in loaded from:", [q for q in h.lsof() if "OpenLimiter.vst3" in q][:1])
    say("   Classic Limiter ->", h.call("set_param", index=CLASSIC, value=0.0)["text"], "; OpenClip On ->", h.call("set_param", index=CLIP_ON, value=1.0)["text"])
    ps = h.params()
    say("   OpenClip Output Ceiling On/value:", ps[2590]["text"], ps[2591]["text"], "; Input Gain:", ps[2573]["text"], "; Zero Latency:", ps[2575]["text"])
    h.render("settle", 4.0)
    h.call("show", open="1")
    time.sleep(2.0)
    h.call("master_mute", on=1)
    for secs, tag in ((3.0, "play3"), (9.0, "play9")):
        pos, wall = h.play_realtime(secs)
        say("   played %.1f s (position %.2f s), load %s" % (wall, pos, hl.uptime().split("load averages:")[-1].strip()))
        shot(h, "%s-%s-now" % (label, tag))
        time.sleep(2.0)
        shot(h, "%s-%s-2s-later" % (label, tag))
    h.call("master_mute", on=0)
    h.call("show", open="0")
    os.makedirs(hl.QA + "/proj", exist_ok=True)
    h.call("save_project", path="%s/proj/f3-%s.rpp" % (hl.QA, label))  # a saved project: quitting asks nothing


def main():
    what = sys.argv[1] if len(sys.argv) > 1 else "both"
    if what in ("music", "both"):
        x, _ = hl.read(an.SONGS["A"])
        g = 10 ** ((-6.0 - hl.db(float(np.abs(x).max()))) / 20)
        p = "%s/host/songs/songA_m6.wav" % hl.QA
        write_f32(p, x * g)
        say("music: gain %.2f dB, peak %.2f dBFS" % (hl.db(g), hl.peak(x * g)))
        run("music", p)
        h = hl.Host.get(NAME)
        h.quit()
    if what in ("bursts", "both"):
        p = "%s/host/songs/bursts_m30.wav" % hl.QA
        write_f32(p, bursts())
        say("bursts: noise 0.5 s every 1.5 s at -30 dBFS peak")
        run("bursts", p)
        h = hl.Host.get(NAME)
        h.quit()


main()
