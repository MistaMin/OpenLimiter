#!/bin/zsh
# The rerun at the head 01c9584 (rig tools/h4probe on src-h4): checks 2, 3, 5, 4 and the key timing, one at a time.
cd /Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-12-05-stem-tools || exit 1
M=/Volumes/Developer/OpenGrid/OpenLimiter/crates/stems/build/4stems_fp16.onnx
B=tools/h4probe/target/release
{ uptime; date; $B/h3route inputs/music48.wav inputs/sidechain48.wav $M; echo "exit $?"; date; uptime; } > logs/h4-route.txt 2>&1
{ uptime; date; $B/h3keys inputs/music48.wav inputs/sidechain48.wav $M; echo "exit $?"; date; uptime; } > logs/h4-keys.txt 2>&1
{ uptime; date; $B/h3latency inputs/music48.wav $M; echo "exit $?"; date; uptime; } > logs/h4-latency.txt 2>&1
mkdir -p out/unmask-h4
{ uptime; date; $B/h3unmask inputs/music48.wav $M out/unmask-h4; echo "exit $?"; date; uptime; } > logs/h4-unmask.txt 2>&1
/opt/homebrew/bin/python3.14 -I tools/unmask.py out/unmask-h4 > logs/h4-unmask-py.txt 2>&1
{ uptime; date; $B/h3onset inputs/music48.wav $M; echo "exit $?"; date; uptime; } > logs/h4-onset.txt 2>&1
echo "queue5 done" > logs/queue5.done
