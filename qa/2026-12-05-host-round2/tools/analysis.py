"""Measurements on renders of host round 2: what a render with the stem module on differs from the module-off render by,
against what that difference should be if the stems are there from the first sample."""
import os

import numpy as np

import hostlib2 as hl

QA = hl.QA
SONGS = {"A": QA + "/host/songs/songA.wav", "D": QA + "/host/songs/songD.wav", "E": QA + "/host/songs/songE.wav"}
STEM_NAMES = ["vocals", "drums", "bass", "other"]


def song(name):
    return hl.read(SONGS[name])[0]


def stems_of(name):
    """The engine's own split of the song (offline, float): dict stem -> frames x 2."""
    return {s: hl.read("%s/host/engine/%s/%s.wav" % (QA, name, s))[0] for s in STEM_NAMES}


def expected_diff(name, stem="other", gain_db=-6.0):
    """What module-on minus module-off must be when stem `stem` is played `gain_db` and the rest as it is: (g - 1) x the stem."""
    g = 10 ** (gain_db / 20)
    return (g - 1.0) * stems_of(name)[stem]


def diff_report(on, off, name, stem="other", gain_db=-6.0, seconds=None):
    """Per second from the start: rms of (on - off), rms of what it should be, rms of the rest (on - off - expected), in dBFS.
    Also the same over the first 128, 512, 2048 and 8192 frames. Frames are compared as they are (the render is aligned by the host)."""
    exp = expected_diff(name, stem, gain_db)
    n = min(len(on), len(off), len(exp))
    d = on[:n] - off[:n]
    e = exp[:n]
    r = d - e
    secs = int(n // hl.RATE) if seconds is None else int(seconds)
    rows = []
    for i in range(secs):
        sl = slice(i * hl.RATE, (i + 1) * hl.RATE)
        rows.append((i, hl.rms(d[sl]), hl.rms(e[sl]), hl.rms(r[sl])))
    head = []
    for k in (128, 512, 2048, 8192, 48000):
        head.append((k, hl.rms(d[:k]), hl.rms(e[:k]), hl.rms(r[:k])))
    return {"rows": rows, "head": head, "frames": n}


def text_report(rep, title):
    out = [title, "  per second: difference (on - off) | what it should be | the rest (difference - expected), dBFS rms"]
    for i, dd, ee, rr in rep["rows"]:
        out.append("   %2d s  %7.1f | %7.1f | %7.1f" % (i, dd, ee, rr))
    out.append("  the first frames:")
    for k, dd, ee, rr in rep["head"]:
        out.append("   %5d frames  %7.1f | %7.1f | %7.1f" % (k, dd, ee, rr))
    return "\n".join(out)


def null(a, b):
    """Two renders against each other: (largest sample difference in dBFS, rms of the difference, frames compared, bit equal)."""
    n = min(len(a), len(b))
    d = a[:n] - b[:n]
    return hl.peak(d), hl.rms(d), n, bool(np.array_equal(a[:n], b[:n]))


def first_good(rep, limit=-80.0, step=64, on=None, off=None, name="A", stem="other", gain_db=-6.0):
    """The first frame (in steps of `step`) from which the rest stays under `limit` dBFS in every following window of `step`
    frames, or None. Looks only at the first 2 seconds."""
    exp = expected_diff(name, stem, gain_db)
    n = min(len(on), len(off), len(exp), 2 * hl.RATE)
    r = (on[:n] - off[:n]) - exp[:n]
    ok = [hl.rms(r[i:i + step]) < limit for i in range(0, n - step, step)]
    for i in range(len(ok)):
        if all(ok[i:]):
            return i * step
    return None


def bad_pages(on, off, name="A", stem="other", gain_db=-6.0, page=4096, limit=-90.0, skip_first=0):
    """The pages of `page` frames where (on - off - expected) is above `limit` dBFS rms: the stems are not (all) there.
    Returns [(page index, start seconds, rest dBFS, expected dBFS, difference dBFS)] and the total number of pages looked at."""
    exp = expected_diff(name, stem, gain_db)
    n = min(len(on), len(off), len(exp))
    d = on[:n] - off[:n]
    r = d - exp[:n]
    out = []
    pages = 0
    for i in range(0, n - page + 1, page):
        pages += 1
        if i < skip_first:
            continue
        rr = hl.rms(r[i:i + page])
        if rr > limit:
            out.append((i // page, i / hl.RATE, rr, hl.rms(exp[i:i + page]), hl.rms(d[i:i + page])))
    return out, pages


def zero_runs(d, min_len=1024):
    """Runs of frames where the difference to the module-off render is exactly zero in both channels, at least min_len long:
    [(start, end)]."""
    z = np.all(d == 0, axis=1)
    runs, i, n = [], 0, len(z)
    while i < n:
        if z[i]:
            j = i
            while j < n and z[j]:
                j += 1
            if j - i >= min_len:
                runs.append((i, j))
            i = j
        else:
            i += 1
    return runs


def unprocessed_runs(on, off, name="A", stem="other", gain_db=-6.0, min_len=32, after=2048):
    """Stretches after the first `after` frames where the render equals the module-off render exactly while the stems should
    change it: [(start, length)]. Any glitch of the stems shows up here, however short (min_len frames)."""
    exp = expected_diff(name, stem, gain_db)
    n = min(len(on), len(off), len(exp))
    d = on[:n] - off[:n]
    out = []
    for a, b in zero_runs(d[after:], min_len):
        a, b = a + after, b + after
        if hl.rms(exp[a:b]) > -90:
            out.append((a, b - a))
    return out


def start_frames(on, off, name="A", stem="other", gain_db=-6.0, step=16, limit=-80.0):
    """The first frame from which the rest (difference - expected) stays under `limit` dBFS in every window of `step` frames to 2 s."""
    exp = expected_diff(name, stem, gain_db)
    n = min(len(on), len(off), len(exp), 2 * hl.RATE)
    r = (on[:n] - off[:n]) - exp[:n]
    ok = [hl.rms(r[i:i + step]) < limit for i in range(0, n - step, step)]
    for i in range(len(ok)):
        if all(ok[i:]):
            return i * step
    return None
