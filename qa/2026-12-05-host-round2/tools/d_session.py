#!/opt/homebrew/bin/python3.14
"""Part D: what a user does after the song was analysed. One instance, song A, "other" at -6 dB, played once, then:
  1. a render of 10 s to 16 s only (time selection);
  2. the item moved 0.5 s later and back, rendered without playing again;
  3. a render at 44.1 and at 96 kHz from the 48 kHz session.
Each case is set against the render with the module off made the same way. "share" = how much of the expected change is in the
difference (1 = the right stems, 0 = none of it).
  OPENLIMITER_STEMS_DIR=<empty folder> d_session.py
"""
import os
import sys
import time

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analysis as an  # noqa: E402
import hostlib2 as hl  # noqa: E402

LOG = open("%s/logs/d-session%s.txt" % (hl.QA, os.environ.get("RUN", "")), "a")
FULL = len(an.song("A")) // 4096
SR = hl.RATE


def say(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    LOG.write(s + "\n")
    LOG.flush()


def share(d, e):
    n = min(len(d), len(e))
    return float(np.sum(d[:n] * e[:n]) / np.sum(e[:n] ** 2))


def main():
    os.environ["OPENLIMITER_STEMS_DIR"]
    h = hl.Host.get("d-session" + os.environ.get("RUN", ""), env={"OPENLIMITER_STEM_MODEL": hl.MODEL})
    h.new_track(path=an.SONGS["A"], fx=hl.FORMATS["vst3"], name="songA")
    say("== D: after the analysis", hl.now(), hl.uptime())
    say("   plug-in from", [q for q in h.lsof() if "Contents/MacOS" in q][:1])
    by = {p["name"]: p["index"] for p in h.params()}

    def put(name, v):
        return h.call("set_param", index=by[name], value=v)["text"]

    def render(label, start=0.0, end=21.0, rate=SR):
        path = "%s/%s.wav" % (h.dir, label)
        if os.path.exists(path):
            os.remove(path)
        h.call("render2", timeout=900, name=label, start=start, seconds=end, outdir=h.dir, samplerate=rate, format="ZXZhdyAAAAAAAAAA")
        time.sleep(0.4)
        x, sr = hl.read(path)
        assert sr == rate, (sr, rate)
        return x

    def pair(label, on_off, **kw):
        put("Stems On", on_off)
        render(label + "-settle", **kw)  # the first render after a change is not clean (findings E3)
        return render(label, **kw)

    put("Classic Limiter On", 0.0)
    say("   Other level:", put("Stems Other Level", (-6 + 24) / 36.0))
    off = pair("off", 0.0)
    off_moved = None
    h.call("item_pos", track=0, pos=0.5)
    off_moved = pair("off-moved", 0.0, end=21.5)
    h.call("item_pos", track=0, pos=0.0)
    off_rate = {r: pair("off-%d" % r, 0.0, rate=r) for r in (44100, 96000)}
    put("Stems On", 1.0)
    h.call("master_mute", on=1)
    h.play_realtime(25.5)
    h.call("master_mute", on=0)
    t0 = time.time()
    while time.time() - t0 < 120 and not any((e or 0) >= FULL for _, _, e in hl.holding_summary()["lists"]):
        time.sleep(1.0)
    time.sleep(12.0)
    say("   analysed: lists", [e for _, _, e in hl.holding_summary()["lists"]])
    exp = an.expected_diff("A", "other", -6.0)

    x = pair("whole", 1.0)
    d = x - off[:len(x)]
    say("   control, whole song: share %.3f; share in the first 4096 frames %.3f" % (share(d, exp), share(d[:4096], exp)))

    x = render("part", start=10.0, end=16.0)
    d = x - off[10 * SR:10 * SR + len(x)]
    e = exp[10 * SR:10 * SR + len(x)]
    say("   1. 10 s to 16 s only: share %.3f; share in the first 4096 frames %.3f; rest %.1f dBFS rms" % (share(d, e), share(d[:4096], e[:4096]), hl.rms(d - e)))

    h.call("item_pos", track=0, pos=0.5)
    for k in (0, 1):
        x = render("moved%d" % k, end=21.5)
        d = x - off_moved[:len(x)]
        e = np.vstack([np.zeros((SR // 2, 2)), exp])[:len(x)]
        stale = exp[:len(x)]  # the stems left where the audio was before the move
        say("   2. item 0.5 s later, render %d: difference from module-off %.1f dBFS rms (expected change %.1f); share of the change moved with the item %.3f, of the change at the old place %.3f; per second share %s" % (
            k, hl.rms(d), hl.rms(e), share(d, e), share(d[:len(stale)], stale), [round(share(d[i * SR:(i + 1) * SR], e[i * SR:(i + 1) * SR]), 2) for i in range(1, 8)]))
    h.call("item_pos", track=0, pos=0.0)
    x = render("moved-back")
    d = x - off[:len(x)]
    say("   moved back: share %.3f" % share(d, exp))

    for r in (44100, 96000):
        x = pair("on-%d" % r, 1.0, rate=r)
        n = min(len(x), len(off_rate[r]))
        d = x[:n] - off_rate[r][:n]
        say("   3. render at %d Hz: difference from module-off %.1f dBFS rms (at 48 kHz the expected change is %.1f); bit equal to module-off: %s; peak of the difference %.1f" % (
            r, hl.rms(d), hl.rms(exp), bool(np.array_equal(x[:n], off_rate[r][:n])), hl.peak(d)))
    x = render("back-48k")
    say("   back at 48 kHz after those: share %.3f" % share(x - off[:len(x)], exp))
    say("   lists now:", [e for _, _, e in hl.holding_summary()["lists"]], hl.uptime().split("load averages:")[-1].strip())
    h.call("open2", path=hl.QA + "/proj/empty.rpp")
    h.quit()


main()
