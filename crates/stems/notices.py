"""Writes NOTICES from the dependency tree: `python3 notices.py` in this folder, after Cargo.lock changes."""
import json, re, subprocess
from pathlib import Path

PERMISSION = """Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""
PROJECTS = [
    ("Demucs (https://github.com/facebookresearch/demucs)",
     "The htdemucs path ports its transforms, normalisation and segment handling, and the graph inside\n"
     "the engine is exported from its model code. Its trained weights are not part of this notice: they\n"
     "are not under the MIT licence and are not shipped; people download them from their maker.",
     "Copyright (c) Meta Platforms, Inc. and affiliates."),
    ("SCNet (https://github.com/starrytong/SCNet)",
     "The SCNet path ports its transforms and normalisation, and its trained model is distributed for\n"
     "this engine, converted to another file format. Its author confirmed that the licence covers the\n"
     "trained model, also in such a form (issue 35).",
     "Copyright (c) 2024 starrytong"),
    ("Spleeter (https://github.com/deezer/spleeter)",
     "The mask path ports its inference steps, and its 4-stem pre-trained model is distributed for this\n"
     "engine, converted to another file format.",
     "Copyright (c) 2019-present, Deezer SA."),
]

def section(title, body):
    return f"{title}\n{'=' * len(title)}\n\n{body.strip()}\n\n\n"

run = lambda *cmd: subprocess.run(cmd, check=True, capture_output=True, text=True).stdout
dirs = {f"{p['name']} v{p['version']}": Path(p["manifest_path"]).parent for p in json.loads(run("cargo", "metadata", "--format-version", "1", "--locked"))["packages"]}
# Crates linked into a binary on any platform; build scripts, proc macros and test crates are not.
linked = {}
for line in run("cargo", "tree", "--locked", "-e", "normal", "--target", "all", "--prefix", "none", "-f", "{p}|{l}").splitlines():
    crate, licence = line.replace(" (*)", "").split("|")
    if "(proc-macro)" not in crate and not crate.startswith("stems "):
        linked[crate.split(" (")[0]] = licence

out = "".join(section(title, f"{use}\n\nMIT License\n\n{holder}\n\n{PERMISSION}") for title, use, holder in PROJECTS)
choice = []
for crate, licence in sorted(linked.items()):
    options = re.split(r"\s*(?:OR|/)\s*", licence.strip("()"))
    if "Unlicense" in options:
        continue  # public domain, no notice to carry
    if len(options) > 1 and "MIT" in licence:
        choice.append(crate)
        continue
    files = sorted(f for f in dirs[crate].iterdir() if re.match(r"(?i)(licen[sc]e|copying|notice)", f.name))
    text = "\n\n".join(f.read_text(errors="replace").strip() for f in files)
    out += section(f"{crate} ({licence})", text or "The package holds no licence file; its manifest names the licence above.")
out += section("Rust crates offered under several licences, used here under the MIT licence",
               "The copyright notices are in each crate's source, at the version named.\n\n" + "\n".join(choice))
Path(__file__).with_name("NOTICES").write_text(out.rstrip() + "\n")
print(len(linked), "linked crates;", len(choice), "with a choice of licence")
