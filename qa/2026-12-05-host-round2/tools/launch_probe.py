"""Starts REAPER with host/cfg, waits for the bridge, reports whether it came up (and the audio device); kills it again."""
import json, os, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hostlib2 as hl

name = sys.argv[1] if len(sys.argv) > 1 else "probe"
wait = float(sys.argv[2]) if len(sys.argv) > 2 else 40
d = hl.QA + "/host/" + name
os.makedirs(d, exist_ok=True)
for f in ("ready.txt", "resp.txt", "cmd.txt"):
    try: os.remove(d + "/" + f)
    except OSError: pass
env = dict(os.environ, PLUGIN_QA_DIR=d)
log = open(d + "/reaper.log", "w")
p = subprocess.Popen([hl.REAPER, "-newinst", "-nosplash", "-new", "-cfgfile", hl.CFG + "/reaper.ini", "-ApplePersistenceIgnoreState", "YES"], env=env, stdout=log, stderr=log, start_new_session=True)
t0 = time.time()
ok = False
while time.time() - t0 < wait:
    if os.path.exists(d + "/ready.txt"):
        ok = True
        break
    time.sleep(0.5)
print("ready:", ok, "after %.1f s" % (time.time() - t0))
if ok:
    b = hl.rq.Bridge(d)
    print(b.call("audio"))
else:
    subprocess.run([hl.rq.hide_tool(d), "0", "0"], capture_output=True)  # compile only
    wins = json.loads(subprocess.run(hl.rq.winlist_cmd(d) + [str(p.pid)], capture_output=True, text=True).stdout or "[]")
    print([ (w["id"], w["title"], w["width"], w["height"]) for w in wins if w["width"] < 400 and w["height"] > 100][:5])
p.kill()
print("killed", p.pid)
