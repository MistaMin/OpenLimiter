#!/bin/zsh
# The keys piece: the keyed tools in every key scenario, raw outputs from 3769584 (h6) and dc2a558 (h7), compared by tools/keys_compare.py.
cd /Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-12-05-stem-tools || exit 1
M=/Volumes/Developer/OpenGrid/OpenLimiter/crates/stems/build/4stems_fp16.onnx
for label in h6 h7; do
  B=tools/h7probe/bin-${label}r
  mkdir -p results/keys-$label
  { uptime; date; $B/h7regress inputs/music48.wav inputs/sidechain48.wav $M results/keys-$label; echo "exit $?"; date; } > logs/$label-regress.txt 2>&1
done
echo done > logs/queue10.done
