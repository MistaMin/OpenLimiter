#!/usr/bin/env python3
"""Stem Mastering in the host, only that module on.

  stems.py nomodel          REAPER without OPENLIMITER_STEM_MODEL: output against dry
  stems.py model [rate]     with the fp16 model: capture, wait, tools off null, each stem soloed against
                            the stem engine's own split of the dry render (crates/stems example)
"""
import os
import subprocess
import sys
import time

import numpy as np

import hostlib as H

H.FX = os.environ.get("QA_FX", H.FX)

MUSIC = H.QA + "/host-music.wav"
MODEL = H.PROJECT + "/crates/stems/build/4stems_fp16.onnx"
STEMS = ["vocals", "drums", "bass", "other"]
SECONDS = 10.0


def shot(h, name):
    win = H.rq.editor_window(h.dir, H.rq.reaper_pid(h.dir), h.info["name"])
    if win:
        H.rq.capture(win["id"], os.path.join(h.dir, name + ".png"))


def main():
    model = sys.argv[1] == "model"
    rate = int(sys.argv[2]) if len(sys.argv) > 2 else 48_000
    if not model:
        os.environ.pop("OPENLIMITER_STEM_MODEL", None)
    h = H.Host("stems-" + sys.argv[1] + ("-vst3" if H.FX.startswith("VST3") else ""), env={"OPENLIMITER_STEM_MODEL": MODEL} if model else None)
    try:
        h.open(MUSIC)
        h.only(None)
        dry = h.render("dry", SECONDS, rate)
        print("lsof:", h.lsof())
        h.only("stems")
        h.set(H.LAYOUT["rack_shown"], 0.0)
        h.render("settle", 1.0, rate)
        h.b.call("show", open="1")
        time.sleep(1.5)
        first = h.render("first", SECONDS, rate)
        print("first pass (capture): difference to dry %.1f dBFS, reported latency %s" % (H.diff(first, dry), h.latency()))
        if not model:
            time.sleep(8)
            second = h.render("second", SECONDS, rate)
            print("second pass: difference to dry %.1f dBFS" % H.diff(second, dry))
            h.set("stems.vocalsSolo", 1.0)
            solo = h.render("vocals-solo", SECONDS, rate)
            print("vocals solo without a model: peak %.1f dBFS, difference to dry %.1f dBFS" % (H.peak(solo), H.diff(solo, dry)))
            shot(h, "editor-nomodel")
            return
        h.set("stems.vocalsSolo", 1.0)
        t0 = time.time()
        while True:
            solo = h.render("warm", SECONDS, rate)
            if H.peak(solo) > -96:
                break
            if time.time() - t0 > 600:
                shot(h, "editor-timeout")
                print("FAIL: no stems after 600 s")
                return
            time.sleep(3)
        print("stems audible %.0f s after the capture pass" % (time.time() - t0))
        time.sleep(5)
        h.set("stems.vocalsSolo", 0.0)
        off = h.render("tools-off", SECONDS, rate)
        again = h.render("tools-off2", SECONDS, rate)
        print("tools off: difference to dry %.1f dBFS (dry peak %.1f), repeat %.1f dBFS" % (H.diff(off, dry), H.peak(dry), H.diff(off, again)))
        shot(h, "editor-ready")
        # The engine's own split of the same input, as the reference for "that stem".
        ref_dir = os.path.join(h.dir, "engine-%d" % rate)
        dry_path = os.path.join(h.dir, "dry.wav")
        # The binary built by the stems crate (cargo run would write into that crate folder).
        subprocess.run([H.PROJECT + "/crates/stems/target/release/examples/split", dry_path, ref_dir, MODEL],
                       check=True, capture_output=True)
        solos = {}
        for stem in STEMS:
            h.set("stems.%sSolo" % stem, 1.0)
            solos[stem] = h.render(stem + "-solo", SECONDS, rate)
            h.set("stems.%sSolo" % stem, 0.0)
        for stem in STEMS:
            ref = read_float(os.path.join(ref_dir, stem + ".wav"))
            x = solos[stem]
            n = min(len(ref), len(x))
            # The edges: the capture covers whole 4096-sample pages only.
            a, b = 4096 * 2, n - 4096 * 2
            e = x[a:b] - ref[a:b]
            snr = H.rms(ref[a:b]) - H.rms(e)
            line = "%-6s solo: rms %6.1f dBFS, engine stem %6.1f, difference %6.1f (SNR %5.1f dB)" % (
                stem, H.rms(x[a:b]), H.rms(ref[a:b]), H.rms(e), snr)
            others = {s: H.rms(ref[a:b]) for s in [stem]}
            for other in STEMS:
                if other != stem:
                    o = read_float(os.path.join(ref_dir, other + ".wav"))
                    others[other] = H.rms(x[a:b] - o[a:b])
            line += "; difference to the other engine stems: " + ", ".join(
                "%s %.1f" % (k, v) for k, v in others.items() if k != stem)
            print(line)
        total = sum(solos.values())
        print("sum of the four solos against dry: %.1f dBFS" % H.diff(total, dry))
    finally:
        h.quit()


def read_float(path):
    """32-bit float WAV (extensible header) as the split example writes it."""
    raw = open(path, "rb").read()
    at = 12
    while at < len(raw):
        tag, size = raw[at:at + 4], int.from_bytes(raw[at + 4:at + 8], "little")
        if tag == b"fmt ":
            ch = int.from_bytes(raw[at + 10:at + 12], "little")
        if tag == b"data":
            return np.frombuffer(raw[at + 8:at + 8 + size], "<f4").reshape(-1, ch).astype(float)
        at += 8 + size + (size & 1)
    raise ValueError("no data in " + path)


if __name__ == "__main__":
    main()
