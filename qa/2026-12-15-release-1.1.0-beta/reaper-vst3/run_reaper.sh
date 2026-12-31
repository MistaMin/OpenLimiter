#!/bin/sh
# REAPER VST3 suite for OpenLimiter 1.1.0-Beta with the harness of the 1.0.4 run (plugin-daw-test scripts).
# Usage: run_reaper.sh <qa-dir> [suite options]. REAPER is always quit afterwards, which restores the shared loader.
H="/Volumes/Developer/DSP Engineering Wiki/skills/plugin-daw-test/scripts/reaper_qa.py"
# The harness needs numpy and PIL: a venv with --system-site-packages from /usr/bin/python3 plus pillow (PIL 11.3.0).
PY=${QA_PYTHON:-/private/var/folders/ws/dc4h6lrj7j18p3kv5ydd62040000gn/T/opencode/qa-venv/bin/python}
QA="$1"
shift
mkdir -p "$QA"
rc=2
if "$PY" "$H" launch --qa-dir "$QA"; then
  "$PY" "$H" suite --qa-dir "$QA" --fx "VST3: OpenLimiter" "$@"
  rc=$?
fi
"$PY" "$H" quit --qa-dir "$QA"
exit $rc
