#!/bin/zsh
# The keys piece (e64f296, 93f98c5, 07d50dc, dc2a558): every probe on the dc2a558 copy (bin-h7) and, where it compares, on 3769584 (bin-h6).
cd /Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-12-05-stem-tools || exit 1
M=/Volumes/Developer/OpenGrid/OpenLimiter/crates/stems/build/4stems_fp16.onnx
label=${1:-h7}
B=tools/h7probe/bin-$label
run() { # name logname args...
  name=$1; log=$2; shift 2
  { uptime; date; $B/$name "$@"; echo "exit $?"; date; uptime; } > logs/$label-$log.txt 2>&1
}
run h7onset onset inputs/music48.wav $M
run h3onset onset-h3 inputs/music48.wav $M
run h3keys keys inputs/music48.wav inputs/sidechain48.wav $M
run h3mbkey mbkey inputs/music48.wav $M
run h7side side inputs/music48.wav $M
echo done > logs/queue8-$label.done
