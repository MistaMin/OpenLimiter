#!/opt/homebrew/bin/python3.14
"""Host round 2, A.7 and A.8.

  a_multi.py FORMAT a7        two instances on two different songs in one session: what each has at once, and what only after its song has played
  a_multi.py FORMAT a8        one instance, one song analysed, then another song put on the same track: is the first song's stems ever heard in the second?

RUN=-x names the run (folders host/m-FORMAT-x, state, logs). Parameter indices are those of the build (Stems On, Other Level, Classic Limiter).
"""
import json
import math
import os
import shutil
import sys
import time

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analysis as an  # noqa: E402
import hostlib2 as hl  # noqa: E402

fmt, what = sys.argv[1], sys.argv[2]
FX = hl.FORMATS[fmt]
RUN = os.environ.get("RUN", "")
NAME = "m-%s%s-%s" % (fmt, RUN, what)
LOG = open("%s/logs/%s.txt" % (hl.QA, NAME), "a")
ON = LEVEL = CLASSIC = None  # looked up by name when the first track has the plug-in: the indices move between builds
STEM, GAIN_DB = "other", -6.0
PAGE = 4096


def say(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    LOG.write(s + "\n")
    LOG.flush()


def env():
    return {"OPENLIMITER_STEM_MODEL": hl.MODEL}


def setp(h, track, index, value):
    h.call("select", track=track, fx=0)
    return h.call("set_param", index=index, value=value)["text"]


def lookup(h):
    global ON, LEVEL, CLASSIC
    h.call("select", track=0, fx=0)
    at = {p["name"]: p["index"] for p in h.params()}
    ON, LEVEL, CLASSIC = at["Stems On"], at["Stems Other Level"], at["Classic Limiter On"]
    say("parameters by name: Stems On %d, Stems Other Level %d, Classic Limiter On %d" % (ON, LEVEL, CLASSIC))


def mute(h, track, on):
    h.call("set_track", track=track, key="B_MUTE", value=1 if on else 0)


def holding():
    s = hl.holding_summary()
    return "%d stem files %.1f MB, lists %s" % (s["stem_files"], s["stem_bytes"] / 1e6, [(n[:6], e) for n, _, e in s["lists"]])


def wait_lists(want, timeout=600, stable=12.0):
    """Until the lists on disk together name `want` pages, unchanged for `stable` seconds."""
    t0, last, since = time.time(), None, time.time()
    while time.time() - t0 < timeout:
        s = hl.holding_summary()
        key = (s["stem_files"], s["stem_bytes"], tuple(sorted(e or 0 for _, _, e in s["lists"])))
        if key != last:
            last, since = key, time.time()
        pages = {}
        for n, _, e in s["lists"]:
            pages[n] = e or 0
        if sorted(pages.values(), reverse=True)[:len(want)] and all(a >= b for a, b in zip(sorted(pages.values(), reverse=True), sorted(want, reverse=True))) and time.time() - since >= stable:
            return time.time() - t0
        time.sleep(1.0)
    return None


def proj(d, e):
    """How much of the expected difference e is in d: 1 when the stems of that song are in, 0 when nothing is."""
    num = float(np.sum(d.astype(float) * e))
    den = float(np.sum(e.astype(float) ** 2))
    return num / den if den > 0 else 0.0


def table(x, off, songs, label, seconds=None, skip_head=0):
    """Per second: the difference (on - off), and how much of each song's expected change it holds."""
    n = min(len(x), len(off))
    d = x[:n] - off[:n]
    exps = {s: an.expected_diff(s, STEM, GAIN_DB) for s in songs}
    n = min([n] + [len(e) for e in exps.values()])
    secs = int(n // hl.RATE) if seconds is None else seconds
    say("   %s: per second: difference dBFS | share of each song's expected change (1 = its stems are in, 0 = none)" % label)
    rows = []
    for i in range(min(secs, int(n // hl.RATE))):
        sl = slice(i * hl.RATE, (i + 1) * hl.RATE)
        shares = {s: proj(d[sl], exps[s][sl]) for s in songs}
        rows.append((i, hl.rms(d[sl]), shares))
        say("      %2d s  %7.1f | %s" % (i, hl.rms(d[sl]), "  ".join("%s %.3f" % (s, shares[s]) for s in songs)))
    return rows


def first_frames(x, off, song, label):
    exp = an.expected_diff(song, STEM, GAIN_DB)
    n = min(len(x), len(off), len(exp))
    r = (x[:n] - off[:n]) - exp[:n]
    first = None
    step = 32
    ok = [hl.rms(r[i:i + step]) < -80 for i in range(0, min(n, 2 * hl.RATE) - step, step)]
    for i in range(len(ok)):
        if all(ok[i:]):
            first = i * step
            break
    bad, pages = an.bad_pages(x, off, song, STEM, GAIN_DB, skip_first=PAGE) if True else ([], 0)
    say("   %s: stems in from frame %s (rest under -80 dBFS from there to the 2 s mark); unprocessed pages after the first page: %s of %d" % (
        label, first, [(b[0], round(b[1], 2)) for b in bad][:10], pages))
    return first, bad


def two_songs_session(h):
    h.new_track(path=an.SONGS["A"], fx=FX, name="songA")
    h.new_track(path=an.SONGS["D"], fx=FX, name="songD")
    lookup(h)
    for tr in (0, 1):
        setp(h, tr, CLASSIC, 0.0)


def a7():
    say("== A.7 two instances on two songs,", fmt, "run", RUN or "-", hl.now(), hl.uptime())
    say("holding place at the start:", holding())
    h = hl.Host(NAME, env=env())
    two_songs_session(h)
    say("host loaded:", [os.path.basename(p) for p in h.lsof()][:1], "; tracks:", h.call("tracks")["tracks"])
    # baselines: modules off, one track at a time
    for tr in (0, 1):
        setp(h, tr, ON, 0.0)
    base = {}
    for tr, song in ((0, "A"), (1, "D")):
        mute(h, 1 - tr, True)
        mute(h, tr, False)
        h.render("off%s_0" % song, 21.0)
        x, _ = h.render("off%s_1" % song, 21.0)
        dry, _ = hl.read(an.SONGS[song])
        base[song] = x
        say("   module-off baseline of song %s: against the song file %s" % (song, an.null(x, dry[:len(x)])[:2]))
    mute(h, 0, False)
    mute(h, 1, False)
    for tr in (0, 1):
        say("   track %d Stems On: %s, Other Level: %s" % (tr, setp(h, tr, ON, 1.0), setp(h, tr, LEVEL, (GAIN_DB + 24) / 36.0)))
    # real-time play of both songs at once
    h.call("master_mute", on=1)
    pos, wall = h.play_realtime(24.0 + 1.5)
    h.call("master_mute", on=0)
    say("played both in real time: %.1f s wall clock, position %.2f s; load %s" % (wall, pos, hl.uptime().split("load averages:")[-1].strip()))
    full = {"A": len(an.song("A")) // PAGE, "D": len(an.song("D")) // PAGE}
    t = wait_lists([full["A"], full["D"]])
    say("lists ready after %s s more; holding place: %s" % ("%.0f" % t if t is not None else "NOT", holding()))
    # renders of each track alone, twice each
    results = {}
    for tr, song in ((0, "A"), (1, "D")):
        mute(h, 1 - tr, True)
        mute(h, tr, False)
        for k in range(2):
            x, taken = h.render("on%s_%d" % (song, k), 21.0)
            first, bad = first_frames(x, base[song], song, "song %s, render %d after the pass" % (song, k))
            results[(song, k)] = x
    for song in "AD":
        say("   song %s, the two renders against each other:" % song, an.null(results[(song, 0)], results[(song, 1)]))
    snap = holding()
    say("holding place after the renders:", snap)
    mute(h, 0, False)
    mute(h, 1, False)
    os.makedirs(hl.QA + "/proj", exist_ok=True)
    proj_path = "%s/proj/%s.rpp" % (hl.QA, NAME)
    h.call("save_project", path=proj_path)
    json.dump({"base": {k: None for k in base}}, open("%s/host/%s-state.json" % (hl.QA, NAME), "w"))
    for song, x in base.items():
        shutil.copy(os.path.join(h.dir, "off%s_1.wav" % song), "%s/host/%s-off%s.wav" % (hl.QA, NAME, song))
    h.quit()
    time.sleep(2)
    # quit and reopen
    say("== REAPER quit and started again")
    h = hl.Host(NAME + "-2", env=env())
    r = h.call("open2", path=proj_path, track=0, fx=0, timeout=300)
    say("session opened in %.2f s; tracks %s; holding place %s" % (r["seconds"], h.call("tracks")["tracks"], holding()))
    after_restart = {}
    for tr, song in ((0, "A"), (1, "D")):
        mute(h, 1 - tr, True)
        mute(h, tr, False)
        for k in range(2):
            x, taken = h.render("re%s_%d" % (song, k), 21.0)
            first_frames(x, base[song], song, "song %s after the restart, render %d, no pass first" % (song, k))
            after_restart[(song, k)] = x
        say("   holding place after: %s" % holding())
    # now play both once and render again
    mute(h, 0, False)
    mute(h, 1, False)
    h.call("master_mute", on=1)
    pos, wall = h.play_realtime(24.0 + 1.5)
    h.call("master_mute", on=0)
    t = wait_lists([full["A"], full["D"]], timeout=300)
    say("played both again: ready after %s s; holding place %s" % ("%.0f" % t if t is not None else "NOT", holding()))
    for tr, song in ((0, "A"), (1, "D")):
        mute(h, 1 - tr, True)
        mute(h, tr, False)
        x, taken = h.render("rp%s" % song, 21.0)
        first_frames(x, base[song], song, "song %s after the second pass" % song)
    h.quit()


def a8():
    say("== A.8 one instance, song A analysed, then song D on the same track,", fmt, "run", RUN or "-", hl.now(), hl.uptime())
    say("holding place at the start:", holding())
    h = hl.Host(NAME, env=env())
    h.new_track(path=an.SONGS["A"], fx=FX, name="song")
    lookup(h)
    setp(h, 0, CLASSIC, 0.0)
    setp(h, 0, ON, 0.0)
    offs = {}
    for song in ("A", "D"):
        if song == "D":
            h.call("set_source", track=0, path=an.SONGS["D"])
        h.render("off%s_0" % song, 21.0)
        x, _ = h.render("off%s_1" % song, 21.0)
        offs[song] = x
        say("   module-off baseline of song %s: against the song file %s" % (song, an.null(x, hl.read(an.SONGS[song])[0][:len(x)])[:2]))
    h.call("set_source", track=0, path=an.SONGS["A"])
    say("Stems On: %s, Other Level: %s" % (setp(h, 0, ON, 1.0), setp(h, 0, LEVEL, (GAIN_DB + 24) / 36.0)))
    h.call("master_mute", on=1)
    h.play_realtime(24.0 + 1.5)
    h.call("master_mute", on=0)
    t = wait_lists([len(an.song("A")) // PAGE])
    say("song A played and analysed: ready after %s s; holding place %s" % ("%.0f" % t if t is not None else "NOT", holding()))
    x, _ = h.render("A_ok", 21.0)
    first_frames(x, offs["A"], "A", "song A render after its pass")
    # the same instance now has song D on its track
    h.call("set_source", track=0, path=an.SONGS["D"])
    say("song D put on the same track (the instance keeps its settings)")
    for k in range(3):
        x, taken = h.render("D_%d" % k, 21.0)
        table(x, offs["D"], ["D", "A"], "song D, render %d after the switch (nothing of D analysed yet)" % k, seconds=21)
        say("   first 4096 frames: difference %.1f dBFS peak %.1f; holding place %s" % (hl.rms((x[:4096] - offs["D"][:4096])), hl.peak(x[:4096] - offs["D"][:4096]), holding()))
    h.call("master_mute", on=1)
    h.play_realtime(21.6 + 1.5)
    h.call("master_mute", on=0)
    t = wait_lists([len(an.song("A")) // PAGE, len(an.song("D")) // PAGE])
    say("song D played: ready after %s s; holding place %s" % ("%.0f" % t if t is not None else "NOT", holding()))
    x, _ = h.render("D_after", 21.0)
    table(x, offs["D"], ["D", "A"], "song D after its own pass", seconds=21)
    first_frames(x, offs["D"], "D", "song D after its own pass")
    h.call("set_source", track=0, path=an.SONGS["A"])
    x, _ = h.render("A_back", 21.0)
    first_frames(x, offs["A"], "A", "song A again, put back")
    h.quit()


{"a7": a7, "a8": a8}[what]()
