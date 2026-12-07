#!/bin/zsh
# PrecisionEQ re-check, last probes: the advice sessions (Phase of the other bands at 100) and every parameter random with every Phase at 0.
cd /Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-12-05-stem-tools || exit 1
run() { # label name args...
  label=$1; name=$2; shift 2
  { uptime; date; tools/pfix-$label/target/release/$name "$@"; echo "exit $?"; date; uptime; } > logs/pfix-$label-$name.txt 2>&1
}
for label in before after; do
  run $label fx_phase inputs/stems results/phase-$label
done
for label in before after; do
  run $label fx_same2 inputs/stems results/same2-$label
done
echo done > logs/queue7.done
