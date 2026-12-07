#!/bin/zsh
# The heavy runs of round 2, one at a time, each with `uptime` before and after.
# 1. wait for the PrecisionEQ rows of check 2   2. the Floor study's stems and renders (two songs)
# 3. checks 3, 5, 4, 6.   Logs in logs/, floor data in floor/ (not for git).
cd /Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-12-05-stem-tools || exit 1
M=/Volumes/Developer/OpenGrid/OpenLimiter/crates/stems/build/4stems_fp16.onnx
SPLIT=/Volumes/Developer/OpenGrid/OpenLimiter/crates/stems/target/release/examples/split
B=tools/h3probe/target/release
until grep -q "^exit" logs/h3route2-peq.txt; do sleep 10; done
mkdir -p floor && printf '*\n' > floor/.gitignore
for song in A B; do
  mkdir -p floor/song$song/stems
  { uptime; date; $SPLIT inputs/song${song}48.wav floor/song$song/stems $M; echo "exit $?"; date; uptime; } > logs/split-$song.txt 2>&1
  { uptime; date; $B/h3floor floor/song$song/stems/other.wav floor/song$song/stems/vocals.wav floor/song$song/stems; echo "exit $?"; date; uptime; } > logs/h3floor-$song.txt 2>&1
done
{ uptime; date; $B/h3keys inputs/music48.wav inputs/sidechain48.wav $M; echo "exit $?"; date; uptime; } > logs/h3keys.txt 2>&1
{ uptime; date; $B/h3latency inputs/music48.wav $M; echo "exit $?"; date; uptime; } > logs/h3latency.txt 2>&1
mkdir -p out/unmask
{ uptime; date; $B/h3unmask inputs/music48.wav $M out/unmask; echo "exit $?"; date; uptime; } > logs/h3unmask.txt 2>&1
/opt/homebrew/bin/python3.14 -I tools/unmask.py out/unmask > logs/unmask-py.txt 2>&1
{ uptime; date; $B/h3real inputs/music48.wav inputs/intro48.wav $M; echo "exit $?"; date; uptime; } > logs/h3real.txt 2>&1
echo "queue1 done" > logs/queue1.done
