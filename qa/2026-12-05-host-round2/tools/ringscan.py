#!/opt/homebrew/bin/python3.14
"""Reads the probe build's rings (host/probe-rings/ring-*.txt): per ring the blocks the module passed without using stems, grouped
in stretches with the reason, and the raw lines around each stretch.

  ringscan.py [DIR] [--all]     --all also prints rings without a stretch
"""
import glob
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
DIR = next((a for a in sys.argv[1:] if not a.startswith("--")), os.path.join(os.path.dirname(HERE), "host", "probe-rings"))
ALL = "--all" in sys.argv
KV = re.compile(r"(\w+)=(\S+)")


def parse(path):
    head, blocks, events, wlines = {}, [], [], []
    for line in open(path):
        if line.startswith("H "):
            head = dict(KV.findall(line))
        elif line.startswith("B "):
            parts = line.split()
            d = {"seq": int(parts[1])}
            d.update({k: v for k, v in KV.findall(line)})
            ph = d.get("ph", "0000")
            d["ph"] = ph
            blocks.append(d)
        elif line.startswith("E "):
            events.append({k: int(v) for k, v in KV.findall(line)})
        elif line.startswith("W "):
            m = re.match(r"W t=(\d+) (.*)", line.rstrip("\n"))
            if m:
                wlines.append((int(m.group(1)), m.group(2)))
    return head, blocks, events, wlines


def reason(b):
    r = []
    if b["pl"] == "0":
        r.append("not playing")
    elif b["from"] == "0":
        r.append("no position")
    if b["pl"] == "1" and (b["pf"] == "0" or b["plast"] == "0"):
        r.append("page missing (first %s last %s)" % (b["pf"], b["plast"]))
    if int(b["shut"]) > 0:
        r.append("lent: %s samples shut out" % b["shut"])
    if b["pres"] == "1" and int(b["closed"]) > 0:
        r.append("gate closed %s samples" % b["closed"])
    if b["ph"] != "0000":
        r.append("phase %s" % b["ph"])
    if b["pl"] == "1" and b["pres"] == "0" and not r:
        r.append("no stems read, no reason found")
    return r


def unused(b):
    """True when the block went out without stems: nothing read, or the gate shut, or not playing."""
    return b["pl"] == "0" or b["pres"] == "0" or (int(b["closed"]) >= int(b["n"]) and int(b["n"]) > 0)


rings = sorted(glob.glob(os.path.join(DIR, "ring-*.txt")), key=lambda p: int(os.path.basename(p).split("-")[1]))
print("%d rings in %s" % (len(rings), DIR))
for path in rings:
    head, blocks, events, wlines = parse(path)
    offl = sum(1 for b in blocks if b["off"] == "1")
    playing = [b for b in blocks if b["pl"] == "1"]
    bad = [b for b in blocks if unused(b) and b["pl"] == "1" and b["off"] == "1" and int(b["pos"]) > 8192]
    stretches, cur = [], []
    for b in blocks:
        if b in bad and (not cur or b["seq"] == cur[-1]["seq"] + 1):
            cur.append(b)
        else:
            if cur:
                stretches.append(cur)
            cur = [b] if b in bad else []
    if cur:
        stretches.append(cur)
    gaps = [(a["seq"], int(a["pos"]), int(b["pos"]) - int(a["pos"]) - int(a["n"])) for a, b in zip(blocks, blocks[1:]) if a["pl"] == "1" and b["pl"] == "1" and int(b["pos"]) != int(a["pos"]) + int(a["n"])]
    tag = "%s id=%s born=%s blocks=%s (playing %d, offline %d) restored_pages=%s events=%s" % (os.path.basename(path), head.get("id"), head.get("born_ms"), head.get("blocks"), len(playing), offl, head.get("restored_pages"), head.get("events"))
    if not stretches and not gaps and not ALL:
        continue
    print("\n==", tag)
    print("   transport: blocks without a fresh set_transport before them: %d; blocks where the module's playing differs from the host's last word: %d" % (
        sum(1 for b in playing if b["tf"] == "0"), sum(1 for b in blocks if b["pl"] != b["tpl"])))
    print("   worker lines in this ring: %d; queue full total at the end: %s, chunks lost: %s; latency values seen: %s; prepare/reset/offline events: %s" % (
        len(wlines), blocks[-1]["qfull"] if blocks else "?", blocks[-1]["qskip"] if blocks else "?", sorted({b["lat"] for b in blocks}), sorted({(e["kind"], e["index"]) for e in events if e["kind"] >= 10})))
    print("   position jumps between consecutive playing blocks (at block, position, gap in frames): %s" % (gaps[:10],))
    for st in stretches:
        reasons = {}
        for b in st:
            for r in reason(b) or ["?"]:
                reasons[r] = reasons.get(r, 0) + 1
        a, z = st[0], st[-1]
        print("   stretch: blocks %s..%s = %d blocks, positions %s..%s: reasons %s" % (a["seq"], z["seq"], len(st), a["pos"], z["pos"], reasons))
        ia, iz = blocks.index(a), blocks.index(z)
        shown = list(range(max(0, ia - 3), min(len(blocks), ia + 3))) + ([None] if iz - ia > 6 else []) + list(range(max(ia + 3, iz - 2), min(len(blocks), iz + 4)))
        for k in shown:
            if k is None:
                print("      ... %d blocks of the stretch not shown ..." % (iz - ia - 5))
                continue
            b = blocks[k]
            mark = "*" if b in st else " "
            print("    %s B %s host=%s tcalls=%s tf=%s tpl=%s tpos=%s pl=%s pos=%s n=%s calln=%s off=%s from=%s pf=%s plast=%s lent=%s pres=%s same=%s shut=%s closed=%s gate=%s ready=%s lat=%s qf=%s qs=%s t=%s ph=%s" % (
                mark, b["seq"], b["host"], b["tcalls"], b["tf"], b["tpl"], b["tpos"], b["pl"], b["pos"], b["n"], b["calln"], b["off"], b["from"], b["pf"], b["plast"], b["lent"], b["pres"], b["same"], b["shut"], b["closed"], b["gate"], b["ready"], b["lat"], b["qfull"], b["qskip"], b["t"], b["ph"]))
        t0, t1 = int(a["t"]) - 400_000, int(z["t"]) + 200_000
        print("    worker lines from 400 ms before the stretch to 200 ms after it (us since process start):")
        for t, text in wlines:
            if t0 <= t <= t1:
                print("      W t=%d (%+d ms from the stretch start) %s" % (t, (t - int(a["t"])) // 1000, text[:220]))
        near = [e for e in events if a["seq"] - 8 <= e["at_block"] <= z["seq"] + 2]
        print("    events near it (at_block, kind 1 put 2 lend 3 drop 4 trust, page):", [(e["at_block"], e["kind"], e["index"]) for e in near][:20])
