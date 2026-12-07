"""The test signals of f3_meter.py, importable (that script runs on import)."""
import struct

import numpy as np

import hostlib2 as hl


def write_f32(path, x, rate=hl.RATE):
    x = np.ascontiguousarray(x, dtype="<f4")
    data = x.tobytes()
    ch = x.shape[1]
    head = b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVE" + b"fmt " + struct.pack("<IHHIIHH", 16, 3, ch, rate, rate * ch * 4, ch * 4, 32)
    open(path, "wb").write(head + b"data" + struct.pack("<I", len(data)) + data)


def bursts(seconds=24.0, level_db=-30.0):
    """Noise bursts of 0.5 s at level_db every 1.5 s (stereo, 48 kHz): onsets with nothing to clip."""
    rng = np.random.default_rng(7)
    n = int(seconds * hl.RATE)
    x = np.zeros((n, 2))
    amp = 10 ** (level_db / 20) / 3.0
    for start in np.arange(0.25, seconds - 0.5, 1.5):
        a, b = int(start * hl.RATE), int((start + 0.5) * hl.RATE)
        x[a:b] = np.clip(rng.standard_normal((b - a, 2)) * amp, -10 ** (level_db / 20), 10 ** (level_db / 20))
    return x
