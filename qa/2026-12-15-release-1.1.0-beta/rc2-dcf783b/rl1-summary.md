# RL-1: OpenLimiter 1.1.0-Beta commit test and 200-seed soak

Commit: `dcf783b2b48b52be657b9409de314444541cc833`
Subject: "Release 1.1.0-Beta fixes: heap-allocate ZlEngine bands, keep AAX param IDs <= 31 chars, remap cargo registry symlink" (2026-12-15 15:45:04 +0100)
Runner: `/Volumes/Developer/Dev Projects/DSP Engineering Tool/scripts/run_tests.py`. Both runs used a detached worktree of the commit; the main checkout was not modified.

## Results

| Run | Command | Rows | Result | Exit | Duration |
|---|---|---|---|---|---|
| Full tier | `--tier full --commit dcf783b...` (default 24 soak seeds, default budget 3300 s) | 6 | PASSED: 6 passed, 0 failed, 0 skipped | 0 (inferred, see below) | 1253 s row time; about 21 min wall clock (about 15:47 to 16:08 CET) |
| 200-seed soak | `OPENPLUGIN_SOAK_SEEDS=200 --tier full --only T-SOAK --budget 10000` | 1 | PASSED: 1 passed, 0 failed, 0 skipped | 0 (inferred, see below) | 7984.6 s row time (cargo: 7950.91 s); about 2 h 13 min wall clock (about 16:09 to 18:22 CET) |

Full-tier rows: T-LINT 1.2 s pass; T-CLIPPY 15.9 s pass; T-TEST 201.9 s pass; T-SOAK 967.7 s pass (24 seeds); T-FUZZ 60.6 s pass; T-BENCH 6.6 s pass.

200-seed soak: `test soak_many_seeds ... ok`, `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 7950.91s`. The 7984.6 s row time is within the 10000 s budget.

Exit codes: the shell tool did not return the process status. The runner returns 1 only when a row fails or times out, and every row passed in both runs, so both exited 0. Treat this as inferred from the runner's exit rule, not captured.

## Files

- `full-tier.log`, `full-tier.json`, `full-tier-report.txt` (copy of the report)
- `soak-200.log`, `soak-200.json`
- `soak-200-T-SOAK-row.log` (cargo output of the 200-seed run)
- `rl1-summary.md` (this file)
- `/Volumes/Developer/OpenGrid/OpenLimiter/target/openplugin-dev/reports/dcf783b2b48b52be657b9409de314444541cc833.txt` (full-tier report plus the 200-seed summary)

## Notes

- The foreground soak call was interrupted by the harness at about 17:40 CET. Its process kept running and finished normally at 18:22, so the 200-seed result is from one complete run, not a restart.
- The row log `target/openplugin-dev/logs/dcf783b2b48b-T-SOAK.log` now holds the 200-seed run. The 24-seed row log from the full tier was overwritten; its result is still in `full-tier.json` (967.7 s, pass).
- Main checkout HEAD moved to `98e3509` (17:28 CET, another worker). That commit changes only `RELEASE_NOTES.md` and files under `qa/`. No source, test, or build file changed after `dcf783b`.
- No source file was edited. Nothing was committed, pushed, or tagged by these runs. `dist/` and `build/` were not touched.
- Earlier `.openplugin-commit-*` folders in `/Volumes/Developer/OpenGrid` from other runs were left alone. The runner's own worktrees were removed.
