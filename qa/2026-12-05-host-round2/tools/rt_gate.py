#!/opt/homebrew/bin/python3.14
"""Host round 2, step 2: in real time (and in an online render, which runs through the host's real-time engine), what does the SDK's gate do
when REAPER saves the project or changes the track's name or colour? Needs the probe build (OPENLIMITER_PROBE_DIR: sdk-gate.log).

  rt_gate.py STEP [STEP ...]
    setup    hot song (peak +6 dBFS) on a track with the plugin, limiter on, stems off; the session saved; speed variants
    quiet    N online renders of it with nothing done to the track (baseline, null between renders)
    name     an online render with the track renamed ~15 times a second (the script loop of the host), counts and holes
    color    the same with the track colour
    save     the same with Main_SaveProject (the plugin's state saved by the host: ungated for this plugin)
    undo     the same with undo points
    play     real-time transport play (no file), master muted, with save + name + colour in turn
Environment: RUN=-x names the run, N=quiet renders.
"""
import json
import os
import re
import struct
import sys
import time

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analysis as an  # noqa: E402
import hostlib2 as hl  # noqa: E402

RUN = os.environ.get("RUN", "")
NAME = "rt-vst3" + RUN
FX = hl.FORMATS["vst3"]
PROBE = "%s/host/probe-rt%s" % (hl.QA, RUN)
GATE = PROBE + "/sdk-gate.log"
LOG = open("%s/logs/rt-gate%s.txt" % (hl.QA, RUN), "a")
HOT = "%s/host/songs/songA_hot%s.wav" % (hl.QA, "" if os.environ.get("PEAK_DB", "6.0") == "6.0" else os.environ["PEAK_DB"])
STATE = "%s/host/%s-state.json" % (hl.QA, NAME)
PEAK_DB = float(os.environ.get("PEAK_DB", "6.0"))
KV = re.compile(r"(\w+)=(\S+)")
STEPS = sys.argv[1:]


def say(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    LOG.write(s + "\n")
    LOG.flush()


def host():
    os.makedirs(PROBE, exist_ok=True)
    return hl.Host.get(NAME, env={"OPENLIMITER_STEM_MODEL": hl.MODEL, "OPENLIMITER_PROBE_DIR": PROBE})


def write_f32(path, x, rate=hl.RATE):
    x = np.ascontiguousarray(x, dtype="<f4")
    data = x.tobytes()
    ch = x.shape[1]
    head = b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVE" + b"fmt " + struct.pack("<IHHIIHH", 16, 3, ch, rate, rate * ch * 4, ch * 4, 32)
    open(path, "wb").write(head + b"data" + struct.pack("<I", len(data)) + data)


def gate_size():
    try:
        return os.path.getsize(GATE)
    except OSError:
        return 0


def gate_lines(a, b):
    if not os.path.exists(GATE):
        return []
    with open(GATE, "rb") as f:
        f.seek(a)
        text = f.read(b - a).decode("utf-8", "replace")
    out = []
    for line in text.splitlines():
        d = {k: v for k, v in KV.findall(line)}
        d["tag"] = line.split()[0] if line.strip() else ""
        out.append(d)
    return out


def gate_report(a, b, label):
    """What the SDK's gate saw between two sizes of the log: calls taking the gate, calls that did not, runs of dry blocks."""
    ls = gate_lines(a, b)
    ex = [d for d in ls if d["tag"] == "EXCL"]
    st = [d for d in ls if d["tag"] == "STATE"]
    sk = [d for d in ls if d["tag"] == "SKIP"]
    kinds = {}
    for d in ex:
        kinds[d["kind"]] = kinds.get(d["kind"], 0) + 1
    waits = sorted(int(d["gate_wait_us"]) for d in ex)
    holds = [int(d["hold_us"]) for d in ex]
    sk_frames = [int(d["frames"]) for d in sk]
    say("   %s gate: %d calls that took the gate %s%s; hold max %s us; wait (us) median %s, p90 %s, max %s;  ungated state calls: %s%s;  runs of dry blocks: %d (blocks %s, frames %s, frames total %d, peak of the dry output %s dB)" % (
        label, len(ex), kinds, " threads %s" % sorted({d["thread"] for d in ex}) if ex else "", max(holds) if holds else "-",
        waits[len(waits) // 2] if waits else "-", waits[int(len(waits) * .9)] if waits else "-", waits[-1] if waits else "-",
        len(st), " (%s; us max %d)" % (sorted({d["kind"] for d in st}), max(int(d["us"]) for d in st)) if st else "",
        len(sk), [int(d["blocks"]) for d in sk], sk_frames, sum(sk_frames), [float(d["peak_db"]) for d in sk]))
    return ex, st, sk


def runs_of(mask, gap=512):
    idx = np.flatnonzero(mask)
    out = []
    if idx.size:
        s = p = idx[0]
        for i in idx[1:]:
            if i - p > gap:
                out.append((int(s), int(p) + 1))
                s = i
            p = i
        out.append((int(s), int(p) + 1))
    return out


def wav_report(x, base, label):
    """The render against the baseline render: stretches that differ (hole = the dry signal went through), and samples over the baseline's peak."""
    n = min(len(x), len(base))
    d = np.abs(x[:n] - base[:n]).max(axis=1) > 0
    runs = runs_of(d)
    top = float(np.abs(base).max())
    over = np.abs(x[:n]).max(axis=1) > top * 1.0001
    say("   %s render: %d frames; peak %.2f dBFS (baseline %.2f); frames differing from the baseline: %d in %d stretches %s; frames over the baseline's peak: %d; peak inside the stretches %s dBFS" % (
        label, len(x), hl.db(float(np.abs(x).max())), hl.db(top), int(d.sum()), len(runs), runs[:8], int(over.sum()),
        [round(hl.db(float(np.abs(x[a:b]).max())), 2) for a, b in runs[:8]]))
    return runs


def save_state(st):
    json.dump(st, open(STATE, "w"), indent=1)


def load_state():
    return json.load(open(STATE)) if os.path.exists(STATE) else {}


def speed_project(path, value):
    src = open(path).read()
    out = path.replace(".rpp", "-speed%d.rpp" % value)
    open(out, "w").write(re.sub(r"(?m)^(\s*RENDER_1X )\d+", r"\g<1>%d" % value, src))
    return out


def setup():
    say("== step 2, setup", hl.now(), hl.uptime())
    x, _ = hl.read(an.SONGS["A"])
    g = 10 ** ((PEAK_DB - hl.db(float(np.abs(x).max()))) / 20)
    write_f32(HOT, x * g)
    say("hot song: gain %.2f dB, peak %.2f dBFS, %d frames -> %s" % (hl.db(g), hl.db(float(np.abs(x * g).max())), len(x), HOT))
    h = host()
    h.new_track(path=HOT, fx=FX, name="hot")
    h.call("select", track=0, fx=0)
    say("   plug-in loaded from:", [q for q in h.lsof() if "OpenLimiter.vst3" in q][:1])
    ps = h.params()
    say("   %d parameters" % len(ps))
    by_name = {p["name"]: p["index"] for p in ps}
    on = by_name.get("Stems On")
    if on is not None:
        say("   Stems On (index %d) was %s ->" % (on, ps[on]["text"]), h.call("set_param", index=on, value=0.0)["text"])
    say("   Classic Limiter On:", ps[by_name["Classic Limiter On"]]["text"], "; Threshold:", ps[by_name["Threshold"]]["text"], "; Output:", ps[by_name["Output"]]["text"], "; Gain L/R:", ps[0]["text"], ps[1]["text"])
    path = "%s/proj/%s.rpp" % (hl.QA, NAME)
    h.call("save_project", path=path)
    save_state({"proj": path, "speed2": speed_project(path, 2)})
    say("saved", path)


def reopen(h, speed=2):
    st = load_state()
    r = h.call("open2", path=st["speed2"], track=0, fx=0, timeout=300)
    say("   project reopened (online render) in %.2f s" % r["seconds"])


def quiet():
    h = host()
    say("== step 2, quiet online renders (nothing done to the track)", hl.now(), hl.uptime())
    reopen(h)
    base = None
    for k in range(int(os.environ.get("N", "3"))):
        a = gate_size()
        x, taken = h.render("quiet%d" % k, 24.0)
        b = gate_size()
        say("render %d: %.1f s taken; load %s" % (k, taken, hl.uptime().split("load averages:")[-1].strip()))
        gate_report(a, b, "render %d" % k)
        if base is None and k >= 1:
            base = x
            save_state(dict(load_state(), base="%s/host/%s/base.wav" % (hl.QA, NAME)))
            write_f32(load_state()["base"], x)
        if base is not None and k >= 2:
            wav_report(x, base, "render %d against render 1" % k)
    if base is None:
        say("need N >= 2")


def hammered(mode, n, every, label):
    h = host()
    st = load_state()
    base, _ = hl.read(st["base"])
    say("== step 2, online render with the track's %s changed: %d changes, one every %d loop runs" % (label, n, every), hl.now(), hl.uptime())
    reopen(h)
    h.call("hammer", mode=mode, n=n, every=every)
    a = gate_size()
    x, taken = h.render("hammer_%s" % mode, 24.0)
    b = gate_size()
    s = h.call("hammer_status")
    say("   render %.1f s taken; the host's script loop made %s of %d changes during it (running %s, %.1f s)" % (taken, s["done"], n, s["running"], s["seconds"]))
    h.call("hammer_stop")
    gate_report(a, b, mode)
    wav_report(x, base, mode)


def play():
    h = host()
    say("== step 2, transport play in real time, master muted: save, name, colour in turn", hl.now(), hl.uptime())
    reopen(h)
    for mode, n, every in (("save", 12, 60), ("name", 300, 2), ("color", 300, 2), ("undo", 150, 4)):
        h.call("hammer", mode=mode, n=n, every=every)
        h.call("master_mute", on=1)
        a = gate_size()
        pos, wall = h.play_realtime(25.0)
        b = gate_size()
        h.call("master_mute", on=0)
        s = h.call("hammer_status")
        say("   %s: played %.1f s (position %.2f s); changes made: %s of %d; load %s" % (mode, wall, pos, s["done"], n, hl.uptime().split("load averages:")[-1].strip()))
        h.call("hammer_stop")
        gate_report(a, b, "play + " + mode)


def offline():
    """Full-speed offline renders of the hot song (the way a bounce runs): how many have a hole, how long, and how far over the limiter's ceiling."""
    h = host()
    st = load_state()
    n_all = int(os.environ.get("N", "30"))
    say("== step 2, %d full-speed offline renders of the hot song (limiter on, ceiling 0 dBFS)" % n_all, hl.now(), hl.uptime())
    r = h.call("open2", path=st["proj"], track=0, fx=0, timeout=300)
    say("   project reopened (full speed) in %.2f s" % r["seconds"])
    first = None
    found = []
    for k in range(n_all):
        a = gate_size()
        x, taken = h.render("offtmp", 24.0)
        b = gate_size()
        if first is None:
            first = x
            say("   render 0: %.1f s taken (peak %.2f dBFS), the reference for this run" % (taken, hl.peak(x)))
            continue
        n = min(len(x), len(first))
        d = np.abs(x[:n] - first[:n]).max(axis=1) > 0
        runs = runs_of(d)
        ls = gate_lines(a, b)
        ex = [q for q in ls if q["tag"] == "EXCL"]
        sk = [q for q in ls if q["tag"] == "SKIP"]
        top = float(np.abs(first).max())
        over = int((np.abs(x[:n]).max(axis=1) > top * 1.0001).sum())
        if runs or sk:
            os.replace(os.path.join(h.dir, "offtmp.wav"), os.path.join(h.dir, "hole%d.wav" % k))
            found.append((k, runs, sk, over, max([hl.peak(x[a:b]) for a, b in runs] or [-999.0])))
            say("   render %d (%.1f s, load %s): %d gate calls (waits us %s); frames differing from render 0: %d in %s; dry runs in the SDK log: blocks %s frames %s dry peak %s dB; frames over the ceiling: %d, peak %.2f dBFS, inside the holes %s dBFS (ceiling %.2f)" % (
                k, taken, hl.uptime().split("load averages:")[-1].strip(), len(ex), [int(q["gate_wait_us"]) for q in ex], int(d.sum()), runs[:4],
                [int(q["blocks"]) for q in sk], [int(q["frames"]) for q in sk], [float(q["peak_db"]) for q in sk], over, hl.peak(x), [round(hl.peak(x[a:b]), 2) for a, b in runs[:4]], hl.db(top)))
    say("   %d of %d renders (after the reference) have a hole; frames lost %s; frames over the ceiling %s; worst peak over %s" % (
        len(found), n_all - 1, [sum(b - a for a, b in f[1]) for f in found], [f[3] for f in found], "-"))
    if found:
        say("   peak of the output inside each hole (dBFS; the ceiling is 0.00): %s" % [round(f[4], 2) for f in found])


def finish():
    h = host()
    h.quit()
    say("REAPER quit (the objects' rings are written when they are destroyed)")


TABLE = {"offline": offline, "setup": setup, "quiet": quiet, "play": play, "finish": finish,
         "name": lambda: hammered("name", 400, 2, "name"), "color": lambda: hammered("color", 400, 2, "colour"),
         "save": lambda: hammered("save", 12, 60, "project save"), "undo": lambda: hammered("undo", 200, 4, "undo point")}
for s in STEPS:
    TABLE[s]()
