#!/bin/zsh
# After queue3: the module route of the Unmask Floor study and the listening examples on song D's passage.
cd /Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-12-05-stem-tools || exit 1
M=/Volumes/Developer/OpenGrid/OpenLimiter/crates/stems/build/4stems_fp16.onnx
B=tools/h3probe/target/release
until [ -f logs/queue3.done ]; do sleep 15; done
mkdir -p floor/songD/module
{ uptime; date; $B/h3listen inputs/songD-exc.wav $M floor/songD/module D 5.61 14.0; echo "exit $?"; date; uptime; } > logs/h3listen-D.txt 2>&1
echo "queue4 done" > logs/queue4.done
