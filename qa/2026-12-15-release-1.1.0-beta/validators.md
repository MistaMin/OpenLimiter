# OpenLimiter 1.1.0-Beta: format validators (RL-4 part 1)

Date: 2026-12-15. Machine: this Mac (arm64). Bundles: `dist/` (universal, built 2026-12-15 13:37 to 13:41). Installed copies in `~/Library/Audio/Plug-Ins/` were confirmed identical to dist for the AU binary, and both report version 1.1.0.

No rebuild, re-sign, source edit, commit, push, tag, or touch of `target/openplugin-commit`.

## Summary

| # | Check | Result | Counts | Log |
|---|---|---|---|---|
| 1 | AU `auval -v aufx OLim Ogrd` | PASS | Version 1.1.0 (0x10100); Sidechain bus present; `AU VALIDATION SUCCEEDED` | `auval.log` |
| 2 | VST3 pluginval, strictness 10, editor | PASS | Exit 0, `SUCCESS`; Editor and Editor Automation tests ran and completed | `pluginval-vst3.log` |
| 3 | AU pluginval, strictness 10, editor | **FAIL** | Crashes (exit 132, SIGILL) in "Audio processing", on both attempts; GUI-skipped rerun also fails | `pluginval-au.log`, `pluginval-au-attempt1.log`, `pluginval-au-nogui-diagnostic.log`, `pluginval-au-lldb.log` |
| 4 | CLAP `clap-validator validate` | PASS | 33 passed, 0 failed, 1 warning, 10 skipped (44 run) | `clap-validator.log` |
| 5 | AAX `aax_validate.sh` | **FAIL** | 14 results: 9 passed, 4 failed (3 E_ABORTED, 1 E_COMPLETED_FAIL), 1 skipped (`test.cycle_counts`, needs HDX) | `aax-validator/aax_validate.log`, `aax-validator/aax_validate.raw.log`, `aax-validator/aax_validate.summary.txt`, `aax-validator-run.log` |

## 1. AU: auval

- Command: `auval -v aufx OLim Ogrd > auval.log 2>&1`
- Component version reported: **1.1.0 (0x10100)**. The Info.plist for the dist bundle and the installed copy both say 1.1.0.
- Input scope: Default Bus Count 2, bus 1 named **Sidechain**.
- Result: `AU VALIDATION SUCCEEDED.`, no FAIL lines.

## 2. VST3: pluginval (strictness 10, editor)

- Command: `pluginval --strictness-level 10 --validate-in-process --validate dist/OpenLimiter.vst3 > pluginval-vst3.log 2>&1`
- The flag `--validate-in-process` is accepted by this pluginval build and the run exits 0. The 1.0.4 logs do not record their command line, so the 1.0.4 flags could not be matched; this command is the brief's command.
- Result: exit 0, `SUCCESS`. 25 test groups completed, including Editor and Editor Automation.

## 3. AU: pluginval (strictness 10, editor): FAIL

- Target: the installed `~/Library/Audio/Plug-Ins/Components/OpenLimiter.component`, the same path the 1.0.4 run used. Its binary is byte-identical to `dist/OpenLimiter.component`.
- Command: `pluginval --strictness-level 10 --validate ~/Library/Audio/Plug-Ins/Components/OpenLimiter.component`
- The 1.0.4 run passed this check (`qa/2026-11-29-release-1.0.4-beta/pluginval-au.log`, ends in `SUCCESS`).
- Result on two attempts: exit 132 (SIGILL). The log stops at `Starting tests in: pluginval / Audio processing...`. Everything before it passes, including Editor and Open editor whilst processing.
- Diagnostic: the same run with `--skip-gui-tests` also exits 132 at the same test, so the editor is not the trigger.
- lldb backtrace (`pluginval-au-lldb.log`): `EXC_BAD_ACCESS` on thread #8 in `OpenLimiter\`<eq_core::engine::ZlEngine as core::default::Default>::default + 32`. The faulting instruction is a stack-probe store (`str xzr, [sp]`) in a loop that steps down `sub sp, sp, #0xfa0`. This looks like a stack overflow on the audio thread.
- Probable cause, not yet measured: `ZlEngine::default()` builds the whole engine struct by value on the stack before it is boxed. Since v1.0.4 (`git show v1.0.4-Beta:crates/eq-core/src/engine.rs`) the struct gained `settled` and `ln_memo` fields, and `eq-core` has changed in three commits (`50fc942`, `18b4961`, `cbbd52b`). The 1.0.4 build passed this same test.
- Not done: no source change, no fix, no measurement of the frame size. The owner needs to decide the fix. The likely direction is to build the engine on the heap in place, rather than by value.
- VST3 passes the same processing stage, so the fault is specific to this AU path, or to the thread pluginval uses for AU audio.

## 4. CLAP: clap-validator

- Command: `clap-validator validate dist/OpenLimiter.clap > clap-validator.log 2>&1`
- Result: **44 tests run, 33 passed, 0 failed, 1 warning, 10 skipped.** Exit 0.
- The warning is `scan-time`: the plugin took 114 ms to scan. It is not a failure.
- 1.0.4 recorded 34 passed and 10 skipped; the 1.1.0 count is one lower and carries one warning. The warning is not a failure, so this count is recorded as-is.

## 5. AAX: aax_validate.sh

Final run (copy at no-space path, same bundle and out folder): **9 passed, 4 failed, 1 skipped** of 14.

| Test | Result |
|---|---|
| info.productids | E_ABORTED |
| info.support.general | E_ABORTED |
| test.data_model | E_ABORTED |
| test.page_table.automation_list | E_COMPLETED_FAIL |
| test.cycle_counts | SKIPPED_NEEDS_DSP_HARDWARE |
| the other 9 (audiosuite, s6_feature, describe_validation, load_unload, page_table.load, parameter_traversal x3, parameters) | E_COMPLETED_PASS |

- The raw log does not name the failing tests or give reasons, so the cause of these four is not known. This is an open item, not a diagnosis.
- The 1.0.4 AAX run had 13 of 13 passing (`aax-validator-summary.txt`). The 1.1.0 results differ, and the unsigned or non-PACE-wrapped bundle (below) is one candidate, not a confirmed cause.

### What happened before the final run

- The brief's command failed at once. `aax_validate.sh` refuses a validator directory with a space in its path (`/Volumes/Developer 2/...`), and the validator's child processes break on the same space.
- A symlink without spaces did not help. dsh resolves the symlink, and the children still failed with `ruby: Is a directory -- /Volumes`, with `ServeTests error: bind: Address already in use`. Those results (3 passed, 7 failed, 4 skipped) reflect the harness, not the plugin, and are not counted as results.
- The stray test children from that run were stopped (pids 15632, 15638, 19225), and the symlink was removed.
- The validator was then copied (`cp -a`, 2.8 GB) to `/Volumes/Developer/tmp/aax-tools/aax-validator-dsh-2024-6-0`, a path without spaces. The final run uses that copy and the same bundle and output arguments as the brief.
- The `dist/OpenLimiter.aaxplugin` bundle is not PACE-wrapped in this run (`wraptool` is not on the PATH, and the codesign shows hardened runtime only). The 1.0.4 AAX was PACE-signed (`aax-sign.log`). The owner should confirm whether the AAX Validator result depends on the PACE wrap.

## Deviations from the brief

1. AAX: the validator was copied to a path without spaces (see section 5). The brief's exact path could not run.
2. AU pluginval: the target is the installed `.component` path, as 1.0.4 used. The binary is identical to the dist build.
3. Extra diagnostics: `pluginval-au-attempt1.log` (first attempt), `pluginval-au-nogui-diagnostic.log`, `pluginval-au-lldb.log`. The `pluginval-au.log` file is the second attempt of the official command.
4. `auval -a` was started once by mistake and stopped (it scans every AU and is slow). No other process was left running.
