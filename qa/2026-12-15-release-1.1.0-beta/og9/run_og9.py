#!/usr/bin/env python3
"""OpenLimiter in OpenGrid9: create, save and reopen per format (VST3=7, AU=0, LV2=2).

Uses the phases of /Volumes/Developer/OpenGrid/qa/og9qa_run.py (not edited) with its output
folder set to this one. Adds two checks the harness does not make: every value after reopen
for all three formats (its LV2 verdict is load-only), and the legacy parameter labels against
the 1.0.4 run. Each format's PASS needs all of them.
Usage: python3 run_og9.py <out_dir> [VST3 AU LV2]
"""
import importlib.util, json, os, re, sys

OUT = os.path.abspath(sys.argv[1])
FORMATS = sys.argv[2:] or ["VST3", "AU", "LV2"]
REF = "/Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-11-29-release-1.0.4-beta/og9"
LEGACY = 1981  # indices 0..1980 keep their 1.0.4 labels (preflight-identity.md, section 2)

spec = importlib.util.spec_from_file_location("og9qa_run", "/Volumes/Developer/OpenGrid/qa/og9qa_run.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
m.QA = OUT
# MacOS/opengrid9-lua is a /bin/sh wrapper, and sh drops DYLD_* variables, so the absolute build-tree dylib
# references (that tree is gone from this Mac) only resolve when the real binary runs with the wrapper's environment.
BUNDLE = "/Applications/OpenGrid9.app/Contents"
os.environ.update(ARDOUR_DATA_PATH=BUNDLE + "/Resources", ARDOUR_CONFIG_PATH=BUNDLE + "/Resources",
                  ARDOUR_DLL_PATH=BUNDLE + "/lib", VAMP_PATH=BUNDLE + "/lib", DYLD_LIBRARY_PATH=BUNDLE + "/lib")
m.OG9 = BUNDLE + "/lib/opengrid9-lua"
os.makedirs(os.path.join(OUT, "sessions"), exist_ok=True)


def read_pattern(path):
    pat = {}
    for line in open(path):
        g = re.match(r"^(\d+)=([^:]+):(.+)$", line.strip())
        if g:
            pat[int(g[1])] = (float(g[2]), float(g[3]))
    return pat


report = []
for fmt in FORMATS:
    slug = "OpenLimiter_" + fmt
    sdir = os.path.join(OUT, "sessions", slug)
    create_json = os.path.join(OUT, slug + "_create.json")
    load_json = os.path.join(OUT, slug + "_load.json")
    pattern = os.path.join(OUT, slug + "_pattern.json")
    for f in (create_json, load_json, pattern):
        if os.path.exists(f):
            os.remove(f)
    pc, create = m.run_lua(["create", sdir, slug, "OpenLimiter", str(m.TYPES[fmt]), create_json, pattern])
    pl, load = m.run_lua(["load", sdir, slug, "OpenLimiter", str(m.TYPES[fmt]), load_json, pattern]) if create else (None, None)
    res = {"format": fmt, "issues": []}
    if create is None:
        res["issues"].append("create phase failed after retries (exit %s)" % pc.returncode)
    else:
        count = create.get("parameter_count")
        ref_labels = json.load(open(os.path.join(REF, "OpenLimiter_%s_create.json" % fmt)))["labels"]
        labels = create.get("labels") or []
        res.update(count=count, ref_count=len(ref_labels), new_labels=labels[LEGACY:],
                   legacy_labels_match=labels[:LEGACY] == ref_labels[:LEGACY])
        if not res["legacy_labels_match"]:
            res["issues"].append("legacy labels differ from the 1.0.4 run")
        if not (isinstance(count, int) and count > len(ref_labels)):
            res["issues"].append("parameter count %s not above the 1.0.4 count %d" % (count, len(ref_labels)))
        if create.get("sweep_ok") is not True:
            res["issues"].append("sweep failed at %s" % create.get("sweep_fail"))
    if create is not None and load is None:
        res["issues"].append("load phase failed after retries (exit %s)" % pl.returncode)
    if load is not None:
        if load.get("ok") is not True:
            res["issues"].append("load phase reports mismatches: %s" % "; ".join(str(x) for x in (load.get("mismatches") or [])[:5]))
        pat = read_pattern(pattern) if os.path.exists(pattern) else {}
        if not pat:
            res["issues"].append("no value pattern file")
        rv = load.get("read_values") or []
        lab = load.get("labels") or []
        bad = [(i, lab[i] if i < len(lab) else "?", round(r, 4), rv[i]) for i, (v, r) in pat.items()
               if i < len(rv) and rv[i] is not None and abs(rv[i] - r) > 0.01]
        res.update(pattern_values=len(pat), strict_mismatches=len(bad), strict_first=bad[:6])
        if len(pat) != res.get("count"):
            res["issues"].append("pattern covers %d values, host reports %s" % (len(pat), res.get("count")))
        if bad:
            res["issues"].append("%d values differ after reopen" % len(bad))
    res["verdict"] = "FAIL" if res["issues"] else "PASS"
    res["phases"] = {"create": create, "load": load}
    report.append(res)
    print("%-4s %s count=%s ref=%s new=%d legacy_match=%s pattern=%s strict_mismatches=%s issues=%s" % (
        fmt, res["verdict"], res.get("count"), res.get("ref_count"), len(res.get("new_labels") or []),
        res.get("legacy_labels_match"), res.get("pattern_values"), res.get("strict_mismatches"), res["issues"]), flush=True)
    json.dump(report, open(os.path.join(OUT, "og9qa-report.json"), "w"), indent=1)

sys.exit(1 if any(r["verdict"] != "PASS" for r in report) else 0)
