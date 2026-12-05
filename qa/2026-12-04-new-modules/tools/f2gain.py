#!/usr/bin/env python3
"""F2 in the host: a 1.0.4 CLAP session whose only change is Input Gain L/R, reopened by 1.0.4, the
build before 48f0e54 and the build after it. Run with the CLAP under test installed in the user folder
(or none, so REAPER loads the 1.0.4 copy in /Library).
  f2gain.py make  --qa-dir D --out DIR      # 1.0.4 loaded: set the gains, render, save, reopen, render
  f2gain.py check --qa-dir D --out DIR --tag T
"""
import argparse
import os
import sys

sys.path.insert(0, os.environ["DAW_TEST_SCRIPTS"])  # the folder holding reaper_qa.py
import reaper_qa as rq  # noqa: E402

FX = "CLAP: OpenLimiter (OpenGrid)"
SIGNAL = "/Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-11-29-release-1.0.4-beta/reaper-vst3/testsignal.wav"
GAIN_L, GAIN_R = 1975, 1976  # inputGainL/R in 1.0.4 (src/lib.rs at v1.0.4-Beta)

ap = argparse.ArgumentParser()
ap.add_argument("action", choices=["make", "check"])
ap.add_argument("--qa-dir", required=True)
ap.add_argument("--out", required=True)
ap.add_argument("--tag", default="v104")
a = ap.parse_args()
out = os.path.abspath(a.out)
rpp = os.path.join(out, "gain104.rpp")
br = rq.Bridge(a.qa_dir)
br.call("add_fx", name=FX, timeout=600)
if a.action == "make":
    br.call("add_audio", path=SIGNAL)
    print(br.call("set_param", index=GAIN_L, value=0.4))
    print(br.call("set_param", index=GAIN_R, value=0.35))
    br.call("render", name="warm-gain", outdir=out, seconds=4, timeout=600)
    br.call("save_project", path=rpp)
info = br.call("open_project", path=rpp, timeout=600)
for i in (GAIN_L, GAIN_R):
    p = br.call("params", timeout=300)["params"][i]
    print("%s: param %d %s = %s" % (a.tag, i, p["name"], p["text"]))
br.call("render", name="%s-gain" % a.tag, outdir=out, seconds=4, timeout=600)
print(a.tag, info.get("numParams"), "parameters")
