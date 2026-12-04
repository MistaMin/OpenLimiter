pub mod crossover;
pub mod linear;
mod params;

use crossover::{Crossover, Slope};
use linear::LinearCrossover;
use olm_api::{Kind, Meters, Module, ParamDesc};

pub use crossover::{MAX_BANDS, MAX_SPLITS};
pub use params::*;

pub mod view {
    use super::{MAX_BANDS, MAX_SPLITS};

    pub const BAND_COUNT: usize = 0;
    pub const SLOPE: usize = 1;
    pub const XOVER: usize = 2;
    pub const SAMPLE_RATE: usize = XOVER + MAX_SPLITS;
    pub const KEY_PRESENT: usize = SAMPLE_RATE + 1;
    pub const PEAK_IN: usize = KEY_PRESENT + 1;
    pub const PEAK_OUT: usize = PEAK_IN + 2;
    pub const LIMITER: usize = PEAK_OUT + 2;
    pub const BANDS: usize = LIMITER + SECTION_STRIDE;

    pub const GAIN: usize = 0;
    pub const LEVEL: usize = 2;
    pub const ACTIVE: usize = 4;
    pub const SECTION_STRIDE: usize = 5;
    pub const BAND_GAIN: usize = 0;
    pub const BAND_LEVEL: usize = 1;
    pub const BAND_SECTION_BASE: usize = 2;
    pub const BAND_STRIDE: usize = BAND_SECTION_BASE + super::BAND_SECTIONS * SECTION_STRIDE;
    pub const LEN: usize = BANDS + MAX_BANDS * BAND_STRIDE;

    pub const fn band(band: usize) -> usize {
        BANDS + band * BAND_STRIDE
    }

    pub const fn section(band: usize, section: usize) -> usize {
        self::band(band) + BAND_SECTION_BASE + section * SECTION_STRIDE
    }
}

fn band_modules() -> [Box<dyn Module>; BAND_SECTIONS] {
    [
        Box::new(dynamics::Gate::default()),
        Box::new(dynamics::Compressor::default()),
        Box::new(dyn_deexpand::DeExpander::default()),
        Box::new(dyn_decompress::Decompressor::default()),
    ]
}

fn max_latency_samples(sample_rate: f32) -> usize {
    (42.0 * 1e-3 * sample_rate).ceil() as usize + dyn_decompress::TP_DELAY
}

const FADE_MS: f32 = 10.0;
const DIP_MS: f32 = 5.0;

#[derive(Default)]
struct Delay {
    buf: Vec<f32>,
    pos: usize,
}

impl Delay {
    fn alloc(&mut self, len: usize) {
        self.buf = vec![0.0; len.max(1)];
        self.pos = 0;
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }

    #[inline]
    fn push(&mut self, x: f32, delay: usize) -> f32 {
        let n = self.buf.len();
        if n == 0 || delay == 0 {
            return x;
        }
        self.buf[self.pos] = x;
        let out = self.buf[(self.pos + n - delay.min(n - 1)) % n];
        self.pos = (self.pos + 1) % n;
        out
    }
}

struct Section {
    module: Box<dyn Module>,
    on: bool,
    fade: f32,
    dry: [Delay; 2],
}

impl Section {
    fn new(module: Box<dyn Module>) -> Self {
        Self { module, on: false, fade: 0.0, dry: Default::default() }
    }
}

struct BandState {
    sections: [Section; BAND_SECTIONS],
    gain: f32,
    gain_target: f32,
    solo: bool,
    mute: bool,
    bypass: bool,
    bypass_fade: f32,
    aud: f32,
    align: [Delay; 2],
    dry_band: [Delay; 2],
}

impl BandState {
    fn new() -> Self {
        let sections: [Section; BAND_SECTIONS] = band_modules().into_iter().map(Section::new).collect::<Vec<_>>().try_into().ok().expect("4 sections");
        Self {
            sections,
            gain: 1.0,
            gain_target: 1.0,
            solo: false,
            mute: false,
            bypass: false,
            bypass_fade: 0.0,
            aud: 1.0,
            align: Default::default(),
            dry_band: Default::default(),
        }
    }

    fn latency(&self) -> usize {
        self.sections.iter().map(|section| section.module.latency()).sum()
    }
}

pub struct Multiband {
    values: [f32; PARAM_COUNT],
    crossover: Crossover,
    /// The linear-phase crossover, when it takes the place of `crossover` (`set_linear_phase`).
    linear: Option<Box<LinearCrossover>>,
    bands: [BandState; MAX_BANDS],
    limiter: Section,
    in_gain: f32,
    in_gain_target: f32,
    out_gain: f32,
    out_gain_target: f32,
    smooth: f32,
    fade_step: f32,
    sample_rate: f32,
    max_block: usize,
    band_l: [Vec<f32>; MAX_BANDS],
    band_r: [Vec<f32>; MAX_BANDS],
    band_dry_l: Vec<f32>,
    band_dry_r: Vec<f32>,
    sec_dry: [Vec<f32>; 2],
    sum: [Vec<f32>; 2],
    section_view: [f32; 16],
    view_data: [f32; view::LEN],
    zero_want: bool,
    zero: bool,
    bands_want: usize,
    bands_active: usize,
    slope_want: Slope,
    slope_active: Slope,
    dip: f32,
    dip_step: f32,
    key_hold: usize,
}

fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn lin_to_db(value: f32) -> f32 {
    if value > 1e-9 { 20.0 * value.log10() } else { -200.0 }
}

impl Default for Multiband {
    fn default() -> Self {
        let values = PARAMS.map(|param| param.default);
        let bands: [BandState; MAX_BANDS] = std::array::from_fn(|_| BandState::new());
        let mut module = Self {
            values,
            crossover: Crossover::default(),
            linear: None,
            bands,
            limiter: Section::new(Box::new(dynamics::Limiter::default())),
            in_gain: 1.0,
            in_gain_target: 1.0,
            out_gain: 1.0,
            out_gain_target: 1.0,
            smooth: 1.0,
            fade_step: 1.0,
            sample_rate: 48_000.0,
            max_block: 0,
            band_l: std::array::from_fn(|_| Vec::new()),
            band_r: std::array::from_fn(|_| Vec::new()),
            band_dry_l: Vec::new(),
            band_dry_r: Vec::new(),
            sec_dry: Default::default(),
            sum: Default::default(),
            section_view: [0.0; 16],
            view_data: [0.0; view::LEN],
            zero_want: false,
            zero: false,
            bands_want: 4,
            bands_active: 4,
            slope_want: Slope::Db24,
            slope_active: Slope::Db24,
            dip: 1.0,
            dip_step: 1.0,
            key_hold: 0,
        };
        for (index, &value) in values.iter().enumerate() {
            module.set_param(index, value);
        }
        module.apply_topology();
        for band in &mut module.bands {
            band.bypass_fade = if band.bypass { 1.0 } else { 0.0 };
            for section in &mut band.sections {
                section.fade = if section.on { 1.0 } else { 0.0 };
            }
        }
        module.limiter.fade = if module.limiter.on { 1.0 } else { 0.0 };
        module
    }
}

impl Multiband {
    /// Splits the bands with the linear-phase crossover (`linear::LinearCrossover`) instead of the
    /// Linkwitz-Riley one: the bands then add up to the input, `latency()` grows by the
    /// crossover's delay, and no parameter changes. Not a parameter itself: a host of this module
    /// chooses it once. Main thread only (it allocates); off by default.
    pub fn set_linear_phase(&mut self, on: bool) {
        if on == self.linear.is_some() {
            return;
        }
        self.linear = on.then(|| {
            let mut linear = Box::new(LinearCrossover::default());
            for (split, value) in self.values[P_XOVER_BASE..P_XOVER_BASE + MAX_SPLITS].iter().enumerate() {
                linear.set_freq(split, *value);
            }
            if self.max_block > 0 {
                linear.prepare(self.sample_rate);
            }
            linear.set_topology(self.bands_active, self.slope_active);
            linear
        });
    }

    pub fn param(&self, index: usize) -> Option<f32> {
        self.values.get(index).copied()
    }

    fn snap_glides(&mut self) {
        let active = self.bands_active;
        let any_solo = (0..active).any(|band| self.bands[band].solo);
        for band in 0..MAX_BANDS {
            self.bands[band].aud = if any_solo {
                if self.bands[band].solo { 1.0 } else { 0.0 }
            } else if self.bands[band].mute {
                0.0
            } else {
                1.0
            };
        }
        self.dip = 1.0;
        self.in_gain = self.in_gain_target;
        self.out_gain = self.out_gain_target;
        self.key_hold = 0;
        self.view_data[view::KEY_PRESENT] = 0.0;
    }

    fn topology_pending(&self) -> bool {
        self.zero != self.zero_want || self.bands_active != self.bands_want || self.slope_active != self.slope_want
    }

    fn apply_topology(&mut self) {
        self.zero = self.zero_want;
        self.bands_active = self.bands_want;
        self.slope_active = self.slope_want;
        self.crossover.set_topology(self.bands_active, self.slope_active);
        if let Some(linear) = &mut self.linear {
            linear.set_topology(self.bands_active, self.slope_active);
        }
        for band in &mut self.bands {
            for section in &mut band.sections {
                section.module.set_zero_latency(self.zero);
                section.module.reset();
                section.dry[0].clear();
                section.dry[1].clear();
            }
            band.align[0].clear();
            band.align[1].clear();
            band.dry_band[0].clear();
            band.dry_band[1].clear();
        }
        self.limiter.module.set_zero_latency(self.zero);
        self.limiter.module.reset();
        self.limiter.dry[0].clear();
        self.limiter.dry[1].clear();
        self.view_data[view::BAND_COUNT] = self.bands_active as f32;
        self.view_data[view::SLOPE] = self.slope_active as usize as f32;
    }

    fn max_band_latency(&self) -> usize {
        (0..self.bands_active).map(|band| self.bands[band].latency()).max().unwrap_or(0)
    }

    fn total_latency(&self) -> usize {
        self.linear.as_ref().map_or(0, |linear| linear.latency()) + self.max_band_latency() + self.limiter.module.latency()
    }

    fn band_section_view(data: &mut [f32; view::LEN], band: usize, section: usize, gain: [f32; 2], level: [f32; 2], active: bool) {
        let offset = view::section(band, section);
        data[offset + view::GAIN] = gain[0];
        data[offset + view::GAIN + 1] = gain[1];
        data[offset + view::LEVEL] = level[0];
        data[offset + view::LEVEL + 1] = level[1];
        data[offset + view::ACTIVE] = if active { 1.0 } else { 0.0 };
    }

    fn band_summary_view(data: &mut [f32; view::LEN], band: usize, gain_db: f32, level_db: f32) {
        let offset = view::band(band);
        data[offset + view::BAND_GAIN] = gain_db;
        data[offset + view::BAND_LEVEL] = level_db;
    }

    fn limiter_view(data: &mut [f32; view::LEN], gain: [f32; 2], level: [f32; 2], active: bool) {
        data[view::LIMITER + view::GAIN] = gain[0];
        data[view::LIMITER + view::GAIN + 1] = gain[1];
        data[view::LIMITER + view::LEVEL] = level[0];
        data[view::LIMITER + view::LEVEL + 1] = level[1];
        data[view::LIMITER + view::ACTIVE] = if active { 1.0 } else { 0.0 };
    }

    fn run(&mut self, left: &mut [f32], right: &mut [f32], key: Option<[&[f32]; 2]>) {
        let n = left.len();
        if self.dip <= 0.0 && self.topology_pending() {
            self.apply_topology();
        }
        for value in left.iter_mut().chain(right.iter_mut()) {
            if !value.is_finite() {
                *value = 0.0;
            }
        }

        let mut peak_in = [0.0f32; 2];
        for i in 0..n {
            self.in_gain += (self.in_gain_target - self.in_gain) * self.smooth;
            left[i] *= self.in_gain;
            right[i] *= self.in_gain;
            peak_in[0] = peak_in[0].max(left[i].abs());
            peak_in[1] = peak_in[1].max(right[i].abs());
        }

        match &mut self.linear {
            Some(linear) => linear.split_block(left, right, &mut self.band_l, &mut self.band_r),
            None => self.crossover.split_block_no_ref(left, right, &mut self.band_l, &mut self.band_r),
        }

        let max_band_lat = self.max_band_latency();
        self.sum[0][..n].fill(0.0);
        self.sum[1][..n].fill(0.0);

        let active = self.bands_active;
        let any_solo = (0..active).any(|band| self.bands[band].solo);
        let step = self.fade_step;
        let smooth = self.smooth;

        for band_index in 0..MAX_BANDS {
            if band_index >= active {
                for section in 0..BAND_SECTIONS {
                    Self::band_section_view(&mut self.view_data, band_index, section, [0.0; 2], [-200.0; 2], false);
                }
                Self::band_summary_view(&mut self.view_data, band_index, 0.0, -200.0);
                continue;
            }
            let band_lat = self.bands[band_index].latency();
            let align_d = max_band_lat.saturating_sub(band_lat);
            let band_left = &mut self.band_l[band_index][..n];
            let band_right = &mut self.band_r[band_index][..n];
            self.band_dry_l[..n].copy_from_slice(band_left);
            self.band_dry_r[..n].copy_from_slice(band_right);

            let band = &mut self.bands[band_index];
            let aud_target = if any_solo {
                if band.solo { 1.0 } else { 0.0 }
            } else if band.mute {
                0.0
            } else {
                1.0
            };

            let mut net_gain_db = 0.0f32;
            let skip_chain = band.bypass && band.bypass_fade >= 1.0;
            if skip_chain {
                for section in 0..BAND_SECTIONS {
                    Self::band_section_view(&mut self.view_data, band_index, section, [0.0; 2], [-200.0; 2], false);
                }
            } else {
                if !band.bypass && band.bypass_fade >= 1.0 {
                    for section in &mut band.sections {
                        section.module.reset();
                    }
                    band.align[0].clear();
                    band.align[1].clear();
                }
                for section_index in BAND_CHAIN {
                    let section = &mut band.sections[section_index];
                    let latency = section.module.latency();
                    if !section.on && section.fade <= 0.0 {
                        for i in 0..n {
                            band_left[i] = section.dry[0].push(band_left[i], latency);
                            band_right[i] = section.dry[1].push(band_right[i], latency);
                        }
                        Self::band_section_view(&mut self.view_data, band_index, section_index, [0.0; 2], [-200.0; 2], false);
                        continue;
                    }
                    if section.on && section.fade <= 0.0 {
                        section.module.reset();
                    }
                    self.sec_dry[0][..n].copy_from_slice(band_left);
                    self.sec_dry[1][..n].copy_from_slice(band_right);
                    match key {
                        Some([key_left, key_right]) => section.module.process_keyed(band_left, band_right, key_left, key_right),
                        None => section.module.process_keyed(band_left, band_right, &self.sec_dry[0][..n], &self.sec_dry[1][..n]),
                    }
                    let target = if section.on { 1.0 } else { 0.0 };
                    for i in 0..n {
                        let dry_left = section.dry[0].push(self.sec_dry[0][i], latency);
                        let dry_right = section.dry[1].push(self.sec_dry[1][i], latency);
                        if section.fade != target {
                            section.fade = if section.fade < target { (section.fade + step).min(1.0) } else { (section.fade - step).max(0.0) };
                        }
                        if section.fade < 1.0 {
                            band_left[i] = dry_left + (band_left[i] - dry_left) * section.fade;
                            band_right[i] = dry_right + (band_right[i] - dry_right) * section.fade;
                        }
                    }
                    let got = section.module.view(&mut self.section_view);
                    let lift = section.module.lift_db();
                    let reduction = section.module.meters().reduction_db;
                    let (gain, detector) = if got >= 4 {
                        ([self.section_view[0], self.section_view[1]], [self.section_view[2], self.section_view[3]])
                    } else {
                        ([lift - reduction; 2], [-200.0; 2])
                    };
                    let dominant = if gain[0].abs() >= gain[1].abs() { gain[0] } else { gain[1] };
                    net_gain_db += dominant * section.fade;
                    Self::band_section_view(&mut self.view_data, band_index, section_index, gain, detector, true);
                }
            }

            let bypass_target = if band.bypass { 1.0 } else { 0.0 };
            let mut band_peak = 0.0f32;
            for i in 0..n {
                let dry_left = band.dry_band[0].push(self.band_dry_l[i], max_band_lat);
                let dry_right = band.dry_band[1].push(self.band_dry_r[i], max_band_lat);
                band.gain += (band.gain_target - band.gain) * smooth;
                band.aud += (aud_target - band.aud) * smooth;
                if band.bypass_fade != bypass_target {
                    band.bypass_fade = if band.bypass_fade < bypass_target {
                        (band.bypass_fade + step).min(1.0)
                    } else {
                        (band.bypass_fade - step).max(0.0)
                    };
                }
                let (wet_left, wet_right) = if skip_chain {
                    (dry_left, dry_right)
                } else {
                    let aligned_left = band.align[0].push(band_left[i], align_d) * band.gain;
                    let aligned_right = band.align[1].push(band_right[i], align_d) * band.gain;
                    if band.bypass_fade > 0.0 {
                        (
                            aligned_left + (dry_left - aligned_left) * band.bypass_fade,
                            aligned_right + (dry_right - aligned_right) * band.bypass_fade,
                        )
                    } else {
                        (aligned_left, aligned_right)
                    }
                };
                let out_left = wet_left * band.aud;
                let out_right = wet_right * band.aud;
                band_peak = band_peak.max(out_left.abs()).max(out_right.abs());
                self.sum[0][i] += out_left;
                self.sum[1][i] += out_right;
            }
            Self::band_summary_view(&mut self.view_data, band_index, if skip_chain { 0.0 } else { net_gain_db }, lin_to_db(band_peak));
        }

        left.copy_from_slice(&self.sum[0][..n]);
        right.copy_from_slice(&self.sum[1][..n]);

        {
            let section = &mut self.limiter;
            let latency = section.module.latency();
            if !section.on && section.fade <= 0.0 {
                for i in 0..n {
                    left[i] = section.dry[0].push(left[i], latency);
                    right[i] = section.dry[1].push(right[i], latency);
                }
                Self::limiter_view(&mut self.view_data, [0.0; 2], [-200.0; 2], false);
            } else {
                if section.on && section.fade <= 0.0 {
                    section.module.reset();
                }
                self.sec_dry[0][..n].copy_from_slice(left);
                self.sec_dry[1][..n].copy_from_slice(right);
                section.module.process_keyed(left, right, &self.sec_dry[0][..n], &self.sec_dry[1][..n]);
                let target = if section.on { 1.0 } else { 0.0 };
                for i in 0..n {
                    let dry_left = section.dry[0].push(self.sec_dry[0][i], latency);
                    let dry_right = section.dry[1].push(self.sec_dry[1][i], latency);
                    if section.fade != target {
                        section.fade = if section.fade < target { (section.fade + step).min(1.0) } else { (section.fade - step).max(0.0) };
                    }
                    if section.fade < 1.0 {
                        left[i] = dry_left + (left[i] - dry_left) * section.fade;
                        right[i] = dry_right + (right[i] - dry_right) * section.fade;
                    }
                }
                let got = section.module.view(&mut self.section_view);
                let reduction = section.module.meters().reduction_db;
                let (gain, detector) = if got >= 4 {
                    ([self.section_view[0], self.section_view[1]], [self.section_view[2], self.section_view[3]])
                } else {
                    ([-reduction; 2], [-200.0; 2])
                };
                Self::limiter_view(&mut self.view_data, gain, detector, true);
            }
        }

        let mut peak_out = [0.0f32; 2];
        let dip_target = if self.topology_pending() { 0.0 } else { 1.0 };
        for i in 0..n {
            self.out_gain += (self.out_gain_target - self.out_gain) * smooth;
            if self.dip != dip_target {
                self.dip = if self.dip < dip_target { (self.dip + self.dip_step).min(1.0) } else { (self.dip - self.dip_step).max(0.0) };
            }
            let gain = self.out_gain * self.dip;
            left[i] *= gain;
            right[i] *= gain;
            peak_out[0] = peak_out[0].max(left[i].abs());
            peak_out[1] = peak_out[1].max(right[i].abs());
        }
        self.view_data[view::PEAK_IN] = peak_in[0];
        self.view_data[view::PEAK_IN + 1] = peak_in[1];
        self.view_data[view::PEAK_OUT] = peak_out[0];
        self.view_data[view::PEAK_OUT + 1] = peak_out[1];

        for value in left.iter_mut().chain(right.iter_mut()) {
            if value.abs() < 1e-30 {
                *value = 0.0;
            }
        }
    }

    fn note_key(&mut self, key: Option<[&[f32]; 2]>, frames: usize) {
        let heard = key.is_some_and(|[left, right]| left.iter().chain(right.iter()).any(|value| value.abs() > 1e-5));
        self.key_hold = if heard { self.sample_rate as usize } else { self.key_hold.saturating_sub(frames) };
        self.view_data[view::KEY_PRESENT] = if self.key_hold > 0 { 1.0 } else { 0.0 };
    }

    fn process_impl(&mut self, left: &mut [f32], right: &mut [f32], key: Option<[&[f32]; 2]>) {
        if self.max_block == 0 {
            return;
        }
        let n = left.len().min(right.len());
        let mut start = 0;
        while start < n {
            let mut block = (n - start).min(self.max_block);
            if self.topology_pending() && self.dip > 0.0 {
                block = block.min(((self.dip / self.dip_step).ceil() as usize).max(1));
            }
            let block_key = key.map(|[key_left, key_right]| [&key_left[start..start + block], &key_right[start..start + block]]);
            self.run(&mut left[start..start + block], &mut right[start..start + block], block_key);
            start += block;
        }
    }
}

impl Module for Multiband {
    fn params(&self) -> &'static [ParamDesc] {
        &PARAMS
    }

    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        // The vendored sections fall back to 48 kHz for anything below 8 kHz or not finite; do the
        // same here so a hostile rate cannot size the delay buffers from an infinity.
        let sample_rate = if sample_rate.is_finite() && sample_rate >= 8_000.0 { sample_rate } else { 48_000.0 };
        self.sample_rate = sample_rate;
        self.max_block = max_block.max(1);
        let dry_len = max_latency_samples(self.sample_rate) + 2;
        self.crossover.prepare(self.sample_rate);
        if let Some(linear) = &mut self.linear {
            linear.prepare(self.sample_rate);
            linear.set_topology(self.bands_active, self.slope_active);
        }
        for band in &mut self.bands {
            for section in &mut band.sections {
                section.module.prepare(self.sample_rate, self.max_block);
                section.dry[0].alloc(dry_len);
                section.dry[1].alloc(dry_len);
                section.fade = if section.on { 1.0 } else { 0.0 };
            }
            band.align[0].alloc(dry_len);
            band.align[1].alloc(dry_len);
            band.dry_band[0].alloc(dry_len);
            band.dry_band[1].alloc(dry_len);
            band.gain = band.gain_target;
            band.bypass_fade = if band.bypass { 1.0 } else { 0.0 };
        }
        self.limiter.module.prepare(self.sample_rate, self.max_block);
        self.limiter.dry[0].alloc(dry_len);
        self.limiter.dry[1].alloc(dry_len);
        self.limiter.fade = if self.limiter.on { 1.0 } else { 0.0 };

        for band in 0..MAX_BANDS {
            self.band_l[band] = vec![0.0; self.max_block];
            self.band_r[band] = vec![0.0; self.max_block];
        }
        self.band_dry_l = vec![0.0; self.max_block];
        self.band_dry_r = vec![0.0; self.max_block];
        self.sec_dry = [vec![0.0; self.max_block], vec![0.0; self.max_block]];
        self.sum = [vec![0.0; self.max_block], vec![0.0; self.max_block]];

        self.smooth = 1.0 - (-1.0 / (0.005 * self.sample_rate)).exp();
        self.fade_step = 1.0 / (FADE_MS * 1e-3 * self.sample_rate);
        self.dip_step = 1.0 / (DIP_MS * 1e-3 * self.sample_rate);
        if self.topology_pending() {
            self.apply_topology();
        }
        self.snap_glides();
        self.view_data[view::SAMPLE_RATE] = self.sample_rate;
    }

    fn reset(&mut self) {
        self.crossover.reset();
        if let Some(linear) = &mut self.linear {
            linear.reset();
        }
        for band in &mut self.bands {
            for section in &mut band.sections {
                section.module.reset();
                section.dry[0].clear();
                section.dry[1].clear();
                section.fade = if section.on { 1.0 } else { 0.0 };
            }
            band.align[0].clear();
            band.align[1].clear();
            band.dry_band[0].clear();
            band.dry_band[1].clear();
            band.gain = band.gain_target;
            band.bypass_fade = if band.bypass { 1.0 } else { 0.0 };
        }
        self.limiter.module.reset();
        self.limiter.dry[0].clear();
        self.limiter.dry[1].clear();
        self.limiter.fade = if self.limiter.on { 1.0 } else { 0.0 };
        self.snap_glides();
    }

    fn set_param(&mut self, index: usize, value: f32) {
        let Some(info) = PARAMS.get(index) else { return };
        if value.is_nan() {
            return;
        }
        let mut value = value.clamp(info.min, info.max);
        if info.steps > 0 || matches!(info.kind, Kind::Toggle | Kind::Choice(_)) {
            value = value.round();
        }
        self.values[index] = value;
        match index {
            P_INPUT => {
                self.in_gain_target = db_to_gain(value);
                return;
            }
            P_OUTPUT => {
                self.out_gain_target = db_to_gain(value);
                return;
            }
            P_ZERO_LATENCY => {
                self.zero_want = value >= 0.5;
                if self.max_block == 0 {
                    self.apply_topology();
                }
                return;
            }
            P_BAND_COUNT => {
                self.bands_want = (value.round() as usize + 1).clamp(1, MAX_BANDS);
                if self.max_block == 0 {
                    self.apply_topology();
                }
                return;
            }
            P_XOVER_SLOPE => {
                self.slope_want = Slope::from_param(value);
                if self.max_block == 0 {
                    self.apply_topology();
                }
                return;
            }
            i if (P_XOVER_BASE..P_XOVER_BASE + MAX_SPLITS).contains(&i) => {
                self.crossover.set_freq(i - P_XOVER_BASE, value);
                if let Some(linear) = &mut self.linear {
                    linear.set_freq(i - P_XOVER_BASE, value);
                }
                return;
            }
            _ => {}
        }

        let limiter = &LAYOUT.limiter;
        if index == limiter.on {
            self.limiter.on = value >= 0.5;
            return;
        }
        if (limiter.base..limiter.base + limiter.count).contains(&index) {
            self.limiter.module.set_param(index - limiter.base, value);
            return;
        }

        for (band, band_layout) in self.bands.iter_mut().zip(LAYOUT.bands.iter()) {
            if index == band_layout.gain {
                band.gain_target = db_to_gain(value);
                return;
            }
            if index == band_layout.solo {
                band.solo = value >= 0.5;
                return;
            }
            if index == band_layout.mute {
                band.mute = value >= 0.5;
                return;
            }
            if index == band_layout.bypass {
                band.bypass = value >= 0.5;
                return;
            }
            for (section, section_layout) in band.sections.iter_mut().zip(band_layout.sections.iter()) {
                if index == section_layout.on {
                    section.on = value >= 0.5;
                    return;
                }
                if (section_layout.base..section_layout.base + section_layout.count).contains(&index) {
                    section.module.set_param(index - section_layout.base, value);
                    return;
                }
            }
        }
    }

    fn latency(&self) -> usize {
        self.total_latency()
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.max_block == 0 {
            return;
        }
        let n = left.len().min(right.len());
        self.note_key(None, n);
        self.process_impl(left, right, None);
    }

    /// A key shorter than the block keys the prefix; the rest falls back to the module's own
    /// signal, like `process`, so every input frame is processed and none is left untouched.
    fn process_keyed(&mut self, left: &mut [f32], right: &mut [f32], key_left: &[f32], key_right: &[f32]) {
        if self.max_block == 0 {
            return;
        }
        let n = left.len().min(right.len());
        let key_n = key_left.len().min(key_right.len()).min(n);
        self.note_key(if key_n > 0 { Some([&key_left[..key_n], &key_right[..key_n]]) } else { None }, n);
        if key_n > 0 {
            self.process_impl(&mut left[..key_n], &mut right[..key_n], Some([&key_left[..key_n], &key_right[..key_n]]));
        }
        if key_n < n {
            self.process_impl(&mut left[key_n..n], &mut right[key_n..n], None);
        }
    }

    fn meters(&self) -> Meters {
        let mut meters = Meters::default();
        for band in 0..self.bands_active {
            if self.bands[band].bypass || self.bands[band].mute {
                continue;
            }
            meters.band_reduction_db[band] = self.bands[band]
                .sections
                .iter()
                .filter(|section| section.on)
                .map(|section| section.module.meters().reduction_db)
                .fold(0.0f32, f32::max);
        }
        let band_peak = meters.band_reduction_db.iter().copied().fold(0.0f32, f32::max);
        let limiter = if self.limiter.on { self.limiter.module.meters().reduction_db } else { 0.0 };
        meters.reduction_db = band_peak.max(limiter);
        meters
    }

    fn set_offline(&mut self, offline: bool) {
        for band in &mut self.bands {
            for section in &mut band.sections {
                section.module.set_offline(offline);
            }
        }
        self.limiter.module.set_offline(offline);
    }

    fn set_zero_latency(&mut self, on: bool) {
        self.set_param(P_ZERO_LATENCY, if on { 1.0 } else { 0.0 });
    }

    fn lift_db(&self) -> f32 {
        self.bands
            .iter()
            .take(self.bands_active)
            .filter(|band| !band.bypass && !band.mute)
            .flat_map(|band| band.sections.iter().filter(|section| section.on))
            .map(|section| section.module.lift_db())
            .fold(0.0f32, f32::max)
    }

    fn view(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(view::LEN);
        out[..n].copy_from_slice(&self.view_data[..n]);
        if n > view::BAND_COUNT {
            out[view::BAND_COUNT] = self.bands_active as f32;
        }
        if n > view::SLOPE {
            out[view::SLOPE] = self.slope_active as usize as f32;
        }
        let mut frequencies = [0.0f32; MAX_SPLITS];
        self.crossover.write_active_freqs(&mut frequencies);
        for (offset, &frequency) in frequencies.iter().enumerate() {
            let slot = view::XOVER + offset;
            if slot < n {
                out[slot] = frequency;
            }
        }
        n
    }
}
