#!/bin/sh
# run_suite.sh <qa-subdir> <fx> [reaper_qa.py suite args]: own hidden REAPER, suite, lsof, quit.
S="${DAW_TEST_SCRIPTS:?set it to the folder holding reaper_qa.py}"
Q=/Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-12-04-new-modules
PY=/opt/homebrew/bin/python3.14
D="$Q/$1"; FX="$2"; shift 2
$PY "$S/reaper_qa.py" launch --qa-dir "$D" || exit 2
$PY -u "$S/reaper_qa.py" suite --qa-dir "$D" --fx "$FX" "$@"; rc=$?
lsof -p "$(cat "$D/reaper.pid")" 2>/dev/null | grep -i "openlimiter" | awk '{print $NF}' | sort -u > "$D/lsof.txt"
$PY "$S/reaper_qa.py" quit --qa-dir "$D"
exit $rc
