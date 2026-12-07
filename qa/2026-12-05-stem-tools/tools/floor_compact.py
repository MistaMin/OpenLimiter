#!/usr/bin/env python3
"""Floor study, one compact table per Depth over the songs: median (lowest..highest) of each song's number.
  floor_compact.py floor LABEL..."""
import csv
import statistics
import sys

ROOT, LABELS = sys.argv[1], sys.argv[2:]
CL = {"silent": "singer silent (leftover only)", "between": "in between", "sings": "singer sings"}
data = {}
for lab in LABELS:
    for r in csv.DictReader(open(f"{ROOT}/song{lab}/stems/floor-{lab}.tsv"), delimiter="\t"):
        data[(lab, r["render"], r["class"])] = r


def med(depth, floor, cls, key, scale=1.0, fmt="{:.2f}"):
    v = [float(data[(l, f"d{depth}-f{floor}", CL[cls])][key]) * scale for l in LABELS if (l, f"d{depth}-f{floor}", CL[cls]) in data]
    return f"{fmt.format(statistics.median(v))} ({fmt.format(min(v))}..{fmt.format(max(v))})"


for depth in (100, 50):
    print(f"\nDepth {depth} %, median over the songs (lowest..highest)\n")
    print("| Floor | silent: Other down (dB) | silent: frames over 0.5 dB | in between: dB | in between: frames over 0.5 dB | singing: dB | singing: frames over 0.5 dB | singing: frames over 3 dB |")
    print("|---|---|---|---|---|---|---|---|")
    for floor in (80, 70, 60, 50):
        print(f"| -{floor} | {med(depth, floor, 'silent', 'overall_db')} | {med(depth, floor, 'silent', 'share_time_gt_0.5dB', 100, '{:.0f}')} % | {med(depth, floor, 'between', 'overall_db')} | "
              f"{med(depth, floor, 'between', 'share_time_gt_0.5dB', 100, '{:.0f}')} % | {med(depth, floor, 'sings', 'overall_db', 1, '{:.1f}')} | {med(depth, floor, 'sings', 'share_time_gt_0.5dB', 100, '{:.0f}')} % | {med(depth, floor, 'sings', 'share_time_gt_3dB', 100, '{:.0f}')} % |")
