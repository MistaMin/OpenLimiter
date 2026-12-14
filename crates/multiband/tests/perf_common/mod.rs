//! Shared by `perf_bit_exact` and `perf_bench`: a programme made without any library call (so its
//! bits are the same on every platform), the settings both use, and the digest.
#![allow(dead_code)]

use multiband::{Multiband, PARAMS, P_BAND_COUNT};
use olm_api::Module;

pub struct Lcg(pub u32);

impl Lcg {
    pub fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }

    /// 0 to 1.
    pub fn unit(&mut self) -> f32 {
        self.next() as f32 / (1u32 << 24) as f32
    }
}

/// Noise with a low and a middle part, in bursts: full, falling, silent, quiet.
pub fn programme(n: usize, seed: u32) -> Vec<f32> {
    let mut rng = Lcg(seed);
    let (mut low, mut mid) = (0.0f32, 0.0f32);
    (0..n)
        .map(|i| {
            let white = rng.unit() - 0.5;
            low += (white - low) * 0.05;
            mid += (white - mid) * 0.4;
            let phase = i % 6000;
            let level = if phase < 2500 {
                1.0
            } else if phase < 4500 {
                1.0 - (phase - 2500) as f32 / 2000.0
            } else if phase < 5200 {
                0.0
            } else {
                0.25
            };
            (5.0 * low + mid + 0.25 * white) * level
        })
        .collect()
}

pub fn param(id: &str) -> usize {
    PARAMS.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no parameter {id}"))
}

pub fn at_top(ends: &[&str]) -> Vec<(usize, f32)> {
    PARAMS.iter().enumerate().filter(|(_, p)| ends.iter().any(|end| p.id.ends_with(end))).map(|(i, p)| (i, p.max)).collect()
}

/// Six bands, every section and the limiter on.
pub fn all_on() -> Vec<(usize, f32)> {
    let mut setup = at_top(&[".on"]);
    setup.push((P_BAND_COUNT, 5.0));
    setup
}

/// `all_on` with every decompressor's ceiling on (true peak, its default type); `lift` raises
/// the input 12 dB, so that the ceilings work hard.
pub fn true_peak_on(lift: bool) -> Vec<(usize, f32)> {
    let mut setup = all_on();
    setup.extend(PARAMS.iter().enumerate().filter(|(_, p)| p.id.ends_with(".ceilingOn")).map(|(i, _)| (i, 1.0)));
    if lift {
        setup.push((param("input"), 12.0));
    }
    setup
}

/// `all_on` with Auto Attack and Auto Release everywhere.
pub fn all_on_auto() -> Vec<(usize, f32)> {
    let mut setup = at_top(&[".on", ".autoAttack", ".autoRelease"]);
    setup.push((P_BAND_COUNT, 5.0));
    setup
}

/// The dearest takeover: `all_on`, every look-ahead and hold at its top, RMS detectors (their
/// level falls smoothly when the programme stops, which fills the level hold queues).
pub fn dearest_takeover() -> Vec<(usize, f32)> {
    let mut setup = at_top(&[".on", ".lookahead", "Hold"]);
    setup.extend(PARAMS.iter().enumerate().filter(|(_, p)| p.id.ends_with(".detector")).map(|(i, _)| (i, 1.0)));
    setup.push((P_BAND_COUNT, 5.0));
    setup
}

pub fn module(linear: bool, setup: &[(usize, f32)], rate: f32, max_block: usize) -> Multiband {
    let mut module = Multiband::default();
    module.set_linear_phase(linear);
    for &(index, value) in setup {
        module.set_param(index, value);
    }
    module.prepare(rate, max_block);
    module
}

/// FNV-1a, 64 bits.
pub struct Fnv(pub u64);

impl Fnv {
    pub fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    pub fn u32(&mut self, value: u32) {
        for byte in value.to_le_bytes() {
            self.0 ^= u64::from(byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    pub fn f32s(&mut self, values: &[f32]) {
        for value in values {
            self.u32(value.to_bits());
        }
    }

    /// A block's output and the figure after it.
    pub fn audio(&mut self, module: &Multiband, left: &[f32], right: &[f32]) {
        self.f32s(left);
        self.f32s(right);
        self.u32(module.latency() as u32);
    }

    /// Everything else the module says after a block.
    pub fn said(&mut self, module: &Multiband) {
        let meters = module.meters();
        self.u32(meters.reduction_db.to_bits());
        self.f32s(&meters.band_reduction_db);
        let mut view = [0.0f32; multiband::view::LEN];
        let got = module.view(&mut view);
        self.u32(got as u32);
        self.f32s(&view);
        self.u32(module.lift_db().to_bits());
    }
}

/// A write at a sample: (sample, parameter, value). `RESET` as the parameter calls `reset`.
pub type WriteAt = (usize, usize, f32);
pub const RESET: usize = usize::MAX;

/// Plays `left`/`right` in blocks of these sizes in turn, a block cut short only to start on a
/// write's sample, and digests every block. `key`: the blocks go through `process_keyed`.
pub fn play(module: &mut Multiband, blocks: &[usize], writes: &[WriteAt], left: &mut [f32], right: &mut [f32], key: Option<(&[f32], &[f32])>) -> [u64; 2] {
    let (mut audio, mut said) = (Fnv::new(), Fnv::new());
    let (mut start, mut turn, mut next) = (0, 0, 0);
    while start < left.len() {
        while let Some(&(at, index, value)) = writes.get(next) {
            if at > start {
                break;
            }
            if index == RESET {
                module.reset();
            } else {
                module.set_param(index, value);
            }
            next += 1;
        }
        let mut end = (start + blocks[turn % blocks.len()]).min(left.len());
        if let Some(&(at, _, _)) = writes.get(next) {
            end = end.min(at.max(start + 1));
        }
        turn += 1;
        match key {
            Some((key_left, key_right)) => module.process_keyed(&mut left[start..end], &mut right[start..end], &key_left[start..end], &key_right[start..end]),
            None => module.process(&mut left[start..end], &mut right[start..end]),
        }
        audio.audio(module, &left[start..end], &right[start..end]);
        said.said(module);
        start = end;
    }
    [audio.0, said.0]
}
