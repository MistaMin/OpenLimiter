use crate::crossover::{DEFAULT_FREQS, FREQ_MAX, FREQ_MIN, SLOPE_LABELS, MAX_BANDS, MAX_SPLITS};
use dynamics::keyboost;
use olm_api::{Kind, ParamDesc};

pub const BAND_SECTIONS: usize = 4;
pub const BAND_CHAIN: [usize; BAND_SECTIONS] = [3, 0, 1, 2];
pub const BAND_SECTION_KEYS: [(&str, &str, &str, bool); BAND_SECTIONS] = [
    ("gate", "Gate / Expander", "Gate", false),
    ("comp", "Compressor", "Comp", true),
    ("deexp", "De-Expander", "DeExp", false),
    ("decomp", "Decompressor", "DeComp", false),
];
pub const BAND_COUNT_CHOICES: &[&str] = &["1", "2", "3", "4", "5", "6"];

pub const P_INPUT: usize = 0;
pub const P_OUTPUT: usize = 1;
pub const P_ZERO_LATENCY: usize = 2;
pub const P_BAND_COUNT: usize = 3;
pub const P_XOVER_SLOPE: usize = 4;
pub const P_XOVER_BASE: usize = 5;
pub const P_LIMITER_ON: usize = P_XOVER_BASE + MAX_SPLITS;
pub const P_LIMITER_BASE: usize = P_LIMITER_ON + 1;
pub const LIMITER_PARAM_COUNT: usize = 9;
pub const P_BAND_BASE: usize = P_LIMITER_BASE + LIMITER_PARAM_COUNT;
pub const PER_BAND: usize = 95;
pub const PARAM_COUNT: usize = P_BAND_BASE + MAX_BANDS * PER_BAND;

#[derive(Clone, Copy)]
pub struct SectionInfo {
    pub key: &'static str,
    pub label: &'static str,
    pub on: usize,
    pub base: usize,
    pub count: usize,
}

#[derive(Clone, Copy)]
pub struct BandInfo {
    pub index: usize,
    pub gain: usize,
    pub solo: usize,
    pub mute: usize,
    pub bypass: usize,
    pub sections: [SectionInfo; BAND_SECTIONS],
}

pub struct ParamLayout {
    pub limiter: SectionInfo,
    pub bands: [BandInfo; MAX_BANDS],
}

const GATE_COUNT: usize = 21;
const COMP_COUNT: usize = 19;
const DEEXP_COUNT: usize = 21;
const DECOMP_COUNT: usize = 26;

pub const fn band_param(band: usize, offset: usize) -> usize {
    P_BAND_BASE + band * PER_BAND + offset
}

const fn section(band: usize, offset: usize, key: &'static str, label: &'static str, count: usize) -> SectionInfo {
    SectionInfo { key, label, on: band_param(band, offset), base: band_param(band, offset + 1), count }
}

const fn band_info(index: usize) -> BandInfo {
    BandInfo {
        index,
        gain: band_param(index, 0),
        solo: band_param(index, 1),
        mute: band_param(index, 2),
        bypass: band_param(index, 3),
        sections: [
            section(index, 4, "gate", "Gate / Expander", GATE_COUNT),
            section(index, 26, "comp", "Compressor", COMP_COUNT),
            section(index, 46, "deexp", "De-Expander", DEEXP_COUNT),
            section(index, 68, "decomp", "Decompressor", DECOMP_COUNT),
        ],
    }
}

pub static LAYOUT: ParamLayout = ParamLayout {
    limiter: SectionInfo { key: "limit", label: "Master Limiter", on: P_LIMITER_ON, base: P_LIMITER_BASE, count: LIMITER_PARAM_COUNT },
    bands: [band_info(0), band_info(1), band_info(2), band_info(3), band_info(4), band_info(5)],
};

const KEY_SOURCES: &[&str] = &["Internal", "External"];
const DETECTORS: &[&str] = &["Peak", "RMS"];
const DEEXP_DETECTORS: &[&str] = &["Peak", "RMS"];
const DECOMP_DETECTORS: &[&str] = &["Peak", "RMS", "Transient"];
const CEILING_TYPES: &[&str] = &["Sample peak", "True peak"];

const fn whole(v: f32) -> bool {
    v as i32 as f32 == v
}

const fn finish(mut d: ParamDesc) -> ParamDesc {
    if d.steps == 0 && matches!(d.kind, Kind::Db | Kind::Ratio) && whole(d.min) && whole(d.max) {
        d.steps = (d.max - d.min) as u32 + 1;
    }
    d
}

const fn prefixed(mut d: ParamDesc, id: &'static str, name: &'static str) -> ParamDesc {
    d.id = id;
    d.name = name;
    finish(d)
}

macro_rules! bp {
    ($band:literal, $section:literal, $short:literal, $id:literal, $name:literal, $constructor:ident($($arg:expr),*)) => {
        prefixed(
            ParamDesc::$constructor($id, $name, $($arg),*),
            concat!("b", $band, ".", $section, ".", $id),
            concat!("B", $band, " ", $short, " ", $name),
        )
    };
}

macro_rules! lp {
    ($id:literal, $name:literal, $constructor:ident($($arg:expr),*)) => {
        prefixed(ParamDesc::$constructor($id, $name, $($arg),*), concat!("limit.", $id), concat!("Limiter ", $name))
    };
}

macro_rules! band_params {
    ($band:literal) => {
        [
            ParamDesc::new(concat!("b", $band, ".gain"), concat!("Band ", $band, " Gain"), -24.0, 24.0, 0.0, Kind::Db).steps(49),
            ParamDesc::new(concat!("b", $band, ".solo"), concat!("Band ", $band, " Solo"), 0.0, 1.0, 0.0, Kind::Toggle),
            ParamDesc::new(concat!("b", $band, ".mute"), concat!("Band ", $band, " Mute"), 0.0, 1.0, 0.0, Kind::Toggle),
            ParamDesc::new(concat!("b", $band, ".bypass"), concat!("Band ", $band, " Bypass"), 0.0, 1.0, 0.0, Kind::Toggle),

            bp!($band, "gate", "Gate", "on", "On", new(0.0, 1.0, 0.0, Kind::Toggle)),
            bp!($band, "gate", "Gate", "mode", "Mode", choice(dynamics::gate::MODES, dynamics::gate::MODE_GATE)),
            bp!($band, "gate", "Gate", "threshold", "Threshold", new(-90.0, 0.0, -50.0, Kind::Db)),
            bp!($band, "gate", "Gate", "ratio", "Ratio", new(1.0, 20.0, 2.0, Kind::Ratio)).log(),
            bp!($band, "gate", "Gate", "range", "Range", new(0.0, 90.0, 40.0, Kind::Db)),
            bp!($band, "gate", "Gate", "knee", "Knee", new(0.0, 24.0, 6.0, Kind::Db)),
            bp!($band, "gate", "Gate", "hysteresis", "Hysteresis", new(0.0, 12.0, 3.0, Kind::Db)),
            bp!($band, "gate", "Gate", "attack", "Attack", new(0.01, 100.0, 0.5, Kind::Ms)).log(),
            bp!($band, "gate", "Gate", "hold", "Hold", new(0.0, 500.0, 20.0, Kind::Ms)),
            bp!($band, "gate", "Gate", "release", "Release", new(5.0, 5000.0, 150.0, Kind::Ms)).log(),
            bp!($band, "gate", "Gate", "detector", "Detector", choice(DETECTORS, 0)),
            bp!($band, "gate", "Gate", "rmsWindow", "RMS Window", new(1.0, 300.0, 10.0, Kind::Ms)).log(),
            bp!($band, "gate", "Gate", "lookahead", "Look-Ahead", new(0.0, 10.0, 2.0, Kind::Ms)),
            bp!($band, "gate", "Gate", "stereoLink", "Stereo Link", new(0.0, 100.0, 100.0, Kind::Percent)),
            bp!($band, "gate", "Gate", "keySource", "Key Source", choice(KEY_SOURCES, 0)),
            bp!($band, "gate", "Gate", "keyHighPass", "Key High-Pass", new(10.0, 2000.0, 10.0, Kind::Hz)).log(),
            bp!($band, "gate", "Gate", "keyLowPass", "Key Low-Pass", new(500.0, 22_000.0, 22_000.0, Kind::Hz)).log(),
            bp!($band, "gate", "Gate", "autoAttack", "Auto Attack", toggle(false)),
            bp!($band, "gate", "Gate", "autoRelease", "Auto Release", toggle(false)),
            bp!($band, "gate", "Gate", "keyBoostFreq", "Key Boost Freq", new(keyboost::FREQ_MIN, keyboost::FREQ_MAX, keyboost::FREQ_DEFAULT, Kind::Hz)).log(),
            bp!($band, "gate", "Gate", "keyBoost", "Key Boost", new(keyboost::GAIN_MIN, keyboost::GAIN_MAX, 0.0, Kind::Db)),
            bp!($band, "gate", "Gate", "keyBoostQ", "Key Boost Q", new(keyboost::Q_MIN, keyboost::Q_MAX, keyboost::Q_DEFAULT, Kind::Plain)).log(),

            bp!($band, "comp", "Comp", "on", "On", new(0.0, 1.0, 1.0, Kind::Toggle)),
            bp!($band, "comp", "Comp", "threshold", "Threshold", new(-60.0, 0.0, -18.0, Kind::Db)),
            bp!($band, "comp", "Comp", "ratio", "Ratio", new(1.0, 30.0, 4.0, Kind::Ratio)).log(),
            bp!($band, "comp", "Comp", "knee", "Knee", new(0.0, 24.0, 6.0, Kind::Db)),
            bp!($band, "comp", "Comp", "attack", "Attack", new(0.01, 300.0, 10.0, Kind::Ms)).log(),
            bp!($band, "comp", "Comp", "release", "Release", new(5.0, 5000.0, 120.0, Kind::Ms)).log(),
            bp!($band, "comp", "Comp", "detector", "Detector", choice(DETECTORS, 0)),
            bp!($band, "comp", "Comp", "rmsWindow", "RMS Window", new(1.0, 300.0, 10.0, Kind::Ms)).log(),
            bp!($band, "comp", "Comp", "lookahead", "Look-Ahead", new(0.0, 10.0, 2.0, Kind::Ms)),
            bp!($band, "comp", "Comp", "stereoLink", "Stereo Link", new(0.0, 100.0, 100.0, Kind::Percent)),
            bp!($band, "comp", "Comp", "keySource", "Key Source", choice(KEY_SOURCES, 0)),
            bp!($band, "comp", "Comp", "keyHighPass", "Key High-Pass", new(10.0, 2000.0, 10.0, Kind::Hz)).log(),
            bp!($band, "comp", "Comp", "keyLowPass", "Key Low-Pass", new(500.0, 22_000.0, 22_000.0, Kind::Hz)).log(),
            bp!($band, "comp", "Comp", "makeup", "Make-Up", new(-12.0, 24.0, 0.0, Kind::Db)),
            bp!($band, "comp", "Comp", "mix", "Mix", new(0.0, 100.0, 100.0, Kind::Percent)),
            bp!($band, "comp", "Comp", "autoAttack", "Auto Attack", toggle(false)),
            bp!($band, "comp", "Comp", "autoRelease", "Auto Release", toggle(false)),
            bp!($band, "comp", "Comp", "keyBoostFreq", "Key Boost Freq", new(keyboost::FREQ_MIN, keyboost::FREQ_MAX, keyboost::FREQ_DEFAULT, Kind::Hz)).log(),
            bp!($band, "comp", "Comp", "keyBoost", "Key Boost", new(keyboost::GAIN_MIN, keyboost::GAIN_MAX, 0.0, Kind::Db)),
            bp!($band, "comp", "Comp", "keyBoostQ", "Key Boost Q", new(keyboost::Q_MIN, keyboost::Q_MAX, keyboost::Q_DEFAULT, Kind::Plain)).log(),

            bp!($band, "deexp", "DeExp", "on", "On", new(0.0, 1.0, 0.0, Kind::Toggle)),
            bp!($band, "deexp", "DeExp", "threshold", "Threshold", new(-80.0, 0.0, -40.0, Kind::Db)),
            bp!($band, "deexp", "DeExp", "ratio", "Ratio", new(1.0, 8.0, 2.0, Kind::Ratio)).log(),
            bp!($band, "deexp", "DeExp", "range", "Range", new(0.0, 36.0, 12.0, Kind::Db)),
            bp!($band, "deexp", "DeExp", "knee", "Knee", new(0.0, 24.0, 6.0, Kind::Db)),
            bp!($band, "deexp", "DeExp", "floor", "Floor", new(-120.0, -20.0, -72.0, Kind::Db)),
            bp!($band, "deexp", "DeExp", "attack", "Attack", new(0.01, 100.0, 0.5, Kind::Ms)).log(),
            bp!($band, "deexp", "DeExp", "hold", "Hold", new(0.0, 500.0, 20.0, Kind::Ms)),
            bp!($band, "deexp", "DeExp", "release", "Release", new(1.0, 5000.0, 150.0, Kind::Ms)).log(),
            bp!($band, "deexp", "DeExp", "detector", "Detector", choice(DEEXP_DETECTORS, 1)),
            bp!($band, "deexp", "DeExp", "detectorWindow", "RMS Window", new(1.0, 500.0, 10.0, Kind::Ms)).log(),
            bp!($band, "deexp", "DeExp", "lookahead", "Look-Ahead", new(0.0, 10.0, 2.0, Kind::Ms)),
            bp!($band, "deexp", "DeExp", "stereoLink", "Stereo Link", new(0.0, 100.0, 100.0, Kind::Percent)),
            bp!($band, "deexp", "DeExp", "keySource", "Key Source", choice(KEY_SOURCES, 0)),
            bp!($band, "deexp", "DeExp", "keyHighPass", "Key High-Pass", new(10.0, 2000.0, 10.0, Kind::Hz)).log(),
            bp!($band, "deexp", "DeExp", "keyLowPass", "Key Low-Pass", new(500.0, 22_000.0, 22_000.0, Kind::Hz)).log(),
            bp!($band, "deexp", "DeExp", "mix", "Mix", new(0.0, 100.0, 100.0, Kind::Percent)),
            bp!($band, "deexp", "DeExp", "autoAttack", "Auto Attack", toggle(false)),
            bp!($band, "deexp", "DeExp", "autoRelease", "Auto Release", toggle(false)),
            bp!($band, "deexp", "DeExp", "keyBoostFreq", "Key Boost Freq", new(keyboost::FREQ_MIN, keyboost::FREQ_MAX, keyboost::FREQ_DEFAULT, Kind::Hz)).log(),
            bp!($band, "deexp", "DeExp", "keyBoost", "Key Boost", new(keyboost::GAIN_MIN, keyboost::GAIN_MAX, 0.0, Kind::Db)),
            bp!($band, "deexp", "DeExp", "keyBoostQ", "Key Boost Q", new(keyboost::Q_MIN, keyboost::Q_MAX, keyboost::Q_DEFAULT, Kind::Plain)).log(),

            bp!($band, "decomp", "DeComp", "on", "On", new(0.0, 1.0, 0.0, Kind::Toggle)),
            bp!($band, "decomp", "DeComp", "threshold", "Threshold", new(-60.0, 0.0, -18.0, Kind::Db)),
            bp!($band, "decomp", "DeComp", "ratio", "Ratio", new(1.0, 4.0, 2.0, Kind::Ratio)),
            bp!($band, "decomp", "DeComp", "range", "Range", new(0.0, 24.0, 6.0, Kind::Db)),
            bp!($band, "decomp", "DeComp", "knee", "Knee", new(0.0, 24.0, 6.0, Kind::Db)),
            bp!($band, "decomp", "DeComp", "attack", "Attack", new(0.01, 100.0, 1.0, Kind::Ms)).log(),
            bp!($band, "decomp", "DeComp", "release", "Release", new(1.0, 2000.0, 80.0, Kind::Ms)).log(),
            bp!($band, "decomp", "DeComp", "detector", "Detector", choice(DECOMP_DETECTORS, 0)),
            bp!($band, "decomp", "DeComp", "detectorWindow", "RMS Window", new(1.0, 500.0, 30.0, Kind::Ms)).log(),
            bp!($band, "decomp", "DeComp", "transientCrest", "Transient Crest", new(0.0, 24.0, 6.0, Kind::Db)),
            bp!($band, "decomp", "DeComp", "lookahead", "Look-Ahead", new(0.0, 10.0, 2.0, Kind::Ms)),
            bp!($band, "decomp", "DeComp", "stereoLink", "Stereo Link", new(0.0, 100.0, 100.0, Kind::Percent)),
            bp!($band, "decomp", "DeComp", "keySource", "Key Source", choice(KEY_SOURCES, 0)),
            bp!($band, "decomp", "DeComp", "keyHighPass", "Key High-Pass", new(10.0, 2000.0, 10.0, Kind::Hz)).log(),
            bp!($band, "decomp", "DeComp", "keyLowPass", "Key Low-Pass", new(500.0, 22_000.0, 22_000.0, Kind::Hz)).log(),
            bp!($band, "decomp", "DeComp", "mix", "Mix", new(0.0, 100.0, 100.0, Kind::Percent)),
            bp!($band, "decomp", "DeComp", "ceilingOn", "Ceiling", toggle(false)),
            bp!($band, "decomp", "DeComp", "ceiling", "Ceiling Level", new(-24.0, 0.0, -1.0, Kind::Db)),
            bp!($band, "decomp", "DeComp", "ceilingType", "Ceiling Type", choice(CEILING_TYPES, 1)),
            bp!($band, "decomp", "DeComp", "trim", "Output Trim", new(-24.0, 0.0, 0.0, Kind::Db)),
            bp!($band, "decomp", "DeComp", "match", "Match", toggle(false)),
            bp!($band, "decomp", "DeComp", "matchTarget", "Match Target Crest", new(6.0, 24.0, 12.0, Kind::Db)),
            bp!($band, "decomp", "DeComp", "autoAttack", "Auto Attack", toggle(false)),
            bp!($band, "decomp", "DeComp", "autoRelease", "Auto Release", toggle(false)),
            bp!($band, "decomp", "DeComp", "keyBoostFreq", "Key Boost Freq", new(keyboost::FREQ_MIN, keyboost::FREQ_MAX, keyboost::FREQ_DEFAULT, Kind::Hz)).log(),
            bp!($band, "decomp", "DeComp", "keyBoost", "Key Boost", new(keyboost::GAIN_MIN, keyboost::GAIN_MAX, 0.0, Kind::Db)),
            bp!($band, "decomp", "DeComp", "keyBoostQ", "Key Boost Q", new(keyboost::Q_MIN, keyboost::Q_MAX, keyboost::Q_DEFAULT, Kind::Plain)).log(),
        ]
    };
}

const LIMITER_PARAMS: [ParamDesc; LIMITER_PARAM_COUNT] = [
    lp!("threshold", "Threshold", new(-24.0, 0.0, 0.0, Kind::Db)),
    lp!("ceiling", "Ceiling", new(-24.0, 0.0, -1.0, Kind::Db)),
    lp!("attack", "Attack", new(0.0, 10.0, 0.0, Kind::Ms)),
    lp!("release", "Release", new(1.0, 2000.0, 100.0, Kind::Ms)).log(),
    lp!("stereoLink", "Stereo Link", new(0.0, 100.0, 100.0, Kind::Percent)),
    lp!("clean", "Clean", toggle(true)),
    lp!("bassHold", "Bass Hold", new(0.0, dynamics::limiter::MAX_BASS_HOLD_MS, 14.0, Kind::Ms)),
    lp!("autoAttack", "Auto Attack", toggle(false)),
    lp!("autoRelease", "Auto Release", toggle(false)),
];

const GLOBAL_PARAMS: [ParamDesc; P_BAND_BASE] = [
    ParamDesc::new("input", "Input Gain", -24.0, 24.0, 0.0, Kind::Db).steps(49),
    ParamDesc::new("output", "Output Gain", -24.0, 24.0, 0.0, Kind::Db).steps(49),
    ParamDesc::new("zeroLatency", "Zero Latency", 0.0, 1.0, 0.0, Kind::Toggle),
    ParamDesc::choice("bandCount", "Bands", BAND_COUNT_CHOICES, 3),
    ParamDesc::choice("xoverSlope", "Crossover Slope", SLOPE_LABELS, 1),
    ParamDesc::new("xover1", "Crossover 1", FREQ_MIN, FREQ_MAX, DEFAULT_FREQS[0], Kind::Hz).log(),
    ParamDesc::new("xover2", "Crossover 2", FREQ_MIN, FREQ_MAX, DEFAULT_FREQS[1], Kind::Hz).log(),
    ParamDesc::new("xover3", "Crossover 3", FREQ_MIN, FREQ_MAX, DEFAULT_FREQS[2], Kind::Hz).log(),
    ParamDesc::new("xover4", "Crossover 4", FREQ_MIN, FREQ_MAX, DEFAULT_FREQS[3], Kind::Hz).log(),
    ParamDesc::new("xover5", "Crossover 5", FREQ_MIN, FREQ_MAX, DEFAULT_FREQS[4], Kind::Hz).log(),
    ParamDesc::new("limit.on", "Limiter On", 0.0, 1.0, 1.0, Kind::Toggle),
    LIMITER_PARAMS[0],
    LIMITER_PARAMS[1],
    LIMITER_PARAMS[2],
    LIMITER_PARAMS[3],
    LIMITER_PARAMS[4],
    LIMITER_PARAMS[5],
    LIMITER_PARAMS[6],
    LIMITER_PARAMS[7],
    LIMITER_PARAMS[8],
];

#[allow(clippy::large_const_arrays)]
const BAND_PARAMS: [[ParamDesc; PER_BAND]; MAX_BANDS] = [
    band_params!("1"),
    band_params!("2"),
    band_params!("3"),
    band_params!("4"),
    band_params!("5"),
    band_params!("6"),
];

const fn build_params() -> [ParamDesc; PARAM_COUNT] {
    let mut out = [GLOBAL_PARAMS[0]; PARAM_COUNT];
    let mut i = 0;
    while i < P_BAND_BASE {
        out[i] = GLOBAL_PARAMS[i];
        i += 1;
    }
    let mut b = 0;
    while b < MAX_BANDS {
        let mut k = 0;
        while k < PER_BAND {
            out[P_BAND_BASE + b * PER_BAND + k] = BAND_PARAMS[b][k];
            k += 1;
        }
        b += 1;
    }
    out
}

pub static PARAMS: [ParamDesc; PARAM_COUNT] = build_params();

