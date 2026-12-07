#!/bin/zsh
# The PrecisionEQ fixes (06eae77, 4f1da3f, ce92581, fe52dda) and 3769584: every probe on the commit before (ad39e97, pfix-before)
# and after (3769584, pfix-after), one at a time.
cd /Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-12-05-stem-tools || exit 1
M=/Volumes/Developer/OpenGrid/OpenLimiter/crates/stems/build/4stems_fp16.onnx
mkdir -p inputs/stems results
run() { # label name args...
  label=$1; name=$2; shift 2
  { uptime; date; tools/pfix-$label/target/release/$name "$@"; echo "exit $?"; date; uptime; } > logs/pfix-$label-$name.txt 2>&1
}
run after fx_export inputs/music48.wav $M inputs/stems
for label in before after; do
  run $label fx_reset inputs/music48.wav $M
  run $label fx_place inputs/music48.wav $M
  run $label fx_phase inputs/stems results/phase-$label
  run $label fx_lat
  run $label fx_off
  run $label fx_same inputs/stems results/same-$label inputs/music48.wav $M
done
echo done > logs/queue6.done
