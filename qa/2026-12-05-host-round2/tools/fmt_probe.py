#!/opt/homebrew/bin/python3.14
"""Finds the render format blob (base64 of 'evaw' + two int32) that makes REAPER write a 32-bit float WAV; prints the fmt chunk each blob gave."""
import base64
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hostlib2 as hl  # noqa: E402

h = hl.Host.get("fmt-probe")
h.call("new_project")
h.new_track(path=hl.QA + "/host/songs/songA.wav", name="t")
for bps, flags in ((24, 0), (32, 0), (32, 1), (32, 2), (32, 3), (32, 4), (64, 0), (64, 1)):
    blob = base64.b64encode(b"evaw" + struct.pack("<II", bps, flags)).decode()
    name = "f%d_%d" % (bps, flags)
    r = h.call("render2", name=name, seconds=1.0, start=0.0, outdir=h.dir, format=blob)
    path = os.path.join(h.dir, name + ".wav")
    raw = open(path, "rb").read(64)
    tag, ch, rate, _, _, bits = struct.unpack("<HHIIHH", raw[20:36])
    print("bps %d flags %d blob %s -> format tag %d, %d bit" % (bps, flags, blob, tag, bits), flush=True)
h.quit()
