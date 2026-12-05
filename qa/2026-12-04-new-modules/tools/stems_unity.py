#!/usr/bin/env python3
"""Stem Mastering with stems present, VST3 (CLAP gets none, findings F4): the stem multiband switched
on with every section and its limiter off must null against dry (linear-phase crossover, latency
compensated), on the drums and after moving it to the vocals; with a band gain it must be heard."""
import os
import time

import hostlib as H

H.FX = "VST3: OpenLimiter (OpenGrid)"
MODEL = H.PROJECT + "/crates/stems/build/4stems_fp16.onnx"
MUSIC = H.QA + "/host-music.wav"
SECONDS = 10.0

if __name__ == "__main__":
    h = H.Host("stems-unity", env={"OPENLIMITER_STEM_MODEL": MODEL})
    try:
        h.open(MUSIC)
        h.only(None)
        dry = h.render("dry", SECONDS)
        print("lsof:", h.lsof()[:1])
        h.only("stems")
        h.set("stems.vocalsSolo", 1.0)
        t0 = time.time()
        while H.peak(h.render("warm", SECONDS)) < -96:
            if time.time() - t0 > 600:
                raise SystemExit("FAIL: no stems")
            time.sleep(3)
        h.set("stems.vocalsSolo", 0.0)
        off = h.render("tools-off", SECONDS)
        print("tools off: difference to dry %.1f dBFS, reported latency %s" % (H.diff(off, dry), h.latency()))
        sections = [i for i in H.IDS if i.startswith("stems.mbandB") and i.endswith(("GateOn", "CompOn", "DecompOn", "DeexpOn"))]
        h.set("stems.mbandOn", 1.0)
        h.set("stems.mbandLimitOn", 0.0)
        for i in sections:
            h.set(i, 0.0)
        for label, stem in (("drums", None), ("vocals", 0.0), ("bass", 2 / 3)):
            if stem is not None:
                h.set("stems.mbandStem", stem)
            out = h.render("unity-" + label, SECONDS)
            print("stem multiband on %-6s (%d sections off): difference to dry %.1f dBFS, lag %d, reported latency %s" % (
                label, len(sections), H.diff(out, dry), H.lag(dry, out), h.latency()))
        h.set("stems.mbandB1Gain", 1.0)
        out = h.render("unity-gain", SECONDS)
        print("the same with band 1 gain at its maximum: difference to dry %.1f dBFS" % H.diff(out, dry))
    finally:
        h.quit()
