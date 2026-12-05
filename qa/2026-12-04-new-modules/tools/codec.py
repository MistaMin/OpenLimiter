#!/usr/bin/env python3
"""Codec Preview in the host: each codec (offline render, only that module on), Difference mode
against codec minus dry, determinism, no substituted silence. The editor is open on the codec page
during the renders, so its read-outs (availability, BOUNCE INEXACT) are in the screenshot."""
import os
import time

import numpy as np

import hostlib as H

CODECS = [("Opus", 0.0), ("Vorbis", 1 / 3), ("MP3", 2 / 3), ("AAC", 1.0)]
# A copy of crates/stems/build/example.wav at -6 dB: decoded audio overshoots, 24-bit renders clip at full scale.
MUSIC = H.QA + "/host-music.wav"

if __name__ == "__main__":
    h = H.Host("codec")
    try:
        h.open(MUSIC)
        h.only(None)
        seconds = 10.0
        dry = h.render("dry", seconds)
        print("lsof:", h.lsof())
        h.only("codec")
        h.set(H.LAYOUT["rack_shown"], 0.0)
        h.render("settle", 1.0)
        h.b.call("show", open="1")
        time.sleep(2)
        for name, value in CODECS:
            h.set("codec.codec", value)
            h.set("codec.monitor", 0.0)
            out = h.render(name, seconds)
            again = h.render(name + "2", seconds)
            time.sleep(1.5)
            win = H.rq.editor_window(h.dir, H.rq.reaper_pid(h.dir), h.info["name"])
            if win:
                H.rq.capture(win["id"], os.path.join(h.dir, "editor-%s.png" % name))
            h.set("codec.monitor", 1.0)
            difference = h.render(name + "-difference", seconds)
            n = min(len(dry), len(out), len(difference))
            changed = out[:n] - dry[:n]
            # 100 ms blocks where there is music: the dry signal passed through, or silence in its place.
            blocks = [slice(k, k + 4800) for k in range(4800, n - 4800, 4800) if H.rms(dry[k:k + 4800]) > -60]
            passed = sum(H.diff(out[b], dry[b]) < -100 for b in blocks)
            silent = sum(H.rms(out[b]) < -90 for b in blocks)
            print("%-6s lag %d, codec-dry %6.1f dBFS rms (dry %6.1f), repeat %6.1f dB, longest zero run %d, "
                  "of %d music blocks %d dry, %d silent; Difference minus (codec-dry): peak %6.1f dBFS" % (
                      name, H.lag(dry, out), H.rms(changed), H.rms(dry), H.diff(out, again),
                      H.zero_run(out[:n], 4800), len(blocks), passed, silent, H.diff(difference[:n], changed)), flush=True)
        h.b.call("show", open="0")
    finally:
        h.quit()
