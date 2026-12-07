#!/bin/zsh
# More songs for the Unmask Floor study, after queue1 (one heavy run at a time).
cd /Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-12-05-stem-tools || exit 1
M=/Volumes/Developer/OpenGrid/OpenLimiter/crates/stems/build/4stems_fp16.onnx
SPLIT=/Volumes/Developer/OpenGrid/OpenLimiter/crates/stems/target/release/examples/split
B=tools/h3probe/target/release
until [ -f logs/queue1.done ]; do sleep 15; done
for song in C D E; do
  mkdir -p floor/song$song/stems
  { uptime; date; $SPLIT inputs/song${song}48.wav floor/song$song/stems $M; echo "exit $?"; date; uptime; } > logs/split-$song.txt 2>&1
  { uptime; date; $B/h3floor floor/song$song/stems/other.wav floor/song$song/stems/vocals.wav floor/song$song/stems; echo "exit $?"; date; uptime; } > logs/h3floor-$song.txt 2>&1
done
echo "queue2 done" > logs/queue2.done
