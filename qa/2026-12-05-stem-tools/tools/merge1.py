#!/usr/bin/env python3
"""Check 1: one verdict per parameter. The full sweep's rows, with the PrecisionEQ's rows from the sweep
paced for its filter thread, and the rows that were dead in the random states settled by hand:
  logs/h3targets.txt  (nine rows that need their section forced on)
  logs/h3peq2.txt     (PrecisionEQ Placement and Pan: they act only while every audible band has Phase 0)
usage: merge1.py   (run in the QA folder)"""
import collections
import csv

full = {r["id"]: r for r in csv.DictReader(open("logs/h3sweep.tsv"), delimiter="\t")}
peq = {r["id"]: r for r in csv.DictReader(open("logs/h3sweep-peq.tsv"), delimiter="\t")}
rows = []
for pid, r in full.items():
    src = "sweep"
    if pid in peq:
        r, src = peq[pid], "sweep of the PrecisionEQ, paced"
    rows.append([r["index"], pid, r["result"], r["detail"], src])

targets = {}
for line in open("logs/h3targets.txt"):
    if ": acts (state" in line:
        pid, rest = line.split(": ", 1)
        targets[pid] = rest.strip()
for row in rows:
    pid = row[1]
    if row[2] == "DEAD" and pid in targets:
        row[2], row[3], row[4] = "conditional", targets[pid], "targeted: section forced on, then random states"
    elif row[2] == "DEAD" and pid.startswith("peqB") and pid[5:] in ("Placement", "Pan"):
        row[2], row[3], row[4] = "conditional", "acts only while no audible band has Phase other than 0 (logs/h3peq2.txt)", "two routes by hand"

rows.sort(key=lambda r: int(r[0]))
with open("logs/check1-verdicts.tsv", "w") as f:
    f.write("index\tid\tresult\tdetail\tsource\n")
    for r in rows:
        f.write("\t".join(r) + "\n")
count = collections.Counter(r[2] for r in rows)
print(len(rows), "parameters:", dict(count))
by_tool = collections.defaultdict(collections.Counter)
for r in rows:
    pid = r[1]
    tool = next((t for t in ("voxComp", "voxSone", "drumSone", "drumRestore", "mband", "drumPunch", "drumClip", "bassOver", "drumOver", "voxOver", "supp", "deq", "peq") if pid.startswith(t)), "mix")
    by_tool[tool][r[2]] += 1
for t, c in by_tool.items():
    print(f"  {t:12} {sum(c.values()):4}  acts {c['acts']:4}  conditional {c['conditional']:4}  dead {c['DEAD']:2}")
