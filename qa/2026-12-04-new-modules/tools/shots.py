#!/usr/bin/env python3
"""Each new module's page in the host: only that module on and nothing else in the rack, so a fresh
editor opens on it (src/ui/mod.rs, bind). Captured after a render with the editor open.
  shots.py [module ...]      default: mband clip codec stems
"""
import os
import sys
import time

import hostlib as H

MUSIC = H.QA + "/host-music.wav"


def main(modules):
    h = H.Host("shots")
    try:
        h.open(MUSIC)
        print("lsof:", h.lsof())
        for module in modules:
            h.b.call("show", open="0")
            h.only(module)
            h.set(H.LAYOUT["rack_shown"], 0.0)
            h.render("apply-" + module, 1.0)
            h.b.call("show", open="1")
            time.sleep(2.0)
            h.render("play-" + module, 6.0)
            # At once and again later: after the render the analysers run on whatever the idle host feeds.
            for name, wait in ((module + "-now", 0.0), (module, 2.0)):
                time.sleep(wait)
                win = H.rq.editor_window(h.dir, H.rq.reaper_pid(h.dir), h.info["name"])
                path = os.path.join(h.dir, name + ".png")
                if win:
                    H.rq.capture(win["id"], path)
                    print("%s: %s (%dx%d)" % (module, path, win["width"], win["height"]))
                else:
                    print("%s: no editor window" % module)
    finally:
        h.quit()


if __name__ == "__main__":
    main(sys.argv[1:] or ["mband", "clip", "codec", "stems"])
