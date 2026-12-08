#!/bin/zsh
# Makes crates/stems/build/4stems.onnx again from Spleeter's published 4-stem checkpoint (MIT).
#
#   zsh crates/stems/tools/make-model.sh WORK_DIR [OUT.onnx]
#
# Everything it fetches or makes stays in WORK_DIR: the checkpoint archive (download/), a Python
# 3.11 of its own (python/), a virtual environment (venv/), every cache and temporary file
# (cache/, tmp/). Nothing is installed elsewhere. It fetches: the checkpoint archive and the
# release's checksum index from GitHub, a Python build and the pinned packages below (uv).
# OUT defaults to build/4stems.onnx in this crate; the probe files of the crate's reference test
# are written beside it. See this crate's README.md.
set -eu

WORK=${1:?usage: make-model.sh WORK_DIR [OUT.onnx]}
HERE=${0:A:h}
OUT=${2:-$HERE/../build/4stems.onnx}
OUT=${OUT:A}

RELEASE=https://github.com/deezer/spleeter/releases/download/v1.4.0
# The 4-stem archive's SHA-256, as the release's checksum.json gives it.
ARCHIVE_SHA256=3adb4a50ad4eb18c7c4d65fcf4cf2367a07d48408a5eb7d03cd20067429dfaa8
PYTHON=3.11
# uv 0.11 or newer on PATH (README.md says how to get it).
command -v uv >/dev/null || { echo "make-model.sh needs uv (0.11 or newer) on PATH: see crates/stems/README.md"; exit 1; }
PACKAGES=(tensorflow==2.15.1 tf2onnx==1.16.1 onnx==1.16.2 onnxruntime==1.19.2 numpy==1.26.4 protobuf==3.20.3)

mkdir -p "$WORK"/{download,cache,tmp,python,checkpoint}
WORK=${WORK:A}
export TMPDIR="$WORK/tmp/" TMPPREFIX="$WORK/tmp/zsh" XDG_CACHE_HOME="$WORK/cache" PIP_CACHE_DIR="$WORK/cache/pip" \
  UV_CACHE_DIR="$WORK/cache/uv" UV_PYTHON_INSTALL_DIR="$WORK/python" UV_PYTHON_PREFERENCE=only-managed \
  KERAS_HOME="$WORK/cache/keras" TF_CPP_MIN_LOG_LEVEL=2 PYTHONNOUSERSITE=1 UV_NO_CONFIG=1

# Nothing runs with the download folder (data) as its working folder: uv and Python read
# configuration and code from the folder they run in. Everything runs from tmp/, which is ours.
cd "$WORK/tmp"
D="$WORK/download"

# The checkpoint, checked against the release's own checksum index.
[ -f "$D/checksum.json" ] || curl -fsSL -o "$D/checksum.json" "$RELEASE/checksum.json"
grep -q "\"4stems\": \"$ARCHIVE_SHA256\"" "$D/checksum.json" || { echo "checksum.json does not give the expected SHA-256 for 4stems"; exit 1; }
[ -f "$D/4stems.tar.gz" ] || curl -fsSL -o "$D/4stems.tar.gz" "$RELEASE/4stems.tar.gz"
[ "$(shasum -a 256 "$D/4stems.tar.gz" | cut -d' ' -f1)" = "$ARCHIVE_SHA256" ] || { echo "4stems.tar.gz is not the published archive"; exit 1; }
# Only plain names inside the archive; it is unpacked into checkpoint/, never run.
tar -tzf "$D/4stems.tar.gz" | grep -qE '(^/|\.\./)' && { echo "4stems.tar.gz holds a path outside its folder"; exit 1; }
tar -xzf "$D/4stems.tar.gz" -C "$WORK/checkpoint"

# The converter's environment.
uv python install "$PYTHON"
[ -x "$WORK/venv/bin/python" ] || uv venv --python "$PYTHON" "$WORK/venv"
uv pip install --python "$WORK/venv/bin/python" $PACKAGES
uv pip freeze --python "$WORK/venv/bin/python" > "$WORK/versions.txt"

"$WORK/venv/bin/python" -I "$HERE/make_model.py" "$WORK/checkpoint" "$OUT" "${OUT:h}"
echo "size $(stat -f %z "$OUT" 2>/dev/null || stat -c %s "$OUT") bytes, SHA-256 $(shasum -a 256 "$OUT" | cut -d' ' -f1)"
