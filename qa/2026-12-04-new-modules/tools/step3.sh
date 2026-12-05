#!/bin/sh
# The 1.0.4 session check. 1.0.4's CLAP sits in the USER CLAP folder only while the session is made;
# build 2 is put back from dist/ on every exit and confirmed by checksum.
set -e
cd /Volumes/Developer/OpenGrid/OpenLimiter
Q=qa/2026-12-04-new-modules
PY=/opt/homebrew/bin/python3.14
: "${DAW_TEST_SCRIPTS:?set it to the folder holding reaper_qa.py}"
export DAW_TEST_SCRIPTS
USER_CLAP="$HOME/Library/Audio/Plug-Ins/CLAP/OpenLimiter.clap"
BIN=Contents/MacOS/OpenLimiter
sum() { shasum "$1/$BIN" | cut -c1-40; }
B2=$(sum dist/OpenLimiter.clap)
OLD=$(sum "$Q/bundles-104/OpenLimiter-clap.pkg/Payload/OpenLimiter.clap")
[ "$(sum "$USER_CLAP")" = "$B2" ] || { echo "user CLAP is not build 2: stopping, nothing touched"; exit 1; }
put() { rm -rf "$USER_CLAP"; cp -R "$1" "$USER_CLAP"; }
restore() {
    put dist/OpenLimiter.clap
    if [ "$(sum "$USER_CLAP")" = "$B2" ]; then echo "build 2 back in the user CLAP folder: $B2"; else echo "RESTORE FAILED"; fi
}
trap restore EXIT
put "$Q/bundles-104/OpenLimiter-clap.pkg/Payload/OpenLimiter.clap"
[ "$(sum "$USER_CLAP")" = "$OLD" ] || { echo "1.0.4 copy failed"; exit 1; }
echo "$(date +%H:%M:%S) 1.0.4 in the user CLAP folder: $OLD"
(cd $Q/tools && $PY -u session104.py make)
restore
trap - EXIT
echo "$(date +%H:%M:%S) reopening in build 2"
(cd $Q/tools && $PY -u session104.py check)
echo "user CLAP at the end: $(sum "$USER_CLAP")"
