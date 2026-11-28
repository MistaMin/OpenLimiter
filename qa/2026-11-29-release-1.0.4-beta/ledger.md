# OpenLimiter 1.0.4-Beta release

**Owner's requests (2026-11-28):** "port this project onto the new main 247999b", then the release with "use github runs to build windows exe and linux .tar.gz versions". Version 1.0.4-Beta and no standalone follow the 1.0.3-Beta decisions.

**Source:** `ff588a2` for every platform (clean tree), OpenPluginSDK `247999b` (main). The later release commit adds this record only.

| Platform | Where | Output |
|---|---|---|
| macOS | this Mac (arm64), `scripts/build.sh`, release, universal arm64 + x86_64, minos 11.0 | VST3, AU, CLAP, LV2, AAX |
| Windows x64 | GitHub Actions run 46202535432 at `ff588a2`, windows-latest | VST3, CLAP; Inno Setup installer, not code-signed |
| Linux x86_64 | GitHub Actions run 46202535432 at `ff588a2`, ubuntu-22.04 | CLAP, LV2 (no editor), tar.gz |

## What changed since 1.0.3-Beta

- No plugin source change. Two SDK changes reach the plugin through the shells:
  - Audio Unit: an effect with a sidechain starts with two input elements, the second named "Sidechain".
  - macOS editor: the view reports when the pointer leaves, as a move to (-1, -1); the editor's `mouse_move` handles a point outside the window (read in the code, not tried on screen).
- The SDK's conformance kit reports a peak over its output bound as a warning. The tests no longer raise the bound to 1e6 (the exception 1.0.3-Beta added); they use the kit's default of 64.

## Checks on the release build

| Check | Result | Evidence |
|---|---|---|
| Full tier on the `247999b` working tree that became `ff588a2` (lint, clippy, release tests with full conformance, soak 24 seeds, strict fuzz, bench) | PASS 6/6 | |
| Release soak, 200 seeds, and strict fuzz | PASS (1216 s). A peak over the kit's bound of 64 is a warning in this SDK and does not fail a seed | |
| Build: 0 warnings; every binary universal, minos 11.0; shells 7.67 to 7.76 MB | PASS | build log (not kept in git) |
| auval; the input scope lists 2 buses, bus 1 "Sidechain" | PASS | auval.log |
| pluginval strictness 10 with editor tests, VST3 and AU | PASS | pluginval-*.log |
| clap-validator: 34 passed, 0 failed, 10 skipped (optional) | PASS | clap-validator.log |
| AAX: PACE Eden signature (wrap GUID F0BC4C20-E72E-11F1-AC32-00505692AD3E), signed and verified | PASS | aax-sign.log |
| AAX Validator 2024.6 on the signed AAX: 13 passed, 0 failed | PASS | aax-validator-summary.txt |
| AAX Validator `test.cycle_counts` | SKIPPED: needs HDX hardware | |
| REAPER suite, VST3, first 24 parameters: load (1985), finite, not silent, deterministic (-240 dB), editor opens, sound (14 ok, 10 conditional), GUI 24/24, state save and reopen, 5 editor cycles | PASS 9/9 | reaper-vst3/report.md |
| OpenGrid9: VST3 (1982), AU (1981), LV2 (1989 ports); every value compared after save and reopen | PASS; VST3 0 and AU 0 wrong | og9/, `../2026-11-26-sdk-19fac89/og9-strict.py` |
| Manual PDF rebuilt (version line 1.0.4 Beta) | PASS; pages not looked at again, the text is otherwise that of 1.0.3 | |
| The Audio Unit sidechain in Logic; hover clearing on screen | not done | owner |
| Listening, Pro Tools, other hosts; Windows and Linux in a host; Windows code signing | not done | owner / no machines |

## Installer and files

| Check | Result | Evidence |
|---|---|---|
| Installer: Developer ID Installer, notarized (Accepted), stapled, Gatekeeper "Notarized Developer ID" | PASS | pkg-build.log |
| Installer payload after a full expand: every binary universal and signed by team ZQYU67JUBH; VST3, AU, CLAP and LV2 with hardened runtime; the AAX carries the PACE signature, which verifies, and no hardened-runtime flag (the same as in the 1.0.3-Beta installer); no `._` files; manual 1.0.4 and licences inside | PASS | |
| Windows and Linux: the plugin's tests pass in the same run that built the files; checksums of the downloaded files match | PASS | run 46202535432 |
| Linux archive: CLAP, LV2 and licences only, no `._` or `.DS_Store` | PASS | |
| Manifest: schema 2, three archives, all `modern` (macOS 11.0, Windows 10.0, Linux glibc 2.35); sizes and hashes from the final files | PASS | `opengrid-manifest.json` in the release |

| File | Bytes | SHA-256 |
|---|---|---|
| OpenLimiter-1.0.4-Beta-macos.pkg | 16492438 | 9c75c6d03127dc1c370a68c5c1e507bd720de458e7faac3939aadcd1700be7cd |
| OpenLimiter-1.0.4-Beta-windows-x64-setup.exe | 3690333 | 7110caffa8336db74dfe6c798addece4e5ffc12a63e73e8f95d1fba43c17ce70 |
| OpenLimiter-1.0.4-Beta-linux-x86_64.tar.gz | 3584086 | 6242121214ab220108b120c119e314ce556bdd6c61dc9f292b067736764cb6c2 |
| OpenLimiter-1.0.4-Beta-User-Manual.pdf | 474151 | 8c1f675ab4e6d3fef77cb87919fc597f8a0c8a6b98f0717a6dedde1516e735f1 |

## Earlier in the same work

- 1.0.4-Beta was first prepared on SDK `1777483` (commit `0f685e3`) and stopped by the owner before any installer, tag or release was made. The checks above were all run again on `247999b`.
