# OpenLimiter User Manual

OpenLimiter is a modular mastering chain by OpenGrid: twenty-one processing modules that you switch on, order and set in one plug-in, followed by a word-length stage (Requantise). It is built to be the last plug-in before the master is printed, so it has no output gain after its limiters.

Version 1.1.0 Beta. This is a beta: the processing has been measured and tested, but it has not yet had a full listening review. Report anything that sounds wrong.

![OpenLimiter, Classic Limiter page](images/limiter.png)

## Formats and systems

| System | Formats | Editor |
|---|---|---|
| macOS 11 or later, Apple silicon and Intel | VST3, Audio Unit, CLAP, LV2, AAX | yes |
| Windows 10 or later, x64 | VST3, CLAP | yes |
| Linux x86_64 | CLAP, LV2 | no: the host shows its own controls |

## Signal path

Input, then input gain, then the input meters and loudness, then the modules in the order you set, then Requantise (always last), then the output meters, loudness and true peak, then the output.

Autogain and Delta, the two listening aids on the top bar, come after the output meters. The meters always show the real output.

## The window

### Top bar

- **Chain preset**: the arrows step through the factory presets; the name shows Custom once you change something.
- **A / B**: two complete settings to compare. Click the other letter to switch.
- **AUTOGAIN**: plays the output at the loudness of the plug-in's input (measured before the input gain), so that a louder master does not sound better only for being louder. It measures loudness over about 3 seconds, reaches at most 24 dB either way, and holds its gain while the input is quiet. The gain it applies is shown next to the switch.
- **DELTA**: plays only what OpenLimiter changes: the output minus the input (after the input gain), lined up for the plug-in's delay. With Autogain also on, the difference is played at the matched level.
- **SETUP**: theme, readouts and the channel alignment controls (below).
- **Theme**: dark, light, graphite or paper.

Autogain and Delta change what leaves the plug-in. **Switch both off before you print or bounce.** They are never stored in presets.

### Meters and displays

- **Left rail**: input level per channel, input gain faders with their link.
- **History, LEVELS** (chosen in its header): input, output and gain reduction over the last seconds, with the threshold and the soft clip level of the page you are on. Gain reduction shows each peak, then falls at 60 dB/s.
- **History, 2D**: a spectrogram of the chain's output; time runs left to right, frequency bottom to top, level in colour.
- **History, 3D**: a waterfall of the output spectrum, one slice per 0.2 s, smoothed to third octaves; older slices move back and fade.
- **Loudness radar**: short-term loudness (3 s window), 30 seconds per turn, output in colour and input as a line.
- **Pop-out windows**: the pop-out button in the History, Loudness radar and module page headers opens that display or module page in its own window, which you can move to another screen and resize. It stays open when you close the plug-in window, reopens where you left it, and closes with the plug-in. Up to eight module page windows can show live meters at once. Click the button again (it is lit while the window is open) to close it. A pop-out window follows the theme and the loudness target set in the plug-in, and displays keep running while the plug-in window is closed.
- **Right rail**: output level and gain reduction, true peak, RMS, the Requantise settings and the total latency.
- **Bottom bar**: momentary, short-term and integrated loudness (LUFS) with the input value beside each, loudness range, loudness gain, peak to loudness ratio, and a target with its reset. Loudness and RMS read in whole numbers; true peak to a tenth.

The numbers refresh four times a second so they can be read.

### The rack

The rack shows the modules in the chain, in signal order.

- Click a module's dot to switch it on or off.
- Click its name to open its page.
- Drag a module to move it in the chain.
- **+** adds a module that is not shown yet.
- **Alt-click** (Option-click on macOS) a module to remove it from the rack.
- **Cmd-click** (Ctrl-click on Windows and Linux) a module to reset its controls to their defaults; its on switch and its place in the chain stay.
- **REQUANTISE** is fixed at the end of the chain.

Each module's page has its on switch, its name, a short description, its own latency, and the **MORE** button where a module has further controls.

## Modules

### Limiters

| Module | What it does |
|---|---|
| Classic Limiter | Look-ahead limiter with a two-stage release (automatic or manual), oversampled peak detection, soft clip and channel link. |
| Loudness MAX | Maximizer with ten styles and three types. |
| Clean Peak | Transparent peak limiter. |
| Final Wall | Wall limiter with an input clipper; two look-ahead styles and strict true-peak control. |
| Smart Limiter | Six switchable limiter engines. |
| OpenClip | 1-to-6 band clipper with six algorithms (Honey, Flint, Ghost, Ember, Magnet, Volt) plus a drawn curve, phase-aligned Single/Multi/Dry blend, optional output ceiling, Zero Latency mode and up to 8× oversampling. |

![OpenClip page](images/clip.png)

### Compressors

| Module | What it does |
|---|---|
| DualSone | Leveller plus transient engine. |
| Compressor / De-esser | Two-set compressor, wide band or one band. |
| Multiband | Five bands, each with a compressor and an optional band limiter. |
| OpenMultiband | Up to six bands, each with De-compressor, Gate, Compressor, De-expander and a master ceiling limiter, with Linkwitz-Riley or linear-phase crossovers and Zero Latency mode. |
| Harmonic Compressor | Compressor with seven styles. |

![OpenMultiband page](images/mband.png)

On the Multiband page, the part of each band's level above its threshold is drawn in the accent colour. The band readouts rise in 50 ms and fall at 20 dB/s, so they can be followed by eye.

### Expanders

| Module | What it does |
|---|---|
| Dynamics Restore | Restores peaks that earlier processing took away. |
| Floor Lifter | Lifts quiet parts and tails. |

### EQ and spectral

| Module | What it does |
|---|---|
| SimplEQ | Six bands and a low cut, in left/right or mid/side. |
| PrecisionEQ | 32-band equaliser with five processing modes: Zero Latency, Linear Phase, Analog, Mix and Analog ZL. |
| DynEQ | 32-band dynamic equaliser with an internal or external key. |
| Suppressor | Tames ringing resonances. |

### Colour

| Module | What it does |
|---|---|
| Punch & Energy | Lift, punch and saturation. |
| Overtone Generator | Adds the 2nd to 5th harmonics without aliasing. |

### Monitoring

| Module | What it does |
|---|---|
| Codec Preview | Latency-aligned lossy codec auditioning in Opus, Vorbis, MP3 and AAC (48 to 320 kb/s), with 14 streaming platform presets, platform loudness normalisation, equal-loudness matching, decoded true-peak readouts and Codec / Difference / Original monitoring. |

![Codec Preview page](images/codec.png)

**Switch Codec Preview off before you print or bounce.** On macOS, AAC uses the system AudioToolbox encoder; on Windows and Linux, AAC uses an available system or user-provided encoder and passes audio unchanged if unavailable.

### Stem Mastering

| Module | What it does |
|---|---|
| Stem Mastering | Splits the master into four stems (Vocals, Drums, Bass and Other) with level, solo, mute and per-stem tools (compressor/de-esser, DualSone, Dynamics Restore, Multiband, Punch & Energy, linear-phase Clipper, Overtone Generator, Suppressor with Unmask, DynEQ, linear-phase PrecisionEQ and a vocal reverb send). The residual (input minus stem sum) is always added back so untreated stems reproduce the input bit for bit. |

![Stem Mastering page](images/stems.png)

- **How stems are captured:** separation runs offline on a worker thread as the host plays, keyed to the host timeline. In builds with ARA 2 enabled, placing Stem Mastering as the **first active module in the chain** lets it analyse clips ahead of time without a playback pass. Stems can also serve as sidechain key sources for keyed stem tools.

#### Model setup

Stem Mastering needs a model that splits the song. The first time you open its page, it shows three. You choose one and download it once for every host and session.

| Model | Quality | Separation | Download | Four-minute song | Memory | What you may use it for |
|---|---|---|---|---|---|---|
| Spleeter | Good | 5.9 dB | 157 MB | 24 s | 0.6 GB | Any work, paid work too (MIT licence) |
| SCNet | Best | 9.0 dB | 43 MB | 44 s | 0.7 GB | MIT licence, but it learned from songs that are mostly for non-commercial use: see its terms |
| Demucs | Best | 8.8 dB | 84 MB | 86 s | 1.8 GB | Scientific purposes only: not for releases, not for paid work |

![The choice of stem models](images/stem-models.png)

The separation is the average of the four stems on a set of test songs (MUSDB18-HQ), as the papers of SCNet and Demucs give it; more is better. The time is the wait for the stems after a four-minute song was played once, and the memory is what the separation needs at most; both were measured on a Mac with an M1 Max (10 cores, 32 GB), and other computers may take longer. Minimum: a processor with 4 cores and 8 GB of memory. No graphics card is needed.

- **Install a model:** click **Choose**, read its terms, tick **I accept these terms** and click **Download**. If you have the file already, click **Install from file…** instead. OpenLimiter checks every file by size and SHA-256 and uses it only if it is the right one.
- **Take another one later:** click **Stem model: …** at the top right of the page. You can install several; **Use** switches between them.
- **After a switch** the stems you have stay as they are, and the model in use makes the new ones. To split a song again with the new model, click **Remove stems**, save, close and reopen the project, and play the song once.
- **Demucs** comes from its maker's server (`https://dl.fbaipublicfiles.com/demucs/hybrid_transformer/955717e8-8726e21a.th`). OpenGrid helps you download it, but does not provide or license it.
- **Linux** has no editor, so put the model's file into `~/.local/share/OpenGrid/OpenLimiter/models/` under the name OpenLimiter looks for: `stem-model-2c163067.onnx` for Spleeter, `scnet-222701ea.onnx` for SCNet or `demucs-8726e21a.th` for Demucs.

### Requantise

Reduces the word length for the delivery format, with dither, noise shaping, auto-blank for silent passages and a DC filter. It is always the last stage. Set the word length to that of the file you deliver (for example 16 bit for CD); leave it Off for 32-bit float delivery.

## Sidechain

Modules with a key show **KEY INT / EXT** in their header. With EXT, the module listens to the plug-in's sidechain input instead of its own signal. Each module receives the key delayed by the latency of the modules ahead of it, so the key stays lined up.

## Latency

Several modules look ahead or use linear-phase filters, and their delay adds up. The total is shown on the right rail and reported to the host, which compensates for it. Each module's own latency is shown in its header.

## Setup

| Control | What it does |
|---|---|
| Delay L / R and Delay Fine | Delays one channel against the other (alignment). |
| Delay Unit | Shows the delay in milliseconds or in frames at 24, 25 or 30 frames per second. Display only. |
| Phase Inv L / R | Inverts the polarity of a channel. |
| Headroom | Kept so that older sessions load; it has no effect on the sound. |
| RMS readout | Plain RMS (default) or with the AES +3 dB offset; window 2 seconds by default. |

## Factory presets

Default, Ceiling 0 dBFS, Ceiling -6 dBFS, Broadcast EU, Broadcast US, Soft Clip -12 dBFS.

## Before you print

- Switch Autogain, Delta and Codec Preview off.
- Set Requantise to the delivery word length.
- Check the true peak reading against your delivery limit.

## Known limits of this beta

- No listening review has been done yet.
- Linux has no editor; the host's generic controls are used.
- Windows has no LV2 and no AAX.
- The Windows and Linux builds are made by automated builds and have not been tested in a host.
- The pop-out windows have been tried in a host on macOS only.

## License

OpenLimiter's source code is MIT licensed. The official binaries are freeware under `BINARY_LICENSE.txt`. Third-party components keep their own licences: see `THIRD_PARTY_LICENSES.md`.

VST is a trademark of Steinberg Media Technologies GmbH. Audio Units is a trademark of Apple Inc. AAX and Pro Tools are trademarks of Avid Technology, Inc.
