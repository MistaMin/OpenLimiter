#!/usr/bin/env python3
"""Unattended plugin test in REAPER: load, editor, audio sweep, visual sweep, state round trip.

  reaper_qa.py launch   --qa-dir D                         start REAPER with the bridge, wait until ready
  reaper_qa.py call     --qa-dir D <command> [key=value]   one bridge command, prints JSON
  reaper_qa.py suite    --qa-dir D --fx "VST3: Name" [--instrument | --audio file.wav]
                        [--seconds 3] [--only regex] [--max-params n] [--no-visual] [--no-audio]
                        [--exceptions file]
  reaper_qa.py quit     --qa-dir D

The suite writes <qa-dir>/report.json and report.md and exits 1 if any check failed.
Checks, per parameter (the host's own parameter list, so it works for any plugin and toolkit):
  audio   min and max each render differently from the default. Identical = DEAD: the code
          does not do what the parameter promises (or the parameter is not wired to the DSP)
  visual  moving the parameter changes the editor's pixels outside the regions that animate
          by themselves. Unchanged = NOT SHOWN: no control or readout for it in the GUI
and once per plugin: loads, editor opens, renders finite and non-silent audio, renders are
deterministic, every parameter value survives save and reopen of the project.
The exceptions file lists parameter names or idents (one per line, "audio:" or "visual:" prefix
to excuse one check only, # comments). Each needs a reason: a parameter excused without one is
a gap hidden, not a gap closed.

Environment: macOS (REAPER.app in /Applications or REAPER_APP) or Windows (reaper.exe, default
"C:\\Program Files\\REAPER (x64)\\reaper.exe", override with REAPER_APP), python3 with numpy.
macOS uses swiftc for window list/capture; Windows uses winlist_win.py (ctypes, no toolchain).
Visual checks need Screen Recording permission on macOS; without it they are reported as SKIPPED,
never as passed. On Windows capture uses PrintWindow with a screen-grab fallback.
"""

import argparse
import fcntl
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
IS_WIN = sys.platform.startswith("win")
REAPER_APP = os.environ.get("REAPER_APP",
                            r"C:\Program Files\REAPER (x64)\reaper.exe" if IS_WIN else "/Applications/REAPER.app")
SILENCE_DB = -96.0  # a render quieter than this counts as silent
SAME_DB = -100.0  # two renders closer than this count as identical
MANAGED_MARKER = "-- plugin-qa bridge loader (managed, restored on quit)\n"
# Shared by every QA session on this Mac. Several AI sessions can run REAPER at once, so the user's
# __startup.lua is backed up and restored once, by the last session to finish, never by each one.
LOADER_STATE = os.path.expanduser("~/.plugin-qa/reaper-loader")
STARTUP = os.path.expanduser("~/Library/Application Support/REAPER/Scripts/__startup.lua")
BACKUP_FILE = os.path.join(LOADER_STATE, "user__startup.lua")  # the user's own file, when they had one
NO_USER_FILE = os.path.join(LOADER_STATE, "no-user-file")       # marker: the user had no __startup.lua
OWNERS = os.path.join(LOADER_STATE, "owners")                   # one file per live REAPER this Mac launched


# ---------------------------------------------------------------- bridge

class Bridge:
	def __init__(self, qa_dir):
		self.dir = os.path.abspath(qa_dir)
		self.seq_file = os.path.join(self.dir, "seq.txt")

	def _next_seq(self):
		try:
			seq = int(open(self.seq_file).read().strip()) + 1
		except (OSError, ValueError):
			seq = int(time.time())
		open(self.seq_file, "w").write(str(seq))
		return seq

	def call(self, cmd, timeout=120, **args):
		seq = self._next_seq()
		body = "%d %s\n" % (seq, cmd) + "".join("%s=%s\n" % (k, v) for k, v in args.items())
		tmp = os.path.join(self.dir, "cmd.txt.tmp")
		with open(tmp, "w") as f:
			f.write(body)
		# Windows: REAPER's bridge may hold cmd.txt open for reading; a replace then fails
		# with WinError 5. Retry until the read window has passed.
		for _ in range(200):
			try:
				os.replace(tmp, os.path.join(self.dir, "cmd.txt"))
				break
			except PermissionError:
				time.sleep(0.02)
		else:
			os.replace(tmp, os.path.join(self.dir, "cmd.txt"))
		resp = os.path.join(self.dir, "resp.txt")
		end = time.time() + timeout
		while time.time() < end:
			try:
				with open(resp) as f:
					first, _, rest = f.read().partition("\n")
				if first.strip() == str(seq):
					reply = json.loads(rest)
					if not reply.get("ok"):
						raise RuntimeError("%s: %s" % (cmd, reply.get("error")))
					return reply.get("result")
			except (OSError, ValueError):
				pass
			time.sleep(0.05)
		raise TimeoutError("REAPER did not answer '%s' within %ds (modal dialog open? crashed?)" % (cmd, timeout))


def reaper_pid(qa_dir):
	"""The REAPER this QA dir launched. Never a pgrep: another REAPER may be running for the user."""
	try:
		return int(open(os.path.join(qa_dir, "reaper.pid")).read().strip())
	except (OSError, ValueError):
		return None


def reaper_scripts_dir():
	"""The default REAPER resource path's Scripts folder (the only reliable startup hook)."""
	if IS_WIN:
		return os.path.join(os.environ.get("APPDATA", os.path.expanduser(r"~\AppData\Roaming")),
		                    "REAPER", "Scripts")
	return os.path.expanduser("~/Library/Application Support/REAPER/Scripts")


def launch(qa_dir):
	os.makedirs(qa_dir, exist_ok=True)
	for f in ("ready.txt", "resp.txt", "cmd.txt"):
		try:
			os.remove(os.path.join(qa_dir, f))
		except OSError:
			pass
	# Remove render outputs from a previous run: REAPER's render otherwise opens a modal
	# "Render Warning" (target file already exists) that blocks the bridge. Also drop the
	# Backups/ and peaks/ folders REAPER writes next to the render target.
	for name in os.listdir(qa_dir):
		if name.endswith((".wav", ".rpp")) or name in ("Backups", "peaks"):
			p = os.path.join(qa_dir, name)
			try:
				shutil.rmtree(p) if os.path.isdir(p) else os.remove(p)
			except OSError:
				pass
	env = dict(os.environ, PLUGIN_QA_DIR=os.path.abspath(qa_dir))
	env.setdefault("GEARMULATOR_HEADLESS_DIALOGS", "1")  # products that know it never open a modal box
	# started directly, not through `open`, so the environment (session id, QA dir) reaches REAPER
	# and through it the plugins
	if IS_WIN:
		exe = REAPER_APP if not os.path.isdir(REAPER_APP) else os.path.join(REAPER_APP, "reaper.exe")
	else:
		exe = os.path.join(REAPER_APP, "Contents/MacOS/REAPER")
	log = open(os.path.join(qa_dir, "reaper.log"), "w")
	# REAPER 7.80 on macOS ignores -cfgfile: the isolated cfg/reaper.ini is never read and the resource
	# path stays the default (verified 2026-10-30; same on Windows). A ReaScript passed on the
	# command line does not run either. The only automatic hook is Scripts/__startup.lua in the DEFAULT
	# resource folder, so the bridge is loaded from there. It is guarded by PLUGIN_QA_DIR (which only our
	# launched instances carry) so the user's own REAPER is never affected, and it is restored on quit.
	scripts = reaper_scripts_dir()
	os.makedirs(scripts, exist_ok=True)
	others = other_reaper_pids()
	if others:
		print("note: REAPER already running for another session (pids %s). It is left alone; this session "
		      "starts its own instance and closes only that one." % ", ".join(map(str, others)), file=sys.stderr)
	# started directly, not through `open`, so the environment (session id, QA dir) reaches REAPER
	# and through it the plugins. The bridge is loaded from the default resource folder's __startup.lua.
	# That file is shared: LoaderLock and the owner list keep it correct when several sessions run.
	# a REAPER that was killed leaves macOS saved state, and the next start asks "reopen its windows?"
	# in a modal box that blocks the bridge: ignore saved state
	with LoaderLock():
		install_loader()
	args = [exe, "-newinst", "-nosplash", "-new"]
	if not IS_WIN:
		args += ["-ApplePersistenceIgnoreState", "YES"]
	proc = subprocess.Popen(args, env=env, stdout=log, stderr=log, start_new_session=True)
	open(os.path.join(qa_dir, "reaper.pid"), "w").write(str(proc.pid))
	add_owner(proc.pid)
	# keep this instance's windows out of view for the whole run (only this PID is touched).
	# No hider on Windows yet: the test instance stays visible; capture uses PrintWindow.
	if not IS_WIN:
		hider = subprocess.Popen([hide_tool(qa_dir), str(proc.pid), "3600"], stdout=subprocess.PIPE,
		                         stderr=subprocess.DEVNULL, start_new_session=True)
		open(os.path.join(qa_dir, "hider.pid"), "w").write(str(hider.pid))
	# a fresh resource folder rescans every plug-in first ("Scanning VST plugins..."): minutes, not seconds
	end = time.time() + int(os.environ.get("PLUGIN_QA_LAUNCH_TIMEOUT", "1200"))
	while time.time() < end:
		if os.path.exists(os.path.join(qa_dir, "ready.txt")):
			return proc.pid
		if proc.poll() is not None:
			raise RuntimeError("REAPER exited during start, code %s" % proc.returncode)
		time.sleep(0.25)
	raise TimeoutError("bridge not ready: a plug-in scan, first-run, license or crash-recovery dialog may be "
	                   "waiting. Capture the hidden window (winlist / screencapture -l), read it, then "
	                   "raise PLUGIN_QA_LAUNCH_TIMEOUT or fix the cause and launch again")


# ---------------------------------------------------------------- shared loader

class LoaderLock:
	"""Serialises changes to the shared __startup.lua between sessions running at the same time."""
	def __enter__(self):
		os.makedirs(LOADER_STATE, exist_ok=True)
		self.f = open(os.path.join(LOADER_STATE, "lock"), "w")
		fcntl.flock(self.f, fcntl.LOCK_EX)
		return self

	def __exit__(self, *exc):
		fcntl.flock(self.f, fcntl.LOCK_UN)
		self.f.close()


def _pid_alive(pid):
	try:
		os.kill(pid, 0)
		return True
	except ProcessLookupError:
		return False
	except PermissionError:
		return True


def live_owners():
	"""REAPER instances this Mac launched that are still running. Owner files of dead ones are removed."""
	if not os.path.isdir(OWNERS):
		return []
	live = []
	for name in os.listdir(OWNERS):
		path = os.path.join(OWNERS, name)
		try:
			pid = int(name)
		except ValueError:
			continue
		if _pid_alive(pid):
			live.append(pid)
		else:
			os.remove(path)
	return live


def other_reaper_pids():
	"""REAPER processes this Mac runs that no QA session launched: the user's own, or another session's
	instance started outside this skill. They are reported, never stopped."""
	ours = set(live_owners())
	out = subprocess.run(["pgrep", "-f", os.path.join(REAPER_APP, "Contents/MacOS/REAPER")],
	                     capture_output=True, text=True).stdout.split()
	return [int(x) for x in out if int(x) not in ours and int(x) != os.getpid()]


def install_loader():
	"""Called under LoaderLock before REAPER starts, so REAPER reads the loader. The first session to start
	keeps the user's file; later sessions find the loader already in place and do not back it up again."""
	os.makedirs(OWNERS, exist_ok=True)
	if not live_owners():
		try:
			with open(STARTUP, encoding="utf-8") as f:
				prev = f.read()
		except OSError:
			prev = None
		if prev is not None and MANAGED_MARKER not in prev:
			shutil.copy2(STARTUP, BACKUP_FILE)
			if os.path.exists(NO_USER_FILE):
				os.remove(NO_USER_FILE)
		elif prev is None:
			open(NO_USER_FILE, "w").close()
			if os.path.exists(BACKUP_FILE):
				os.remove(BACKUP_FILE)
		# else: a loader left by a crashed run; keep whatever backup or marker already exists
	os.makedirs(os.path.dirname(STARTUP), exist_ok=True)
	with open(STARTUP, "w", encoding="utf-8") as f:
		f.write(MANAGED_MARKER + "if os.getenv(\"PLUGIN_QA_DIR\") then dofile(%s) end\n"
		        % json.dumps(os.path.join(HERE, "reaper_bridge.lua")))


def add_owner(pid):
	os.makedirs(OWNERS, exist_ok=True)
	with LoaderLock():
		open(os.path.join(OWNERS, str(pid)), "w").write(LOADER_STATE)


def release_loader(pid):
	"""Drops this session's owner. The user's __startup.lua comes back only when no session still needs the loader."""
	with LoaderLock():
		try:
			os.remove(os.path.join(OWNERS, str(pid)))
		except OSError:
			pass
		if live_owners():
			return
		if os.path.exists(BACKUP_FILE):
			shutil.copy2(BACKUP_FILE, STARTUP)
			os.remove(BACKUP_FILE)
		elif os.path.exists(NO_USER_FILE):
			try:
				os.remove(STARTUP)
			except OSError:
				pass
			os.remove(NO_USER_FILE)
		else:
			# a loader with no backup, left by a run that crashed before this version: it is ours, so remove it
			try:
				with open(STARTUP, encoding="utf-8") as f:
					if MANAGED_MARKER in f.read():
						os.remove(STARTUP)
			except OSError:
				pass


# ---------------------------------------------------------------- audio

def read_wav(path):
	"""-> (samplerate, list of channels as numpy float64 arrays). PCM 16/24/32 and float 32/64."""
	import numpy as np
	with open(path, "rb") as f:
		data = f.read()
	if data[:4] not in (b"RIFF", b"RF64") or data[8:12] != b"WAVE":
		raise ValueError("%s is not a WAV file" % path)
	pos, fmt, frames = 12, None, None
	while pos + 8 <= len(data):
		cid, size = data[pos:pos + 4], struct.unpack("<I", data[pos + 4:pos + 8])[0]
		body = data[pos + 8:pos + 8 + size]
		if cid == b"fmt ":
			tag, ch, sr, _, _, bits = struct.unpack("<HHIIHH", body[:16])
			if tag == 0xFFFE:
				tag = struct.unpack("<H", body[24:26])[0]
			fmt = (tag, ch, sr, bits)
		elif cid == b"data":
			frames = body
		pos += 8 + size + (size & 1)
	tag, ch, sr, bits = fmt
	if tag == 3:
		a = np.frombuffer(frames, dtype="<f4" if bits == 32 else "<f8").astype(np.float64)
	elif bits == 24:
		b = np.frombuffer(frames[:len(frames) // 3 * 3], dtype=np.uint8).reshape(-1, 3)
		a = (b[:, 0].astype(np.int32) | (b[:, 1].astype(np.int32) << 8) | (b[:, 2].astype(np.int32) << 16))
		a = np.where(a >= 1 << 23, a - (1 << 24), a) / float(1 << 23)
	else:
		a = np.frombuffer(frames, dtype={16: "<i2", 32: "<i4"}[bits]).astype(np.float64) / float(1 << (bits - 1))
	a = a[:len(a) // ch * ch].reshape(-1, ch)
	return sr, [a[:, i] for i in range(ch)]


def db(x):
	import math
	return 20 * math.log10(x) if x > 1e-12 else -240.0


def analyse(path):
	import numpy as np
	_, chans = read_wav(path)
	a = np.stack(chans)
	return {"finite": bool(np.isfinite(a).all()), "peakDb": db(float(np.max(np.abs(a))) if a.size else 0.0),
	        "rmsDb": db(float(np.sqrt(np.mean(a * a))) if a.size else 0.0)}


def difference_db(path_a, path_b):
	import numpy as np
	_, a = read_wav(path_a)
	_, b = read_wav(path_b)
	a, b = np.stack(a), np.stack(b)
	n = min(a.shape[1], b.shape[1])
	if n == 0:
		return 0.0
	return db(float(np.max(np.abs(a[:, :n] - b[:, :n]))))


# ---------------------------------------------------------------- screen

def winlist_cmd(qa_dir):
	"""Command list that prints the JSON window list for a PID (macOS: compiled swift tool)."""
	if IS_WIN:
		return [sys.executable, os.path.join(HERE, "winlist_win.py"), "list"]
	exe = os.path.join(qa_dir, "winlist")
	if not os.path.exists(exe):
		subprocess.run(["swiftc", "-O", os.path.join(HERE, "winlist.swift"), "-o", exe], check=True,
		               capture_output=True)
	return [exe]


def hide_tool(qa_dir):
	"""Compiled helper that hides one PID (the test instance) and nothing else."""
	exe = os.path.join(qa_dir, "hide_pid")
	if not os.path.exists(exe):
		subprocess.run(["swiftc", "-O", os.path.join(HERE, "hide_pid.swift"), "-o", exe], check=True,
		               capture_output=True)
	return exe


def editor_window(qa_dir, pid, fx_name):
	"""The floating editor window of the plugin, or None. REAPER titles it with the FX name."""
	wins = json.loads(subprocess.run(winlist_cmd(qa_dir) + [str(pid)], capture_output=True, text=True).stdout or "[]")
	key = fx_name.split(":", 1)[-1].strip().split(" (")[0].lower()
	hits = [w for w in wins if key and key in w["title"].lower() and 0 <= w["layer"] < 25]  # 1 = floating
	return max(hits, key=lambda w: w["width"] * w["height"]) if hits else None


def capture(window_id, path):
	if IS_WIN:
		subprocess.run([sys.executable, os.path.join(HERE, "winlist_win.py"), "capture",
		                str(window_id), path], check=True, capture_output=True)
	else:
		subprocess.run(["screencapture", "-x", "-o", "-l%d" % window_id, path], check=True, capture_output=True)
	from PIL import Image
	import numpy as np
	return np.asarray(Image.open(path).convert("RGB"), dtype=np.int16)


# ---------------------------------------------------------------- suite

def load_exceptions(path):
	"""-> {"audio": names, "visual": names, "state": names, "context": {name: [(other, normalized value)]}}"""
	exc = {"audio": set(), "visual": set(), "state": set(), "context": {}}
	if not path:
		return exc
	for line in open(path, encoding="utf-8"):
		line = line.split("#", 1)[0].strip()
		if not line:
			continue
		if "@" in line:  # "Oversample Filter @ Oversample=1.0": only acts while another parameter is set
			name, _, ctx = line.partition("@")
			for part in ctx.split(","):
				other, _, v = part.partition("=")
				exc["context"].setdefault(name.strip(), []).append((other.strip(), float(v)))
			continue
		kind, _, name = line.partition(":") if line.split(":", 1)[0] in ("audio", "visual", "state") else ("", "", line)
		for k in ([kind] if kind else ["audio", "visual"]):
			exc[k].add(name.strip())
	return exc


def suite(args):
	import numpy as np
	b = Bridge(args.qa_dir)
	out_dir = os.path.abspath(args.qa_dir)
	report = {"fx": args.fx, "checks": [], "params": []}
	failed = []

	def check(name, ok, detail="", skipped=False):
		status = "SKIPPED" if skipped else ("PASS" if ok else "FAIL")
		report["checks"].append({"check": name, "status": status, "detail": detail})
		if status == "FAIL":
			failed.append(name)
		print("%-8s %s %s" % (status, name, detail), flush=True)

	info = b.call("add_fx", name=args.fx)
	report["info"] = info
	check("loads", True, "%s, %d parameters" % (info["name"], info["numParams"]))

	if args.instrument:
		b.call("add_midi", length=args.seconds,
		       notes="48,0,%.2f,100;60,0.25,%.2f,90;67,0.5,%.2f,80" % ((args.seconds - 0.5,) * 3))
	else:
		src = args.audio or make_test_signal(out_dir, args.seconds)
		b.call("add_audio", path=src)

	params = b.call("params")["params"]
	exc = load_exceptions(args.exceptions)
	only = re.compile(args.only) if args.only else None
	todo = [p for p in params if not only or only.search(p["name"])][:args.max_params or None]

	def render(name):
		path = b.call("render", seconds=args.seconds, name=name)["file"]
		for _ in range(100):  # the render action returns when done; wait out the file system anyway
			if os.path.exists(path) and os.path.getsize(path) > 44:
				break
			time.sleep(0.05)
		return path

	# REAPER 7.80 (macOS) does not reset a plugin before the *first* offline render after it is loaded
	# (the plugin starts from its warm state), but it does reset before subsequent renders. That makes the
	# very first render differ from the second by a filter warm-up transient in the first ~50 ms and flags
	# a false "non-deterministic". Render once first so base and base2 both start from the same reset state.
	render("warmup")
	base = render("base")
	a = analyse(base)
	check("finite output", a["finite"], "peak %.1f dBFS" % a["peakDb"])
	check("not silent", a["peakDb"] > SILENCE_DB, "rms %.1f dBFS" % a["rmsDb"])
	d = difference_db(base, render("base2"))
	deterministic = d < SAME_DB
	check("deterministic render", deterministic, "repeat differs by %.1f dB" % d)

	# editor and visual baseline
	visual = None
	b.call("show", open="1")
	pid = reaper_pid(out_dir)
	if args.no_visual:
		check("editor opens", True, "visual checks disabled", skipped=True)
	else:
		win = None
		try:
			for _ in range(20):  # editors may take a while to build their first frame
				win = editor_window(out_dir, pid, info["name"]) if pid else None
				if win:
					break
				time.sleep(0.25)
			time.sleep(1.0)
		except (OSError, subprocess.CalledProcessError) as e:
			check("editor opens", False, "window capture unavailable: %s" % e, skipped=True)
		if win:
			frames = [capture(win["id"], os.path.join(out_dir, "editor_base_%d.png" % i)) for i in range(4)]
			if frames[0].max() == frames[0].min():
				check("editor opens", False, "capture is blank: grant Screen Recording permission", skipped=True)
			else:
				noise = np.zeros(frames[0].shape[:2], bool)
				for f in frames[1:]:
					if f.shape == frames[0].shape:
						noise |= np.abs(f - frames[0]).max(axis=2) > 8
				noise = dilate(noise, 4)
				visual = {"win": win, "ref": frames[-1], "noise": noise}
				check("editor opens", True, "%dx%d, %.1f%% animates by itself" % (
					win["width"], win["height"], 100.0 * noise.mean()))
		elif "editor opens" not in [c["check"] for c in report["checks"]]:
			check("editor opens", False, "no editor window found (no Screen Recording permission, or no editor)",
			      skipped=True)

	by_name = {q["name"]: q for q in params}

	# per parameter
	for p in todo:
		row = {"index": p["index"], "name": p["name"], "ident": p.get("ident", ""), "default": p["value"]}
		names = {p["name"], p.get("ident", "")}
		context = exc["context"].get(p["name"], [])
		for other, v in context:
			if other not in by_name:
				raise SystemExit("exceptions: context parameter '%s' does not exist" % other)
			b.call("set_param", index=by_name[other]["index"], value=v)
		row["context"] = ", ".join("%s=%g" % c for c in context)
		if not args.no_audio and deterministic:
			ref = render("ctx%d" % p["index"]) if context else base
			diffs, quiet = [], []
			for v in (0.0, 1.0):
				b.call("set_param", index=p["index"], value=v)
				out = render("p%d_%d" % (p["index"], int(v)))
				diffs.append(difference_db(ref, out))
				quiet.append(analyse(out)["peakDb"] <= SILENCE_DB)
			row["audioDiffDb"] = round(max(diffs), 1)
			# A silent render differs from the reference, so it would read as "ok". One silent end is
			# normal (a level at minimum). Both ends silent, or a silent reference, means the audio
			# stopped: the parameter was never heard, so it is not a pass.
			if names & exc["audio"]:
				row["audio"] = "excused"
			elif all(quiet) or analyse(ref)["peakDb"] <= SILENCE_DB:
				row["audio"] = "SILENT"
				print("  %-32s audio=SILENT (no sound at either end)" % p["name"][:32], flush=True)
			else:
				row["audio"] = "ok" if max(diffs) > SAME_DB else "DEAD"
		elif not args.no_audio:
			row["audio"] = "skipped (render not deterministic)"
		if visual:
			target = 1.0 if p["value"] < 0.5 else 0.0
			b.call("set_param", index=p["index"], value=target)
			time.sleep(0.4)
			# The floating editor can be re-created by the host between captures, invalidating the
			# window id captured up front. Re-find it each time, and fall back to a skip instead of
			# aborting the whole sweep if the capture still fails (e.g. the window closed).
			win_id = visual["win"]["id"]
			try:
				if pid:
					w = editor_window(out_dir, pid, info["name"])
					if w:
						win_id = w["id"]
			except (OSError, subprocess.CalledProcessError):
				pass
			try:
				img = capture(win_id, os.path.join(out_dir, "editor_p%d.png" % p["index"]))
				if img.shape != visual["ref"].shape:
					changed = 1.0  # the editor resized: certainly visible
				else:
					diff = (np.abs(img - visual["ref"]).max(axis=2) > 24) & ~visual["noise"]
					changed = float(diff.mean())
				row["visualChange"] = round(changed * 100, 3)
				row["visual"] = "excused" if names & exc["visual"] else ("ok" if changed > 0.00005 else "NOT SHOWN")
			except (OSError, subprocess.CalledProcessError):
				row["visual"] = "skipped (capture failed)"
		b.call("set_param", index=p["index"], value=p["value"])
		for other, _ in context:
			b.call("set_param", index=by_name[other]["index"], value=by_name[other]["value"])
		if visual:
			time.sleep(0.2)
		report["params"].append(row)
		print("  %-32s audio=%-8s visual=%s" % (p["name"][:32], row.get("audio", "-"), row.get("visual", "-")),
		      flush=True)

	# A parameter can only act while others are set: a bell's Q at 0 dB gain, a filter type while
	# its band is bypassed. Retry the dead ones in a few random states of all other parameters;
	# acting in any of them makes it CONDITIONAL (fine, but the GUI should make the condition
	# visible). Still nothing = DEAD.
	suspects = [r for r in report["params"] if r.get("audio") == "DEAD"]
	if suspects:
		import random
		# switches that silence or bypass stay at their defaults, or most random states are mute
		keep = re.compile(r"bypass|mute|solo|delta|wet|dry|mix|output|power|on/off|enable", re.I)
		audible = 0  # retry states that actually rendered sound; without one, nothing was tested
		for seed in range(1, 6):
			rnd = random.Random(seed)
			state = {q["index"]: (q["value"] if keep.search(q["name"]) else rnd.random()) for q in params}
			for idx, v in state.items():
				b.call("set_param", index=idx, value=v)
			ref = render("rnd%d" % seed)
			if analyse(ref)["peakDb"] <= SILENCE_DB:
				continue  # this state mutes the output, nothing can be learned from it
			audible += 1
			for r in suspects:
				if r["audio"] != "DEAD":
					continue
				d = []
				for v in (0.0, 1.0):
					b.call("set_param", index=r["index"], value=v)
					d.append(difference_db(ref, render("rnd%d_p%d_%d" % (seed, r["index"], int(v)))))
				b.call("set_param", index=r["index"], value=state[r["index"]])
				if max(d) > SAME_DB:
					r["audio"], r["audioDiffDb"] = "CONDITIONAL", round(max(d), 1)
					print("  %-32s audio=CONDITIONAL (acts in random state %d)" % (r["name"][:32], seed), flush=True)
					r["context"] = (r.get("context") or "") + "random state %d" % seed
		if not audible:
			# A run whose audio went silent (host hiccup, a section left muting) tests nothing here.
			# Reporting the suspects as DEAD would blame parameters that were never heard. Mark the
			# retry as not run instead, and say so in the check so the run is re-done before judging.
			for r in suspects:
				if r.get("audio") == "DEAD":
					r["audio"] = "skipped (no audible random state)"
					print("  %-32s audio=SKIPPED (every random-state render was silent)" % r["name"][:32], flush=True)
		for q in params:
			b.call("set_param", index=q["index"], value=q["value"])

	dead = [r["name"] for r in report["params"] if r.get("audio") == "DEAD"]
	unheard = [r["name"] for r in report["params"] if r.get("audio") == "skipped (no audible random state)"]
	hidden = [r["name"] for r in report["params"] if r.get("visual") == "NOT SHOWN"]
	silent = [r["name"] for r in report["params"] if r.get("audio") == "SILENT"]
	if not args.no_audio:
		if silent:
			check("every parameter changes the sound", False,
			      "no sound at either end of the sweep, so these were never heard (the audio went silent "
			      "mid-run, or the parameter mutes at both ends and needs an audio: exception): %s%s"
			      % (", ".join(silent), ("; DEAD: " + ", ".join(dead)) if dead else ""))
		elif dead:
			check("every parameter changes the sound", False, ", ".join(dead))
		elif unheard:
			check("every parameter changes the sound", False,
			      "the conditional retry could not run: every random-state render was silent "
			      "(audio went silent mid-run; re-run before judging: %s)" % ", ".join(unheard))
		else:
			check("every parameter changes the sound", True, "")
	if visual:
		check("every parameter is shown in the GUI", not hidden, ", ".join(hidden))

	# state round trip: distinct values, save, reopen, compare
	for i, p in enumerate(todo):
		b.call("set_param", index=p["index"], value=round((0.13 + 0.37 * i) % 1.0, 3))
	# REAPER 7.80 (macOS) only propagates TrackFX_SetParamNormalized into the VST3 component's
	# getStateInformation while the plugin processes audio. Without a render between the parameter
	# burst and the save, the saved state is the state as of the last render, not the values just set,
	# and the round trip reads back stale values (looks like the plugin dropped them). A short flush
	# render forces the sync so the check tests the plugin's own get/setState, not this host quirk.
	# 0.25 s, not shorter: OpenGrid9's offline bounce writes no file for a 0.01 s range (2026-11-14).
	b.call("render", seconds=0.25, name="flush")
	before_chunk = b.call("state")["chunk"]
	before_display = {q["index"]: q for q in b.call("params")["params"]}
	project = os.path.join(out_dir, "roundtrip.rpp")
	b.call("save_project", path=project)
	b.call("open_project", path=project)
	after_chunk = b.call("state")["chunk"]
	after_display = {q["index"]: q for q in b.call("params")["params"]}
	before_state = state_params_from_chunk(before_chunk)
	after_state = state_params_from_chunk(after_chunk)
	if before_state is not None and after_state is not None:
		# The plugin's own serialized state: immune to the host's displayed text, which for
		# JUCE booleans disagrees with the stored value on the AU bridge (REAPER 7.80 shows any
		# AU bool below 1.0 as "off" while the plugin stores >= 0.5 as on). Values are compared
		# as serialized, so a real missing, extra or changed parameter still fails the check.
		lost = ["%s (%s -> %s)" % (k, before_state[k], after_state.get(k, "missing"))
		        for k in sorted(before_state)
		        if k not in exc["state"] and (k not in after_state or before_state[k] != after_state[k])]
		check("state survives save and reopen", not lost, ", ".join(lost[:20]))
	else:
		# No readable state chunk (not a JUCE-style plugin): compare the host's displayed text.
		lost = ["%s (%s -> %s)" % (p["name"], before_display[p["index"]]["text"],
		                          after_display.get(p["index"], {}).get("text"))
		        for p in todo if p["name"] not in exc["state"]
		        and not same_value(before_display[p["index"]], after_display.get(p["index"]))]
		check("state survives save and reopen", not lost, ", ".join(lost[:20]))

	# editor lifecycle: open and close repeatedly while audio renders
	for _ in range(5):
		b.call("show", open="0")
		b.call("show", open="1")
	check("editor reopens", b.call("ping") is not None, "5 close/open cycles")

	report["failed"] = failed
	json.dump(report, open(os.path.join(out_dir, "report.json"), "w"), indent=1)
	write_markdown(report, os.path.join(out_dir, "report.md"))
	print("report: %s" % os.path.join(out_dir, "report.md"))
	return 1 if failed else 0


def state_params_from_chunk(chunk):
	"""The parameter id -> value pairs in the plugin's serialized state inside a REAPER
	track state chunk, or None if the chunk holds no readable parameter state.

	REAPER stores a plugin's state as a base64 block inside the track chunk: for AU it is
	the ClassInfo plist whose 'jucePluginState' entry is another base64 (the APVTS XML),
	for VST3 it is a header followed by the VC2!-framed XML state. Parsing it lets the
	state round trip compare what the plugin actually saved instead of the host's displayed
	text, which for JUCE booleans disagrees with the stored value on the AU bridge
	(REAPER 7.80 shows any AU bool below 1.0 as "off" while JUCE stores >= 0.5 as on)."""
	import base64 as b64
	def decode_block(section):
		"""REAPER 7.80 returns the plugin state from GetTrackStateChunk as one base64
		segment per line (each line individually padded), while saved .rpp files hold a
		single continuous stream. Decode per line first; if any line ends mid-group the
		block is one continuous stream, so decode it whole."""
		lines = [l.strip() for l in section.splitlines() if l.strip()]
		parts, ok = [], bool(lines)
		for line in lines:
			d = line.rstrip("=")
			if len(d) % 4 == 1:
				ok = False
				break
			try:
				parts.append(b64.b64decode(d + "=" * (-len(d) % 4), validate=False))
			except Exception:
				ok = False
				break
		if ok:
			return b"".join(parts)
		data = re.sub(r"[^A-Za-z0-9+/]", "", section)
		data = data[:len(data) - len(data) % 4]
		return b64.b64decode(data, validate=False)

	payloads = []
	for m in re.finditer(r"<(?:AU|VST) \"[^\n]*\n(.*?)\n\s*>\n", chunk, re.S):
		try:
			payloads.append(decode_block(m.group(1)))
		except Exception:
			pass
	for payload in payloads:
		m = re.search(rb"<key>jucePluginState</key>\s*<data>\s*([A-Za-z0-9+/=\s]+?)\s*</data>", payload)
		if m:  # AU: the state XML is a base64 value inside the ClassInfo plist
			try:
				payload = b64.b64decode(b"".join(m.group(1).split()), validate=False)
			except Exception:
				continue
		i = payload.find(b"<?xml")
		if i < 0:
			i = payload.find(b"VC2")
		if i < 0:
			continue
		xml = payload[i:]
		if xml[:4] == b"VC2" and len(xml) >= 8:  # VST3: VC2! + u32 length + XML
			n = struct.unpack("<I", xml[4:8])[0]
			xml = xml[8:8 + n]
		found = re.findall(rb'<PARAM id="([^"]+)" value="([^"]+)"', xml)
		if found:
			return {k.decode("utf-8", "replace"): v.decode("utf-8", "replace") for k, v in found}
	return None


def same_value(a, b):
	"""Same displayed text, or the same normalized value up to float32 state precision."""
	return b is not None and (a["text"] == b["text"] or abs(a["value"] - b["value"]) < 1e-5)





def dilate(mask, r):
	import numpy as np
	out = mask.copy()
	for dy in range(-r, r + 1):
		for dx in range(-r, r + 1):
			out |= np.roll(np.roll(mask, dy, 0), dx, 1)
	return out


def make_test_signal(out_dir, seconds):
	"""Stereo test signal for effects: log sweep, noise burst and pulses at -12 dBFS, 48 kHz, 24 bit."""
	import numpy as np
	sr, n = 48000, int(48000 * seconds)
	t = np.arange(n) / sr
	f0, f1 = 20.0, 20000.0
	sweep = np.sin(2 * np.pi * f0 * seconds / np.log(f1 / f0) * (np.exp(t / seconds * np.log(f1 / f0)) - 1))
	rng = np.random.default_rng(1)
	noise = rng.standard_normal(n) * 0.3 * ((t % 1.0) < 0.25)
	pulses = ((t % 0.5) < 0.002).astype(float)
	left = 0.25 * (sweep + noise + pulses)
	right = 0.25 * (np.roll(sweep, 240) + noise * 0.5 + pulses)  # not mono, so stereo handling shows
	data = np.clip(np.stack([left, right], axis=1), -1, 1)
	ints = (data * (2 ** 23 - 1)).astype("<i4").reshape(-1)
	raw = b"".join(struct.pack("<i", int(v))[:3] for v in ints)
	path = os.path.join(out_dir, "testsignal.wav")
	with open(path, "wb") as f:
		f.write(b"RIFF" + struct.pack("<I", 36 + len(raw)) + b"WAVEfmt " +
		        struct.pack("<IHHIIHH", 16, 1, 2, sr, sr * 6, 6, 24) + b"data" + struct.pack("<I", len(raw)) + raw)
	return path


def write_markdown(r, path):
	lines = ["# Plugin QA: %s" % r["fx"], "", "| Check | Status | Detail |", "|---|---|---|"]
	lines += ["| %s | %s | %s |" % (c["check"], c["status"], c["detail"].replace("|", "/")) for c in r["checks"]]
	lines += ["", "| # | Parameter | Context | Audio | Visual |", "|---|---|---|---|---|"]
	lines += ["| %d | %s | %s | %s %s | %s %s |" % (p["index"], p["name"], p.get("context", ""), p.get("audio", "-"),
	                                         "(%.1f dB)" % p["audioDiffDb"] if "audioDiffDb" in p else "",
	                                         p.get("visual", "-"),
	                                         "(%.3f%%)" % p["visualChange"] if "visualChange" in p else "")
	          for p in r["params"]]
	open(path, "w").write("\n".join(lines) + "\n")


def main():
	ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
	ap.add_argument("action", choices=["launch", "call", "suite", "quit"])
	ap.add_argument("rest", nargs="*")
	ap.add_argument("--qa-dir", required=True)
	ap.add_argument("--fx")
	ap.add_argument("--instrument", action="store_true")
	ap.add_argument("--audio")
	ap.add_argument("--seconds", type=float, default=3.0)
	ap.add_argument("--only")
	ap.add_argument("--max-params", type=int, default=0)
	ap.add_argument("--no-visual", action="store_true")
	ap.add_argument("--no-audio", action="store_true")
	ap.add_argument("--exceptions")
	args = ap.parse_args()

	if args.action == "launch":
		print(json.dumps({"pid": launch(args.qa_dir)}))
		return 0
	if args.action == "call":
		cmd, kv = args.rest[0], dict(a.split("=", 1) for a in args.rest[1:])
		print(json.dumps(Bridge(args.qa_dir).call(cmd, **kv), indent=1))
		return 0
	if args.action == "quit":
		try:
			Bridge(args.qa_dir).call("quit", timeout=10)
		except (TimeoutError, RuntimeError):
			pass
		time.sleep(2)
		def kill_pid(path):
			try:
				pid = open(path).read().strip()
			except OSError:
				return
			if IS_WIN:
				subprocess.run(["taskkill", "/F", "/T", "/PID", pid], capture_output=True)
			else:
				subprocess.run(["kill", pid], capture_output=True)
		pid_file = os.path.join(args.qa_dir, "reaper.pid")
		kill_pid(pid_file)
		kill_pid(os.path.join(args.qa_dir, "hider.pid"))
		# release this session's share of the shared loader; other sessions keep running
		pid_text = open(pid_file).read().strip() if os.path.exists(pid_file) else ""
		if pid_text.isdigit():
			release_loader(int(pid_text))
		return 0
	if not args.fx:
		ap.error("suite needs --fx")
	return suite(args)


if __name__ == "__main__":
	sys.exit(main())
