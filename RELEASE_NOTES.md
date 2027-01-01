# OpenLimiter 1.1.0-Beta

A feature and performance release of OpenLimiter, a modular mastering chain by
OpenGrid: twenty-one modules you switch on, order and set in one plugin, ending
in a word-length stage. It is made to be the last plugin before the master is
printed. This is a beta.

## Formats and requirements

| Download | System | Formats |
|---|---|---|
| `OpenLimiter-1.1.0-Beta-macos.pkg` | macOS 11 or later, Apple silicon and Intel (universal) | VST3, Audio Unit, CLAP, LV2, AAX (VST3, AU and CLAP include ARA 2) |
| `OpenLimiter-1.1.0-Beta-windows-x64-setup.exe` | Windows 10 or later, x64 | VST3, CLAP |
| `OpenLimiter-1.1.0-Beta-linux-x86_64.tar.gz` | Linux x86_64 | CLAP, LV2 (no editor) |

## Install

- **macOS:** open the `.pkg` and choose the formats. It is signed with
  Developer ID and notarized by Apple; the AAX is signed with PACE Eden.
- **Windows:** run the setup and choose VST3, CLAP or both. The installer is
  not code-signed, so Windows SmartScreen may ask before it runs.
- **Linux:** unpack the archive and copy `usr/lib/clap/OpenLimiter.clap` to
  `~/.clap` and `usr/lib/lv2/OpenLimiter.lv2` to `~/.lv2` (or the system
  folders under `/usr/lib`).

## What is new

- **Four new modules** (twenty-one in the movable chain, keeping every 1.0.4
  parameter at its original index so existing sessions and automation lanes
  load unchanged):
  - **OpenMultiband:** up to six bands with De-compressor, Gate, Compressor,
    De-expander and ceiling limiter, optional linear-phase crossover and Zero
    Latency mode.
  - **OpenClip:** 1-to-6 band clipper with six algorithms (Honey, Flint, Ghost,
    Ember, Magnet, Volt), custom drawn curve, phase-aligned Single/Multi/Dry
    blend and up to 8x oversampling.
  - **Codec Preview:** latency-aligned Opus, Vorbis, MP3 and AAC auditioning
    (48–320 kb/s), 14 streaming platform presets, decoded true-peak readouts
    and difference monitoring. Switch off before printing.
  - **Stem Mastering:** on-device 4-stem separation (Vocals, Drums, Bass,
    Other) with residual preservation, per-stem tools, stems as sidechain key
    sources, ARA 2 pre-analysis when first in the chain, and a choice of three
    stem models (Spleeter, SCNet, Demucs), each shown with its quality, speed
    and terms before you download it, and verified by SHA-256.
- **Pop-out module windows:** any module page (and Requantise) opens in its own
  window alongside History and Loudness Radar.
- **Performance:** bit-exact DSP speed-ups across the core engine and every
  module crate, guarded by raw-bit NaN golden tests on arm64 and x86_64.

## Checks

- Full-tier commit test on `dcf783b` (rt-lint, clippy, release tests with full
  conformance, soak, strict fuzz, bench): 6/6 passed (`1253 s`), plus the
  200-seed release soak (`OPENPLUGIN_SOAK_SEEDS=200`): passed (`7984 s`).
- macOS universal signed bundles verified (`x86_64 arm64`, `minos 11.0`,
  `codesign --verify --deep --strict`, PACE Eden `wraptool verify`, 0 leaked
  build or home paths); installer notarized (`Accepted`) and stapled.
- Validators on `dcf783b`: `auval` passes (`1.1.0`, Sidechain bus present);
  `pluginval` strictness 10 passes for both VST3 and Audio Unit with editor
  tests; `clap-validator` passes (33 passed, 0 failed, 1 scan-time warning,
  10 skipped); Avid AAX Validator passes all 10 plugin tests including
  `test.page_table.automation_list` (3 validator-harness tests aborted inside
  Avid's `SysInfo.rb:249` on a non-APFS mount; `test.cycle_counts` skipped
  without HDX hardware).
- Host tests (REAPER 7.80 VST3 9/9 on parity and new-module samples; OpenGrid9
  VST3 and AU save/reopen with 0 strict mismatches; LV2 loads).
- Windows and Linux: plugin tests and packaging pass in GitHub Actions run
  49566809755 on `dcf783b`.
- Details: `qa/2026-12-15-release-1.1.0-beta/ledger.md` in the repository.

## Known limits

- No full listening review has been done yet.
- Linux has no editor; the host shows its own controls.
- Windows has no LV2 and no AAX, and its installer is not code-signed.
- Windows and Linux builds are made by GitHub Actions and have only been
  through automated tests, not a host.
- There is no standalone application.
- Stem Mastering needs a stem model, which you choose and download on first use:
  Spleeter (157 MB), SCNet (43 MB) or Demucs (84 MB). Demucs is for scientific
  purposes only and comes from its maker. SCNet and Demucs learned from songs
  that are mostly licensed for non-commercial use only; their terms say so.
- Chain slot `position` parameters widened from 1–17 to 1–24 to accommodate up
  to 24 slots.

## Files

- `OpenLimiter-1.1.0-Beta-macos.pkg` and `.sha256`
- `OpenLimiter-1.1.0-Beta-windows-x64-setup.exe` and `.sha256`
- `OpenLimiter-1.1.0-Beta-linux-x86_64.tar.gz` and `.sha256`
- `OpenLimiter-1.1.0-Beta-User-Manual.pdf` and `.sha256`
- `opengrid-manifest.json`
