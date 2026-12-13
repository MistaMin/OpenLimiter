//! Bit-exact golden digests of the Dynamic EQ, pinned at the baseline commit before any speed
//! work. FNV-1a over the bit patterns (`to_bits`) of the left and right outputs, `meters()`,
//! `view()` and `latency()` after every block, at 44.1, 48 and 96 kHz, in blocks of 32, 64 and
//! 512 and a ragged sequence: idle; 32 dynamic bands (+3 dB, threshold -40 dB, range -12 dB,
//! band look-ahead 5 ms, transient 50 %, global look-ahead 5 ms); relative detection against
//! its own band-pass and against the broadband level; automatic threshold; the modern
//! (Below/Above) and classic gain computers with every placement and detector source; an
//! external key. Each render has a parameter move and a silence settle.
//!
//! Set `PERF_GOLDEN_PRINT=1` to print the table instead of checking it.

#![allow(dead_code)]

use eq_core::cx::C32;
use eq_dynamic::DynamicEq;
use olm_api::Module;

// Digests are per platform: libm (the twiddles, the designs) and the default NaN differ
// between them. A platform without a table prints its digests and checks nothing. The
// optimised and the debug build differ too (at -O `10f64.powf(x)` becomes `exp10(x)`), so
// macOS aarch64 has a table for each; x86_64 is checked in the optimised build.
// GOLDEN-AARCH64-BEGIN
const GOLDEN_MACOS_AARCH64: &[(&str, u64)] = &[
    ("dynamic/44100/idle/b32", 0x1804b6ca5248a9dc),
    ("dynamic/44100/idle/b64", 0x20a4c35096d93d05),
    ("dynamic/44100/idle/b512", 0x8ce4745a0e119166),
    ("dynamic/44100/idle/b0", 0x4f0a469c9b871ee2),
    ("dynamic/44100/heavy/b32", 0xeae0d7cff4d4b751),
    ("dynamic/44100/heavy/b64", 0x2b71e49eb38aaab0),
    ("dynamic/44100/heavy/b512", 0x15fc11cf46f60205),
    ("dynamic/44100/heavy/b0", 0x0e379491d9638053),
    ("dynamic/44100/relative/b32", 0x1b77cf5c129cbc42),
    ("dynamic/44100/relative/b64", 0x07f005cac562f680),
    ("dynamic/44100/relative/b512", 0x4bfe370394043f95),
    ("dynamic/44100/relative/b0", 0xab7452d8630eb4ee),
    ("dynamic/44100/auto/b32", 0x07b1b7e400a18cfb),
    ("dynamic/44100/auto/b64", 0x582a4a727033f414),
    ("dynamic/44100/auto/b512", 0x963987e2b3361bf3),
    ("dynamic/44100/auto/b0", 0x39a2dd81f980790a),
    ("dynamic/44100/modern/b32", 0x26e1f88709b618ab),
    ("dynamic/44100/modern/b64", 0x37f02ad1269cd7b9),
    ("dynamic/44100/modern/b512", 0x35527d7ad94a8cef),
    ("dynamic/44100/modern/b0", 0x30a2c83d53ec70dc),
    ("dynamic/44100/classic/b32", 0xab96ec4931073a4d),
    ("dynamic/44100/classic/b64", 0xab583bbc7e9f8172),
    ("dynamic/44100/classic/b512", 0x397886ca03722e29),
    ("dynamic/44100/classic/b0", 0xdc474409dbaab252),
    ("dynamic/44100/keyed/b32", 0xb487063e8da85a5c),
    ("dynamic/44100/keyed/b64", 0x67e69002b454be60),
    ("dynamic/44100/keyed/b512", 0xc0bfbfe79817760a),
    ("dynamic/44100/keyed/b0", 0x5fab345664593d19),
    ("dynamic/48000/idle/b32", 0x51e855a36d66d917),
    ("dynamic/48000/idle/b64", 0xeefff7323196a476),
    ("dynamic/48000/idle/b512", 0x2f02e7a7dff2bf43),
    ("dynamic/48000/idle/b0", 0x1edd2eec66c6dc7e),
    ("dynamic/48000/heavy/b32", 0x866feb11ea579631),
    ("dynamic/48000/heavy/b64", 0x11db65ad383a59f3),
    ("dynamic/48000/heavy/b512", 0x750a4e8aef7d243e),
    ("dynamic/48000/heavy/b0", 0x2be64177dde7657a),
    ("dynamic/48000/relative/b32", 0x70553887b5ded5cf),
    ("dynamic/48000/relative/b64", 0x1b8b19539ab17109),
    ("dynamic/48000/relative/b512", 0xbc44ec5a951b3d45),
    ("dynamic/48000/relative/b0", 0x13ae5109d9cc026c),
    ("dynamic/48000/auto/b32", 0x059fe1b3eb76f755),
    ("dynamic/48000/auto/b64", 0x5c8544283b8db0bb),
    ("dynamic/48000/auto/b512", 0x640521cd9c9cf294),
    ("dynamic/48000/auto/b0", 0x5c41ae9fddb98e95),
    ("dynamic/48000/modern/b32", 0x914ac9bcbd950fc7),
    ("dynamic/48000/modern/b64", 0xe1f54d29cc9d9f34),
    ("dynamic/48000/modern/b512", 0x38af471fc13bcb9b),
    ("dynamic/48000/modern/b0", 0x70b09998d13b4dcf),
    ("dynamic/48000/classic/b32", 0x0bb15088e6cf1633),
    ("dynamic/48000/classic/b64", 0x7ef0995ab5192a08),
    ("dynamic/48000/classic/b512", 0xa39a1f7d202e2dff),
    ("dynamic/48000/classic/b0", 0xb402add7b8df30c4),
    ("dynamic/48000/keyed/b32", 0xee309f47753af22a),
    ("dynamic/48000/keyed/b64", 0xbe6e9195ba962104),
    ("dynamic/48000/keyed/b512", 0xc813da2025291fcc),
    ("dynamic/48000/keyed/b0", 0x7b3a7f5d2869c83a),
    ("dynamic/96000/idle/b32", 0x78a1f26fa63e3c4c),
    ("dynamic/96000/idle/b64", 0x639b761d65d8f92b),
    ("dynamic/96000/idle/b512", 0x019537bfa2b89eea),
    ("dynamic/96000/idle/b0", 0x22a64f5f72f636a9),
    ("dynamic/96000/heavy/b32", 0x583f9914360ff822),
    ("dynamic/96000/heavy/b64", 0x5853c835c31f950f),
    ("dynamic/96000/heavy/b512", 0x71a144ab0a30f3ad),
    ("dynamic/96000/heavy/b0", 0xd423511b503b7d0b),
    ("dynamic/96000/relative/b32", 0x115be77807671dd3),
    ("dynamic/96000/relative/b64", 0xdf1e89d78791102e),
    ("dynamic/96000/relative/b512", 0x1818002d74683ead),
    ("dynamic/96000/relative/b0", 0xb432a4726159e7be),
    ("dynamic/96000/auto/b32", 0x5a66636abcdb3d8e),
    ("dynamic/96000/auto/b64", 0x32d97487171f306a),
    ("dynamic/96000/auto/b512", 0xcf2b7b254c678902),
    ("dynamic/96000/auto/b0", 0xb8bc925915ba0323),
    ("dynamic/96000/modern/b32", 0x336ffb66200aa876),
    ("dynamic/96000/modern/b64", 0xbde6ba6cd1aa1195),
    ("dynamic/96000/modern/b512", 0x3d316ee9ffcf3f3f),
    ("dynamic/96000/modern/b0", 0xb02bfc053f85a3d9),
    ("dynamic/96000/classic/b32", 0xe3d99d4a83c04dde),
    ("dynamic/96000/classic/b64", 0x3e54d927151db876),
    ("dynamic/96000/classic/b512", 0xdcb8640e3b1bdea3),
    ("dynamic/96000/classic/b0", 0xa091a254d82cacc4),
    ("dynamic/96000/keyed/b32", 0x1b9f8c6d3c994614),
    ("dynamic/96000/keyed/b64", 0x82a14b5698eb59dd),
    ("dynamic/96000/keyed/b512", 0x3744559c52aa6cd5),
    ("dynamic/96000/keyed/b0", 0x4a52d845bf5edd7d),
];
// GOLDEN-AARCH64-END
// GOLDEN-AARCH64_DEBUG-BEGIN
const GOLDEN_MACOS_AARCH64_DEBUG: &[(&str, u64)] = &[
    ("dynamic/44100/idle/b32", 0x1804b6ca5248a9dc),
    ("dynamic/44100/idle/b64", 0x20a4c35096d93d05),
    ("dynamic/44100/idle/b512", 0x8ce4745a0e119166),
    ("dynamic/44100/idle/b0", 0x4f0a469c9b871ee2),
    ("dynamic/44100/heavy/b32", 0xeae0d7cff4d4b751),
    ("dynamic/44100/heavy/b64", 0x2b71e49eb38aaab0),
    ("dynamic/44100/heavy/b512", 0x15fc11cf46f60205),
    ("dynamic/44100/heavy/b0", 0x0e379491d9638053),
    ("dynamic/44100/relative/b32", 0x1b77cf5c129cbc42),
    ("dynamic/44100/relative/b64", 0x07f005cac562f680),
    ("dynamic/44100/relative/b512", 0x4bfe370394043f95),
    ("dynamic/44100/relative/b0", 0xab7452d8630eb4ee),
    ("dynamic/44100/auto/b32", 0x07b1b7e400a18cfb),
    ("dynamic/44100/auto/b64", 0x34b5ff398b56271a),
    ("dynamic/44100/auto/b512", 0x963987e2b3361bf3),
    ("dynamic/44100/auto/b0", 0x39a2dd81f980790a),
    ("dynamic/44100/modern/b32", 0x26e1f88709b618ab),
    ("dynamic/44100/modern/b64", 0x37f02ad1269cd7b9),
    ("dynamic/44100/modern/b512", 0x35527d7ad94a8cef),
    ("dynamic/44100/modern/b0", 0x30a2c83d53ec70dc),
    ("dynamic/44100/classic/b32", 0xab96ec4931073a4d),
    ("dynamic/44100/classic/b64", 0xab583bbc7e9f8172),
    ("dynamic/44100/classic/b512", 0x397886ca03722e29),
    ("dynamic/44100/classic/b0", 0xdc474409dbaab252),
    ("dynamic/44100/keyed/b32", 0xb487063e8da85a5c),
    ("dynamic/44100/keyed/b64", 0x67e69002b454be60),
    ("dynamic/44100/keyed/b512", 0xc0bfbfe79817760a),
    ("dynamic/44100/keyed/b0", 0x5fab345664593d19),
    ("dynamic/48000/idle/b32", 0x51e855a36d66d917),
    ("dynamic/48000/idle/b64", 0xeefff7323196a476),
    ("dynamic/48000/idle/b512", 0x2f02e7a7dff2bf43),
    ("dynamic/48000/idle/b0", 0x1edd2eec66c6dc7e),
    ("dynamic/48000/heavy/b32", 0x866feb11ea579631),
    ("dynamic/48000/heavy/b64", 0x11db65ad383a59f3),
    ("dynamic/48000/heavy/b512", 0x750a4e8aef7d243e),
    ("dynamic/48000/heavy/b0", 0x2be64177dde7657a),
    ("dynamic/48000/relative/b32", 0x70553887b5ded5cf),
    ("dynamic/48000/relative/b64", 0x1b8b19539ab17109),
    ("dynamic/48000/relative/b512", 0xbc44ec5a951b3d45),
    ("dynamic/48000/relative/b0", 0x13ae5109d9cc026c),
    ("dynamic/48000/auto/b32", 0x059fe1b3eb76f755),
    ("dynamic/48000/auto/b64", 0x5c8544283b8db0bb),
    ("dynamic/48000/auto/b512", 0x640521cd9c9cf294),
    ("dynamic/48000/auto/b0", 0x5c41ae9fddb98e95),
    ("dynamic/48000/modern/b32", 0xb141d74f2533e2ac),
    ("dynamic/48000/modern/b64", 0xe1f54d29cc9d9f34),
    ("dynamic/48000/modern/b512", 0x38af471fc13bcb9b),
    ("dynamic/48000/modern/b0", 0x70b09998d13b4dcf),
    ("dynamic/48000/classic/b32", 0x0bb15088e6cf1633),
    ("dynamic/48000/classic/b64", 0x7ef0995ab5192a08),
    ("dynamic/48000/classic/b512", 0xa39a1f7d202e2dff),
    ("dynamic/48000/classic/b0", 0xb402add7b8df30c4),
    ("dynamic/48000/keyed/b32", 0xee309f47753af22a),
    ("dynamic/48000/keyed/b64", 0xbe6e9195ba962104),
    ("dynamic/48000/keyed/b512", 0xc813da2025291fcc),
    ("dynamic/48000/keyed/b0", 0x7b3a7f5d2869c83a),
    ("dynamic/96000/idle/b32", 0x78a1f26fa63e3c4c),
    ("dynamic/96000/idle/b64", 0x639b761d65d8f92b),
    ("dynamic/96000/idle/b512", 0x019537bfa2b89eea),
    ("dynamic/96000/idle/b0", 0x22a64f5f72f636a9),
    ("dynamic/96000/heavy/b32", 0x583f9914360ff822),
    ("dynamic/96000/heavy/b64", 0x5853c835c31f950f),
    ("dynamic/96000/heavy/b512", 0x71a144ab0a30f3ad),
    ("dynamic/96000/heavy/b0", 0xd423511b503b7d0b),
    ("dynamic/96000/relative/b32", 0x115be77807671dd3),
    ("dynamic/96000/relative/b64", 0xdf1e89d78791102e),
    ("dynamic/96000/relative/b512", 0x1818002d74683ead),
    ("dynamic/96000/relative/b0", 0xb432a4726159e7be),
    ("dynamic/96000/auto/b32", 0x5a66636abcdb3d8e),
    ("dynamic/96000/auto/b64", 0x32d97487171f306a),
    ("dynamic/96000/auto/b512", 0xcf2b7b254c678902),
    ("dynamic/96000/auto/b0", 0xb8bc925915ba0323),
    ("dynamic/96000/modern/b32", 0x27373555a69d0ad2),
    ("dynamic/96000/modern/b64", 0xbde6ba6cd1aa1195),
    ("dynamic/96000/modern/b512", 0x3d316ee9ffcf3f3f),
    ("dynamic/96000/modern/b0", 0xb02bfc053f85a3d9),
    ("dynamic/96000/classic/b32", 0xe3d99d4a83c04dde),
    ("dynamic/96000/classic/b64", 0x3e54d927151db876),
    ("dynamic/96000/classic/b512", 0xdcb8640e3b1bdea3),
    ("dynamic/96000/classic/b0", 0xa091a254d82cacc4),
    ("dynamic/96000/keyed/b32", 0x1b9f8c6d3c994614),
    ("dynamic/96000/keyed/b64", 0x82a14b5698eb59dd),
    ("dynamic/96000/keyed/b512", 0x3744559c52aa6cd5),
    ("dynamic/96000/keyed/b0", 0x4a52d845bf5edd7d),
];
// GOLDEN-AARCH64_DEBUG-END
// GOLDEN-X86_64-BEGIN
const GOLDEN_MACOS_X86_64: &[(&str, u64)] = &[
    ("dynamic/44100/idle/b32", 0x1804b6ca5248a9dc),
    ("dynamic/44100/idle/b64", 0x20a4c35096d93d05),
    ("dynamic/44100/idle/b512", 0x8ce4745a0e119166),
    ("dynamic/44100/idle/b0", 0x4f0a469c9b871ee2),
    ("dynamic/44100/heavy/b32", 0xf38faa477fb684d4),
    ("dynamic/44100/heavy/b64", 0x2b71e49eb38aaab0),
    ("dynamic/44100/heavy/b512", 0x15fc11cf46f60205),
    ("dynamic/44100/heavy/b0", 0x04d076e72e1d2fea),
    ("dynamic/44100/relative/b32", 0x64481a963c5ccb66),
    ("dynamic/44100/relative/b64", 0x07f005cac562f680),
    ("dynamic/44100/relative/b512", 0x4bfe370394043f95),
    ("dynamic/44100/relative/b0", 0x241b1c462a6594f3),
    ("dynamic/44100/auto/b32", 0x741ac7a8bdb32f43),
    ("dynamic/44100/auto/b64", 0xa4327da61667c763),
    ("dynamic/44100/auto/b512", 0x963987e2b3361bf3),
    ("dynamic/44100/auto/b0", 0xb63ac61d08a4f26c),
    ("dynamic/44100/modern/b32", 0x6f71446103faec61),
    ("dynamic/44100/modern/b64", 0x37f02ad1269cd7b9),
    ("dynamic/44100/modern/b512", 0xf8357c1081213ff5),
    ("dynamic/44100/modern/b0", 0x442d37f54d2f8abb),
    ("dynamic/44100/classic/b32", 0xd9b3e50d8615b439),
    ("dynamic/44100/classic/b64", 0xab583bbc7e9f8172),
    ("dynamic/44100/classic/b512", 0x397886ca03722e29),
    ("dynamic/44100/classic/b0", 0x3081192d8fd73c9e),
    ("dynamic/44100/keyed/b32", 0xf038d08adeb0f9f0),
    ("dynamic/44100/keyed/b64", 0x67e69002b454be60),
    ("dynamic/44100/keyed/b512", 0xc0bfbfe79817760a),
    ("dynamic/44100/keyed/b0", 0xf4cf98f416e75178),
    ("dynamic/48000/idle/b32", 0x51e855a36d66d917),
    ("dynamic/48000/idle/b64", 0xeefff7323196a476),
    ("dynamic/48000/idle/b512", 0x2f02e7a7dff2bf43),
    ("dynamic/48000/idle/b0", 0x1edd2eec66c6dc7e),
    ("dynamic/48000/heavy/b32", 0x270e81b4bf09095e),
    ("dynamic/48000/heavy/b64", 0xd6858e3253a77fa8),
    ("dynamic/48000/heavy/b512", 0x4a3356946a2a8a35),
    ("dynamic/48000/heavy/b0", 0x2be64177dde7657a),
    ("dynamic/48000/relative/b32", 0x4f8a69b1a9e314ca),
    ("dynamic/48000/relative/b64", 0x3c06abde248b600f),
    ("dynamic/48000/relative/b512", 0xcddee96786fa1605),
    ("dynamic/48000/relative/b0", 0x13ae5109d9cc026c),
    ("dynamic/48000/auto/b32", 0x6e1616a1892d02ba),
    ("dynamic/48000/auto/b64", 0x35dac215da188720),
    ("dynamic/48000/auto/b512", 0xa6ca922b6e6284a0),
    ("dynamic/48000/auto/b0", 0x432aeda0ee61ada4),
    ("dynamic/48000/modern/b32", 0x5c99532769de98de),
    ("dynamic/48000/modern/b64", 0x653d19c8219fe966),
    ("dynamic/48000/modern/b512", 0x1746adf61ebb9f73),
    ("dynamic/48000/modern/b0", 0x70b09998d13b4dcf),
    ("dynamic/48000/classic/b32", 0x08f94d51fc16e268),
    ("dynamic/48000/classic/b64", 0x2dbc35d5ffa5f2b4),
    ("dynamic/48000/classic/b512", 0xe090ddf8e415776a),
    ("dynamic/48000/classic/b0", 0xb402add7b8df30c4),
    ("dynamic/48000/keyed/b32", 0xc840af0e02973fcc),
    ("dynamic/48000/keyed/b64", 0x4db45d6321f42510),
    ("dynamic/48000/keyed/b512", 0x208e47d2dfed7647),
    ("dynamic/48000/keyed/b0", 0x7b3a7f5d2869c83a),
    ("dynamic/96000/idle/b32", 0x78a1f26fa63e3c4c),
    ("dynamic/96000/idle/b64", 0x639b761d65d8f92b),
    ("dynamic/96000/idle/b512", 0x019537bfa2b89eea),
    ("dynamic/96000/idle/b0", 0x22a64f5f72f636a9),
    ("dynamic/96000/heavy/b32", 0x583f9914360ff822),
    ("dynamic/96000/heavy/b64", 0x055930eec4e0f755),
    ("dynamic/96000/heavy/b512", 0x8d882aa456bae67f),
    ("dynamic/96000/heavy/b0", 0x220184cec4c422a2),
    ("dynamic/96000/relative/b32", 0x115be77807671dd3),
    ("dynamic/96000/relative/b64", 0xcd83f4d62f84ccdc),
    ("dynamic/96000/relative/b512", 0x625875b5706674b3),
    ("dynamic/96000/relative/b0", 0x1c57203a8aaf5d6d),
    ("dynamic/96000/auto/b32", 0x5a66636abcdb3d8e),
    ("dynamic/96000/auto/b64", 0x87636e57fd26d98a),
    ("dynamic/96000/auto/b512", 0x049353a076c91b65),
    ("dynamic/96000/auto/b0", 0x36eee051296216c7),
    ("dynamic/96000/modern/b32", 0x8064363f70c4b3b1),
    ("dynamic/96000/modern/b64", 0xa63f2b3b544513e5),
    ("dynamic/96000/modern/b512", 0xc875fca966d7086f),
    ("dynamic/96000/modern/b0", 0x6a082c19bb9902fa),
    ("dynamic/96000/classic/b32", 0x3ac1ce2a45e476f6),
    ("dynamic/96000/classic/b64", 0xbffe84de774fbe5b),
    ("dynamic/96000/classic/b512", 0xa28d498225170e50),
    ("dynamic/96000/classic/b0", 0x7594a1da5e0af242),
    ("dynamic/96000/keyed/b32", 0x1b9f8c6d3c994614),
    ("dynamic/96000/keyed/b64", 0x1286c44dbfcd07c7),
    ("dynamic/96000/keyed/b512", 0x453fee7c1548c1af),
    ("dynamic/96000/keyed/b0", 0x584d92acd0e99c34),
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

fn set(m: &mut DynamicEq, id: &str, v: f32) {
    let i = DynamicEq::param_index(id).unwrap_or_else(|| panic!("unknown {id}"));
    m.set_param(i, v);
}

/// A preset is a list of parameter settings; `{b}` in an id is every band 1..=32.
fn apply(m: &mut DynamicEq, preset: &[(&str, f32)]) {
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

const HEAVY: [(&str, f32); 10] = [
    ("b{b}On", 1.0),
    ("b{b}Gain", 3.0),
    ("b{b}Dyn", 1.0),
    ("b{b}Thresh", -40.0),
    ("b{b}Range", -12.0),
    ("b{b}Lookahead", 5.0),
    ("b{b}Transient", 50.0),
    ("lookaheadOn", 1.0),
    ("lookaheadMs", 5.0),
    ("b{b}Q", 1.0),
];

fn preset(name: &str) -> Vec<(&'static str, f32)> {
    let mut p: Vec<(&'static str, f32)> = Vec::new();
    match name {
        "idle" => {}
        "heavy" => p.extend_from_slice(&HEAVY),
        "relative" => {
            p.extend_from_slice(&HEAVY[..5]);
            p.extend_from_slice(&[("b{b}Relative", 60.0), ("b{b}RelFree", 1.0), ("b{b}RelFreq", 2500.0), ("b{b}RelQ", 0.8)]);
            // Every third band compares against the broadband level instead.
            for id in ["b3RelFree", "b6RelFree", "b9RelFree", "b12RelFree", "b15RelFree", "b18RelFree", "b21RelFree", "b24RelFree", "b27RelFree", "b30RelFree"] {
                p.push((id, 0.0));
            }
            p.extend_from_slice(&[("b2RelSource", 1.0), ("b4RelSource", 2.0), ("b5RelSource", 3.0), ("b7RelSource", 4.0)]);
        }
        "auto" => {
            p.extend_from_slice(&HEAVY[..5]);
            p.extend_from_slice(&[("b{b}Auto", 1.0), ("b{b}Knee", 6.0)]);
        }
        "modern" => {
            p.extend_from_slice(&HEAVY[..5]);
            p.extend_from_slice(&[
                ("b{b}BelowOn", 1.0),
                ("b{b}BelowRange", 6.0),
                ("b{b}BelowRatio", 0.5),
                ("b{b}AboveOn", 1.0),
                ("b{b}AboveRange", -9.0),
                ("b{b}AboveRatio", 0.8),
                ("b{b}Knee", 4.0),
                ("b{b}Thresh", -30.0),
            ]);
        }
        "classic" => {
            p.extend_from_slice(&HEAVY[..5]);
            p.extend_from_slice(&[("b{b}Action", 1.0), ("b{b}Range", 9.0), ("b{b}Knee", 3.0), ("b{b}Attack", 2.0), ("b{b}Release", 60.0)]);
            p.extend_from_slice(&[("b2Placement", 1.0), ("b3Placement", 2.0), ("b4Placement", 3.0), ("b5Placement", 4.0), ("b6Placement", 5.0)]);
            p.extend_from_slice(&[("b7Source", 1.0), ("b8Source", 2.0), ("b9Source", 3.0), ("b10Source", 4.0), ("b11DetLink", 0.0), ("b11DetFreq", 300.0), ("b11DetQ", 3.0)]);
            p.extend_from_slice(&[("b12Pan", 50.0), ("b13Type", 1.0), ("b14Type", 2.0), ("b15Solo", 0.0)]);
        }
        "keyed" => {
            p.extend_from_slice(&HEAVY[..5]);
            p.extend_from_slice(&[("b{b}Source", 5.0), ("b2RelSource", 5.0), ("b2Relative", 50.0), ("b3Source", 0.0)]);
        }
        _ => panic!("unknown preset {name}"),
    }
    p
}

fn moves(name: &str) -> Vec<(&'static str, f32)> {
    match name {
        "idle" => vec![("b1Gain", 4.0), ("b2Freq", 300.0), ("b3On", 0.0), ("b4On", 1.0), ("b4Dyn", 1.0), ("b4Thresh", -50.0)],
        _ => vec![("b1Gain", -3.0), ("b2Freq", 900.0), ("b3Q", 0.7), ("b4On", 0.0), ("b5Thresh", -20.0), ("b6Dyn", 0.0), ("lookaheadOn", 0.0), ("b{b}Lookahead", 0.0)],
    }
}

fn render(sr: f64, block: usize, preset_name: &str) -> u64 {
    let mut m = DynamicEq::default();
    apply(&mut m, &preset(preset_name));
    m.prepare(sr as f32, 512);
    let keyed = preset_name == "keyed";
    let n = (0.4 * sr) as usize;
    let x = signal(n, 51, sr);
    let y = signal(n, 52, sr);
    let kx = signal(n, 53, sr);
    let ky = signal(n, 54, sr);
    let (mut l, mut r) = (x.clone(), y.clone());
    let mut h = Fnv::new();
    let mut view = [0.0f32; 96];
    let mut moved = false;
    for (s, e) in blocks(n, block) {
        if !moved && s >= n / 3 {
            moved = true;
            apply(&mut m, &moves(preset_name));
        }
        if keyed {
            m.process_keyed(&mut l[s..e], &mut r[s..e], &kx[s..e], &ky[s..e]);
        } else {
            m.process(&mut l[s..e], &mut r[s..e]);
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
    let tail = (0.3 * sr) as usize;
    let (mut a, mut b) = (vec![0.0f32; tail], vec![0.0f32; tail]);
    for (s, e) in blocks(tail, block) {
        m.process(&mut a[s..e], &mut b[s..e]);
        let k = m.view(&mut view);
        h.f32s(&view[..k]);
    }
    h.f32s(&a);
    h.f32s(&b);
    h.u64(m.latency() as u64);
    h.0
}

const PRESETS: [&str; 7] = ["idle", "heavy", "relative", "auto", "modern", "classic", "keyed"];

#[test]
fn dynamic_render_digests() {
    let mut g = Golden::new();
    for sr in [44_100.0, 48_000.0, 96_000.0] {
        for name in PRESETS {
            for block in [32usize, 64, 512, 0] {
                g.check(&format!("dynamic/{sr}/{name}/b{block}"), render(sr, block, name));
            }
        }
    }
    g.finish();
}
