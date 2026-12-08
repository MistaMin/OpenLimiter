//! The rejoin after a completed switch, held to 703dab6 itself: any write sequence that 703dab6
//! renders is a reference. Seeded sequences of bursts of Zero Latency, band count, slope and other
//! writes, the bursts far enough apart for every switch to have ended; the stretch before each next
//! burst and the end are digested (every output sample, and `latency()` at the stretch's end) and
//! compared with the digests that 703dab6's `src/lib.rs` gives for the same sequence.
use multiband::{Multiband, MAX_BANDS, PARAMS, P_BAND_COUNT, P_XOVER_SLOPE, P_ZERO_LATENCY};
use olm_api::Module;

/// Made with 703dab6's `src/lib.rs` (and this file), by `the_rejoin_is_703dab6s -- --nocapture`.
const AT_703DAB6: &[u64] = &[
    0x5e4ca25755bf4ee0,
    0xcb82dcbc71e8c43d,
    0xe5709171abef12dc,
    0xf6b6cdfacd2d6237,
    0xe724bf3c8b28a2e4,
    0xf45ea4eab496884a,
    0x71b153be69252881,
    0x25818c502f5e44e2,
    0x584c347232afac14,
    0xfd2f68082aa0eecc,
    0x1d2ec92d53841b18,
    0x67f9554ac12b1046,
    0x40ed982bb6f77e81,
    0x1b6d7540defd90ed,
    0x579461ba2c8ebfaa,
    0xdad9881958711224,
    0x6a9208f262954a2c,
    0x96f41759436bba81,
    0x582c133c79e7d776,
    0x1fcf76a3ecd62b46,
    0x58175af23bdb43dc,
    0x41ea70fa246d5176,
    0x17275b3c9389f35a,
    0x37f598c4731edadc,
    0x29a22fa1816aecc7,
    0xe1098834d0b8f2b5,
    0x38baf0d0794a4683,
    0xb8065c0000b9d2c6,
    0x278877c9a57c71df,
    0xcd917963408dca2b,
    0xa7d260d55fa968ae,
    0x17533fe449186232,
    0xc9e7f5cd683d0a44,
    0xd0555aa3b5d89e94,
    0x31493f31d43c3445,
    0x0f4ab4f7df24fd40,
    0x42f7ed293ba01c95,
    0xa62baded810da321,
    0x89d0299207a2f35c,
    0x58c723fa2008f431,
    0xd1678f66a6f17353,
    0xef7d78cca5ebcd99,
    0x6acce28eabf0c3ee,
    0x4bb00b89f2b42f7c,
    0x4b4a1bd35222ef22,
    0xcc16a6c1ddb2db2e,
    0x4717ee73e337396c,
    0x056dd621ccad61b3,
    0xc8484905299c5cd2,
    0x0b9d9bdfa7388de6,
    0x838ab00283dbfa6e,
    0x3184f9ec5e41de2c,
    0xdd971b893197cb45,
    0xd7a486c061ec96e6,
    0x1fc876dfbebf38cc,
    0xaf43601e21b5eb9e,
    0xf4b8bc127443ea88,
    0xa020282681b7b501,
    0xa6ab9d1addd7c887,
    0xe4579d73181b659e,
    0x3fdd8991e5d9abe0,
    0xf989eb4866e7f2cc,
    0x8ade16c96206e33b,
    0x81386587d83cd048,
    0x8be1fcd38e306d1a,
    0x4a3073150f59f0f8,
    0x620c6056e2a05aae,
    0xeca5d9cdde0a0d62,
    0xdda625e7cb46f9ba,
    0xc9fe2214c95a8fbe,
    0xfd07fea11515e047,
    0x612a2a90200392a2,
    0x1cae395cc9e25e2c,
    0x1d139c91ae8db104,
    0x10c28e3c53fe348d,
    0x99894c151df93f9f,
    0x875fdf2ee61eb548,
    0x489452dfa8e22b6b,
    0xa6dab0c86d3cfead,
    0xb2ae8ac282ebfa34,
    0x687a3ac5fc7c3c9d,
    0x9ad931b8a44ce4f5,
    0x0d39788413a796cc,
    0x313b4768b7bba7e4,
    0xc58ec9b0cddd4b47,
    0x5990e38b9629aa42,
    0xb65c52076c328cc7,
    0xc0a13359a69c44db,
    0x4045761ae92a2d96,
    0x21b1570c7ef66609,
    0x35ab27eb7b4236f0,
    0x3324131c59b7e51b,
    0xd159eec887dcffe4,
    0xb805173cb5ae7fc3,
    0xd6c5f582b7cfc5a7,
    0x6f3db0f9ef99c018,
    0x005a59817166a56a,
    0x16125272af910b20,
    0x1ad3f9ec3d20d806,
    0xc28c92cf34c1efdd,
    0xbee85a3ab71886ca,
    0x7a363b9c4b0e1010,
    0x57cef7d66645e66c,
    0xc186ef2b901255b3,
    0xc43f1cc4106bd7a0,
    0x7055286c734daae0,
    0xcde0b32ce48a7903,
    0xf5554b65662290cc,
    0x97c155bcab8f468b,
    0x4f8b2b387dfcee0e,
    0x7394a8d9c9b02690,
    0xddf1eaefa148d0a2,
    0xa71e84d4dd735dcc,
    0x1a420a304d088167,
    0x03359778b5037b96,
    0xbc00f44f597d0d35,
    0x65ae66aa3ceb4455,
    0x7d7799ef040b515e,
    0x5678dbb29879cbbf,
    0x955ab96141434d97,
];

const SEQUENCES: usize = 120;
const BLOCKS: &[usize] = &[1, 7, 64, 3, 256, 33, 128];

struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f32) as usize).min(n - 1)
    }
}

fn param(id: &str) -> usize {
    PARAMS.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no parameter {id}"))
}

fn programme(n: usize, rate: f32, right: bool) -> Vec<f32> {
    const TONES: [f64; 8] = [137.0, 293.0, 521.0, 953.0, 1789.0, 3371.0, 6173.0, 9_777.0];
    (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            TONES.iter().enumerate().map(|(k, hz)| 0.06 * (std::f64::consts::TAU * hz * t + k as f64 * if right { 2.3 } else { 1.7 }).sin()).sum::<f64>() as f32
        })
        .collect()
}

fn fnv(hash: &mut u64, bits: u32) {
    for byte in bits.to_le_bytes() {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// Sequence `index`: its digest.
fn digest(index: usize) -> u64 {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ (index as u64 + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9));
    let rate = [44_100.0f32, 48_000.0, 96_000.0][rng.below(3)];
    let linear = rng.unit() < 0.5;
    let ms = |x: f32| (x * 1e-3 * rate) as usize;
    let mut m = Multiband::default();
    m.set_linear_phase(linear);
    if rng.unit() < 0.5 {
        for band in 1..=MAX_BANDS {
            m.set_param(param(&format!("b{band}.comp.threshold")), -40.0);
            m.set_param(param(&format!("b{band}.comp.ratio")), 8.0);
        }
    }
    let far = 1 + rng.below(MAX_BANDS);
    m.set_param(param(&format!("b{far}.gate.lookahead")), 8.0);
    m.set_param(P_ZERO_LATENCY, rng.below(2) as f32);
    m.set_param(P_BAND_COUNT, rng.below(MAX_BANDS) as f32);
    m.set_param(P_XOVER_SLOPE, rng.below(3) as f32);
    m.prepare(rate, 256);

    // Bursts of one to three writes 0 to 30 ms apart, each 400 ms after the last write before it.
    let mut writes = Vec::new();
    let mut stretches = Vec::new();
    let mut at = ms(200.0);
    for _ in 0..3 {
        for k in 0..1 + rng.below(3) {
            if k > 0 {
                at += ms(rng.unit() * 30.0);
            }
            let write = match rng.below(4) {
                0 => (P_ZERO_LATENCY, rng.below(2) as f32),
                1 => (P_BAND_COUNT, rng.below(MAX_BANDS) as f32),
                2 => (P_XOVER_SLOPE, rng.below(3) as f32),
                _ => (param(&format!("b{}.comp.lookahead", 1 + rng.below(MAX_BANDS))), rng.unit() * 10.0),
            };
            writes.push((at, write.0, write.1));
        }
        at += ms(400.0);
        stretches.push((at - ms(40.0), at));
    }
    let n = at;
    let mut out = [programme(n, rate, false), programme(n, rate, true)];
    let [left, right] = &mut out;
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let (mut start, mut k, mut next) = (0, 0, 0);
    while start < n {
        while next < writes.len() && writes[next].0 <= start {
            m.set_param(writes[next].1, writes[next].2);
            next += 1;
        }
        let mut end = start + BLOCKS[k % BLOCKS.len()].min(n - start);
        if next < writes.len() {
            end = end.min(writes[next].0);
        }
        for &(_, to) in &stretches {
            if start < to && to < end {
                end = to;
            }
        }
        m.process(&mut left[start..end], &mut right[start..end]);
        for &(from, to) in &stretches {
            for i in start.max(from)..end.min(to) {
                fnv(&mut hash, left[i].to_bits());
                fnv(&mut hash, right[i].to_bits());
            }
            if end == to {
                fnv(&mut hash, m.latency() as u32);
            }
        }
        start = end;
        k += 1;
    }
    hash
}

#[test]
fn the_rejoin_is_703dab6s() {
    let count = if cfg!(debug_assertions) { 24 } else { SEQUENCES };
    let got: Vec<u64> = (0..count).map(digest).collect();
    if AT_703DAB6.is_empty() {
        println!("{}", got.iter().map(|d| format!("    {d:#018x},")).collect::<Vec<_>>().join("\n"));
    }
    assert_eq!(AT_703DAB6.len(), SEQUENCES, "one digest for each sequence");
    let wrong: Vec<usize> = (0..count).filter(|&i| got[i] != AT_703DAB6[i]).collect();
    assert!(wrong.is_empty(), "not as at 703dab6: sequences {wrong:?}");
}

/// Made with 703dab6's `src/lib.rs` (and this file), by `after_the_one_sequence_off_the_figure -- --nocapture`.
const NAMED_AT_703DAB6: &[u64] = &[
    0xb82bdb1d40f5b437,
    0x601b68de70630513,
    0xb82bdb1d40f5b437,
    0x601b68de70630513,
    0xb82bdb1d40f5b437,
    0x601b68de70630513,
    0xb82bdb1d40f5b437,
    0x601b68de70630513,
    0x351ffcb95342dcc5,
    0x1c38f8b87f76617e,
    0x351ffcb95342dcc5,
    0x1c38f8b87f76617e,
    0x351ffcb95342dcc5,
    0x1c38f8b87f76617e,
    0x351ffcb95342dcc5,
    0x1c38f8b87f76617e,
    0x3821b22ac07caebf,
    0xa97660626fdc2ada,
    0x3821b22ac07caebf,
    0xa97660626fdc2ada,
    0x3821b22ac07caebf,
    0xa97660626fdc2ada,
    0x3821b22ac07caebf,
    0xa97660626fdc2ada,
    0x9cc20f34746d9955,
    0xdecef9935a5cde94,
    0x9cc20f34746d9955,
    0xdecef9935a5cde94,
    0x9cc20f34746d9955,
    0xdecef9935a5cde94,
    0x9cc20f34746d9955,
    0xdecef9935a5cde94,
    0x1d4e3a980bcf12ad,
    0xbb5c121c36bc0e49,
    0x1d4e3a980bcf12ad,
    0xbb5c121c36bc0e49,
    0x1d4e3a980bcf12ad,
    0xbb5c121c36bc0e49,
    0x1d4e3a980bcf12ad,
    0xbb5c121c36bc0e49,
];

/// The one sequence that is heard off the figure for a while (Zero Latency on, then off and one band
/// less, the band taken away looking furthest ahead), under hard compression: what follows it is
/// 703dab6's, bit for bit, also after one more write. Both crossovers, blocks of 32 to 2048, the
/// second write 0 to 384 samples after the first.
fn named(index: usize) -> u64 {
    let rate = 48_000.0;
    let linear = index % 2 == 1;
    let block = [32usize, 64, 256, 2048][index / 2 % 4];
    let later = index / 8 * 96;
    let ms = |x: f32| (x * 1e-3 * rate) as usize;
    let mut m = Multiband::default();
    m.set_linear_phase(linear);
    for band in 1..=MAX_BANDS {
        m.set_param(param(&format!("b{band}.comp.threshold")), -40.0);
        m.set_param(param(&format!("b{band}.comp.ratio")), 8.0);
    }
    m.set_param(P_BAND_COUNT, 2.0);
    m.set_param(param("b3.comp.lookahead"), 8.0);
    m.set_param(P_ZERO_LATENCY, 0.0);
    m.prepare(rate, 2048);
    let at = ms(250.0);
    let writes = [(at, P_ZERO_LATENCY, 1.0), (at + later, P_ZERO_LATENCY, 0.0), (at + later, P_BAND_COUNT, 1.0), (at + later + ms(400.0), P_ZERO_LATENCY, 1.0)];
    let stretches = [(at + later + ms(360.0), at + later + ms(400.0)), (at + later + ms(760.0), at + later + ms(800.0))];
    let n = stretches[1].1;
    let mut out = [programme(n, rate, false), programme(n, rate, true)];
    let [left, right] = &mut out;
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let (mut start, mut next) = (0, 0);
    while start < n {
        while next < writes.len() && writes[next].0 <= start {
            m.set_param(writes[next].1, writes[next].2);
            next += 1;
        }
        let mut end = (start + block).min(n);
        if next < writes.len() {
            end = end.min(writes[next].0);
        }
        for &(_, to) in &stretches {
            if start < to && to < end {
                end = to;
            }
        }
        m.process(&mut left[start..end], &mut right[start..end]);
        for &(from, to) in &stretches {
            for i in start.max(from)..end.min(to) {
                fnv(&mut hash, left[i].to_bits());
                fnv(&mut hash, right[i].to_bits());
            }
            if end == to {
                fnv(&mut hash, m.latency() as u32);
            }
        }
        start = end;
    }
    hash
}

#[test]
fn after_the_one_sequence_off_the_figure() {
    let got: Vec<u64> = (0..40).map(named).collect();
    if NAMED_AT_703DAB6.is_empty() {
        println!("{}", got.iter().map(|d| format!("    {d:#018x},")).collect::<Vec<_>>().join("\n"));
    }
    assert_eq!(NAMED_AT_703DAB6.len(), got.len(), "one digest for each case");
    let wrong: Vec<usize> = (0..got.len()).filter(|&i| got[i] != NAMED_AT_703DAB6[i]).collect();
    assert!(wrong.is_empty(), "not as at 703dab6: cases {wrong:?}");
}
