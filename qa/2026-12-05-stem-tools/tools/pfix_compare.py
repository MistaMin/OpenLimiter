#!/usr/bin/env python3
"""Compares what the probes wrote on the commit before (ad39e97) and after (3769584) the PrecisionEQ fixes.
  pfix_compare.py phase     the sessions with a Phase on one band: magnitude and phase moved, the vocals' difference
  pfix_compare.py same      random EQ states with every Phase at 0: bit equal or how far"""
import collections
import glob
import os
import sys

import numpy as np

RATE = 48000
FREQS = [100, 200, 400, 700, 1000, 1500, 2500, 5000, 10000]


def load(path):
    return np.fromfile(path, dtype="<f4")


def tf(ir, n=65536):
    return np.fft.rfft(ir, n)


def db(x):
    return 20 * np.log10(np.maximum(np.abs(x), 1e-12))


def at(h, f, n=65536):
    return h[int(round(f * n / RATE))]


def phase_report():
    names = sorted(os.path.basename(p)[3:-4] for p in glob.glob("results/phase-after/ir-*.f32"))
    vocals = load("inputs/stems/stem-vocals.f32")
    n = len(vocals) // 2
    vin = vocals.reshape(2, n)
    print("== the same session, before (ad39e97) and after (3769584): left-to-left response and the real vocals through it")
    rows = []
    for name in names:
        old, new = load(f"results/phase-before/ir-{name}.f32"), load(f"results/phase-after/ir-{name}.f32")
        ho, hn = tf(old[:20000]), tf(new[:20000])
        band = (np.arange(len(ho)) * RATE / 65536 >= 20) & (np.arange(len(ho)) * RATE / 65536 <= 20000) & (db(ho) > -80)
        dm = np.abs(db(hn) - db(ho))[band]
        dp = np.abs(np.degrees(np.angle(hn / ho)))[band]
        fr = (np.arange(len(ho)) * RATE / 65536)[band]
        oo, on = load(f"results/phase-before/out-{name}.f32").reshape(2, n), load(f"results/phase-after/out-{name}.f32").reshape(2, n)
        s = slice(4096, n)
        rms = lambda x: 10 * np.log10(np.mean(x[:, s].astype(np.float64) ** 2) + 1e-30)
        effect = rms(oo - vin)  # what the EQ changes in the vocals (old)
        diff = rms(on - oo)
        rows.append((name, dm.max(), fr[dm.argmax()], dp.max(), fr[dp.argmax()], np.median(dp), diff, effect, rms(oo)))
        print(f"   {name:36} magnitude moved at most {dm.max():5.2f} dB (at {fr[dm.argmax()]:6.0f} Hz); phase moved at most {dp.max():6.1f} deg (at {fr[dp.argmax()]:6.0f} Hz), median {np.median(dp):5.1f} deg; "
              f"vocals: change {diff:6.1f} dBFS rms against the EQ's own change {effect:6.1f} ({diff - effect:+.1f} dB), vocals {rms(oo):.1f}")
    print("\n== the phase of the left-to-left response at some frequencies (degrees, the delay of the centred kernel taken out), before / after")
    print("   session".ljust(40) + " ".join(f"{f:>13}" for f in FREQS))
    for name in names:
        old, new = load(f"results/phase-before/ir-{name}.f32"), load(f"results/phase-after/ir-{name}.f32")
        ho, hn = tf(old[:20000]), tf(new[:20000])
        lat = 2048 if "analog" not in name else 2048
        # the delay of the kernel is the same before and after: the ratio below needs none; show the phase of the ratio
        line = " ".join(f"{np.degrees(np.angle(at(hn, f) / at(ho, f))):13.1f}" for f in FREQS)
        print(f"   {name:36} {line}   <- phase after minus phase before")
    # the claims of the commit message
    def ir(label, name):
        return load(f"results/phase-{label}/ir-{name}.f32")[:20000]

    print("\n== claims of the commit message")
    a, b = ir("before", "neighbour-phase50"), ir("after", "neighbour-phase100-on-band1")
    print(f"   'setting the Phase of the other bands to 100 gives exactly the old result': before(neighbour at Phase 0) vs after(neighbour at Phase 100): largest sample difference {np.abs(a - b).max():.2e} of a peak {np.abs(a).max():.3f} ({20 * np.log10(max(np.abs(a - b).max(), 1e-12) / np.abs(a).max()):.1f} dB)")
    a, b = ir("after", "neighbour-phase50"), ir("after", "no-phase")
    print(f"   after: a flat band at Phase 50 beside the bell leaves the bell as without it: largest sample difference {np.abs(a - b).max():.2e}")
    a, b = ir("before", "neighbour-phase50"), ir("before", "no-phase")
    print(f"   before: the same comparison: largest sample difference {np.abs(a - b).max():.2e} (peak {np.abs(a).max():.3f}); magnitude moved {np.abs(db(tf(a)) - db(tf(b)))[int(20 * 65536 / RATE):int(20000 * 65536 / RATE)].max():.2f} dB")
    ha, hb = tf(ir("before", "neighbour-phase50")), tf(ir("before", "no-phase"))
    print("   before, phase of the bell moved by a Phase +50 on a flat neighbour (degrees) at " + ", ".join(f"{f} Hz {np.degrees(np.angle(at(ha, f) / at(hb, f))):.1f}" for f in FREQS))
    ha, hb = tf(ir("after", "neighbour-phase50")), tf(ir("after", "no-phase"))
    print("   after, the same                                                                 " + ", ".join(f"{f} Hz {np.degrees(np.angle(at(ha, f) / at(hb, f))):.1f}" for f in FREQS))

    print("\n== the advice for the release notes: the session as it sounded before (ad39e97) against the same session after (3769584) with the Phase of every band that was at 0 set to 100")
    for base, fixed in [("S1-highpass80-min-phase", "S1-others-at-100"), ("S2-highshelf-phase50", "S2-others-at-100"), ("S3-four-bands-inverse-phase", "S3-others-at-100"),
                        ("S4-mild-phase25", "S4-others-at-100"), ("S2-highshelf-phase50-analog", "S2-others-at-100-analog")]:
        if not os.path.exists(f"results/phase-after/ir-{fixed}.f32"):
            continue
        a, b = load(f"results/phase-before/ir-{base}.f32"), load(f"results/phase-after/ir-{fixed}.f32")
        oa, ob = load(f"results/phase-before/out-{base}.f32"), load(f"results/phase-after/out-{fixed}.f32")
        print(f"   {base:34} impulse responses (both channels): largest sample difference {np.abs(a - b).max():.2e} (peak {np.abs(a).max():.3f}); the vocals through it: largest sample difference {np.abs(oa - ob).max():.2e} (peak {np.abs(oa).max():.3f}); bit equal: {np.array_equal(a.view(np.uint32), b.view(np.uint32)) and np.array_equal(oa.view(np.uint32), ob.view(np.uint32))}")


def same_report():
    notes = {}
    for line in open("results/same-after/notes.tsv"):
        k, mode, placed = line.rstrip("\n").split("\t")
        notes[k] = (mode, placed)
    groups = collections.defaultdict(list)
    for k, (mode, placed) in sorted(notes.items()):
        old, new = load(f"results/same-before/{k}.f32"), load(f"results/same-after/{k}.f32")
        if k.startswith("module"):
            lo, ln = old[0], new[0]
            old, new = old[1:], new[1:]
        else:
            lo = ln = None
        if old.shape != new.shape:
            groups[(mode, placed)].append((k, None, f"shape {old.shape} {new.shape}"))
            continue
        eq = np.array_equal(old.view(np.uint32), new.view(np.uint32))
        d = np.abs(old.astype(np.float64) - new.astype(np.float64)).max()
        groups[(mode, placed)].append((k, eq, d, lo, ln))
    print("== random EQ states, every Phase at 0, the vocals, no reset in the render: before (ad39e97) against after (3769584)")
    for (mode, placed), rows in groups.items():
        same = sum(1 for r in rows if r[1])
        worst = max((r[2] for r in rows if r[1] is False), default=0.0)
        lat = {(r[3], r[4]) for r in rows if len(r) > 3 and r[3] is not None}
        print(f"   {mode:8} placed={placed:5}: {same} of {len(rows)} bit equal; the others differ by at most {20 * np.log10(max(worst, 1e-12)):.1f} dBFS" + (f"; latency before/after {lat}" if lat else ""))
        for r in rows:
            if r[1] is False and len(rows) <= 40:
                print(f"        {r[0]}: largest difference {20 * np.log10(max(r[2], 1e-12)):.1f} dBFS")


def same2_report():
    notes = {}
    for line in open("results/same2-after/notes.tsv"):
        f = line.rstrip("\n").split("\t")
        notes[f[0]] = f[1:]
    groups = collections.defaultdict(list)
    for k, f in sorted(notes.items()):
        old, new = load(f"results/same2-before/{k}.f32"), load(f"results/same2-after/{k}.f32")
        lo, ln = old[0], new[0]
        old, new = old[1:], new[1:]
        eq = old.shape == new.shape and np.array_equal(old.view(np.uint32), new.view(np.uint32))
        d = float(np.abs(old.astype(np.float64) - new.astype(np.float64)).max()) if old.shape == new.shape else float("inf")
        groups[(f[0], f[1])].append((k, eq and lo == ln, d, float(np.abs(old).max()), lo, ln, f[2:]))
    print("== EVERY parameter random (32 bands, Solo, Split, Digital+, Ultra Precision, 2x, width, side gain, pan, drive, polarity, split settings), every Phase at 0, the vocals, no reset in the render: before (ad39e97) against after (3769584)")
    for (mode, placed), rows in sorted(groups.items()):
        same = sum(1 for r in rows if r[1])
        cov = {key: sum(1 for r in rows if r[6][i].split()[-1] not in ("0", "false")) for i, key in enumerate(["with a band soloed", "with Split bands", "with Digital+", "with Ultra Precision", "with 2x oversampling", "with the split solo"], start=0)}
        print(f"   {mode:8} {placed:14}: {same} of {len(rows)} bit equal, same latency; coverage: " + ", ".join(f"{v} {k}" for k, v in cov.items()))
        for r in rows:
            if not r[1]:
                print(f"        {r[0]}: largest sample difference {20 * np.log10(max(r[2], 1e-12)):.1f} dBFS ({20 * np.log10(max(r[2], 1e-12) / r[3]):.1f} dB re the peak {r[3]:.2f}); latency {r[4]:.0f} -> {r[5]:.0f}; {' '.join(r[6])}")


if __name__ == "__main__":
    {"phase": phase_report, "same": same_report, "same2": same2_report}[sys.argv[1]]()
