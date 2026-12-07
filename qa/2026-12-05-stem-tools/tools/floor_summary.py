#!/usr/bin/env python3
"""Puts the Floor study of every song in one set of tables (markdown).
  floor_summary.py floor LABEL...      reads floor/song<L>/stems/floor-<L>.tsv"""
import csv
import statistics
import sys

ROOT, LABELS = sys.argv[1], sys.argv[2:]
BANDS = ["20-250", "250-500", "500-1k", "1k-2k", "2k-4k", "4k-8k", "8k-20k"]
FLOORS = [80, 70, 60, 50]
CLASSES = {"leftover": "singer silent (leftover only)", "between": "in between", "sings": "singer sings"}
data = {}
for lab in LABELS:
    rows = list(csv.DictReader(open(f"{ROOT}/song{lab}/stems/floor-{lab}.tsv"), delimiter="\t"))
    for r in rows:
        data[(lab, r["render"], r["class"])] = r
    secs = {c: next((float(r["seconds"]) for r in rows if r["class"] == name), 0.0) for c, name in CLASSES.items()}
    print(f"song {lab}: singer silent {secs['leftover']:.1f} s, in between {secs['between']:.1f} s, singing {secs['sings']:.1f} s")
print()


def get(lab, depth, floor, cls, key):
    r = data.get((lab, f"d{depth}-f{floor}", CLASSES[cls]))
    return float(r[key]) if r else float("nan")


for depth in (100, 50):
    print(f"### Depth {depth} %: how much Other is turned down, overall (energy weighted, dB) and the share of 85 ms frames turned down by more than 0.5 dB\n")
    print("| Floor | song | singer silent: dB | singer silent: frames > 0.5 dB | in between: dB | in between: frames > 0.5 dB | singing: dB | singing: frames > 0.5 dB | singing: frames > 3 dB |")
    print("|---|---|---|---|---|---|---|---|---|")
    for floor in FLOORS:
        for lab in LABELS:
            g = lambda c, k: get(lab, depth, floor, c, k)
            print(f"| -{floor} | {lab} | {g('leftover', 'overall_db'):.2f} | {100 * g('leftover', 'share_time_gt_0.5dB'):.0f} % | {g('between', 'overall_db'):.2f} | {100 * g('between', 'share_time_gt_0.5dB'):.0f} % | "
                  f"{g('sings', 'overall_db'):.1f} | {100 * g('sings', 'share_time_gt_0.5dB'):.0f} % | {100 * g('sings', 'share_time_gt_3dB'):.0f} % |")
    print()
    for cls, title in (("sings", "while singing"), ("leftover", "where the singer is silent (leftover only)")):
        print(f"### Depth {depth} %, per band, {title}: Other turned down (dB, energy weighted); median over the songs (lowest to highest)\n")
        print("| Floor | " + " | ".join(BANDS) + " |")
        print("|---|" + "---|" * len(BANDS))
        for floor in FLOORS:
            # the TSV names its band columns band20-250 ... band8000-20000
            names = ["band20-250", "band250-500", "band500-1000", "band1000-2000", "band2000-4000", "band4000-8000", "band8000-20000"]
            row = []
            for n in names:
                v = [get(lab, depth, floor, cls, n) for lab in LABELS]
                v = [x for x in v if x == x]
                row.append(f"{statistics.median(v):.1f} ({min(v):.1f}..{max(v):.1f})" if v else "-")
            print(f"| -{floor} | " + " | ".join(row) + " |")
        print()
print("### Controls\n")
print("| song | silent key (Depth 100, Floor -80): singing, dB | Unmask off, same key (Depth 100): singer silent dB | singing dB |")
print("|---|---|---|---|")
for lab in LABELS:
    sk = data.get((lab, "silent-key-d100-f80", CLASSES["sings"]))
    uo_l, uo_s = data.get((lab, "unmask-off-d100", CLASSES["leftover"])), data.get((lab, "unmask-off-d100", CLASSES["sings"]))
    print(f"| {lab} | {float(sk['overall_db']):.2f} | {float(uo_l['overall_db']):.2f} | {float(uo_s['overall_db']):.1f} |")
