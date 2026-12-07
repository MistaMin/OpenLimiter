#!/opt/homebrew/bin/python3.14
"""Host round 2, part A (and B for CLAP and AU): do the stems survive a render?

  a_stems.py FORMAT STEP [STEP ...]        FORMAT = vst3 | clap | au

Steps, in the order of the coordinator's list (each step keeps its results in host/a-FORMAT-state.json, so a run
that stops can be taken up again; REAPER of this run stays up between steps):
  discover  launch REAPER with the model in its environment, put the song on a track with the plugin, list the parameters
  base      A.0   the same render with the module off, twice
  play      A.1   module on, one stem down 6 dB, play the song once in real time, wait for the stems on disk
  renders   A.2/A.3/A.5   an offline render, a second one, their null, the difference per second, the holding place
  save      saves the session (for the restart)
"""
import json
import math
import os
import re
import sys
import time

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analysis as an  # noqa: E402
import hostlib2 as hl  # noqa: E402

fmt = sys.argv[1]
steps = sys.argv[2:]
FX = hl.FORMATS[fmt]
NAME = "a-" + fmt + os.environ.get("RUN", "")
SONG = os.environ.get("SONG", "A")
SONG_PATH = an.SONGS[SONG]
SONG_FRAMES = len(an.song(SONG))
SONG_S = SONG_FRAMES / hl.RATE
PAGE = 4096
FULL_PAGES = SONG_FRAMES // PAGE
STATE = "%s/host/%s-state.json" % (hl.QA, NAME)
LOG = open("%s/logs/%s.txt" % (hl.QA, NAME), "a")
STEM, GAIN_DB = "other", -6.0


def say(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    LOG.write(s + "\n")
    LOG.flush()


def load():
    try:
        return json.load(open(STATE))
    except (OSError, ValueError):
        return {}


def save(st):
    json.dump(st, open(STATE, "w"), indent=1)


def host(env=True):
    return hl.Host.get(os.environ.get("HOST", NAME), env={"OPENLIMITER_STEM_MODEL": hl.MODEL} if env else None)


def snapshot(label):
    h = hl.holding_summary()
    now = time.time()
    lists = ", ".join("%s..: %d pages" % (n[:6], e if e is not None else -1) for n, _, e in h["lists"])
    say("   holding place %s: %d stem files, %.1f MB; lists: %s; other files %d; total %.1f MB" %
        (label, h["stem_files"], h["stem_bytes"] / 1e6, lists or "none", h["other"], h["total_bytes"] / 1e6))
    return h


def find(ps, pattern, extra=None):
    out = [p for p in ps if re.search(pattern, p["name"], re.I) and (extra is None or re.search(extra, p["name"], re.I))]
    return out


def discover():
    h = host()
    say("== discover", fmt, hl.now(), hl.uptime())
    say("REAPER started in %.0f s, pid %d; the model in its environment: %s" % (h.launch_seconds, h.pid, h.env_of()))
    r = h.new_track(path=SONG_PATH, fx=FX, name="song" + SONG)
    say("track and plugin:", r)
    say("host loaded:", h.lsof())
    t0 = time.time()
    ps = h.params()
    say("%d parameters in %.0f s" % (len(ps), time.time() - t0))
    json.dump(ps, open("%s/%s-params.json" % (h.dir, NAME), "w"))
    for p in ps[:3]:
        say("   first:", p["index"], p["name"], p.get("ident"), p["text"])
    for pat in (r"stem", r"other"):
        c = find(ps, pat)
        say("   names with '%s': %d; first ones: %s" % (pat, len(c), [(p["index"], p["name"]) for p in c[:12]]))
    info = h.call("info")
    say("plugin info:", info)
    st = load()
    st["params"] = len(ps)
    save(st)


def pick_params(h, st):
    ps = json.load(open("%s/%s-params.json" % (h.dir, NAME))) if os.path.exists("%s/%s-params.json" % (h.dir, NAME)) else h.params()
    if "on" not in st:
        raise SystemExit("run `discover` and set the parameter indices in %s (on, level)" % STATE)
    return ps


def set_value(h, index, value):
    r = h.set_norm(index, value)
    return r.get("text")


def base():
    h = host()
    st = load()
    say("== base (module off)", hl.now(), hl.uptime())
    say("Classic Limiter (on by default) off:", set_value(h, st["classic"], 0.0))
    t = set_value(h, st["on"], 0.0)
    say("module off:", t)
    a, ta = h.render("off1", SONG_S)
    b, tb = h.render("off2", SONG_S)
    say("module off, two renders: %d frames, taken %.1f s and %.1f s; null: %s" % (len(a), ta, tb, an.null(a, b)))
    import shutil
    shutil.copy(os.path.join(h.dir, "off2.wav"), os.path.join(hl.QA, "host", NAME + "-off.wav"))
    dry, _ = hl.read(SONG_PATH)
    say("module off against the song file: ", an.null(b, dry))
    st["off"] = NAME + "-off.wav"
    save(st)


def wait_ready(timeout=900, stable=12.0):
    t0 = time.time()
    last, last_change = None, time.time()
    while time.time() - t0 < timeout:
        h = hl.holding_summary()
        best = max([e or 0 for _, _, e in h["lists"]] + [0])
        key = (best, h["stem_files"], h["stem_bytes"])
        if key != last:
            last, last_change = key, time.time()
        if best >= FULL_PAGES and time.time() - last_change >= stable:
            return time.time() - t0, best
        time.sleep(1.0)
    return None, last


def play():
    h = host()
    st = load()
    say("== A.1 play once in real time", hl.now(), hl.uptime())
    snapshot("before")
    say("module on:", set_value(h, st["on"], 1.0))
    say("%s level %.0f dB:" % (STEM, GAIN_DB), set_value(h, st["level"], (GAIN_DB + 24.0) / 36.0))
    info = h.call("info")
    say("plugin latency reported:", info.get("latency"))
    h.call("master_mute", on=1)
    pos, wall = h.play_realtime(SONG_S + 1.5)
    h.call("master_mute", on=0)
    say("played in real time: %.2f s of wall clock, the play position at the stop %.2f s (song %.2f s); %s" % (wall, pos, SONG_S, hl.uptime()))
    st["play_end"] = time.time()
    t, entries = wait_ready()
    say("ready after %s s more (list of %s pages; the song has %d full pages of %d frames)" % ("%.0f" % t if t is not None else "NOT", entries, FULL_PAGES, PAGE))
    snapshot("after play")
    st["ready_wait_s"] = t
    save(st)


def renders():
    h = host()
    st = load()
    say("== A.2 / A.3 / A.5 offline renders", hl.now(), hl.uptime())
    off, _ = hl.read("%s/host/%s" % (hl.QA, st["off"]))
    on1, t1 = h.render("on1", SONG_S)
    say("A.2 first offline render: %d frames, taken %.1f s" % (len(on1), t1))
    snapshot("after render 1")
    on2, t2 = h.render("on2", SONG_S)
    say("A.3 second offline render: %d frames, taken %.1f s" % (len(on2), t2))
    snapshot("after render 2")
    say("   the two renders against each other (largest sample difference dBFS, rms dBFS, frames, bit equal):", an.null(on1, on2))
    for name, x in (("on1", on1), ("on2", on2)):
        rep = an.diff_report(x, off, SONG, STEM, GAIN_DB, seconds=int(SONG_S) - 1)
        say(an.text_report(rep, "   %s against the module-off render" % name))
        say("   first frame from which the rest stays under -80 dBFS:", an.first_good(rep, -80.0, 64, x, off, SONG, STEM, GAIN_DB))
    st["renders_done"] = True
    save(st)


def save_session():
    h = host()
    os.makedirs("%s/proj" % hl.QA, exist_ok=True)
    path = "%s/proj/%s.rpp" % (hl.QA, NAME)
    h.call("save_project", path=path)
    say("session saved:", path, os.path.getsize(path), "bytes")


def speed_project(value):
    src = open("%s/proj/%s.rpp" % (hl.QA, NAME)).read()
    path = "%s/proj/%s-speed%d.rpp" % (hl.QA, NAME, value)
    open(path, "w").write(re.sub(r"(?m)^(\s*RENDER_1X )\d+", r"\g<1>%d" % value, src))
    return path


def online():
    """A.4: the saved session reopened with the project's render speed on Online Render (RENDER_1X 2), the whole song rendered."""
    h = host()
    st = load()
    say("== A.4 render in real time (the project's render speed: Online Render)", hl.now(), hl.uptime())
    off, _ = hl.read("%s/host/%s" % (hl.QA, st["off"]))
    for value, label in ((2, "online"), (1, "1x offline")):
        r = h.call("open2", path=speed_project(value), track=0, fx=0, timeout=300)
        ps = h.params()
        vals = {k: (ps[st[k]]["text"]) for k in ("on", "level", "classic")}
        say("%s: project reopened in %.2f s; Stems On %s, Other Level %s, Classic Limiter %s" % (label, r["seconds"], vals["on"], vals["level"], vals["classic"]))
        x, taken = h.render("on_" + label.replace(" ", "_"), SONG_S)
        say("   render %s: %d frames, taken %.1f s (song %.1f s); %s" % (label, len(x), taken, SONG_S, hl.uptime()))
        snapshot("after " + label)
        rep = an.diff_report(x, off, SONG, STEM, GAIN_DB, seconds=int(SONG_S) - 1)
        say(an.text_report(rep, "   %s render against the module-off render" % label))
        say("   first frame from which the rest stays under -80 dBFS:", an.first_good(rep, -80.0, 64, x, off, SONG, STEM, GAIN_DB))
        on1, _ = hl.read("%s/host/%s/seq_on1.wav" % (hl.QA, NAME))  # the first offline render of `sequence`
        say("   against the first offline render (A.2): largest sample difference, rms, frames, bit equal:", an.null(x, on1))


def repeat():
    """The saved session reopened and rendered again at each render speed, to see which pages come out unprocessed."""
    h = host()
    st = load()
    modes = [int(x) for x in os.environ.get("MODES", "0,2,2,1,0").split(",")]
    off, _ = hl.read("%s/host/%s" % (hl.QA, st["off"]))
    say("== repeated renders of the reopened session, speeds %s" % modes, hl.now(), hl.uptime())
    for k, value in enumerate(modes):
        r = h.call("open2", path=speed_project(value), track=0, fx=0, timeout=300)
        x, taken = h.render("rep%d_s%d" % (k, value), SONG_S)
        bad, pages = an.bad_pages(x, off, SONG, STEM, GAIN_DB, skip_first=4096)
        lst = hl.holding_summary()["lists"]
        say("   run %d, speed %d (%s): opened in %.2f s, render took %.1f s; pages unprocessed after the first: %s of %d; lists now: %s; load: %s" % (
            k, value, {0: "full-speed offline", 1: "1x offline", 2: "online"}[value], r["seconds"], taken,
            [(b[0], round(b[1], 2)) for b in bad], pages, [(n[:6], e) for n, _, e in lst], hl.uptime().split("load averages:")[-1].strip()))


def restart():
    """A.6: quit REAPER, start it again, open the saved session and render WITHOUT playing first."""
    st = load()
    old = hl.Host.attach(NAME)
    if old:
        say("== A.6 quit REAPER (pid %d)" % old.pid, hl.now())
        old.quit()
        time.sleep(2)
    snapshot("before the restart")
    name2 = NAME + "-2"
    h = hl.Host(name2, env={"OPENLIMITER_STEM_MODEL": hl.MODEL})
    say("REAPER started again in %.1f s (pid %d); model in its environment: %s; load %s" % (h.launch_seconds, h.pid, h.env_of(), hl.uptime().split("load averages:")[-1].strip()))
    off, _ = hl.read("%s/host/%s" % (hl.QA, st["off"]))
    r = h.call("open2", path="%s/proj/%s.rpp" % (hl.QA, NAME), track=0, fx=0, timeout=300)
    say("session opened in %.2f s" % r["seconds"])
    ps = h.params()
    say("   Stems On %s, Other Level %s, Classic Limiter %s; host loaded %s" % (ps[st["on"]]["text"], ps[st["level"]]["text"], ps[st["classic"]]["text"], [os.path.basename(x) for x in h.lsof()][:1]))
    for k in range(2):
        x, taken = h.render("restart%d" % k, SONG_S)
        bad, pages = an.bad_pages(x, off, SONG, STEM, GAIN_DB, skip_first=0)
        rep = an.diff_report(x, off, SONG, STEM, GAIN_DB, seconds=3)
        say("   render %d without playing first: taken %.1f s; pages unprocessed: %s of %d; first seconds rest: %s dBFS; first frame from which the rest stays under -80 dBFS: %s" % (
            k, taken, [(b[0], round(b[1], 2)) for b in bad][:12], pages, [round(r_[3], 1) for r_ in rep["rows"]],
            an.first_good(rep, -80.0, 64, x, off, SONG, STEM, GAIN_DB)))
        snapshot("after restart render %d" % k)


def bare():
    """A.6, the other half: a fresh REAPER with an empty holding place opens the session (set OPENLIMITER_STEMS_DIR to an empty folder)."""
    st = load()
    for n in (NAME, NAME + "-2"):
        old = hl.Host.attach(n)
        if old:
            old.quit()
    snapshot("before the open")
    h = hl.Host(NAME + "-3", env={"OPENLIMITER_STEM_MODEL": hl.MODEL})
    r = h.call("open2", path="%s/proj/%s.rpp" % (hl.QA, NAME), track=0, fx=0, timeout=300)
    off, _ = hl.read("%s/host/%s" % (hl.QA, st["off"]))
    x, _ = h.render("bare", SONG_S)
    say("   no stems to restore: session opened in %.2f s; the render against module-off: %s; load %s" % (r["seconds"], an.null(x, off), hl.uptime().split("load averages:")[-1].strip()))
    h.quit()


def opens():
    """A.6: the session opened three times with its stems on disk and three times with an empty holding place, in turn, each in
    a fresh REAPER (OPENLIMITER_STEMS_DIR = the folder with the stems; EMPTY = an empty one)."""
    got = {}
    for k in range(3):
        for label, folder in (("with stems", os.environ["OPENLIMITER_STEMS_DIR"]), ("without", os.environ["EMPTY"])):
            h = hl.Host(NAME + "-o", env={"OPENLIMITER_STEM_MODEL": hl.MODEL, "OPENLIMITER_STEMS_DIR": folder})
            r = h.call("open2", path="%s/proj/%s.rpp" % (hl.QA, NAME), track=0, fx=0, timeout=300)
            got.setdefault(label, []).append(round(r["seconds"], 2))
            say("   open %d %s: %.2f s, load %s" % (k, label, r["seconds"], hl.uptime().split("load averages:")[-1].strip()))
            h.quit()
    say("   seconds to open: %s" % got)


def by_name(ps):
    """Looked up by name: the indices move between builds."""
    at = {p["name"]: p["index"] for p in ps}
    return {"on": at["Stems On"], "level": at["Stems Other Level"], "classic": at["Classic Limiter On"]}


def init_state():
    st = load()
    st.update(by_name(host().params()))
    save(st)


def bad_report(label, x, off):
    bad, pages = an.bad_pages(x, off, SONG, STEM, GAIN_DB, skip_first=PAGE)
    runs = an.unprocessed_runs(x, off, SONG, STEM, GAIN_DB)
    say("   %s: stems in from frame %s; pages unprocessed after the first: %s of %d; stretches equal to the module-off render after frame 2048 (start, frames): %s" % (
        label, an.start_frames(x, off, SONG, STEM, GAIN_DB), [(b[0], round(b[1], 2)) for b in bad], pages, runs[:8]))
    return bad or runs


def sequence():
    """The whole of A in one go from an empty holding place, with the holding place and the unprocessed pages noted after every step."""
    say("== sequence", fmt, "run", os.environ.get("RUN", ""), hl.now(), hl.uptime())
    discover()
    init_state()
    base()
    play()
    rest()


def rest():
    """What follows the real-time play in `sequence`."""
    st = load()
    h = host()
    off, _ = hl.read("%s/host/%s" % (hl.QA, st["off"]))
    for k in (1, 2):
        x, taken = h.render("seq_on%d" % k, SONG_S)
        say("A.%d offline render after the play: %d frames, taken %.1f s" % (k + 1, len(x), taken))
        bad_report("A.%d" % (k + 1), x, off)
        snapshot("after A.%d" % (k + 1))
    save_session()
    snapshot("after the save")
    for value in (0, 2, 0):
        r = h.call("open2", path=speed_project(value), track=0, fx=0, timeout=300)
        snapshot("after reopening (speed %d)" % value)
        x, taken = h.render("seq_speed%d_%d" % (value, int(time.time()) % 1000), SONG_S)
        say("   speed %d render taken %.1f s, session opened in %.2f s; load %s" % (value, taken, r["seconds"], hl.uptime().split("load averages:")[-1].strip()))
        bad_report("speed %d" % value, x, off)
        snapshot("after the speed-%d render" % value)


def batch():
    """N times: reopen the saved session, (wait), render at full speed, note the pages that come out unprocessed."""
    st = load()
    h = host()
    n = int(os.environ.get("N", "8"))
    wait = float(os.environ.get("WAIT", "0"))
    again = int(os.environ.get("AGAIN", "0"))
    off, _ = hl.read("%s/host/%s" % (hl.QA, st["off"]))
    say("== batch: %d times reopen, wait %.0f s, render (and %d more render(s) without reopening)" % (n, wait, again), hl.now(), hl.uptime())
    fails = 0
    for k in range(n):
        if k == 0 or os.environ.get("REOPEN", "1") == "1":
            r = h.call("open2", path=speed_project(0), track=0, fx=0, timeout=300)
        else:
            r = {"seconds": 0.0}
        time.sleep(wait)
        line = []
        for j in range(1 + again):
            x, taken = h.render("batch", SONG_S)
            bad, pages = an.bad_pages(x, off, SONG, STEM, GAIN_DB, skip_first=PAGE)
            runs = an.unprocessed_runs(x, off, SONG, STEM, GAIN_DB)
            line.append({"pages": [b[0] for b in bad], "runs": runs[:6], "start": an.start_frames(x, off, SONG, STEM, GAIN_DB)})
        fails += 1 if (line[0]["pages"] or line[0]["runs"]) else 0
        allfail = globals().setdefault("ALLFAIL", [0, 0])
        for l_ in line:
            allfail[1] += 1
            allfail[0] += 1 if (l_["pages"] or l_["runs"]) else 0
        lists = hl.holding_summary()["lists"]
        say("   %d: opened in %.2f s; unprocessed pages per render: %s; lists %s; load %s" % (k, r["seconds"], line, [(a[:6], e) for a, _, e in lists], hl.uptime().split("load averages:")[-1].strip()))
    say("   first render after reopening had unprocessed stretches in %d of %d; all renders in this batch: %d of %d" % (fails, n, ALLFAIL[0], ALLFAIL[1]))


def catch():
    """Renders at full speed until K of them come out with unprocessed stretches (at most N renders); says where each stretch is."""
    st = load()
    h = host()
    n, want = int(os.environ.get("N", "60")), int(os.environ.get("K", "4"))
    off, _ = hl.read("%s/host/%s" % (hl.QA, st["off"]))
    exp = an.expected_diff(SONG, STEM, GAIN_DB)
    say("== catch: up to %d renders, until %d come out with unprocessed stretches" % (n, want), hl.now(), hl.uptime())
    caught = 0
    for k in range(n):
        t_a = int(time.time() * 1000)
        x, taken = h.render("catch%d" % k, SONG_S)
        t_b = int(time.time() * 1000)
        nn = min(len(x), len(off), len(exp))
        d = x[:nn] - off[:nn]
        runs = [r for r in an.zero_runs(d[hl.RATE // 100:], int(os.environ.get("MINLEN", "1024")))]
        runs = [(a + hl.RATE // 100, b + hl.RATE // 100) for a, b in runs]
        # only where the stems should be audible: the expected difference is not itself zero there
        runs = [(a, b) for a, b in runs if hl.rms(exp[a:b]) > -90]
        if not runs:
            os.remove(os.path.join(h.dir, "catch%d.wav" % k))
            continue
        caught += 1
        say("   render %d (%.1f s taken, wall clock %d..%d ms, load %s): %d unprocessed stretch(es):" % (k, taken, t_a, t_b, hl.uptime().split("load averages:")[-1].strip(), len(runs)))
        for a, b in runs:
            sharp = []
            for c in (a, b):
                rest = d - exp[:nn]
                sharp.append(" ".join("%.0f" % hl.rms(rest[c + w * 16:c + w * 16 + 16]) for w in range(-3, 4)))
            say("      frames %d..%d (%.3f..%.3f s), %d frames = %.2f pages = %.1f blocks of 512; start mod 512 = %d, mod 4096 = %d; end mod 512 = %d, mod 4096 = %d; rest dBFS by 16 frames around the start: %s | around the end: %s" % (
                a, b, a / hl.RATE, b / hl.RATE, b - a, (b - a) / PAGE, (b - a) / 512, a % 512, a % PAGE, b % 512, b % PAGE, sharp[0], sharp[1]))
        if caught >= want:
            break
    say("   %d failing renders in %d" % (caught, k + 1))
    if os.environ.get("QUIT") == "1":
        h.quit()
        say("   REAPER quit (the probe rings are written when the objects are destroyed)")


STEPS = {"opens": opens, "bare": bare, "init": init_state, "catch": catch, "batch": batch, "rest": rest, "sequence": sequence, "restart": restart, "repeat": repeat, "discover": discover, "base": base, "play": play, "renders": renders, "save": save_session, "online": online}
for s in steps:
    STEPS[s]()
