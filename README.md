# OpenLimiter

**A modular mastering chain in one plugin, by OpenGrid.** Twenty-one modules
(limiters, clippers, compressors, expanders, equalisers, colour, codec preview
and stem mastering) that you switch on, put in any order and set on one page
each, ending in a word-length stage. It is made to be the last plugin before
the master is printed.

![OpenLimiter, Classic Limiter page](docs/images/limiter.png)

| PrecisionEQ | Multiband |
|---|---|
| ![PrecisionEQ](docs/images/peq.png) | ![Multiband](docs/images/bands.png) |

| OpenMultiband | OpenClip |
|---|---|
| ![OpenMultiband](docs/images/mband.png) | ![OpenClip](docs/images/clip.png) |

| Codec Preview | Stem Mastering |
|---|---|
| ![Codec Preview](docs/images/codec.png) | ![Stem Mastering](docs/images/stems.png) |

| Smart Limiter | Light theme |
|---|---|
| ![Smart Limiter](docs/images/smart.png) | ![Light theme](docs/images/limiter-light.png) |

*The pictures are rendered from the plugin's own editor code.*

## Version 1.1.0-Beta (unreleased on `main`)

Four new modules, pop-out module windows, ARA 2 support and a full bit-exact
DSP speed pass. Every 1.0.4 parameter index is preserved so existing sessions
and automation lanes load unchanged.

- **Four new modules** (twenty-one in the movable chain, plus Requantise pinned
  at the end): **OpenMultiband**, **OpenClip**, **Codec Preview** and **Stem
  Mastering** (with a choice of three stem models and optional ARA 2
  pre-analysis when first in the chain).
- **Pop-out module pages:** any module page (and Requantise) opens in its own
  window alongside History and Loudness Radar.
- **Performance:** bit-exact DSP speed-ups across the core engine and every
  module crate, guarded by raw-bit golden tests on arm64 and x86_64.

## Download

The latest published binary release is **1.0.4-Beta** (1.1.0-Beta binaries have
not been built or published yet):

**macOS 11 or later, Apple silicon and Intel:**
[OpenLimiter-1.0.4-Beta-macos.pkg](https://github.com/MistaMin/OpenLimiter/releases/download/v1.0.4-Beta/OpenLimiter-1.0.4-Beta-macos.pkg) ·
[User manual (PDF)](https://github.com/MistaMin/OpenLimiter/releases/download/v1.0.4-Beta/OpenLimiter-1.0.4-Beta-User-Manual.pdf)

The installer offers **VST3, Audio Unit, CLAP, LV2 and AAX**. It is signed with
Developer ID and notarized by Apple, and the AAX is signed with PACE Eden for
Pro Tools.

**Windows 10 or later, x64:**
[OpenLimiter-1.0.4-Beta-windows-x64-setup.exe](https://github.com/MistaMin/OpenLimiter/releases/download/v1.0.4-Beta/OpenLimiter-1.0.4-Beta-windows-x64-setup.exe)
installs **VST3 and CLAP** with the editor. It is not code-signed, so Windows
may ask before running it.

**Linux x86_64:**
[OpenLimiter-1.0.4-Beta-linux-x86_64.tar.gz](https://github.com/MistaMin/OpenLimiter/releases/download/v1.0.4-Beta/OpenLimiter-1.0.4-Beta-linux-x86_64.tar.gz)
holds **CLAP and LV2** without an editor; the host shows its own controls.

Checksums are on the
[release page](https://github.com/MistaMin/OpenLimiter/releases/tag/v1.0.4-Beta).

This is a beta. The Windows and Linux builds are made by GitHub Actions and
have not been tested in a host yet. There is no standalone application.

## User guide

See the [user manual](docs/USER_MANUAL.md) and the generated
[parameter reference](docs/PARAMETERS.md). Changes are in the
[changelog](CHANGELOG.md) and the [release notes](RELEASE_NOTES.md).

## What it does

- **Limiters & clippers:** Classic Limiter, Loudness MAX, Clean Peak, Final
  Wall, Smart Limiter and OpenClip (1–6 bands, six algorithms + drawn curve, up
  to 8× oversampling).
- **Compressors & expanders:** DualSone, Compressor / De-esser, Multiband,
  OpenMultiband (up to six bands, four dynamics sections per band + ceiling
  limiter, linear-phase and Zero Latency), Harmonic Compressor, Dynamics
  Restore and Floor Lifter.
- **EQ, spectral & colour:** SimplEQ, PrecisionEQ (32-band, five phase modes),
  DynEQ, Suppressor, Punch & Energy and Overtone Generator.
- **Monitoring & stems:** Codec Preview (Opus, Vorbis, MP3, AAC with streaming
  platform presets and decoded true-peak / difference monitoring) and Stem
  Mastering (4-stem separation with per-stem tools, residual preservation and
  optional ARA 2 pre-analysis).
- **End of chain & metering:** Requantise (word length, dither, noise shaping)
  pinned last; input/output meters, true peak, RMS, BS.1770 loudness, History
  (levels, 2D spectrogram, 3D waterfall), Loudness Radar, pop-out module pages,
  Autogain, Delta, A/B, delay-aligned external sidechain and four themes.

## Build from source

OpenLimiter is written in Rust on OpenPluginSDK, with a GoodLookinDri editor.
Put [OpenPluginSDK](https://github.com/MistaMin/OpenPluginSDK), at the revision
named in `scripts/build.sh`, in `deps/OpenPluginSDK` (a checkout or a link;
`deps/` is git-ignored; the build stops at another revision unless `ALLOW_SDK_MISMATCH=1`); it carries GoodLookinDri in `crates/goodlookindri`. Set `VST3_SDK` and `AU_SDK` to the VST3 and Audio Unit SDKs (and `AAX_SDK` for
AAX, `OP_ARA_SDK` for ARA 2 or `OL_NO_ARA=1` to omit ARA), then:

    cargo test --release
    scripts/build.sh            # macOS: VST3, AU, CLAP, LV2 (and AAX with an AAX SDK) into dist/

The Windows and Linux builds are in `.github/workflows/build.yml`.

| Folder | What |
|---|---|
| `src/` | the chain, the first limiter, loudness, the monitor stage and the editor (`src/ui/`) |
| `crates/` | one crate per module, each with its own tests |
| `docs/` | user manual, parameter reference, pictures |
| `qa/` | test records |
| `scripts/`, `tools/` | build, installer, manual and manifest scripts |
| `installer/` | the Windows installer script |

## License

The source code is MIT licensed, copyright Marcos Quirino Deida (`LICENSE`).
The official binaries are freeware under `BINARY_LICENSE.txt`. Third-party
components keep their own licences: see `THIRD_PARTY_LICENSES.md`.

VST is a trademark of Steinberg Media Technologies GmbH. Audio Units is a
trademark of Apple Inc. AAX and Pro Tools are trademarks of Avid Technology,
Inc.
