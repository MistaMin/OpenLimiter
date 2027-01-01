#!/bin/zsh
# Makes the graphs of SCNet and Demucs again from their published PyTorch checkpoints.
#
#   zsh crates/stems/tools/make-torch-model.sh WORK_DIR scnet|scnet-large|demucs [SONG.wav]
#
# scnet writes build/scnet/scnet.onnx in this crate: the model OpenLimiter offers, with its weights.
# scnet-large writes build/scnet-large/scnet-large.onnx, to measure the bigger network.
# demucs writes models/htdemucs.onnx, the graph without weights that is part of this crate, and puts
# the publisher's weights beside the tests, into build/demucs/. They are for scientific purposes
# only and are never passed on.
# With a song (44.1 kHz, stereo) the published code separates it too, for the crate's tests.
#
# Everything it fetches or makes stays in WORK_DIR: the checkpoints (download/), the two projects'
# source at one commit each (source/), a Python 3.11 of its own (python/), a virtual environment
# (venv/), every cache and temporary file (cache/, tmp/). Nothing is installed elsewhere.
set -eu

WORK=${1:?usage: make-torch-model.sh WORK_DIR scnet|scnet-large|demucs [SONG.wav]}
MODEL=${2:?scnet, scnet-large or demucs}
SONG=${3:+${3:A}}
HERE=${0:A:h}
BUILD=${HERE:h}/build

PYTHON=3.11
PACKAGES=(torch==2.8.0 torchaudio==2.8.0 numpy==1.26.4 onnx==1.18.0 protobuf==7.37.1 einops==0.8.1 julius==0.2.7
  openunmix==1.3.0 pyyaml==6.0.2 soundfile==0.13.1 tqdm==4.67.1)
command -v uv >/dev/null || { echo "make-torch-model.sh needs uv (0.11 or newer) on PATH: see crates/stems/README.md"; exit 1; }

mkdir -p "$WORK"/{download,source,cache,tmp,python}
WORK=${WORK:A}
export TMPDIR="$WORK/tmp/" TMPPREFIX="$WORK/tmp/zsh" XDG_CACHE_HOME="$WORK/cache" PIP_CACHE_DIR="$WORK/cache/pip" \
  UV_CACHE_DIR="$WORK/cache/uv" UV_PYTHON_INSTALL_DIR="$WORK/python" UV_PYTHON_BIN_DIR="$WORK/python/bin" \
  UV_PYTHON_PREFERENCE=only-managed TORCH_HOME="$WORK/cache/torch" PYTHONNOUSERSITE=1 UV_NO_CONFIG=1

# Nothing runs with a fetched folder as its working folder: Python and uv read code and
# configuration from the folder they run in. Everything runs from tmp/, which is ours.
cd "$WORK/tmp"

# fetch NAME SHA256 ADDRESS: a file, only ever used when it has that checksum.
fetch() {
  [ -f "$WORK/download/$1" ] || curl -fsSL -o "$WORK/download/$1" "$3"
  [ "$(shasum -a 256 "$WORK/download/$1" | cut -d' ' -f1)" = "$2" ] || { echo "$1 is not the published file"; exit 1; }
}
# source_at NAME ADDRESS COMMIT: a project's source at that commit, unchanged.
source_at() {
  local folder="$WORK/source/$1"
  if [ ! -d "$folder" ]; then
    git init -q "$folder"
    git -C "$folder" fetch -q --depth 1 "$2" "$3"
    git -C "$folder" checkout -q FETCH_HEAD
  fi
  [ "$(git -C "$folder" rev-parse HEAD)" = "$3" ] && git -C "$folder" diff --quiet HEAD || { echo "$1 is not at commit $3"; exit 1; }
}

DRIVE="https://drive.usercontent.google.com/download?export=download&confirm=t&id="
case $MODEL in
  scnet)
    fetch scnet.th f8aff3bc8dd816aad392800d9d69519add719a2fbd22550af6f8cb2138d25ff5 "${DRIVE}1CdEIIqsoRfHn1SJ7rccPfyYioW3BlXcW"
    OUT="$BUILD/scnet/scnet.onnx" ;;
  scnet-large)
    fetch scnet-large.th 719e5abb8ed920305dad546ac3cd6fb0b1e9c3092d14ce21827bfc0423af3070 "${DRIVE}1s7QvQwn8ag9oVstGDBQ6KZvacJkvyK7t"
    fetch scnet-large.yaml 629a4901184bf1d3a75b0b13904f35974785aa042cad3c010fd576248cdce3f0 "${DRIVE}1qxK7SZx6-Gsp1s3wCrj98X7--UcI4O3K"
    OUT="$BUILD/scnet-large/scnet-large.onnx" ;;
  demucs)
    fetch 955717e8-8726e21a.th 8726e21a993978c7ba086d3872e7608d7d5bfca646ca4aca459ffda844faa8b4 \
      https://dl.fbaipublicfiles.com/demucs/hybrid_transformer/955717e8-8726e21a.th
    mkdir -p "$BUILD/demucs"
    cp "$WORK/download/955717e8-8726e21a.th" "$BUILD/demucs/"
    OUT="${HERE:h}/models/htdemucs.onnx" ;;
  *) echo "scnet, scnet-large or demucs, not $MODEL"; exit 1 ;;
esac
source_at scnet https://github.com/starrytong/SCNet 5d95bf96b19c3eede63248d171efeca8e3abb948
source_at demucs https://github.com/facebookresearch/demucs e976d93ecc3865e5757426930257e200846a520a

# The converter's environment.
uv python install "$PYTHON"
[ -x "$WORK/venv/bin/python" ] || uv venv --python "$PYTHON" "$WORK/venv"
uv pip install --python "$WORK/venv/bin/python" $PACKAGES
uv pip freeze --python "$WORK/venv/bin/python" > "$WORK/versions.txt"

mkdir -p "${OUT:h}"
"$WORK/venv/bin/python" -I "$HERE/make_torch_model.py" "$MODEL" "$WORK" "$OUT" ${SONG:+"$SONG"} ${SONG:+"$BUILD/$MODEL/ref_song"}
echo "size $(stat -f %z "$OUT" 2>/dev/null || stat -c %s "$OUT") bytes, SHA-256 $(shasum -a 256 "$OUT" | cut -d' ' -f1)"
