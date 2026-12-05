#!/bin/sh
# AU and VST3 full suites (no audio sweep), then an editor-opens capture for CLAP, VST3 and AU.
cd /Volumes/Developer/OpenGrid/OpenLimiter/qa/2026-12-04-new-modules || exit 2
run() { name="$1"; fx="$2"; shift 2; sh tools/run_suite.sh "$name" "$fx" "$@" > "logs/$name.log" 2>&1; echo "$name exit $?"; }
run suite-au-a "AU: OpenLimiter (OpenGrid)" --no-audio --no-visual
run suite-vst3-a "VST3: OpenLimiter (OpenGrid)" --no-audio --no-visual
run suite-clap-b "CLAP: OpenLimiter (OpenGrid)" --no-audio --max-params 2
run suite-vst3-b "VST3: OpenLimiter (OpenGrid)" --no-audio --max-params 2
run suite-au-b "AU: OpenLimiter (OpenGrid)" --no-audio --max-params 2
for n in suite-au-a suite-vst3-a suite-clap-b suite-vst3-b suite-au-b; do echo "== $n"; grep -E "^(PASS|FAIL|SKIPPED)" "logs/$n.log"; grep -m3 -iE "error|Traceback" "logs/$n.log"; cat "$n/lsof.txt" 2>/dev/null | grep Contents; done
