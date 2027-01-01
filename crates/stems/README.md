# stems

Offline stem separation for Stem Mastering: a stereo mix in, four time-aligned stems out that sum
back to the mix. The engine runs an ONNX graph with tract; see the head of `src/lib.rs`.

## The stem models

| Model | File | What it is |
|---|---|---|
| Spleeter | `build/4stems.onnx`, 157 MB | graph and weights |
| SCNet | `build/scnet/scnet.onnx`, 43 MB | graph and weights |
| Demucs | `models/htdemucs.onnx`, 216 kB, built into this crate | the graph alone; the weights are the publisher's own file, 84 MB |

`build/` is git-ignored: the files are too large for the repository. The owner hosts the first two,
Demucs' weights come from their maker, and the plugin's model screen installs all three
(`crates/model-install`). Their licences are in `NOTICES`. Each file is made again from the published
checkpoint by a script that pins every tool and gives the same bytes on every run.

The scripts need uv 0.11 or newer on `PATH`, a single program from its makers
(`https://docs.astral.sh/uv/getting-started/installation/`, for example their standalone
installer or `brew install uv`); it fetches Python 3.11 itself. They run uv with
`UV_NO_CONFIG=1` and never from a download folder, so no downloaded file can steer it.
`WORK_DIR` holds everything they fetch and make (the downloads, a Python of its own, the
virtual environment, every cache); nothing is installed elsewhere.

A four-minute song on an M1 Max (10 cores, 32 GB), the bare engine with its usual number of segments
at once:

| Model | Time | Processor time | Peak memory |
|---|---|---|---|
| Spleeter | 7 s | 22 s | 0.8 GB |
| SCNet | 25 s | 81 s | 0.8 GB |
| Demucs | 50 s | 172 s | 1.5 GB |
| SCNet, the larger one | 80 s | 267 s | 1.3 GB |

The memory includes the song and its stems. In the plugin the same song takes 24, 44 and 86 s with
the first three: Stem Mastering analyses it in stretches with some of the song on both sides of each,
and loads the model for every stretch. With the M1's matrix unit switched off
(`TRACT_CPU_ISA=-apple-amx`), which is closer to an Intel or AMD processor, these become 25, 78 and
121 s. The memory on the plugin's screen is the most any of these runs took on top of the host.

### Spleeter

    zsh crates/stems/tools/make-model.sh WORK_DIR

Spleeter's 4-stem model (deezer/spleeter, MIT licence) converted to ONNX at full precision (float32).
The model goes to `build/4stems.onnx`, and the probe files of the
`real_model_matches_reference_runtime` test beside it.

- Source: `https://github.com/deezer/spleeter/releases/download/v1.4.0/4stems.tar.gz`, SHA-256
  `3adb4a50ad4eb18c7c4d65fcf4cf2367a07d48408a5eb7d03cd20067429dfaa8` (the release's own
  `checksum.json`; the script checks both).
- Network: Spleeter 2.4.0's `apply_unet` with the parameters of its `resources/4stems.json` (ELU in
  both halves, T = 512, F = 1024), one U-Net per instrument. Input `mix:0` [1, 512, 1024, 2], the
  STFT magnitudes with channels last; outputs `vocals:0`, `drums:0`, `bass:0`, `other:0`, each the
  instrument's estimated magnitudes, same shape. The crate makes the ratio masks from them.
- Tools (`tools/make-model.sh` pins them): uv 0.11 with CPython 3.11.15, tensorflow 2.15.1
  (keras 2.15.0), tf2onnx 1.16.1 (opset 13), onnx 1.16.2, onnxruntime 1.19.2, numpy 1.26.4,
  protobuf 3.20.3.
- Checks the script makes: every variable of the graph is restored from the checkpoint and every
  weight of the checkpoint is used (296 tensors, 39,307,036 numbers); the ONNX graph, run by
  onnxruntime, gives what TensorFlow gives from the checkpoint (worst difference 2.4e-5 on outputs
  up to 12.6).
- Result (2026-12-08): 157,198,893 bytes, SHA-256
  `2c1630678a5214459a6567ae72f891a184ca667f7a19060d4828b4f1b115b7b9`, the same bytes on every run
  (checked twice): the converter orders independent branches and names merged equal weights as its
  run happens to go, so `make_model.py` puts the graph in one form (nodes in topological order, ties
  by name; weights named by first use) before writing it. The graph holds 39,291,898 numbers: the
  converter folds the encoder's batch normalisations into its convolutions. The first file made again
  (157,214,601 bytes, `bb44d308…8de4`) is this one in the converter's run-dependent order (it
  gives these bytes when put in that form). The file lost on 2026-12-07 (157,214,490 bytes,
  `873d9539…7522`) was made with versions not recorded and without this step; its bytes cannot be
  had again.

### SCNet

    zsh crates/stems/tools/make-torch-model.sh WORK_DIR scnet [SONG.wav]

- Source: `https://github.com/starrytong/SCNet` at commit `5d95bf96b19c3eede63248d171efeca8e3abb948`
  (MIT licence; its author confirmed in issue 35 that it covers the trained models, also converted to
  ONNX). The checkpoint is the project's SCNet on Google Drive (`1CdEIIqsoRfHn1SJ7rccPfyYioW3BlXcW`,
  42,434,545 bytes, SHA-256 `f8aff3bc8dd816aad392800d9d69519add719a2fbd22550af6f8cb2138d25ff5`), its
  configuration the source's own `conf/config.yaml`.
- Graph: input `spectrum` [1, 4, 2049, 480], the real and imaginary parts of both channels for 480
  frames (11.1 s; transforms of 4096 samples without a window function, hop 1024); output `stems`
  [1, 4, 4, 2049, 480], the same for drums, bass, other and vocals. The transforms are the crate's work.
- What the script rewrites, without changing the result: the FFT inside the network is a matrix product
  (its length is fixed), the two-way LSTMs are ONNX's own `LSTM` (`src/lstm.rs` runs it), and means
  are taken one axis at a time, since float32 sums over millions of values lose three digits.
- Result: 42,895,902 bytes, SHA-256 `222701ead8e948dd5f7c6f7bc7f2224f95bd52dca09e78fd49a27953480e08ff`.
- Against the published code, a four-minute song: the difference is 117 dB below the drums, 121 dB
  below the bass, 111 dB below the other stem and 108 dB below the vocals.
- `scnet-large` instead of `scnet` makes the project's larger network
  (`1s7QvQwn8ag9oVstGDBQ6KZvacJkvyK7t`, 168,848,417 bytes, SHA-256
  `719e5abb8ed920305dad546ac3cd6fb0b1e9c3092d14ce21827bfc0423af3070`; configuration
  `1qxK7SZx6-Gsp1s3wCrj98X7--UcI4O3K`, 1,080 bytes, SHA-256
  `629a4901184bf1d3a75b0b13904f35974785aa042cad3c010fd576248cdce3f0`), which the engine runs too:
  164,642,666 bytes, SHA-256 `5922cf1252eee998bf449db55921ba7d238e5cc388f2f23b688d270881dd640e`.
  The plugin offers the smaller one: the larger takes longer than Demucs (80 s against 50 s),
  with 1.6 times its processor time, for 0.7 dB more separation than the smaller one (9.7 against 9.0 dB).

### Demucs

    zsh crates/stems/tools/make-torch-model.sh WORK_DIR demucs [SONG.wav]

- Source: `https://github.com/facebookresearch/demucs` at commit
  `e976d93ecc3865e5757426930257e200846a520a` (MIT licence). The weights are its `htdemucs`,
  `https://dl.fbaipublicfiles.com/demucs/hybrid_transformer/955717e8-8726e21a.th`, 84,141,911 bytes,
  SHA-256 `8726e21a993978c7ba086d3872e7608d7d5bfca646ca4aca459ffda844faa8b4`. They are not under the
  MIT licence: their author provides them for scientific purposes only. They are not in this
  repository and are never handed on.
- Graph: inputs `mix` [1, 2, 343980] (7.8 s) and `spectrum` [1, 4, 2048, 336]; outputs `spectra` and
  `waves`, what each of the network's two branches gives for drums, bass, other and vocals. The crate
  turns the first into audio and adds the second.
- The graph holds no weights. Each one is a range of bytes in the publisher's file, which stores them
  uncompressed. The engine knows that file by its size and SHA-256 and reads the ranges from the bytes
  it checked; it never unpickles anything.
- The graph is inside this crate and not a second download: it is small, it is made from code under the
  MIT licence, and this way the one file from its maker is the whole model, which the graph always fits.
- Result: 216,144 bytes, SHA-256 `d9ac15a65e35cc03e6c9b19801489f9b85058b272ba33c3b2f8630bd654e08aa`.
- Against the published code, a four-minute song: the difference is 112 dB below the drums, 112 dB
  below the bass, 104 dB below the other stem and 103 dB below the vocals.

Tools for both (`tools/make-torch-model.sh` pins them): uv 0.11 with CPython 3.11, torch and torchaudio
2.8.0 (opset 17), onnx 1.18.0, numpy 1.26.4, protobuf 7.37.1. Checkpoints are opened with
`torch.load(..., weights_only=True)` only. With a song (44.1 kHz, stereo) the script also writes what the
published code makes of it to `build/<model>/ref_song/`, and `cargo test --release real_` compares the
engine with that (at least 60 dB in every stem). Built with `--target x86_64-apple-darwin`, the same
tests run on an Apple processor as an Intel program: as they are with SSE4.2, and with
`TRACT_CPU_ISA=+avx,+avx2,+fma,+f16c` with the AVX2 kernels that most PCs use. Both ways the difference
is at least 108 dB down with SCNet and 98 dB with Demucs.
