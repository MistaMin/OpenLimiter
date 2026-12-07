#!/opt/homebrew/bin/python3.14
"""tools/rt_gate.py, unchanged, with the CLAP in place of the VST3 (its host folders and logs keep the name rt-vst3<RUN>).

  RUN=-x PEAK_DB=20 N=51 clap_series.py setup offline finish    environment as for acceptance.py (stems folder, RENDER_FORMAT)
The CLAP is whatever host/cfg/reaper.ini names (clap_path_macos-aarch64); the files the host holds open are printed after
each plug-in load, because a build installed in the user's folder has the same name.
"""
import os
import runpy
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import hostlib2 as hl  # noqa: E402

hl.FORMATS["vst3"] = hl.FORMATS["clap"]
log = "%s/logs/rt-gate%s.txt" % (hl.QA, os.environ["RUN"])
new_track = hl.Host.new_track


def and_say_what_loaded(self, *a, **k):
    r = new_track(self, *a, **k)
    line = "   CLAP: files the host holds open: %s" % [q for q in self.lsof() if ".clap" in q]
    print(line, flush=True)
    open(log, "a").write(line + "\n")
    return r


hl.Host.new_track = and_say_what_loaded
runpy.run_path(HERE + "/rt_gate.py", run_name="__main__")
