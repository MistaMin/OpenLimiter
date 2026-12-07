#!/bin/zsh
# After queue2: the key check again (comparisons from 0.25 s, Restore at its defaults), and the module route
# of the Unmask Floor study on song A's passage with the listening examples.
cd /Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-12-05-stem-tools || exit 1
M=/Volumes/Developer/OpenGrid/OpenLimiter/crates/stems/build/4stems_fp16.onnx
B=tools/h3probe/target/release
until [ -f logs/queue2.done ]; do sleep 15; done
{ uptime; date; $B/h3keys inputs/music48.wav inputs/sidechain48.wav $M; echo "exit $?"; date; uptime; } > logs/h3keys2.txt 2>&1
mkdir -p floor/songA/module
{ uptime; date; $B/h3listen inputs/songA-exc.wav $M floor/songA/module A 8.0 14.0; echo "exit $?"; date; uptime; } > logs/h3listen-A.txt 2>&1
echo "queue3 done" > logs/queue3.done
