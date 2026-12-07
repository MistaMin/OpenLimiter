#!/opt/homebrew/bin/python3.14
"""Part C, G2: do the stem tools' keys work through a real host sidechain?
Track 0: the song with the plug-in (4 channels). Track 1: noise bursts (1 s on, 1 s off) sent to track 0's channels 3/4 only.
The song is analysed once; then, tool by tool, two renders: key track muted and key track playing. A tool that listens to the
sidechain gives different renders, the difference sitting in the seconds with a burst. Control: the same with the tool's own
key switch on Internal (the two renders must be equal). Parameters by name; texts are read back and logged.
"""
import os
import sys
import time

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analysis as an  # noqa: E402
import hostlib2 as hl  # noqa: E402
from f3_meter_lib import write_f32  # noqa: E402

LOG = open("%s/logs/c-g2.txt" % hl.QA, "a")
S = 24.0


def say(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    LOG.write(s + "\n")
    LOG.flush()


def load():
    held = "%d of 2 held" % sum(os.path.exists("/Volumes/Developer/tmp/" + n) for n in ("heavy.lock", "heavy.2.lock"))
    return "load %s, heavy slot %s" % (hl.uptime().split("load averages:")[-1].strip(), held)


# tool: (switches that make it act on its key, the key switches: External then Internal)
TOOLS = {
    "VComp": ({"VComp On": 1, "VComp Threshold 1": 0.35, "VComp Ratio 1": 1.0}, {"VComp Key Source": (1, 0)}),
    "DRest": ({"DRest On": 1, "DRest Threshold": 0.4, "DRest Range": 1.0}, {"DRest Key Source": (1, 0)}),
    "MB": ({"MB On": 1, **{"MB B%d Comp Threshold" % b: 0.3 for b in range(1, 5)}, **{"MB B%d Comp On" % b: 1 for b in range(1, 5)}},
           {"MB B%d Comp Key Source" % b: (1, 0) for b in range(1, 5)}),
    "Supp": ({"Supp On": 1, "Supp Depth": 0.8}, {"Supp Sidechain": (1, 0)}),
    "DEQ": ({"DEQ On": 1, "DEQ Band 1 Dynamic": 1, "DEQ Band 1 Range": 1.0, "DEQ Band 1 Threshold": 0.3}, {"DEQ Band 1 Detector Source": ("External", "Follow")}),
}


def main():
    stems = os.environ["OPENLIMITER_STEMS_DIR"]
    x = an.song("A")
    rng = np.random.default_rng(3)
    key = np.clip(rng.standard_normal((len(x), 2)) * 0.18, -0.5, 0.5)
    key[(np.arange(len(x)) // hl.RATE) % 2 == 1] = 0.0
    path = "%s/host/songs/key_bursts.wav" % hl.QA
    write_f32(path, key)
    h = hl.Host.get("g2" + os.environ.get("RUN", ""), env={"OPENLIMITER_STEM_MODEL": hl.MODEL})
    say("== G2: stem tools' keys through a host sidechain", hl.now(), load(), "stems folder", os.path.basename(stems))
    h.new_track(path=an.SONGS["A"], fx=hl.FORMATS["vst3"], name="song", nchan=4)
    h.new_track(path=path, name="key")
    say("   send:", h.call("send", src=1, dst=0, srcchan=0, dstchan=2, mainoff=1))
    h.call("select", track=0, fx=0)
    ps = h.params()
    at = {p["name"]: p for p in ps}

    def set_(name, v):
        i = at["Stems " + name]["index"]
        if isinstance(v, str):  # a choice by its text
            steps = int(round(1 / at["Stems " + name]["step"]))
            for k in range(steps + 1):
                if h.call("set_param", index=i, value=k / steps)["text"] == v:
                    return v
            raise SystemExit("no choice %s in %s" % (v, name))
        return h.call("set_param", index=i, value=float(v))["text"]

    h.call("set_param", index=at["Classic Limiter On"]["index"], value=0.0)
    h.call("set_param", index=at["Stems On"]["index"], value=1.0)
    h.call("set_track", track=1, key="B_MUTE", value=1)
    h.call("master_mute", on=1)
    h.play_realtime(S + 1.5)
    h.call("master_mute", on=0)
    t0 = time.time()
    while time.time() - t0 < 120 and not any((e or 0) >= len(x) // 4096 for _, _, e in hl.holding_summary()["lists"]):
        time.sleep(1.0)
    time.sleep(3.0)
    say("   analysed: lists", [e for _, _, e in hl.holding_summary()["lists"]])
    off = {}

    def pair(label):
        out = []
        for muted in (1, 0):
            h.call("set_track", track=1, key="B_MUTE", value=muted)
            h.render("settle", S)  # the first render after a change is not clean (findings E3)
            y, _ = h.render("%s-%s" % (label, "keyoff" if muted else "keyon"), S)
            out.append(y)
        return out

    base = pair("none")
    say("   all tools off: key muted against key playing: equal %s" % np.array_equal(base[0], base[1]))
    for tool, (act, switches) in TOOLS.items():
        texts = {n: set_(n, v) for n, v in act.items()}
        ext = set_("%s Ext Key" % tool, "Sidechain") if "Stems %s Ext Key" % tool in at else "-"
        for which, label in ((0, "external"), (1, "internal")):
            sw = {n: set_(n, v[which]) for n, v in switches.items()}
            a, b = pair("%s-%s" % (tool, label))
            d = b - a
            on = np.concatenate([d[k * hl.RATE:(k + 1) * hl.RATE] for k in range(2, 22, 2)])
            gap = np.concatenate([d[k * hl.RATE + hl.RATE // 2:(k + 1) * hl.RATE] for k in range(3, 23, 2)])
            say("   %-5s key switch %s (%s), Ext Key %s: key on against key off: equal %s; difference rms %.1f dBFS in the burst seconds, %.1f in the second half of the silent seconds; "
                "tool against all-off (key muted) %.1f dBFS; render peak %.2f; %s" % (
                    tool, label, sorted(set(sw.values())), ext, np.array_equal(a, b), hl.rms(on), hl.rms(gap), hl.rms(a - base[0]), hl.peak(b), load()))
        say("      settings: %s" % texts)
        for n, v in act.items():
            if n.endswith(" On") and not n.startswith("MB B"):
                set_(n, 0)
    # nothing routed at all: a 2-channel track and no send. Own detector, or silence as the key?
    h.call("open2", path=hl.QA + "/proj/empty.rpp")
    h.new_track(path=an.SONGS["A"], fx=hl.FORMATS["vst3"], name="alone")
    h.call("select", track=0, fx=0)
    h.call("set_param", index=at["Classic Limiter On"]["index"], value=0.0)
    h.call("set_param", index=at["Stems On"]["index"], value=1.0)
    h.render("settle", S)
    plain, _ = h.render("alone-off", S)
    for tool, (act, switches) in TOOLS.items():
        for n, v in act.items():
            set_(n, v)
        got = {}
        for which, label in ((0, "external"), (1, "internal")):
            for n, v in switches.items():
                set_(n, v[which])
            h.render("settle", S)
            got[label], _ = h.render("alone-%s-%s" % (tool, label), S)
        say("   no sidechain, %-5s: external against internal: equal %s, difference %.1f dBFS rms; external against tool off %.1f; internal against tool off %.1f" % (
            tool, np.array_equal(got["external"], got["internal"]), hl.rms(got["external"] - got["internal"]), hl.rms(got["external"] - plain), hl.rms(got["internal"] - plain)))
        for n, v in act.items():
            if n.endswith(" On") and not n.startswith("MB B"):
                set_(n, 0)
    h.quit()


main()
