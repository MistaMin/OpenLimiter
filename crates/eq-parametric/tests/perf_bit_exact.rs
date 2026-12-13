//! Bit-exact golden digests of the Parametric EQ, pinned at the baseline commit before any speed
//! work. FNV-1a over the bit patterns (`to_bits`) of the left and right outputs, `meters()`,
//! `view()` and `latency()` after every block, at 44.1, 48 and 96 kHz, in blocks of 32, 64 and
//! 512 and a ragged sequence: idle, Linear Phase Maximum (32 bands +3 dB Q 2, auto gain), Zero
//! Latency 32 bands plain and with 2x oversampling and the transient/tonal split on every band,
//! Analog (natural phase), Mix, Analog ZL, a preset with every placement, pan, Digital+, drive,
//! width and output stage, and the 117-bit path; each with a parameter move and a silence settle.
//! Kernel modes wait for the worker at fixed blocks, so the renders do not depend on its timing.
//!
//! Set `PERF_GOLDEN_PRINT=1` to print the table instead of checking it.

#![allow(dead_code)]

use eq_core::cx::C32;
use eq_parametric::ParametricEq;
use olm_api::Module;

// Digests are per platform: libm (the twiddles, the designs) and the default NaN differ
// between them. A platform without a table prints its digests and checks nothing. The
// optimised and the debug build differ too (at -O `10f64.powf(x)` becomes `exp10(x)`), so
// macOS aarch64 has a table for each; x86_64 is checked in the optimised build.
// GOLDEN-AARCH64-BEGIN
const GOLDEN_MACOS_AARCH64: &[(&str, u64)] = &[
    ("parametric/44100/idle/b32", 0x46f64a6185d5a4c5),
    ("parametric/44100/idle/b64", 0xbae6d153fd1b4281),
    ("parametric/44100/idle/b512", 0x4f0b4e3b11527167),
    ("parametric/44100/idle/b0", 0x9f633dbf48dd7c82),
    ("parametric/44100/lp_max/b32", 0x9c78d5128fa77462),
    ("parametric/44100/lp_max/b64", 0xb1fc6f4a0eec22b4),
    ("parametric/44100/lp_max/b512", 0xb57899225a0e94fc),
    ("parametric/44100/lp_max/b0", 0x2713bcd20b9d637d),
    ("parametric/44100/zl32/b32", 0xb381ebf9b1bf2533),
    ("parametric/44100/zl32/b64", 0xedd37f32caf74fd0),
    ("parametric/44100/zl32/b512", 0x870f1f31ac9fd613),
    ("parametric/44100/zl32/b0", 0x66648f7d7d48710b),
    ("parametric/44100/zl32_os_split/b32", 0xe03611265c61cd95),
    ("parametric/44100/zl32_os_split/b64", 0xb9b28455c2a2513d),
    ("parametric/44100/zl32_os_split/b512", 0x8876ef152e31b06c),
    ("parametric/44100/zl32_os_split/b0", 0x0ba1341cc0b13aef),
    ("parametric/44100/natural/b32", 0x9ffe8c6945390b0a),
    ("parametric/44100/natural/b64", 0x47f8a40651cc1ccb),
    ("parametric/44100/natural/b512", 0xae96146241007f3d),
    ("parametric/44100/natural/b0", 0x7758f3a7e64eeb33),
    ("parametric/44100/mix_mode/b32", 0x4fa14c61f12bd0ad),
    ("parametric/44100/mix_mode/b64", 0x8557184ef2befdfe),
    ("parametric/44100/mix_mode/b512", 0x3f08c6380106d4cc),
    ("parametric/44100/mix_mode/b0", 0x4fb0a2784cde4dfd),
    ("parametric/44100/analog_zl/b32", 0xf0099dfd151b48e8),
    ("parametric/44100/analog_zl/b64", 0xe44d5019693fb423),
    ("parametric/44100/analog_zl/b512", 0xe50093d43bd3980c),
    ("parametric/44100/analog_zl/b0", 0xda2a1f5e84fa50ee),
    ("parametric/44100/kitchen/b32", 0xf4601e4c5472614b),
    ("parametric/44100/kitchen/b64", 0xaa16b0e2e7c10340),
    ("parametric/44100/kitchen/b512", 0x053b723d0da4abd8),
    ("parametric/44100/kitchen/b0", 0x7ee8e76a7cac2884),
    ("parametric/44100/ultra/b32", 0x6f2b89ad9b3ad0d5),
    ("parametric/44100/ultra/b64", 0x3c7fe6abbf5678b8),
    ("parametric/44100/ultra/b512", 0xd32115f05181b865),
    ("parametric/44100/ultra/b0", 0x1f1c07dfe31ab9dd),
    ("parametric/48000/idle/b32", 0x7a08ce0afbb71458),
    ("parametric/48000/idle/b64", 0xd79473c6e53e9f22),
    ("parametric/48000/idle/b512", 0x877350f90dc6b3cc),
    ("parametric/48000/idle/b0", 0xc18997bc3a1ac4b7),
    ("parametric/48000/lp_max/b32", 0x2ea275b423721495),
    ("parametric/48000/lp_max/b64", 0x7cad2ef2dd7ebe7b),
    ("parametric/48000/lp_max/b512", 0x3ded8230afb53ae5),
    ("parametric/48000/lp_max/b0", 0x240356fe11e746ae),
    ("parametric/48000/zl32/b32", 0x7fc068fdd6d666de),
    ("parametric/48000/zl32/b64", 0xc1578d207495d32f),
    ("parametric/48000/zl32/b512", 0xcdfb35f0193047a1),
    ("parametric/48000/zl32/b0", 0xd8290688f84adf0d),
    ("parametric/48000/zl32_os_split/b32", 0xd730e57ec1d6498b),
    ("parametric/48000/zl32_os_split/b64", 0xced824a519952a86),
    ("parametric/48000/zl32_os_split/b512", 0xd34845ce0940b435),
    ("parametric/48000/zl32_os_split/b0", 0xc58c6a2fb7854821),
    ("parametric/48000/natural/b32", 0xed982f41fe54fa00),
    ("parametric/48000/natural/b64", 0xa11eb231d09365b9),
    ("parametric/48000/natural/b512", 0xcda4c16f0e2f9762),
    ("parametric/48000/natural/b0", 0xbec3e9ea10d7b99a),
    ("parametric/48000/mix_mode/b32", 0x0366b2b84b88ae35),
    ("parametric/48000/mix_mode/b64", 0xe51eb65c8fb5669b),
    ("parametric/48000/mix_mode/b512", 0x0e5acf83797a85f1),
    ("parametric/48000/mix_mode/b0", 0x9642c80072ea61e8),
    ("parametric/48000/analog_zl/b32", 0xcb65a15860a2e70d),
    ("parametric/48000/analog_zl/b64", 0x0f2d0be2fbb2028c),
    ("parametric/48000/analog_zl/b512", 0x759ca2df6e089ca1),
    ("parametric/48000/analog_zl/b0", 0x72ca192b1b7ffc5d),
    ("parametric/48000/kitchen/b32", 0xb473c424b13cb33a),
    ("parametric/48000/kitchen/b64", 0x789bc8b794fafe69),
    ("parametric/48000/kitchen/b512", 0x4ff1f69e6456c92d),
    ("parametric/48000/kitchen/b0", 0xbb3c833fa5518757),
    ("parametric/48000/ultra/b32", 0x0c09d08d0d59cfff),
    ("parametric/48000/ultra/b64", 0xe2ea9ac4f298ed0a),
    ("parametric/48000/ultra/b512", 0xebb70c09a2048748),
    ("parametric/48000/ultra/b0", 0xbb82fda78fc29339),
    ("parametric/96000/idle/b32", 0x75309075d37572ab),
    ("parametric/96000/idle/b64", 0xf8944be377cde62f),
    ("parametric/96000/idle/b512", 0x456809ed32874c21),
    ("parametric/96000/idle/b0", 0xaac74f8c1de56507),
    ("parametric/96000/lp_max/b32", 0x66d0db2cdb76b59b),
    ("parametric/96000/lp_max/b64", 0x0cff0254ef530539),
    ("parametric/96000/lp_max/b512", 0x2da58eac9418f686),
    ("parametric/96000/lp_max/b0", 0x6146962a1bee8348),
    ("parametric/96000/zl32/b32", 0x58598d456506d638),
    ("parametric/96000/zl32/b64", 0x510017d6a9f28e4c),
    ("parametric/96000/zl32/b512", 0xcf8c78666340ba2d),
    ("parametric/96000/zl32/b0", 0x23595dbf49b14739),
    ("parametric/96000/zl32_os_split/b32", 0x5e383fd5e2cea929),
    ("parametric/96000/zl32_os_split/b64", 0x2a0583303a32f71a),
    ("parametric/96000/zl32_os_split/b512", 0xc4d1bb9b5eb8ec83),
    ("parametric/96000/zl32_os_split/b0", 0x78a37a8f6ae30318),
    ("parametric/96000/natural/b32", 0x4a004c5c7a1b7517),
    ("parametric/96000/natural/b64", 0x48cd07854728e1d2),
    ("parametric/96000/natural/b512", 0x68900424936865f6),
    ("parametric/96000/natural/b0", 0xb1d344bf75fb0545),
    ("parametric/96000/mix_mode/b32", 0xbc4f09a37b32a93b),
    ("parametric/96000/mix_mode/b64", 0xe2ba9144a7dc3fce),
    ("parametric/96000/mix_mode/b512", 0x3401d2385169d648),
    ("parametric/96000/mix_mode/b0", 0xfa1956e1d3e11689),
    ("parametric/96000/analog_zl/b32", 0x90151a9949fe320e),
    ("parametric/96000/analog_zl/b64", 0xe65742784cd8ef48),
    ("parametric/96000/analog_zl/b512", 0xd53780ce14a1da39),
    ("parametric/96000/analog_zl/b0", 0xc0c7f73ad9ea81f1),
    ("parametric/96000/kitchen/b32", 0xf9c5cb730c370689),
    ("parametric/96000/kitchen/b64", 0xe92cc1e04b20ec17),
    ("parametric/96000/kitchen/b512", 0x87d89302aa12c865),
    ("parametric/96000/kitchen/b0", 0xd2e8001e677074b6),
    ("parametric/96000/ultra/b32", 0x12ba1ffdb27c9b66),
    ("parametric/96000/ultra/b64", 0xdb97d74171a764e6),
    ("parametric/96000/ultra/b512", 0x1e18d1d774dbc9fa),
    ("parametric/96000/ultra/b0", 0xda3de36d4bc17c07),
];
// GOLDEN-AARCH64-END
// GOLDEN-AARCH64_DEBUG-BEGIN
const GOLDEN_MACOS_AARCH64_DEBUG: &[(&str, u64)] = &[
    ("parametric/44100/idle/b32", 0x46f64a6185d5a4c5),
    ("parametric/44100/idle/b64", 0xbae6d153fd1b4281),
    ("parametric/44100/idle/b512", 0x4f0b4e3b11527167),
    ("parametric/44100/idle/b0", 0x9f633dbf48dd7c82),
    ("parametric/44100/lp_max/b512", 0xb57899225a0e94fc),
    ("parametric/44100/lp_max/b0", 0x2713bcd20b9d637d),
    ("parametric/44100/zl32/b32", 0xb381ebf9b1bf2533),
    ("parametric/44100/zl32/b64", 0xedd37f32caf74fd0),
    ("parametric/44100/zl32/b512", 0x870f1f31ac9fd613),
    ("parametric/44100/zl32/b0", 0x66648f7d7d48710b),
    ("parametric/44100/zl32_os_split/b32", 0xe03611265c61cd95),
    ("parametric/44100/zl32_os_split/b64", 0xb9b28455c2a2513d),
    ("parametric/44100/zl32_os_split/b512", 0x8876ef152e31b06c),
    ("parametric/44100/zl32_os_split/b0", 0x0ba1341cc0b13aef),
    ("parametric/44100/natural/b512", 0xae96146241007f3d),
    ("parametric/44100/natural/b0", 0x7758f3a7e64eeb33),
    ("parametric/44100/mix_mode/b32", 0x4fa14c61f12bd0ad),
    ("parametric/44100/mix_mode/b64", 0x8557184ef2befdfe),
    ("parametric/44100/mix_mode/b512", 0x3f08c6380106d4cc),
    ("parametric/44100/mix_mode/b0", 0x4fb0a2784cde4dfd),
    ("parametric/44100/analog_zl/b32", 0xf0099dfd151b48e8),
    ("parametric/44100/analog_zl/b64", 0xe44d5019693fb423),
    ("parametric/44100/analog_zl/b512", 0xe50093d43bd3980c),
    ("parametric/44100/analog_zl/b0", 0xda2a1f5e84fa50ee),
    ("parametric/44100/kitchen/b32", 0xf4601e4c5472614b),
    ("parametric/44100/kitchen/b64", 0xaa16b0e2e7c10340),
    ("parametric/44100/kitchen/b512", 0x053b723d0da4abd8),
    ("parametric/44100/kitchen/b0", 0x7ee8e76a7cac2884),
    ("parametric/44100/ultra/b32", 0x6f2b89ad9b3ad0d5),
    ("parametric/44100/ultra/b64", 0x3c7fe6abbf5678b8),
    ("parametric/44100/ultra/b512", 0xd32115f05181b865),
    ("parametric/44100/ultra/b0", 0x1f1c07dfe31ab9dd),
    ("parametric/48000/idle/b32", 0x7a08ce0afbb71458),
    ("parametric/48000/idle/b64", 0xd79473c6e53e9f22),
    ("parametric/48000/idle/b512", 0x877350f90dc6b3cc),
    ("parametric/48000/idle/b0", 0xc18997bc3a1ac4b7),
    ("parametric/48000/lp_max/b512", 0x3ded8230afb53ae5),
    ("parametric/48000/lp_max/b0", 0x240356fe11e746ae),
    ("parametric/48000/zl32/b32", 0x7fc068fdd6d666de),
    ("parametric/48000/zl32/b64", 0xc1578d207495d32f),
    ("parametric/48000/zl32/b512", 0xcdfb35f0193047a1),
    ("parametric/48000/zl32/b0", 0xd8290688f84adf0d),
    ("parametric/48000/zl32_os_split/b32", 0xd730e57ec1d6498b),
    ("parametric/48000/zl32_os_split/b64", 0xced824a519952a86),
    ("parametric/48000/zl32_os_split/b512", 0xd34845ce0940b435),
    ("parametric/48000/zl32_os_split/b0", 0xc58c6a2fb7854821),
    ("parametric/48000/natural/b512", 0xcda4c16f0e2f9762),
    ("parametric/48000/natural/b0", 0xbec3e9ea10d7b99a),
    ("parametric/48000/mix_mode/b32", 0x0366b2b84b88ae35),
    ("parametric/48000/mix_mode/b64", 0xe51eb65c8fb5669b),
    ("parametric/48000/mix_mode/b512", 0x0e5acf83797a85f1),
    ("parametric/48000/mix_mode/b0", 0x9642c80072ea61e8),
    ("parametric/48000/analog_zl/b32", 0xcb65a15860a2e70d),
    ("parametric/48000/analog_zl/b64", 0x0f2d0be2fbb2028c),
    ("parametric/48000/analog_zl/b512", 0x759ca2df6e089ca1),
    ("parametric/48000/analog_zl/b0", 0x72ca192b1b7ffc5d),
    ("parametric/48000/kitchen/b32", 0xb473c424b13cb33a),
    ("parametric/48000/kitchen/b64", 0x789bc8b794fafe69),
    ("parametric/48000/kitchen/b512", 0x4ff1f69e6456c92d),
    ("parametric/48000/kitchen/b0", 0xbb3c833fa5518757),
    ("parametric/48000/ultra/b32", 0x0c09d08d0d59cfff),
    ("parametric/48000/ultra/b64", 0xe2ea9ac4f298ed0a),
    ("parametric/48000/ultra/b512", 0xebb70c09a2048748),
    ("parametric/48000/ultra/b0", 0xbb82fda78fc29339),
    ("parametric/96000/idle/b32", 0x75309075d37572ab),
    ("parametric/96000/idle/b64", 0xf8944be377cde62f),
    ("parametric/96000/idle/b512", 0x456809ed32874c21),
    ("parametric/96000/idle/b0", 0xaac74f8c1de56507),
    ("parametric/96000/lp_max/b512", 0x2da58eac9418f686),
    ("parametric/96000/lp_max/b0", 0x6146962a1bee8348),
    ("parametric/96000/zl32/b32", 0x58598d456506d638),
    ("parametric/96000/zl32/b64", 0x510017d6a9f28e4c),
    ("parametric/96000/zl32/b512", 0xcf8c78666340ba2d),
    ("parametric/96000/zl32/b0", 0x23595dbf49b14739),
    ("parametric/96000/zl32_os_split/b32", 0x5e383fd5e2cea929),
    ("parametric/96000/zl32_os_split/b64", 0x2a0583303a32f71a),
    ("parametric/96000/zl32_os_split/b512", 0xc4d1bb9b5eb8ec83),
    ("parametric/96000/zl32_os_split/b0", 0x78a37a8f6ae30318),
    ("parametric/96000/natural/b512", 0x68900424936865f6),
    ("parametric/96000/natural/b0", 0xb1d344bf75fb0545),
    ("parametric/96000/mix_mode/b32", 0xbc4f09a37b32a93b),
    ("parametric/96000/mix_mode/b64", 0xe2ba9144a7dc3fce),
    ("parametric/96000/mix_mode/b512", 0x3401d2385169d648),
    ("parametric/96000/mix_mode/b0", 0xfa1956e1d3e11689),
    ("parametric/96000/analog_zl/b32", 0x90151a9949fe320e),
    ("parametric/96000/analog_zl/b64", 0xe65742784cd8ef48),
    ("parametric/96000/analog_zl/b512", 0xd53780ce14a1da39),
    ("parametric/96000/analog_zl/b0", 0xc0c7f73ad9ea81f1),
    ("parametric/96000/kitchen/b32", 0xf9c5cb730c370689),
    ("parametric/96000/kitchen/b64", 0xe92cc1e04b20ec17),
    ("parametric/96000/kitchen/b512", 0x87d89302aa12c865),
    ("parametric/96000/kitchen/b0", 0xd2e8001e677074b6),
    ("parametric/96000/ultra/b32", 0x12ba1ffdb27c9b66),
    ("parametric/96000/ultra/b64", 0xdb97d74171a764e6),
    ("parametric/96000/ultra/b512", 0x1e18d1d774dbc9fa),
    ("parametric/96000/ultra/b0", 0xda3de36d4bc17c07),
];
// GOLDEN-AARCH64_DEBUG-END
// GOLDEN-X86_64-BEGIN
const GOLDEN_MACOS_X86_64: &[(&str, u64)] = &[
    ("parametric/44100/idle/b32", 0x46f64a6185d5a4c5),
    ("parametric/44100/idle/b64", 0xbae6d153fd1b4281),
    ("parametric/44100/idle/b512", 0x4f0b4e3b11527167),
    ("parametric/44100/idle/b0", 0x9f633dbf48dd7c82),
    ("parametric/44100/lp_max/b32", 0x9c78d5128fa77462),
    ("parametric/44100/lp_max/b64", 0xb1fc6f4a0eec22b4),
    ("parametric/44100/lp_max/b512", 0xb57899225a0e94fc),
    ("parametric/44100/lp_max/b0", 0x2713bcd20b9d637d),
    ("parametric/44100/zl32/b32", 0x1c6084669a374679),
    ("parametric/44100/zl32/b64", 0xedd37f32caf74fd0),
    ("parametric/44100/zl32/b512", 0x870f1f31ac9fd613),
    ("parametric/44100/zl32/b0", 0x66648f7d7d48710b),
    ("parametric/44100/zl32_os_split/b32", 0xa10b5e9c36fd9f49),
    ("parametric/44100/zl32_os_split/b64", 0xaa2afe2cc35fafc0),
    ("parametric/44100/zl32_os_split/b512", 0x7f0fd74825ad9e2c),
    ("parametric/44100/zl32_os_split/b0", 0x4a9cc911872dad08),
    ("parametric/44100/natural/b32", 0x9ffe8c6945390b0a),
    ("parametric/44100/natural/b64", 0x47f8a40651cc1ccb),
    ("parametric/44100/natural/b512", 0xae96146241007f3d),
    ("parametric/44100/natural/b0", 0x7758f3a7e64eeb33),
    ("parametric/44100/mix_mode/b32", 0x4fa14c61f12bd0ad),
    ("parametric/44100/mix_mode/b64", 0x8557184ef2befdfe),
    ("parametric/44100/mix_mode/b512", 0x3f08c6380106d4cc),
    ("parametric/44100/mix_mode/b0", 0x4fb0a2784cde4dfd),
    ("parametric/44100/analog_zl/b32", 0xf0099dfd151b48e8),
    ("parametric/44100/analog_zl/b64", 0xe44d5019693fb423),
    ("parametric/44100/analog_zl/b512", 0xe50093d43bd3980c),
    ("parametric/44100/analog_zl/b0", 0xda2a1f5e84fa50ee),
    ("parametric/44100/kitchen/b32", 0x685071873a51c839),
    ("parametric/44100/kitchen/b64", 0x0630c46a6ea1e8aa),
    ("parametric/44100/kitchen/b512", 0xdaf9bf90062e585e),
    ("parametric/44100/kitchen/b0", 0xdd77e4df1fa7243a),
    ("parametric/44100/ultra/b32", 0x7862174f8cedbd05),
    ("parametric/44100/ultra/b64", 0x7e1e1fed7034cd28),
    ("parametric/44100/ultra/b512", 0x80ac60917b01261d),
    ("parametric/44100/ultra/b0", 0x6bd8a901a76825c8),
    ("parametric/48000/idle/b32", 0x7a08ce0afbb71458),
    ("parametric/48000/idle/b64", 0xd79473c6e53e9f22),
    ("parametric/48000/idle/b512", 0x877350f90dc6b3cc),
    ("parametric/48000/idle/b0", 0xc18997bc3a1ac4b7),
    ("parametric/48000/lp_max/b32", 0x2ea275b423721495),
    ("parametric/48000/lp_max/b64", 0x7cad2ef2dd7ebe7b),
    ("parametric/48000/lp_max/b512", 0x3ded8230afb53ae5),
    ("parametric/48000/lp_max/b0", 0x240356fe11e746ae),
    ("parametric/48000/zl32/b32", 0x7fc068fdd6d666de),
    ("parametric/48000/zl32/b64", 0xc1578d207495d32f),
    ("parametric/48000/zl32/b512", 0xcdfb35f0193047a1),
    ("parametric/48000/zl32/b0", 0xd8290688f84adf0d),
    ("parametric/48000/zl32_os_split/b32", 0x12bc99c8758bab08),
    ("parametric/48000/zl32_os_split/b64", 0xe9258f788b4661b4),
    ("parametric/48000/zl32_os_split/b512", 0x63075005942bd39f),
    ("parametric/48000/zl32_os_split/b0", 0x3d8fb63cc63890f1),
    ("parametric/48000/natural/b32", 0xed982f41fe54fa00),
    ("parametric/48000/natural/b64", 0xa11eb231d09365b9),
    ("parametric/48000/natural/b512", 0xcda4c16f0e2f9762),
    ("parametric/48000/natural/b0", 0xbec3e9ea10d7b99a),
    ("parametric/48000/mix_mode/b32", 0x0366b2b84b88ae35),
    ("parametric/48000/mix_mode/b64", 0xe51eb65c8fb5669b),
    ("parametric/48000/mix_mode/b512", 0x0e5acf83797a85f1),
    ("parametric/48000/mix_mode/b0", 0x9642c80072ea61e8),
    ("parametric/48000/analog_zl/b32", 0xcb65a15860a2e70d),
    ("parametric/48000/analog_zl/b64", 0x0f2d0be2fbb2028c),
    ("parametric/48000/analog_zl/b512", 0x759ca2df6e089ca1),
    ("parametric/48000/analog_zl/b0", 0x72ca192b1b7ffc5d),
    ("parametric/48000/kitchen/b32", 0x2ddcd16113ddcb47),
    ("parametric/48000/kitchen/b64", 0xf47885ad6183972e),
    ("parametric/48000/kitchen/b512", 0x577fd7e5e644e536),
    ("parametric/48000/kitchen/b0", 0x30d1e45a57ecdbac),
    ("parametric/48000/ultra/b32", 0x38516f7cbb5b6d4b),
    ("parametric/48000/ultra/b64", 0xa49d964e86460092),
    ("parametric/48000/ultra/b512", 0x500d74ba830e1b70),
    ("parametric/48000/ultra/b0", 0x211e066ef0e1f591),
    ("parametric/96000/idle/b32", 0x6279db4ff1dc5495),
    ("parametric/96000/idle/b64", 0xf8944be377cde62f),
    ("parametric/96000/idle/b512", 0x456809ed32874c21),
    ("parametric/96000/idle/b0", 0xaac74f8c1de56507),
    ("parametric/96000/lp_max/b32", 0x66d0db2cdb76b59b),
    ("parametric/96000/lp_max/b64", 0x0cff0254ef530539),
    ("parametric/96000/lp_max/b512", 0x2da58eac9418f686),
    ("parametric/96000/lp_max/b0", 0x6146962a1bee8348),
    ("parametric/96000/zl32/b32", 0x58598d456506d638),
    ("parametric/96000/zl32/b64", 0x510017d6a9f28e4c),
    ("parametric/96000/zl32/b512", 0xcf8c78666340ba2d),
    ("parametric/96000/zl32/b0", 0x1c157b70a3e0ec8f),
    ("parametric/96000/zl32_os_split/b32", 0x68d927c4e6417ec5),
    ("parametric/96000/zl32_os_split/b64", 0x912d7ec2fd5f1e17),
    ("parametric/96000/zl32_os_split/b512", 0xa344df66c6397f1a),
    ("parametric/96000/zl32_os_split/b0", 0x0bccf1557172a95e),
    ("parametric/96000/natural/b32", 0x4a004c5c7a1b7517),
    ("parametric/96000/natural/b64", 0x48cd07854728e1d2),
    ("parametric/96000/natural/b512", 0x68900424936865f6),
    ("parametric/96000/natural/b0", 0xb1d344bf75fb0545),
    ("parametric/96000/mix_mode/b32", 0xbc4f09a37b32a93b),
    ("parametric/96000/mix_mode/b64", 0xe2ba9144a7dc3fce),
    ("parametric/96000/mix_mode/b512", 0x3401d2385169d648),
    ("parametric/96000/mix_mode/b0", 0xfa1956e1d3e11689),
    ("parametric/96000/analog_zl/b32", 0x90151a9949fe320e),
    ("parametric/96000/analog_zl/b64", 0xe65742784cd8ef48),
    ("parametric/96000/analog_zl/b512", 0xd53780ce14a1da39),
    ("parametric/96000/analog_zl/b0", 0xc0c7f73ad9ea81f1),
    ("parametric/96000/kitchen/b32", 0x607a418e9fc64729),
    ("parametric/96000/kitchen/b64", 0x786c371666efa23f),
    ("parametric/96000/kitchen/b512", 0x9c8543eaab2204c4),
    ("parametric/96000/kitchen/b0", 0x93903763448d4027),
    ("parametric/96000/ultra/b32", 0x12ba1ffdb27c9b66),
    ("parametric/96000/ultra/b64", 0xdb97d74171a764e6),
    ("parametric/96000/ultra/b512", 0x1e18d1d774dbc9fa),
    ("parametric/96000/ultra/b0", 0x9b2323feba71ad57),
];
// GOLDEN-X86_64-END

fn golden_table() -> Option<&'static [(&'static str, u64)]> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64", not(debug_assertions))) {
        Some(GOLDEN_MACOS_AARCH64)
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64", debug_assertions)) {
        Some(GOLDEN_MACOS_AARCH64_DEBUG)
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64", not(debug_assertions))) {
        Some(GOLDEN_MACOS_X86_64)
    } else {
        None
    }
}

struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    fn byte(&mut self, b: u8) {
        self.0 ^= b as u64;
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }
    fn u32(&mut self, v: u32) {
        for b in v.to_le_bytes() {
            self.byte(b);
        }
    }
    fn u64(&mut self, v: u64) {
        for b in v.to_le_bytes() {
            self.byte(b);
        }
    }
    fn f32s(&mut self, x: &[f32]) {
        for v in x {
            self.u32(v.to_bits());
        }
    }
    fn f64(&mut self, v: f64) {
        self.u64(v.to_bits());
    }
    fn c32s(&mut self, x: &[C32]) {
        for v in x {
            self.u32(v.re.to_bits());
            self.u32(v.im.to_bits());
        }
    }
}

struct Golden {
    print: bool,
    failures: Vec<String>,
    checked: usize,
}

impl Golden {
    fn new() -> Self {
        Golden { print: std::env::var_os("PERF_GOLDEN_PRINT").is_some(), failures: Vec::new(), checked: 0 }
    }
    fn check(&mut self, name: &str, got: u64) {
        let Some(table) = golden_table().filter(|_| !self.print) else {
            println!("GOLDEN (\"{name}\", 0x{got:016x}),");
            return;
        };
        self.checked += 1;
        match table.iter().find(|(n, _)| *n == name) {
            Some(&(_, want)) if want == got => {}
            Some(&(_, want)) => self.failures.push(format!("{name}: 0x{got:016x} differs from the baseline 0x{want:016x}")),
            None => self.failures.push(format!("{name}: no baseline digest")),
        }
    }
    fn finish(self) {
        if self.print || golden_table().is_none() {
            return;
        }
        assert!(self.failures.is_empty(), "{} of {} digests differ:\n{}", self.failures.len(), self.checked, self.failures.join("\n"));
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
    fn bits(&mut self) -> u32 {
        self.next();
        (self.0 >> 32) as u32
    }
}

/// Programme (two tones, noise, a burst twice a second), then a run of signed zeros and
/// subnormals, then large values, then silence (the snap and settle paths).
fn signal(n: usize, seed: u64, sr: f64) -> Vec<f32> {
    let mut rng = Rng(seed | 1);
    let mut out = Vec::with_capacity(n);
    let prog = n * 6 / 10;
    let odd = n * 7 / 10;
    let big = n * 75 / 100;
    for i in 0..n {
        let t = i as f64 / sr;
        let v = if i < prog {
            let burst = if (t * 2.0).fract() < 0.05 { 2.5 } else { 1.0 };
            (burst * (0.3 * (2.0 * std::f64::consts::PI * 55.0 * t).sin() + 0.2 * (2.0 * std::f64::consts::PI * 1234.0 * t).sin() + 0.1 * rng.next())) as f32
        } else if i < odd {
            match i % 4 {
                0 => -0.0,
                1 => f32::from_bits(rng.bits() & 0x007f_ffff),
                2 => -f32::from_bits(rng.bits() & 0x007f_ffff),
                _ => 0.0,
            }
        } else if i < big {
            (rng.next() * 3.0e4) as f32
        } else {
            0.0
        };
        out.push(v);
    }
    out
}

fn blocks(n: usize, block: usize) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    let mut i = 0;
    let ragged = [7usize, 64, 1, 300, 33, 512, 129, 2];
    let mut k = 0;
    while i < n {
        let b = if block == 0 {
            k += 1;
            ragged[k % ragged.len()]
        } else {
            block
        };
        let e = (i + b).min(n);
        v.push((i, e));
        i = e;
    }
    v
}

// ---------------------------------------------------------------- module renders

fn set(m: &mut ParametricEq, id: &str, v: f32) {
    let i = ParametricEq::param_index(id).unwrap_or_else(|| panic!("unknown {id}"));
    m.set_param(i, v);
}

/// A preset is a list of parameter settings; `{b}` in an id is every band 1..=32.
fn apply(m: &mut ParametricEq, preset: &[(&str, f32)]) {
    for &(id, v) in preset {
        if id.contains("{b}") {
            for b in 1..=32 {
                set(m, &id.replace("{b}", &b.to_string()), v);
            }
        } else {
            set(m, id, v);
        }
    }
}

const ALL_ON: [(&str, f32); 3] = [("b{b}On", 1.0), ("b{b}Gain", 3.0), ("b{b}Q", 2.0)];

fn preset(name: &str) -> Vec<(&'static str, f32)> {
    let mut p: Vec<(&'static str, f32)> = Vec::new();
    match name {
        "idle" => {}
        "lp_max" => {
            p.extend_from_slice(&ALL_ON);
            p.extend_from_slice(&[("processingMode", 1.0), ("linearPhaseQuality", 3.0), ("autoGain", 1.0)]);
        }
        "zl32" => p.extend_from_slice(&ALL_ON),
        "zl32_os_split" => {
            p.extend_from_slice(&ALL_ON);
            p.extend_from_slice(&[("oversample2x", 1.0), ("b{b}Split", 1.0), ("b{b}SplitTrans", 2.0), ("b{b}SplitTail", -1.5)]);
        }
        "natural" => {
            p.extend_from_slice(&ALL_ON);
            p.extend_from_slice(&[("processingMode", 2.0), ("linearPhaseQuality", 1.0)]);
        }
        "mix_mode" => {
            p.extend_from_slice(&[("b1On", 1.0), ("b1Gain", 6.0), ("b2On", 1.0), ("b2Gain", -4.0), ("b2Phase", 60.0), ("b3Placement", 5.0), ("b3Gain", 2.0)]);
            p.extend_from_slice(&[("processingMode", 3.0), ("linearPhaseQuality", 0.0)]);
        }
        "analog_zl" => {
            p.extend_from_slice(&[("b1On", 1.0), ("b1Gain", 6.0), ("b2Gain", -4.0), ("b3Placement", 3.0), ("b3Gain", 2.0)]);
            p.extend_from_slice(&[("processingMode", 4.0), ("linearPhaseQuality", 0.0)]);
        }
        "kitchen" => {
            p.extend_from_slice(&ALL_ON);
            p.extend_from_slice(&[
                ("b2Placement", 1.0),
                ("b3Placement", 2.0),
                ("b4Placement", 3.0),
                ("b5Placement", 4.0),
                ("b6Placement", 5.0),
                ("b7Pan", 40.0),
                ("b8Pan", -70.0),
                ("b9Type", 3.0),
                ("b9Slope", 60.0),
                ("b10Type", 1.0),
                ("b11Type", 13.0),
                ("b12Type", 21.0),
                ("b13Placement", 5.0),
                ("b13Pan", 30.0),
                ("b14Placement", 5.0),
                ("digitalPlus", 2.0),
                ("drive", 30.0),
                ("stereoWidth", 150.0),
                ("sideGain", -3.0),
                ("outputPan", 20.0),
                ("outputGain", -3.0),
                ("inputGain", 2.0),
                ("polarity", 1.0),
            ]);
        }
        "ultra" => {
            p.extend_from_slice(&[("b1On", 1.0), ("b1Gain", 6.0), ("b2Gain", -4.0), ("b2Placement", 5.0), ("b3Gain", 2.0)]);
            p.extend_from_slice(&[("ultraPrecision", 1.0), ("oversample2x", 1.0)]);
        }
        _ => panic!("unknown preset {name}"),
    }
    p
}

/// Parameter moves applied once, a third of the way through the programme.
fn moves(name: &str) -> Vec<(&'static str, f32)> {
    match name {
        "idle" => vec![("b1Gain", 4.0), ("b2Freq", 300.0), ("b3On", 0.0), ("b4On", 1.0), ("b4Gain", -6.0)],
        "lp_max" | "natural" | "mix_mode" | "analog_zl" => vec![("b5Gain", -2.0), ("b6Freq", 700.0), ("b7On", 0.0)],
        "kitchen" => vec![("b1Gain", -3.0), ("b2Freq", 900.0), ("stereoWidth", 80.0), ("bypass", 1.0), ("b6Pan", -40.0), ("b3On", 0.0)],
        _ => vec![("b1Gain", -3.0), ("b2Freq", 900.0), ("b3Q", 0.7), ("b4On", 0.0), ("b9Placement", 5.0)],
    }
}

/// Waits for the kernel worker without running audio, so a kernel is taken at a fixed block.
fn wait_designs(m: &ParametricEq, before: u64) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while m.kernel_designs() <= before && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// Prepares the preset and settles it on silence: the kernel modes wait for their kernel and
/// flush the convolution, so the render that follows does not depend on the worker's timing.
fn settled(sr: f64, preset_name: &str) -> ParametricEq {
    let mut m = ParametricEq::default();
    apply(&mut m, &preset(preset_name));
    m.prepare(sr as f32, 512);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let (mut a, mut b) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        m.process(&mut a, &mut b);
        if m.kernel_ready() || std::time::Instant::now() > deadline {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(m.kernel_ready(), "no kernel for {preset_name}");
    let n = 4096.max(2 * m.latency() + 1024) + (0.2 * sr) as usize;
    let mut done = 0;
    while done < n {
        let (mut a, mut b) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        m.process(&mut a, &mut b);
        done += 512;
    }
    m
}

/// One render, or `None` when the new kernel was taken a block early (see `render`).
fn try_render(sr: f64, block: usize, preset_name: &str) -> Option<u64> {
    let mut m = settled(sr, preset_name);
    let n = (0.3 * sr) as usize;
    let x = signal(n, 41, sr);
    let y = signal(n, 42, sr);
    let (mut l, mut r) = (x.clone(), y.clone());
    let mut h = Fnv::new();
    let mut view = [0.0f32; 8];
    let mut moved = false;
    let mut wait_after: Option<u64> = None;
    for (s, e) in blocks(n, block) {
        if !moved && s >= n / 3 {
            moved = true;
            wait_after = Some(m.kernel_designs());
            apply(&mut m, &moves(preset_name));
        }
        m.process(&mut l[s..e], &mut r[s..e]);
        // A move that asked for a new kernel: wait for it here, so it is taken at the next block.
        if let Some(before) = wait_after.take() {
            if !m.kernel_ready() {
                wait_designs(&m, before);
            } else if m.kernel_designs() > before {
                return None;
            }
        }
        let mt = m.meters();
        h.u32(mt.reduction_db.to_bits());
        h.f32s(&mt.band_reduction_db);
        let k = m.view(&mut view);
        h.f32s(&view[..k]);
        h.u64(m.latency() as u64);
    }
    h.f32s(&l);
    h.f32s(&r);
    // Silence settle.
    let tail = (0.2 * sr) as usize;
    let (mut a, mut b) = (vec![0.0f32; tail], vec![0.0f32; tail]);
    for (s, e) in blocks(tail, block) {
        m.process(&mut a[s..e], &mut b[s..e]);
    }
    h.f32s(&a);
    h.f32s(&b);
    h.u64(m.latency() as u64);
    Some(h.0)
}

/// The digest of a render whose new kernel is taken at the block after the one that asked for
/// it, which is what the reference digests pin. The block that asks wakes the worker and looks
/// for a kernel at once; when the test's thread is held up between the two for longer than a
/// design takes (a loaded machine), the kernel is there already and is taken a block early.
/// The module is right either way, a host never knows the block; the render is made again.
fn render(sr: f64, block: usize, preset_name: &str) -> u64 {
    for _ in 0..100 {
        if let Some(digest) = try_render(sr, block, preset_name) {
            return digest;
        }
        println!("EARLY parametric/{sr}/{preset_name}/b{block}: the kernel came a block early, rendered again");
    }
    panic!("parametric/{sr}/{preset_name}/b{block}: the kernel came a block early 100 times running");
}

const PRESETS: [&str; 9] = ["idle", "lp_max", "zl32", "zl32_os_split", "natural", "mix_mode", "analog_zl", "kitchen", "ultra"];

#[test]
fn parametric_render_digests() {
    let mut g = Golden::new();
    for sr in [44_100.0, 48_000.0, 96_000.0] {
        for name in PRESETS {
            for block in [32usize, 64, 512, 0] {
                // The debug build skips the slowest renders (a full transform pair of the longest
                // kernel per 32 or 64 samples); the release run checks them.
                if cfg!(debug_assertions) && (name == "lp_max" || name == "natural") && (block == 32 || block == 64) {
                    continue;
                }
                g.check(&format!("parametric/{sr}/{name}/b{block}"), render(sr, block, name));
            }
        }
    }
    g.finish();
}
