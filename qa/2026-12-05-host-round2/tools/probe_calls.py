#!/opt/homebrew/bin/python3.14
"""Step 3: where do the host's gate calls fall in a render? Reads the extended probe's sdk-gate.log files.
Each EXCL line carries the object it was for, the object whose blocks ran last, how many blocks that one had run since its
burst began, and how long ago the last block was.
  probe_calls.py LABEL=path/to/sdk-gate.log [...]
"""
import re
import sys

import numpy as np

KV = re.compile(r"(\w+)=(\S+)")


def q(v):
    return "median %.0f, p90 %.0f, max %.0f" % (np.median(v), np.percentile(v, 90), max(v)) if len(v) else "none"


for arg in sys.argv[1:]:
    label, path = arg.split("=", 1)
    rows = [(line.split()[0], dict(KV.findall(line))) for line in open(path, errors="replace") if line.strip()]
    calls = [d for t, d in rows if t == "EXCL"]
    skips = [d for t, d in rows if t == "SKIP"]
    bursts = [d for t, d in rows if t == "BURST"]
    kinds = sorted({d["kind"] for d in calls})
    # a render's burst is a long one: the object that ran it ran at least 2000 blocks
    long_bursts = [int(d["previous_blocks"]) for d in bursts if int(d["previous_blocks"]) >= 2000]
    during = [d for d in calls if d["obj"] == d["rendering_obj"] and int(d["blocks"]) > 0 and int(d["since_block_us"]) < 5000]
    other = [d for d in calls if d not in during]
    before = [d for d in other if d["obj"] != d["rendering_obj"] or int(d["blocks"]) == 0]
    after = [d for d in other if d not in before]
    print("%s: %d gate calls %s; bursts of 2000 blocks or more: %d" % (label, len(calls), kinds, len(long_bursts)))
    print("   the called object was running blocks: %d calls; had not run one yet (or another object ran last): %d; had stopped (5 ms or more since its last block): %d" % (len(during), len(before), len(after)))
    print("   while running: blocks done at the call: %s; wait for the block in flight (us): %s; hold (us): %s" % (
        q([int(d["blocks"]) for d in during]), q([int(d["gate_wait_us"]) for d in during]), q([int(d["hold_us"]) for d in during])))
    w = [int(d["gate_wait_us"]) for d in during]
    print("   waits while running: 0 us %d, 1 to 99 us %d, 100 to 999 us %d, 1 ms and more %d" % (
        sum(x == 0 for x in w), sum(0 < x < 100 for x in w), sum(100 <= x < 1000 for x in w), sum(x >= 1000 for x in w)))
    print("   runs of dry blocks: %d (blocks in them: %s)" % (len(skips), q([int(d["blocks"]) for d in skips])))
