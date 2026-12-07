"""Helpers for host round 2 (build 3, 4b05db2): drive OpenLimiter in a REAPER this run launched.

Uses this folder's copy of the skill's REAPER driver (tools/rq) with the extra bridge commands (ext.lua):
transport, several tracks, a new source for an item, sends, master mute, render with bounds.
"""
import glob
import json
import os
import shutil
import struct
import subprocess
import sys
import time
import wave

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
QA = os.path.dirname(HERE)
RQ = os.path.join(HERE, "rq")
sys.path.insert(0, RQ)
import reaper_qa as rq  # noqa: E402  (this folder's copy)

PY = "/opt/homebrew/bin/python3.14"
REAPER = "/Applications/REAPER.app/Contents/MacOS/REAPER"
CFG = QA + "/host/cfg"
MODEL = "/Volumes/Developer/OpenGrid/OpenLimiter/crates/stems/build/4stems_fp16.onnx"
# From the head f78aa3e the plug-in takes its stems folder from OPENLIMITER_STEMS_DIR: export it before a run and the holding place is
# that folder (under this QA folder), the REAPER inherits it, and nothing lands in ~/Library/Caches. Before f78aa3e it is ignored.
CACHE = os.environ.get("OPENLIMITER_STEMS_DIR") or os.path.expanduser("~/Library/Caches/OpenLimiter/stems")
FORMATS = {"vst3": "VST3: OpenLimiter (OpenGrid)", "clap": "CLAP: OpenLimiter (OpenGrid)", "au": "AU: OpenLimiter (OpenGrid)"}
RATE = 48_000


# ----------------------------------------------------------------------------- audio

def read(path):
    """Any PCM or float WAV (also the extensible kind): (frames x channels float array, rate)."""
    raw = open(path, "rb").read()
    if raw[:4] != b"RIFF" or raw[8:12] != b"WAVE":
        raise ValueError("%s is no WAV" % path)
    pos, fmt, data = 12, None, None
    while pos + 8 <= len(raw):
        tag, size = raw[pos:pos + 4], struct.unpack("<I", raw[pos + 4:pos + 8])[0]
        body = raw[pos + 8:pos + 8 + size]
        if tag == b"fmt ":
            fmt = body
        elif tag == b"data":
            data = body if size <= len(raw) - pos - 8 else raw[pos + 8:]
            break
        pos += 8 + size + (size & 1)
    if fmt is None or data is None:
        raise ValueError("%s: no fmt or data chunk" % path)
    tag, ch, sr = struct.unpack("<HHI", fmt[:8])
    bits = struct.unpack("<H", fmt[14:16])[0]
    if tag == 0xFFFE and len(fmt) >= 26:
        tag = struct.unpack("<H", fmt[24:26])[0]
    if tag == 3:
        v = np.frombuffer(data[:len(data) // (bits // 8) * (bits // 8)], np.float32 if bits == 32 else np.float64).astype(float)
    elif bits == 24:
        b = np.frombuffer(data[:len(data) // 3 * 3], np.uint8).reshape(-1, 3)
        v = b[:, 0].astype(np.int32) | (b[:, 1].astype(np.int32) << 8) | (b[:, 2].astype(np.int32) << 16)
        v = np.where(v >= 1 << 23, v - (1 << 24), v) / float(1 << 23)
    elif bits == 16:
        v = np.frombuffer(data[:len(data) // 2 * 2], np.int16) / 32768.0
    elif bits == 32:
        v = np.frombuffer(data[:len(data) // 4 * 4], np.int32) / float(1 << 31)
    else:
        raise ValueError("%s: %d bit, format %d" % (path, bits, tag))
    return v[:len(v) // ch * ch].reshape(-1, ch), sr


def db(x):
    return float(20 * np.log10(x)) if x > 0 else -999.0


def rms(x):
    return db(float(np.sqrt(np.mean(np.square(x))))) if len(x) else -999.0


def peak(x):
    return db(float(np.max(np.abs(x)))) if len(x) else -999.0


def per_second(x, rate=RATE, seconds=None):
    """RMS in dBFS of each whole second of x (frames x channels), from the start."""
    n = int(len(x) // rate) if seconds is None else int(seconds)
    return [rms(x[i * rate:(i + 1) * rate]) for i in range(n)]


def align(a, b):
    """The two renders cut to the same length."""
    n = min(len(a), len(b))
    return a[:n], b[:n]


# ----------------------------------------------------------------------------- the holding place

def holding_place():
    """What the holding place holds: stem files, lists, other, in bytes and count."""
    out = {"stems": [], "lists": [], "other": []}
    for p in sorted(glob.glob(os.path.join(CACHE, "*"))):
        st = os.stat(p)
        kind = "stems" if p.endswith(".stems") else "lists" if p.endswith(".list") else "other"
        out[kind].append((os.path.basename(p), st.st_size, st.st_mtime))
    return out


def list_entries(path):
    """Number of pages a list names (the count word in its header), or None if it is no list."""
    try:
        b = open(path, "rb").read()
    except OSError:
        return None
    if b[:4] != b"OLSL" or len(b) < 80:
        return None
    return struct.unpack("<I", b[44:48])[0]


def holding_summary():
    h = holding_place()
    tot = sum(s for k in h.values() for _, s, _ in k)
    lists = [(n, s, list_entries(os.path.join(CACHE, n))) for n, s, _ in h["lists"]]
    return {"stem_files": len(h["stems"]), "stem_bytes": sum(s for _, s, _ in h["stems"]), "lists": lists, "other": len(h["other"]), "total_bytes": tot}


# ----------------------------------------------------------------------------- the host

class Host:
    """A hidden REAPER of this run (tools/rq driver)."""

    def __init__(self, name, env=None, timeout=600):
        """Starts REAPER with this folder's private resource folder (host/cfg: the user's caches and licence, the audio
        device set to the built-in speakers at 48 kHz) and tools/rq's bridge. The user's REAPER folder is not touched."""
        self.name = name
        self.dir = os.path.join(QA, "host", name)
        os.makedirs(self.dir, exist_ok=True)
        for t in ("hide_pid", "winlist"):  # prebuilt: swiftc would put its module cache on the startup disk
            if not os.path.exists(os.path.join(self.dir, t)):
                shutil.copy2(os.path.join(QA, "host", "bin", t), self.dir)
        for f in ("ready.txt", "resp.txt", "cmd.txt"):
            try:
                os.remove(os.path.join(self.dir, f))
            except OSError:
                pass
        e = dict(os.environ, PLUGIN_QA_DIR=self.dir)
        e.update(env or {})
        log = open(os.path.join(self.dir, "reaper.log"), "w")
        args = [REAPER, "-newinst", "-nosplash", "-new", "-cfgfile", CFG + "/reaper.ini", "-ApplePersistenceIgnoreState", "YES"]
        t0 = time.time()
        proc = subprocess.Popen(args, env=e, stdout=log, stderr=log, start_new_session=True)
        open(os.path.join(self.dir, "reaper.pid"), "w").write(str(proc.pid))
        hider = subprocess.Popen([rq.hide_tool(self.dir), str(proc.pid), "7200"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, start_new_session=True)
        open(os.path.join(self.dir, "hider.pid"), "w").write(str(hider.pid))
        end = time.time() + timeout
        while not os.path.exists(os.path.join(self.dir, "ready.txt")):
            if proc.poll() is not None:
                raise RuntimeError("REAPER exited during start, code %s" % proc.returncode)
            if time.time() > end:
                raise TimeoutError("bridge not ready after %d s (a scan or a dialog?)" % timeout)
            time.sleep(0.25)
        self.launch_seconds = time.time() - t0
        self.b = rq.Bridge(self.dir)
        self.pid, self.proc = proc.pid, proc
        self.count = 0

    @classmethod
    def attach(cls, name):
        """The REAPER of this name when it is still running (this run launched it), else None."""
        self = cls.__new__(cls)
        self.name, self.dir = name, os.path.join(QA, "host", name)
        try:
            self.pid = int(open(os.path.join(self.dir, "reaper.pid")).read().strip())
            os.kill(self.pid, 0)
        except (OSError, ValueError):
            return None
        self.b = rq.Bridge(self.dir)
        self.launch_seconds, self.count = 0.0, 0
        return self

    @classmethod
    def get(cls, name, env=None, timeout=600):
        return cls.attach(name) or cls(name, env=env, timeout=timeout)

    def call(self, cmd, timeout=300, **args):
        return self.b.call(cmd, timeout=timeout, **args)

    def lsof(self):
        out = subprocess.run(["lsof", "-p", str(self.pid)], capture_output=True, text=True).stdout
        return sorted({line.split()[-1] for line in out.splitlines() if "OpenLimiter" in line})

    def env_of(self):
        out = subprocess.run(["ps", "eww", "-p", str(self.pid)], capture_output=True, text=True).stdout
        return [w for w in out.split() if w.startswith("OPENLIMITER_STEM_MODEL=")]

    def new_track(self, path=None, fx=None, name=None, nchan=None, timeout=900):
        args = {}
        if path:
            args["path"] = path
        if fx:
            args["fx"] = fx
        if name:
            args["name"] = name
        if nchan:
            args["nchan"] = nchan
        return self.call("new_track", timeout=timeout, **args)

    def params(self):
        return self.call("params", timeout=900)["params"]

    def set_norm(self, index, value):
        return self.call("set_param", index=index, value=value)

    def render(self, name, seconds, start=0.0, subdir=None, timeout=1800):
        """Renders start..start+seconds of the master mix to <dir>/<name>.wav, returns (audio, seconds taken by the host)."""
        outdir = self.dir if not subdir else os.path.join(self.dir, subdir)
        os.makedirs(outdir, exist_ok=True)
        path = os.path.join(outdir, name + ".wav")
        if os.path.exists(path):
            os.remove(path)
        t0 = time.time()
        extra = {"format": os.environ["RENDER_FORMAT"]} if os.environ.get("RENDER_FORMAT") else {}
        r = self.call("render2", timeout=timeout, name=name, seconds=start + seconds, start=start, outdir=outdir, **extra)
        for _ in range(400):
            if os.path.exists(path) and os.path.getsize(path) > 44:
                break
            time.sleep(0.05)
        taken = time.time() - t0
        time.sleep(0.2)
        return read(path)[0], taken

    def play_realtime(self, seconds, pos=0.0, poll=0.25):
        """Plays from pos in real time for `seconds` of wall clock, returns the position at the end."""
        r = self.call("play", pos=pos)
        t0 = time.time()
        while time.time() - t0 < seconds:
            time.sleep(poll)
        s = self.call("stop")
        return s["pos"], time.time() - t0

    def quit(self, wait=45):
        """Quits this REAPER only (by its bridge, then by its pid if it does not go) and stops its window hider."""
        try:
            self.b.call("open2", path=QA + "/proj/empty.rpp", timeout=30)  # no "save changes?" box at the quit
            self.b.call("action", id=40026, timeout=15)  # the empty project loads as "modified": save it
            self.b.call("quit", timeout=2)  # REAPER is usually gone before it can answer
        except Exception:
            pass
        end = time.time() + wait
        while time.time() < end:
            proc = getattr(self, "proc", None)  # our own child: poll() reaps it, a zombie answers kill(0)
            if proc is not None and proc.poll() is not None:
                break
            try:
                os.kill(self.pid, 0)
            except OSError:
                break
            time.sleep(0.5)
        else:
            try:
                os.kill(self.pid, 15)
            except OSError:
                pass
        try:
            os.kill(int(open(os.path.join(self.dir, "hider.pid")).read().strip()), 15)
        except (OSError, ValueError):
            pass


def now():
    return time.strftime("%H:%M:%S")


def uptime():
    return subprocess.run(["uptime"], capture_output=True, text=True).stdout.strip()
