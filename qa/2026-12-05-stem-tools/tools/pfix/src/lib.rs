//! A rig around the Stem Mastering module of the build under test with the real model: one capture of
//! an excerpt (whole pages), one analysis, then playback passes that are repeated until they settle.
use std::time::{Duration, Instant};

use olm_api::{Kind, Module, ParamDesc};
use stem_master::{StemMaster, VIEW_ERROR, VIEW_LEN, VIEW_STATE};

pub const BLOCK: usize = 512;
pub const STEMS: [&str; 4] = ["vocals", "drums", "bass", "other"];
/// The tools' id prefixes and the stem each starts on.
pub const TOOLS: [(&str, usize); 13] = [
    ("voxComp", 0), ("voxSone", 0), ("drumSone", 1), ("drumRestore", 1), ("mband", 1), ("drumPunch", 1), ("drumClip", 1),
    ("bassOver", 2), ("drumOver", 1), ("voxOver", 0), ("supp", 0), ("deq", 2), ("peq", 0),
];
pub const KEY_LABELS: [&str; 5] = ["sidechain", "vocals", "drums", "bass", "other"];

pub type Stereo = [Vec<f32>; 2];

/// (reported latency, left then right).
#[derive(Clone, PartialEq)]
pub struct Audio {
    pub latency: usize,
    pub data: Vec<f32>,
}

pub fn read(path: &str) -> (Stereo, u32) {
    let mut reader = hound::WavReader::open(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let spec = reader.spec();
    let scale = 1.0 / (1u32 << (spec.bits_per_sample - 1)) as f32;
    let all: Vec<f32> = reader.samples::<i32>().map(|s| s.expect("sample") as f32 * scale).collect();
    ([all.chunks(2).map(|f| f[0]).collect(), all.chunks(2).map(|f| f[1]).collect()], spec.sample_rate)
}

pub fn db(v: f32) -> f32 {
    20.0 * v.max(1e-12).log10()
}

pub fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |a, v| a.max(v.abs()))
}

pub struct Rig {
    pub m: StemMaster,
    pub params: &'static [ParamDesc],
    pub defaults: Vec<f32>,
    set: Vec<f32>,
    pub input: Stereo,
    /// The plugin's sidechain, if the host gives one.
    pub side: Option<Stereo>,
    pub rate: f32,
    pub renders: usize,
}

impl Rig {
    pub fn new(mut m: StemMaster, input: &str, side: Option<&str>, model: &str) -> Rig {
        let (input, rate) = read(input);
        let side = side.map(|p| read(p).0);
        m.set_model(std::path::Path::new(model));
        m.prepare(rate as f32, BLOCK);
        m.set_offline(true);
        let params = m.params();
        let defaults: Vec<f32> = params.iter().map(|p| p.default).collect();
        let mut rig = Rig { m, params, set: defaults.clone(), defaults, input, side, rate: rate as f32, renders: 0 };
        rig.pass();
        let t0 = Instant::now();
        loop {
            let mut v = [0.0f32; VIEW_LEN];
            rig.m.view(&mut v);
            if v[VIEW_STATE] == 4.0 {
                break;
            }
            assert!(t0.elapsed() < Duration::from_secs(900), "no stems: state {} error {}", v[VIEW_STATE], v[VIEW_ERROR]);
            std::thread::sleep(Duration::from_millis(300));
        }
        eprintln!("stems ready after {:.0} s, {} samples at {} Hz", t0.elapsed().as_secs_f32(), rig.len(), rate);
        rig
    }

    pub fn len(&self) -> usize {
        self.input[0].len()
    }

    pub fn at(&self, id: &str) -> usize {
        self.params.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no parameter {id}"))
    }

    pub fn has(&self, id: &str) -> Option<usize> {
        self.params.iter().position(|p| p.id == id)
    }

    /// One playing pass over the excerpt from timeline position 0, then one block with the host stopped.
    pub fn pass(&mut self) -> Vec<f32> {
        let n = self.len();
        let (mut l, mut r) = (self.input[0].clone(), self.input[1].clone());
        for k in (0..n).step_by(BLOCK) {
            let e = (k + BLOCK).min(n);
            self.m.set_transport(true, k as i64);
            match &self.side {
                Some(s) => self.m.process_keyed(&mut l[k..e], &mut r[k..e], &s[0][k..e], &s[1][k..e]),
                None => self.m.process(&mut l[k..e], &mut r[k..e]),
            }
        }
        self.m.set_transport(false, n as i64);
        self.m.process(&mut [0.0; BLOCK], &mut [0.0; BLOCK]);
        l.extend(r);
        l
    }

    pub fn apply(&mut self, values: &[f32]) {
        for (i, v) in values.iter().enumerate() {
            if self.set[i] != *v {
                self.m.set_param(i, *v);
                self.set[i] = *v;
            }
        }
    }

    fn clean_pass(&mut self) -> Vec<f32> {
        self.m.reset();
        self.pass()
    }

    /// The settled output with these values. With the PrecisionEQ on, whose filters are designed on a
    /// thread of its own, passes are paced until two in a row are equal (each after a pause).
    pub fn render(&mut self, values: &[f32]) -> Audio {
        self.apply(values);
        self.renders += 1;
        self.clean_pass();
        let peq = self.has("peqOn").is_some_and(|i| values[i] >= 0.5);
        if !peq {
            let data = self.clean_pass();
            return Audio { latency: self.m.latency(), data };
        }
        // The filters come from a thread of its own, in wall-clock time. After the pass above has asked
        // for them and a pause, passes that follow one another without a reset start from the same
        // state and use the same filters: two of them in a row must be equal.
        // Two equal passes could still both come from the old filters if the thread is slow (load
        // above 100), so a third pass after a pause of a second must equal them too.
        let mut last = Vec::new();
        for attempt in 0..6 {
            std::thread::sleep(Duration::from_millis(250 << attempt.min(2)));
            let first = self.pass();
            let second = self.pass();
            if first == second {
                std::thread::sleep(Duration::from_millis(1000));
                if self.pass() == second {
                    return Audio { latency: self.m.latency(), data: second };
                }
            }
            last = second;
        }
        eprintln!("PrecisionEQ render did not repeat");
        Audio { latency: self.m.latency(), data: last }
    }

    /// Largest difference after aligning the latencies, as a host does, from `skip` samples on.
    pub fn diff(&self, a: &Audio, b: &Audio, skip: usize) -> f32 {
        let n = self.len();
        let len = n - a.latency.max(b.latency);
        (0..2).fold(0.0f32, |w, c| (skip..len).fold(w, |w, i| w.max((a.data[c * n + i + a.latency] - b.data[c * n + i + b.latency]).abs())))
    }

    pub fn differs(&self, a: &Audio, b: &Audio) -> bool {
        self.diff(a, b, 0) > 1e-5
    }

    pub fn finite(a: &Audio) -> bool {
        a.data.iter().all(|x| x.is_finite())
    }

    pub fn silent(a: &Audio) -> bool {
        a.data.iter().all(|x| x.abs() < 1.6e-5)
    }

    /// The stem as the module holds it, exactly: a solo pass played right after one without a reset in
    /// between, so the gate is open from the first sample. No tools, no sidechain.
    pub fn stem(&mut self, s: usize) -> Stereo {
        let mut v = self.defaults.clone();
        v[self.at(&format!("{}Solo", STEMS[s]))] = 1.0;
        self.apply(&v);
        let side = self.side.take();
        self.m.reset();
        self.pass();
        let out = self.pass();
        self.side = side;
        let n = self.len();
        [out[..n].to_vec(), out[n..].to_vec()]
    }
}

pub fn value(p: &ParamDesc, n: f32) -> f32 {
    match p.kind {
        Kind::Toggle => f32::from(u8::from(n >= 0.5)),
        Kind::Choice(labels) => (n * labels.len() as f32).floor().min(labels.len() as f32 - 1.0),
        _ if p.steps > 1 => p.min + (n * (p.steps - 1) as f32).round() / (p.steps - 1) as f32 * (p.max - p.min),
        _ if p.log && p.min > 0.0 => p.min * (p.max / p.min).powf(n),
        _ => p.min + n * (p.max - p.min),
    }
}

/// The tool a parameter belongs to, "mix" for the stems' levels, solos and mutes.
pub fn tool_of(id: &str) -> &'static str {
    TOOLS.iter().map(|t| t.0).find(|t| id.starts_with(t)).unwrap_or("mix")
}

/// Solo, mute and bypass switches stay at their defaults in random states: they silence what is tested.
pub fn held(id: &str) -> bool {
    id.ends_with("Solo") || id.ends_with("Mute") || id.ends_with("Bypass")
}

/// The part of a tool a parameter belongs to: a band's section of the multiband, a band of the
/// clipper or an EQ, the multiband's limiter, or the tool itself.
pub fn group_of(id: &str) -> String {
    let tool = tool_of(id);
    if tool == "mix" {
        return tool.into();
    }
    let rest = &id[tool.len()..];
    if let Some(r) = rest.strip_prefix('B').filter(|r| r.starts_with(|c: char| c.is_ascii_digit())) {
        let band = &r[..1];
        let section = if tool == "mband" { ["Gate", "Comp", "Decomp", "Deexp"].into_iter().find(|s| r[1..].starts_with(s)).unwrap_or("") } else { "" };
        return format!("{tool}.B{band}{section}");
    }
    if tool == "mband" && rest.starts_with("Limit") {
        return "mband.Limit".into();
    }
    tool.into()
}

/// A group's context: its tool on, all bands of the multiband and the clipper, the group's own
/// band or section (or the multiband's limiter) on.
pub fn context(rig: &Rig, group: &str) -> Vec<f32> {
    let mut v = rig.defaults.clone();
    let tool = group.split('.').next().unwrap_or(group);
    if tool == "mix" {
        return v;
    }
    v[rig.at(&format!("{tool}On"))] = 1.0;
    if let Some(i) = rig.has(&format!("{tool}BandCount")) {
        v[i] = rig.params[i].max;
    }
    if let Some(part) = group.split_once('.').map(|p| p.1) {
        if let Some(on) = rig.has(&format!("{tool}{part}On")) {
            v[on] = 1.0;
        }
    }
    v
}

/// A random state of a tool: every one of its parameters but the held ones and those the context
/// forces, and not its On switch.
pub fn random_state(rig: &Rig, base: &[f32], tool: &str, rng: &mut u32) -> Vec<f32> {
    let mut values = base.to_vec();
    for (i, p) in rig.params.iter().enumerate() {
        let forced = base[i] != rig.defaults[i];
        if tool_of(p.id) == tool && !forced && !held(p.id) && p.id != format!("{tool}On") {
            *rng ^= *rng << 13;
            *rng ^= *rng >> 17;
            *rng ^= *rng << 5;
            values[i] = value(p, (*rng >> 8) as f32 / 16_777_216.0);
        }
    }
    values
}

// ---------------------------------------------------------------------------------------------
// The PrecisionEQ crate on its own.
use eq_parametric::ParametricEq;

pub fn eq_new(rate: f32) -> ParametricEq {
    let mut e = ParametricEq::default();
    e.prepare(rate, BLOCK);
    e
}

pub fn eq_at(e: &ParametricEq, id: &str) -> usize {
    e.params().iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no parameter {id}"))
}

pub fn eq_set(e: &mut ParametricEq, id: &str, v: f32) {
    let i = eq_at(e, id);
    e.set_param(i, v);
}

/// Silence through the EQ until its filter is in (kernel_ready, at most 30 s of waiting) and then `seconds` more.
pub fn eq_settle(e: &mut ParametricEq, rate: f32, seconds: f32) {
    let t0 = Instant::now();
    let blocks = (seconds * rate) as usize / BLOCK + 1;
    let (mut z1, mut z2) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
    let mut ready = 0;
    while ready < blocks {
        e.process(&mut z1, &mut z2);
        if e.kernel_ready() {
            ready += 1;
        } else {
            ready = 0;
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(t0.elapsed() < Duration::from_secs(60), "the EQ's filter never arrived");
    }
}

/// The impulse response from one input channel: `len` samples of both outputs.
pub fn eq_ir(e: &mut ParametricEq, rate: f32, in_ch: usize, len: usize) -> [Vec<f32>; 2] {
    let total = len.div_ceil(BLOCK) * BLOCK;
    let mut out = [Vec::with_capacity(total), Vec::with_capacity(total)];
    for k in 0..total / BLOCK {
        let (mut l, mut r) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
        if k == 0 {
            if in_ch == 0 { l[0] = 1.0 } else { r[0] = 1.0 }
        }
        e.process(&mut l, &mut r);
        out[0].extend_from_slice(&l);
        out[1].extend_from_slice(&r);
    }
    out.iter_mut().for_each(|v| v.truncate(len));
    // let what is left of the impulse run out before the next one
    eq_settle(e, rate, 0.5);
    out
}

/// H(f) = sum h[n] e^{-j 2 pi f n / rate}, with the delay `delay` samples taken out: (magnitude dB, phase degrees).
pub fn dft(ir: &[f32], f: f64, rate: f64, delay: usize) -> (f64, f64) {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (n, v) in ir.iter().enumerate() {
        let a = -2.0 * std::f64::consts::PI * f * (n as f64 - delay as f64) / rate;
        re += f64::from(*v) * a.cos();
        im += f64::from(*v) * a.sin();
    }
    (20.0 * re.hypot(im).max(1e-12).log10(), im.atan2(re).to_degrees())
}

/// A repeatable noise stream.
pub struct Noise(pub u32);

impl Noise {
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 8_388_608.0 - 1.0
    }
}

/// A stem written by fx_export: left then right.
pub fn read_raw(path: &str) -> Stereo {
    let raw = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let all: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let n = all.len() / 2;
    [all[..n].to_vec(), all[n..].to_vec()]
}

pub fn write_raw(path: &str, data: &[f32]) {
    let mut b = Vec::with_capacity(data.len() * 4);
    data.iter().for_each(|v| b.extend(v.to_le_bytes()));
    std::fs::write(path, b).expect("write");
}
