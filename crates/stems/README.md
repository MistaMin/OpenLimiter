# stems

Offline stem separation for Stem Mastering: a stereo mix in, four time-aligned stems out that sum
back to the mix. The engine runs an ONNX graph with tract; see the head of `src/lib.rs`.

## The stem model

`build/4stems.onnx` (git-ignored, 157 MB, too large for the repository; the owner hosts it, and
the first-run screen installs it) is Spleeter's 4-stem model (deezer/spleeter, MIT licence; see
`NOTICES`) converted to ONNX at full precision (float32). It is made again from the published
checkpoint with:

    zsh crates/stems/tools/make-model.sh WORK_DIR

It needs uv 0.11 or newer on `PATH`, a single program from its makers
(`https://docs.astral.sh/uv/getting-started/installation/`, for example their standalone
installer or `brew install uv`); it fetches Python 3.11 itself. The script runs uv with
`UV_NO_CONFIG=1` and never from the download folder, so no file in the archive can steer it.

`WORK_DIR` holds everything the procedure fetches and makes (the archive, a Python of its own, the
virtual environment, every cache); nothing is installed elsewhere. The model goes to
`build/4stems.onnx`, and the probe files of the `real_model_matches_reference_runtime` test beside it.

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
