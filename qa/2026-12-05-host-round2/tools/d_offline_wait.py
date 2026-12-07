#!/opt/homebrew/bin/python3.14
"""Part D: how long an offline render takes with Stem Mastering on, by what OPENLIMITER_STEM_MODEL names.
  d_offline_wait.py unset|missing|model SECONDS [SECONDS ...]
Each case is its own REAPER (the variable is read there) with an empty stems folder of its own. Then 6 s of real-time play.
"""
import os
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analysis as an  # noqa: E402
import hostlib2 as hl  # noqa: E402

case, lengths = sys.argv[1], [float(a) for a in sys.argv[2:]]
LOG = open("%s/logs/d-offline-wait.txt" % hl.QA, "a")


def say(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    LOG.write(s + "\n")
    LOG.flush()


def load():
    held = "held" if os.path.exists("/Volumes/Developer/tmp/heavy.lock") else "free"
    return "load %s, heavy slot %s" % (hl.uptime().split("load averages:")[-1].strip(), held)


stems = "%s/host/stems-dir-d-%s" % (hl.QA, case)
shutil.rmtree(stems, ignore_errors=True)
os.makedirs(stems)
os.environ["OPENLIMITER_STEMS_DIR"] = stems
os.environ.pop("OPENLIMITER_STEM_MODEL", None)
env = {"unset": {}, "missing": {"OPENLIMITER_STEM_MODEL": "/Volumes/Developer/tmp/no-such-model.onnx"}, "model": {"OPENLIMITER_STEM_MODEL": hl.MODEL}}[case]
h = hl.Host.get("d-" + case, env=env)
say("== offline render with Stems On, variable %s: %s" % (case, env.get("OPENLIMITER_STEM_MODEL", "(not set)")), hl.now(), load())
h.new_track(path=an.SONGS["A"], fx=hl.FORMATS["vst3"], name=case)
by = {p["name"]: p["index"] for p in h.params()}
h.call("set_param", index=by["Stems On"], value=1.0)
for s in lengths:
    x, taken = h.render("r%g" % s, s)
    say("   render of %.2f s (%d frames): %.1f s taken, %s" % (s, len(x), taken, load()))
h.call("master_mute", on=1)
pos, wall = h.play_realtime(6.0)
say("   real-time play: %.1f s of clock, position %.2f s" % (wall, pos))
h.call("master_mute", on=0)
h.call("open2", path=hl.QA + "/proj/empty.rpp")
h.quit()
