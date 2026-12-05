#!/usr/bin/env python3
"""Reopen saved sessions in a REAPER this QA run launched and render each, twice, in alternation.

  reopen.py --qa-dir D --out DIR --tag T --probe "CLAP: OpenLimiter (OpenGrid)" A.rpp B.rpp ...
Renders DIR/<tag>-<name of the .rpp>-<1|2>.wav. The bridge reopens a project at the track and slot of
its last add_fx, so add_fx runs once (a probe on track 1, slot 1); every session here has its plugin there.
"""
import argparse
import os
import sys
import time

sys.path.insert(0, os.environ["DAW_TEST_SCRIPTS"])  # the folder holding reaper_qa.py
import reaper_qa as rq  # noqa: E402

ap = argparse.ArgumentParser()
ap.add_argument("projects", nargs="+")
ap.add_argument("--qa-dir", required=True)
ap.add_argument("--out", required=True)
ap.add_argument("--tag", required=True)
ap.add_argument("--probe", required=True)
ap.add_argument("--seconds", type=float, default=4.0)
a = ap.parse_args()
out = os.path.abspath(a.out)
br = rq.Bridge(a.qa_dir)
t = time.time()
info = br.call("add_fx", name=a.probe, timeout=600)
print("probe %s: %s parameters, add_fx %.1f s" % (a.probe, info.get("numParams"), time.time() - t))
for k in (1, 2):
    for p in a.projects:
        name = os.path.splitext(os.path.basename(p))[0]
        t = time.time()
        info = br.call("open_project", path=os.path.abspath(p), timeout=600)
        opened = time.time() - t
        br.call("render", name="%s-%s-%d" % (a.tag, name, k), outdir=out, seconds=a.seconds, timeout=900)
        print("%s %s: %s, %s parameters, open %.1f s" % (a.tag, name, info.get("name"), info.get("numParams"), opened))
