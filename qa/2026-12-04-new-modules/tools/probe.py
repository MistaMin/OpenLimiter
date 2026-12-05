#!/usr/bin/env python3
"""How many renders REAPER needs after a CLAP parameter change before a render is a clean reference:
after each change, three renders; the first two are compared with the third, with the latency the
host reports after each."""
import sys

import hostlib
from hostlib import SLOT, Host, QA, diff, read, test_signal


def three(h, label):
    r, lat = [], []
    for k in range(3):
        r.append(h.render("%s_%d" % (label, k), 4.0, settle=False))
        lat.append(h.latency())
    print("%-34s latency after renders 1,2,3: %s | render1 vs 3 %7.1f dB, render2 vs 3 %7.1f dB" % (
        label, ",".join(str(x) for x in lat), diff(r[0], r[2]), diff(r[1], r[2])), flush=True)
    return r[2]


if __name__ == "__main__":
    signal = test_signal(QA + "/host-signal.wav")
    src = read(signal)[0]
    if len(sys.argv) > 1:
        hostlib.FX = sys.argv[1]
    h = Host("probe" + ("-vst3" if hostlib.FX.startswith("VST3") else ""))
    try:
        h.open(signal)
        print("latency after load", h.latency())
        h.only(None)
        dry = three(h, "all_off")
        print("all modules off, against the source file: %.1f dB" % diff(dry, src))
        h.only("mband")
        ref = three(h, "mband_on")
        h.set("mband.input", 0.8)
        three(h, "mband_input_0.8")
        h.set("mband.input", h.defaults[__import__("hostlib").IDS.index("mband.input")])
        back = three(h, "mband_input_restored")
        print("restored state against the first mband reference: %.1f dB" % diff(back, ref))
        h.set("mband.zeroLatency", 1.0)
        three(h, "mband_zero_latency_on")
        h.set("mband.zeroLatency", 0.0)
        back = three(h, "mband_zero_latency_off")
        print("restored state against the first mband reference: %.1f dB" % diff(back, ref))
        h.only("clip")
        three(h, "clip_on")
        h.only(None)
        three(h, "all_off_again")
    finally:
        h.quit()
