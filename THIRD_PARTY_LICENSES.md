# Third-party licenses

OpenLimiter's own source code is MIT licensed (see `LICENSE`). The official
binaries are proprietary freeware (see `BINARY_LICENSE.txt`). That is not a
relicensing of the components below, which keep their own terms. The installers
carry copies of the licence texts in `Licenses/`.

| Component | Used for | License |
|---|---|---|
| OpenPluginSDK (openplugin-core, -dsp, -dri, -host, -targets) | plugin framework; the CLAP and LV2 targets and the VST3, Audio Unit and AAX shells | MIT or Apache License 2.0 |
| GoodLookinDri (including goodlookindri-shell) | the editor's drawing and window code (Rust, linked statically) | MIT |
| Source Sans Pro (Adobe) | the editor's lettering, embedded in GoodLookinDri | SIL Open Font License 1.1 (`Licenses/SourceSansPro-OFL.txt`) |
| Rust standard library | all code | MIT or Apache License 2.0 |
| fontdue, ttf-parser | lettering | MIT or Apache License 2.0 (fontdue also Zlib) |
| rustfft, realfft, rubato, num-complex, num-integer, num-traits, num-bigint, num-rational, primal-check, strength_reduce, transpose | FFTs and resampling for linear-phase filters, displays, codec preview and stem mastering | MIT or Apache License 2.0 (realfft and rubato MIT) |
| tract-core, tract-data, tract-extra, tract-hir, tract-linalg, tract-nnef, tract-onnx, tract-onnx-opl, tract-transformers, ndarray, matrixmultiply, prost, half, rawpointer | on-device ONNX neural-network inference for Stem Mastering | MIT or Apache License 2.0 (prost Apache-2.0) |
| Demucs (Meta Platforms) | Stem Mastering: ported inference steps and the network without its trained weights, inside the plugin | MIT, Copyright (c) Meta Platforms, Inc. and affiliates. (`Licenses/StemSeparation-MIT.txt`) |
| Spleeter 4-stem model (Deezer), in ONNX form | a stem model: not in the installers, downloaded when the user asks for it; its inference steps are ported | MIT, Copyright (c) 2019-present, Deezer SA. (`Licenses/StemSeparation-MIT.txt`) |
| SCNet model (starrytong), in ONNX form | a stem model: not in the installers, downloaded when the user asks for it; its inference steps are ported | MIT, which its author confirmed for the trained model too, Copyright (c) 2024 starrytong (`Licenses/StemSeparation-MIT.txt`) |
| libopus_sys (Opus) | Opus encoding and decoding for Codec Preview | MIT (Opus BSD-3-Clause) |
| aotuv_lancer_vorbis_sys, ogg_next_sys (Ogg Vorbis) | Vorbis encoding and decoding for Codec Preview | BSD-3-Clause |
| rusty_mp3 | MP3 encoding and decoding for Codec Preview | Apache License 2.0 |
| sha2, digest, block-buffer, crypto-common, tar, filetime, xattr, memmap2, walkdir, same-file | model verification, installation and stem storage | MIT or Apache License 2.0 (walkdir and same-file also Unlicense) |
| rayon, rayon-core, crossbeam-deque, crossbeam-epoch, crossbeam-utils, parking_lot, parking_lot_core, lock_api, scopeguard | worker-thread parallelism and synchronisation | MIT or Apache License 2.0 |
| hashbrown, ahash, allocator-api2, anyhow, anymap3, bit-set, bit-vec, byteorder, bytes, cfg-if, chacha20, cpufeatures, downcast-rs, dyn-clone, dyn-hash, either, erased-serde, float-ord, foldhash, generic-array, getrandom, inventory, itertools, itoa, lazy_static, libm, log, maplit, memchr, metrics, nom, nom-language, once_cell, rand, rand_core, rand_distr, rapidhash, serde, serde_core, serde_json, simd-adler32, smallvec, string-interner, typeid, typenum, zerocopy, zmij, raw-window-handle | support libraries | MIT or Apache License 2.0 (foldhash Zlib, zerocopy also BSD-2-Clause, raw-window-handle also Zlib, byteorder and memchr also Unlicense, anymap3 also BlueOak-1.0.0) |
| serde_derive, prost-derive, zerocopy-derive, derive-new, pastey, rustversion, syn, quote, proc-macro2, unicode-ident | compile-time code generation (not linked into runtime code) | MIT or Apache License 2.0 (prost-derive Apache-2.0, unicode-ident also Unicode-3.0) |
| libc, bitflags, windows-sys, windows-link | system interfaces (per platform) | MIT or Apache License 2.0 |
| x11rb, rustix, errno, linux-raw-sys, gethostname | Linux system interfaces | MIT or Apache License 2.0 (linux-raw-sys also Apache-2.0 WITH LLVM-exception) |
| CLAP | CLAP format | MIT |
| LV2 | LV2 format: the interface is written from the specification, and no LV2 code is linked | ISC |
| VST3 SDK (Steinberg) | VST3 format | MIT |
| AudioUnitSDK (Apple) | Audio Unit format | Apache License 2.0 |
| ARA SDK (Celemony) | optional ARA 2 timeline pre-analysis for Stem Mastering | Apache License 2.0 |
| AAX SDK (Avid) | AAX format | Avid AAX Developer Agreement / SDK License |

The trained weights of Demucs (htdemucs) are not part of OpenLimiter, and OpenGrid neither
provides nor licenses them. Users who choose that model download it from its maker's server. Its
author states that the weights "are not covered by the MIT license, and are provided only for
scientific purposes"; the plugin shows this before the download.

The AAX SDK is an external proprietary dependency under the Avid AAX Developer
Agreement and is not committed to this repository. Official AAX binaries are
digitally signed with PACE Eden for Pro Tools compatibility.

VST is a trademark of Steinberg Media Technologies GmbH. Audio Units is a
trademark of Apple Inc. AAX and Pro Tools are trademarks of Avid Technology,
Inc. Other format and host names are used only to describe compatibility.
