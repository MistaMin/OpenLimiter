# OpenLimiter

**A modular mastering chain in one plugin, by OpenGrid.** Seventeen modules
(limiters, compressors, expanders, equalisers and colour) that you switch on,
put in any order and set on one page each, ending in a word-length stage. It is
made to be the last plugin before the master is printed.

![OpenLimiter, Classic Limiter page](docs/images/limiter.png)

| PrecisionEQ | Multiband |
|---|---|
| ![PrecisionEQ](docs/images/peq.png) | ![Multiband](docs/images/bands.png) |

| Smart Limiter | Light theme |
|---|---|
| ![Smart Limiter](docs/images/smart.png) | ![Light theme](docs/images/limiter-light.png) |

*The pictures are rendered from the plugin's own editor code.*

## Version 1.0.4-Beta

Built on the latest OpenPluginSDK. Sound, parameters, sessions and automation
are the same as in 1.0.3-Beta.

- Audio Unit: the sidechain input is offered by hosts that only read the number
  of inputs (Logic's Side Chain menu).
- macOS editor: a control no longer stays highlighted after the pointer leaves.

- VST3: every value you set survives save and reopen, also in hosts that save
  before they hand the last changes to the plug-in.
- NaN, infinity and denormal numbers in the audio are set to 0.
- Seventeen modules in one movable chain, each with its own page, plus
  Requantise (word length, dither, noise shaping) pinned at the end; meters,
  true peak, loudness, history and loudness radar; Autogain and Delta.

## Download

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

## Build from source

OpenLimiter is written in Rust on OpenPluginSDK, with a GoodLookinDri editor.
Put [OpenPluginSDK](https://github.com/MistaMin/OpenPluginSDK), at the revision
named in `scripts/build.sh`, in `deps/OpenPluginSDK` (a checkout or a link;
`deps/` is git-ignored; the build stops at another revision unless `ALLOW_SDK_MISMATCH=1`); it carries GoodLookinDri in `crates/goodlookindri`. Set `VST3_SDK` and `AU_SDK` to the
VST3 and Audio Unit SDKs (and `AAX_SDK` for AAX), then:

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
