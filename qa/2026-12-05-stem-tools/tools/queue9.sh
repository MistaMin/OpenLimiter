#!/bin/zsh
# The keys piece, second pass: the onset tables again with the label fixed and the Suppressor's Floor set explicitly (-80, -60), on both builds.
cd /Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-12-05-stem-tools || exit 1
M=/Volumes/Developer/OpenGrid/OpenLimiter/crates/stems/build/4stems_fp16.onnx
for pair in h6:h6n h7:h7n; do
  label=${pair%%:*}; dir=${pair##*:}
  B=tools/h7probe/bin-$dir
  { uptime; date; $B/h7onset inputs/music48.wav $M; echo "exit $?"; date; } > logs/$label-onset2.txt 2>&1
  { uptime; date; $B/h3onset inputs/music48.wav $M; echo "exit $?"; date; } > logs/$label-onset-h3b.txt 2>&1
done
echo done > logs/queue9.done
