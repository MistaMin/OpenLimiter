#!/usr/bin/env python3
"""Unmask Floor study: reads h3floor's renders of the Other stem keyed by the vocal stem and says how
much Other is turned down where the singer is silent (the leftover only), where the singer sings and in
between; overall and per band, how often, and in how many time-frequency cells. A second route gives
the share of cells in which the KEY is over Floor + knee, which is what decides where the cut falls.
  floor_analyze.py DIR LABEL      DIR holds other.wav, vocals.wav (float32 stems) and h3floor's .f32 files"""
import glob
import os
import sys

import numpy as np

D, LABEL = sys.argv[1], sys.argv[2]
FR = 4096
BANDS = [(20, 250), (250, 500), (500, 1000), (1000, 2000), (2000, 4000), (4000, 8000), (8000, 20000)]
KNEE = 1.0 + 8.0 * 0.35  # the Suppressor's default Selectivity of 35 %


def read_f32_wav(path):
    raw = open(path, "rb").read()
    pos, fmt, data = 12, None, None
    while pos < len(raw):
        cid, size = raw[pos:pos + 4], int.from_bytes(raw[pos + 4:pos + 8], "little")
        if cid == b"fmt ":
            fmt = raw[pos + 8:pos + 8 + size]
        if cid == b"data":
            data = np.frombuffer(raw[pos + 8:pos + 8 + size], "<f4")
            break
        pos += 8 + size + (size & 1)
    ch, rate = int.from_bytes(fmt[2:4], "little"), int.from_bytes(fmt[4:8], "little")
    return data.reshape(-1, ch).T.astype(np.float32), rate


def read_render(path):
    raw = open(path, "rb").read()
    latency = int(np.frombuffer(raw[:4], "<u4")[0])
    return latency, np.frombuffer(raw[4:], "<f4").reshape(2, -1)


other, RATE = read_f32_wav(f"{D}/other.wav")
vocals, _ = read_f32_wav(f"{D}/vocals.wav")
N = other.shape[1]
frames = (N - 8192) // FR  # room at the end for the render's latency
win = np.hanning(FR).astype(np.float32)
scale2 = (2.0 / win.sum()) ** 2
edges = [(int(round(a * FR / RATE)), int(round(b * FR / RATE))) for a, b in BANDS]


def spectra(x):
    """Power per frame, channel and bin."""
    f = x[:, :frames * FR].reshape(2, frames, FR).transpose(1, 0, 2) * win
    return (np.abs(np.fft.rfft(f, axis=2)) ** 2).astype(np.float32)


def frame_db(x):
    f = x[:, :frames * FR].reshape(2, frames, FR)
    return 10 * np.log10(np.maximum((f.astype(np.float64) ** 2).mean((0, 2)), 1e-14))


# The classes, from the vocal stem alone: its level per 85 ms frame, smoothed over about a second,
# split into two modes where the histogram has its valley (Otsu); the singer sings well above that
# valley, the leftover class lies well below it.
lv = frame_db(vocals)
k = 12
pad = np.pad(lv, (k // 2, k - k // 2 - 1), mode="edge")
smooth = np.median(np.lib.stride_tricks.sliding_window_view(pad, k), axis=1)
hist, edges_db = np.histogram(np.clip(smooth, -120, 0), bins=np.arange(-120, 1, 1.0))
centres = edges_db[:-1] + 0.5
best, thr = -1.0, -60.0
for i in range(1, len(hist)):
    w0, w1 = hist[:i].sum(), hist[i:].sum()
    if w0 and w1:
        m0, m1 = (hist[:i] * centres[:i]).sum() / w0, (hist[i:] * centres[i:]).sum() / w1
        between = w0 * w1 * (m0 - m1) ** 2
        if between > best:
            best, thr = between, edges_db[i]
cls = np.full(frames, 1)  # 1 = in between
cls[(smooth >= thr + 6)] = 2  # the singer sings
cls[(smooth <= thr - 6) & (lv <= thr)] = 0  # the singer is silent: what is left in the stem is the leftover
NAMES = ["singer silent (leftover only)", "in between", "singer sings"]
other_db = frame_db(other)
print(f"== {LABEL}: {N / RATE:.1f} s, {RATE} Hz; vocal stem level valley at {thr:.0f} dBFS rms")
for c in (0, 1, 2):
    sel = cls == c
    if sel.any():
        print(f"   {NAMES[c]:30} {sel.sum() * FR / RATE:6.1f} s; vocal stem median {np.median(lv[sel]):6.1f} dBFS rms (loudest {lv[sel].max():6.1f}); Other stem median {np.median(other_db[sel]):6.1f} dBFS rms")
runs = []
c0 = 0
for i in range(frames + 1):
    if i == frames or cls[i] != cls[c0]:
        if cls[c0] == 0 and (i - c0) * FR / RATE >= 2:
            runs.append((c0 * FR / RATE, i * FR / RATE))
        c0 = i
print("   longest passages with the singer silent (s): " + ", ".join(f"{a:.0f}-{b:.0f}" for a, b in sorted(runs, key=lambda r: r[0] - r[1])[:6]))

PX = spectra(other)
audible = (PX * scale2) > 1e-8  # a cell of the Other stem above -80 dBFS
EX = np.stack([PX[:, :, a:b].sum((1, 2)) for a, b in edges], axis=1)  # frames, bands
live = other_db > -90

# Second route: where the key is over Floor + knee, from the vocal stem alone with the engine's own
# frame (2048, hop 512, Hann), magnitude scale and 20 ms detector.
N2, H2 = 2048, 512
w2 = np.hanning(N2 + 1)[:-1].astype(np.float32)
sc2 = 2.0 / w2.sum()
coef = float(np.exp(-(H2 / RATE) / 0.02))
key_level = []
for ch in range(2):
    fr = np.lib.stride_tricks.sliding_window_view(vocals[ch], N2)[::H2]
    P = (np.abs(np.fft.rfft(fr * w2, axis=1)) * sc2) ** 2
    p = np.empty_like(P)
    p[0] = P[0]
    for t in range(1, len(P)):
        p[t] = P[t] + (p[t - 1] - P[t]) * coef
    key_level.append((10 * np.log10(p + 1e-20)).astype(np.float32))
key_level = np.stack(key_level)  # channels, hops, bins
hop_class = cls[np.minimum((np.arange(key_level.shape[1]) * H2) // FR, frames - 1)]

rows = []
renders = sorted(glob.glob(f"{D}/d*-f*.f32")) + [p for p in (f"{D}/unmask-off-d100.f32", f"{D}/silent-key-d100-f80.f32") if os.path.exists(p)]
order = {"d0": 0, "d50": 1, "d100": 2}
renders.sort(key=lambda p: (order.get(os.path.basename(p).split("-")[0], 3), os.path.basename(p)))
for path in renders:
    name = os.path.basename(path)[:-4]
    latency, y = read_render(path)
    y = y[:, latency:latency + frames * FR]
    if y.shape[1] < frames * FR:
        continue
    PY = spectra(y)
    EY = np.stack([PY[:, :, a:b].sum((1, 2)) for a, b in edges], axis=1)
    tot_x, tot_y = EX.sum(1), EY.sum(1)
    R = 10 * np.log10((tot_x + 1e-20) / (tot_y + 1e-20))
    cut_cells = 10 * np.log10((PY + 1e-20) / (PX + 1e-20))
    for c in (0, 1, 2):
        sel = (cls == c) & live
        if not sel.any():
            continue
        overall = 10 * np.log10(tot_x[sel].sum() / max(tot_y[sel].sum(), 1e-20))
        per_band = [10 * np.log10(EX[sel, b].sum() / max(EY[sel, b].sum(), 1e-20)) for b in range(len(BANDS))]
        a = audible[sel]
        cut = cut_cells[sel]
        share1 = float((cut[a] < -1).mean()) if a.any() else 0.0
        share3 = float((cut[a] < -3).mean()) if a.any() else 0.0
        row = dict(render=name, cls=NAMES[c], seconds=sel.sum() * FR / RATE, overall=overall, median=float(np.median(R[sel])), p95=float(np.percentile(R[sel], 95)),
                   t05=float((R[sel] > 0.5).mean()), t3=float((R[sel] > 3).mean()), cells1=share1, cells3=share3, bands=per_band)
        floor = -int(name.split("-f")[1][:2]) if "-f" in name and name.startswith("d") else None
        if floor is not None:
            hs = hop_class == c
            row["key_over"] = float((key_level[:, hs] > floor + KNEE).mean())
        rows.append(row)

print(f"{'render':22} {'class':30} {'overall dB':>10} {'median':>7} {'p95':>6} {'>0.5 dB':>8} {'>3 dB':>6} {'cells>1':>8} {'cells>3':>8} {'key over':>9}   per band 20-250 .. 8k-20k (dB)")
for r in rows:
    ko = f"{100 * r['key_over']:8.0f}%" if "key_over" in r else f"{'':>9}"
    print(f"{r['render']:22} {r['cls']:30} {r['overall']:10.2f} {r['median']:7.2f} {r['p95']:6.1f} {100 * r['t05']:7.0f}% {100 * r['t3']:5.0f}% {100 * r['cells1']:7.1f}% {100 * r['cells3']:7.1f}% {ko}   "
          + " ".join(f"{b:5.1f}" for b in r["bands"]))

# How much Other is turned down by the level of the vocal stem, whatever the class: frames in bins of the
# vocal stem's level (rms dBFS), the energy-weighted reduction of Other in each, and how many frames.
LEVELS = [(-120, -80), (-80, -70), (-70, -60), (-60, -50), (-50, -40), (-40, -30), (-30, -20), (-20, 0)]
print("\nOther turned down (dB, energy-weighted) by the vocal stem's level per 85 ms frame; rows are renders, columns the vocal stem level bins (dBFS rms)")
print(f"{'render':22} " + " ".join(f"{a:>5}..{b:<4}" for a, b in LEVELS))
counts = [int(((lv >= a) & (lv < b) & live[:len(lv)]).sum()) for a, b in LEVELS]
print(f"{'frames in the bin':22} " + " ".join(f"{c:10d}" for c in counts))
for path in renders:
    name = os.path.basename(path)[:-4]
    if not (name.startswith("d50-") or name.startswith("d100-") or name.startswith("unmask-off")):
        continue
    latency, y = read_render(path)
    y = y[:, latency:latency + frames * FR]
    if y.shape[1] < frames * FR:
        continue
    EYt = spectra(y).sum((1, 2))
    EXt = PX.sum((1, 2))
    cells = []
    for a, b in LEVELS:
        sel = (lv[:frames] >= a) & (lv[:frames] < b) & live
        cells.append("       -    " if not sel.any() else f"{10 * np.log10(EXt[sel].sum() / max(EYt[sel].sum(), 1e-20)):10.2f}")
    print(f"{name:22} " + " ".join(cells))

with open(f"{D}/floor-{LABEL}.tsv", "w") as f:
    f.write("render\tclass\tseconds\toverall_db\tmedian_db\tp95_db\tshare_time_gt_0.5dB\tshare_time_gt_3dB\tshare_cells_gt_1dB\tshare_cells_gt_3dB\tkey_over_floor_knee\t" + "\t".join(f"band{a}-{b}" for a, b in BANDS) + "\n")
    for r in rows:
        f.write("\t".join([r["render"], r["cls"], f"{r['seconds']:.1f}", f"{r['overall']:.3f}", f"{r['median']:.3f}", f"{r['p95']:.2f}", f"{r['t05']:.4f}", f"{r['t3']:.4f}", f"{r['cells1']:.4f}", f"{r['cells3']:.4f}",
                           f"{r.get('key_over', float('nan')):.4f}"] + [f"{b:.2f}" for b in r["bands"]]) + "\n")
np.save(f"{D}/classes-{LABEL}.npy", cls)
print(f"wrote {D}/floor-{LABEL}.tsv")
