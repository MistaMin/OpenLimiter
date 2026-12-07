//! The reverb send on the vocals (`voxVerb`, 0b53b8c, in the head 01c9584), eight measurements:
//! (1) every parameter acts, (2) off and Send at the bottom are bit for bit the output without it,
//! (3) the dry vocals are untouched and the return is the engine's reverb of the vocals, (4) the return follows
//! the vocals' Level, Mute and Solo and nothing of another stem reaches it, (5) no latency, other stems and
//! residual untouched, (6) the tail, and the slot switched off and on, (7) Pre-Delay in samples, (8) what
//! happens when a parameter moves while the reverb rings.
//! The reference for the return is the reverb engine run on its own on the vocal stem as the module hands it over.
//!
//!   h4verb IN.wav MODEL.onnx
use h4probe::*;
use olm_api::Module;
use sp9ce_engine::{Engine, Mode, ParamId};
use stem_master::StemMaster;

const MODES: [Mode; 5] = [Mode::Plate, Mode::Chamber, Mode::Hall, Mode::Room, Mode::Ambience];
const TYPES: [&str; 5] = ["Plate", "Chamber", "Hall", "Room", "Ambience"];

#[derive(Clone, Copy)]
struct Setting {
    send: f32,
    pre_ms: f32,
    ty: usize,
    time_ms: f32,
    damp: f32,
    width: f32,
}

impl Default for Setting {
    fn default() -> Self {
        Setting { send: -18.0, pre_ms: 40.0, ty: 0, time_ms: 1400.0, damp: 6000.0, width: 100.0 }
    }
}

type Pair = [Vec<f32>; 2];

/// What the engine returns for this input (left, right) at this setting, run alone, in blocks of 512.
fn engine_return(input: &Pair, rate: f32, s: &Setting) -> Pair {
    let mut e = Engine::new(MODES[s.ty]);
    e.load_defaults(MODES[s.ty]);
    e.set_param(ParamId::Mix, 1.0);
    e.set_param(ParamId::Predelay, s.pre_ms / 1000.0);
    e.set_param(ParamId::ReverbTime, s.time_ms / 1000.0);
    e.set_param(ParamId::HfDamp, s.damp);
    e.set_param(ParamId::Width, s.width / 100.0);
    e.activate(rate);
    e.reset();
    let gain = if s.send <= -60.0 { 0.0 } else { 10.0f32.powf(s.send / 20.0) };
    let n = input[0].len();
    let mut out = [vec![0.0f32; n], vec![0.0f32; n]];
    for k in (0..n).step_by(BLOCK) {
        let end = (k + BLOCK).min(n);
        let l: Vec<f32> = input[0][k..end].iter().map(|v| v * gain).collect();
        let r: Vec<f32> = input[1][k..end].iter().map(|v| v * gain).collect();
        let [ol, or] = &mut out;
        e.process(&l, &r, &mut ol[k..end], &mut or[k..end]);
    }
    out
}

struct Ctx {
    rig: Rig,
    n: usize,
    rate: f32,
}

#[derive(Clone)]
struct Run {
    latency: usize,
    data: Pair,
    /// Largest difference between the first and the second pass from a reset (0 when bit equal).
    repeat: f32,
    /// Largest difference between the second and the third.
    settled: f32,
}

impl Ctx {
    fn values(&self, verb: bool, s: &Setting, solo: Option<usize>) -> Vec<f32> {
        let mut v = self.rig.defaults.clone();
        for (id, x) in [("voxVerbOn", f32::from(u8::from(verb))), ("voxVerbSend", s.send), ("voxVerbPreDelay", s.pre_ms), ("voxVerbType", s.ty as f32), ("voxVerbTime", s.time_ms), ("voxVerbDamping", s.damp), ("voxVerbWidth", s.width)] {
            v[self.rig.at(id)] = x;
        }
        if let Some(q) = solo {
            v[self.rig.at(&format!("{}Solo", STEMS[q]))] = 1.0;
        }
        v
    }

    /// The clip, then `extra` samples of silence with the transport playing (or stopped), from a reset; two passes,
    /// which must be equal. `change` = (parameter index, value, sample at which it is written); it is put back after.
    fn run(&mut self, v: &[f32], extra: usize, playing_after: bool, change: Option<(usize, f32, usize)>) -> Run {
        self.rig.apply(v);
        let go = |c: &mut Ctx| -> Pair {
            let n = c.n;
            c.rig.m.reset();
            let total = n + extra;
            let (mut l, mut r) = (c.rig.input[0].clone(), c.rig.input[1].clone());
            l.resize(total, 0.0);
            r.resize(total, 0.0);
            let mut done = false;
            for k in (0..total).step_by(BLOCK) {
                let e = (k + BLOCK).min(total);
                if let Some((p, to, at)) = change {
                    if !done && k >= at {
                        c.rig.m.set_param(p, to);
                        done = true;
                    }
                }
                c.rig.m.set_transport(k < n || playing_after, k as i64);
                c.rig.m.process(&mut l[k..e], &mut r[k..e]);
            }
            if let Some((p, _, _)) = change {
                c.rig.m.set_param(p, v[p]);
            }
            [l, r]
        };
        let first = go(self);
        let second = go(self);
        let third = go(self);
        let repeat = max_diff(&first, &second, 0, first[0].len());
        let settled = max_diff(&second, &third, 0, first[0].len());
        Run { latency: self.rig.m.latency(), data: second, repeat, settled }
    }

    fn stem_input(&self, run: &Run) -> Pair {
        run.data.clone()
    }
}

fn bits_equal(a: &Pair, b: &Pair) -> (bool, usize, f32) {
    let mut count = 0;
    let mut worst = 0.0f32;
    for c in 0..2 {
        for (x, y) in a[c].iter().zip(&b[c]) {
            if x.to_bits() != y.to_bits() {
                count += 1;
                worst = worst.max((x - y).abs());
            }
        }
    }
    (count == 0, count, worst)
}

fn minus(a: &Pair, b: &Pair) -> Pair {
    [0, 1].map(|c| a[c].iter().zip(&b[c]).map(|(x, y)| x - y).collect())
}

fn peak_range(x: &Pair, from: usize, to: usize) -> f32 {
    (0..2).fold(0.0f32, |w, c| x[c][from.min(x[c].len())..to.min(x[c].len())].iter().fold(w, |w, v| w.max(v.abs())))
}

fn rms_db(x: &Pair, from: usize, to: usize) -> f32 {
    let (mut s, mut k) = (0.0f64, 0usize);
    for c in 0..2 {
        for v in &x[c][from.min(x[c].len())..to.min(x[c].len())] {
            s += f64::from(*v) * f64::from(*v);
            k += 1;
        }
    }
    10.0 * (s / k.max(1) as f64).max(1e-45).log10() as f32
}

fn max_diff(a: &Pair, b: &Pair, from: usize, to: usize) -> f32 {
    (0..2).fold(0.0f32, |w, c| (from..to.min(a[c].len()).min(b[c].len())).fold(w, |w, i| w.max((a[c][i] - b[c][i]).abs())))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let rig = Rig::new(StemMaster::default(), &a[1], None, &a[2]);
    let (n, rate) = (rig.len(), rig.rate);
    let mut c = Ctx { rig, n, rate };
    let s0 = Setting::default();
    let skip = 2048; // 43 ms: the first 5 ms of a send fade in with the module's own switch fade
    println!("== the seven parameters at the head (id, range, default)");
    for id in ["voxVerbOn", "voxVerbSend", "voxVerbPreDelay", "voxVerbType", "voxVerbTime", "voxVerbDamping", "voxVerbWidth"] {
        let p = &c.rig.params[c.rig.at(id)];
        println!("   {id:16} {} .. {} default {} ({:?})", p.min, p.max, p.default, match p.kind { olm_api::Kind::Choice(l) => l.to_vec(), _ => vec![] });
    }
    let latency_off = c.run(&c.values(false, &s0, Some(0)), 0, false, None).latency;

    // ---- the reference return and the module's return, vocals alone
    let off = c.run(&c.values(false, &s0, Some(0)), 0, false, None);
    let on = c.run(&c.values(true, &s0, Some(0)), 0, false, None);
    let r0 = minus(&on.data, &off.data);
    let r0_ref = engine_return(&c.stem_input(&off), rate, &s0);
    println!("\n== (3) the dry vocals are untouched, the return is the engine's reverb of the vocals (default setting, vocals soloed)");
    println!("   vocals alone: rms {:.1} dBFS; the return: rms {:.1} dBFS, peak {:.1} dBFS ({:.1} dB under the vocals)", rms_db(&off.data, 0, n), rms_db(&r0, 0, n), db(peak_range(&r0, 0, n)), rms_db(&off.data, 0, n) - rms_db(&r0, 0, n));
    println!("   return (module on minus off) against the reverb engine run alone on the same vocals: largest difference {:.1} dBFS from sample {skip} on (first {skip}: {:.1})", db(max_diff(&r0, &r0_ref, skip, n)), db(max_diff(&r0, &r0_ref, 0, skip)));
    let dry_back = minus(&on.data, &r0_ref);
    println!("   module on, minus the engine's return, against the module off: largest difference {:.1} dBFS from sample {skip} on", db(max_diff(&dry_back, &off.data, skip, n)));
    let first_nonzero = (0..n).find(|&i| r0[0][i].abs() > 1e-9 || r0[1][i].abs() > 1e-9);
    println!("   the return is below 1e-9 until sample {:?} ({:.1} ms); the Pre-Delay is {} ms", first_nonzero, first_nonzero.unwrap_or(0) as f32 * 1000.0 / rate, s0.pre_ms);

    // ---- (1) every parameter acts
    println!("\n== (1) every parameter acts (vocals alone; return = on minus off; difference to the default return, and the return against the engine run alone)");
    let mut tests: Vec<(String, Setting)> = Vec::new();
    for v in [-60.0, -30.0, -6.0, 0.0] { tests.push((format!("Send {v} dB"), Setting { send: v, ..s0 })); }
    for v in [0.0, 5.0, 120.0, 200.0] { tests.push((format!("Pre-Delay {v} ms"), Setting { pre_ms: v, ..s0 })); }
    for t in 1..5 { tests.push((format!("Type {}", TYPES[t]), Setting { ty: t, ..s0 })); }
    for v in [200.0, 600.0, 3000.0, 6000.0] { tests.push((format!("Time {v} ms"), Setting { time_ms: v, ..s0 })); }
    for v in [500.0, 2000.0, 20000.0] { tests.push((format!("HF Damping {v} Hz"), Setting { damp: v, ..s0 })); }
    for v in [0.0, 50.0, 200.0] { tests.push((format!("Width {v} %"), Setting { width: v, ..s0 })); }
    println!("   On: off -> on: the return goes from silence to peak {:.1} dBFS", db(peak_range(&r0, 0, n)));
    let mut all_act = true;
    for (name, s) in &tests {
        let on_v = c.run(&c.values(true, s, Some(0)), 0, false, None);
        let r = minus(&on_v.data, &off.data);
        let rref = engine_return(&c.stem_input(&off), rate, s);
        let to_default = db(max_diff(&r, &r0, 0, n));
        let silent = peak_range(&r, 0, n) < 1e-9;
        if !silent { all_act &= to_default > -100.0 || s.send == s0.send && name.starts_with("Send"); }
        println!("   {name:22} return peak {:7.1} dBFS, differs from the default return by {:7.1} dBFS; against the engine alone {:7.1} dBFS (from {skip}); first and second pass from a reset differ by {:.1} dBFS, second and third by {:.1}", db(peak_range(&r, 0, n)), to_default, db(max_diff(&r, &rref, skip, n)), db(on_v.repeat), db(on_v.settled));
    }
    let again = c.run(&c.values(true, &s0, Some(0)), 0, false, None);
    println!("   back at the defaults the return is the first one again: {}", bits_equal(&again.data, &on.data).0);
    let _ = all_act;

    // the direction of the shaping parameters
    println!("\n== (1b) Width and HF Damping do what their names say (the return on the real vocals)");
    let corr_lr = |r: &Pair| -> f64 {
        let (mut ab, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
        for i in n / 8..n {
            let (x, y) = (f64::from(r[0][i]), f64::from(r[1][i]));
            ab += x * y;
            aa += x * x;
            bb += y * y;
        }
        ab / (aa * bb).sqrt().max(1e-30)
    };
    let brightness = |r: &Pair| -> f64 {
        // energy of the first difference over the energy: grows with the high frequencies
        let (mut d, mut e) = (0.0f64, 0.0f64);
        for ch in 0..2 {
            for i in n / 8 + 1..n {
                d += (f64::from(r[ch][i]) - f64::from(r[ch][i - 1])).powi(2);
                e += f64::from(r[ch][i]).powi(2);
            }
        }
        10.0 * (d / e.max(1e-30)).log10()
    };
    for w in [0.0f32, 50.0, 100.0, 200.0] {
        let s = Setting { width: w, ..s0 };
        let r = minus(&c.run(&c.values(true, &s, Some(0)), 0, false, None).data, &off.data);
        println!("   Width {w:5.0} %: correlation between the return's left and right {:+.3}, left rms {:.1} dBFS, right rms {:.1} dBFS", corr_lr(&r), rms_db(&[r[0].clone(), r[0].clone()], n / 8, n), rms_db(&[r[1].clone(), r[1].clone()], n / 8, n));
    }
    for d in [500.0f32, 2000.0, 6000.0, 20000.0] {
        let s = Setting { damp: d, ..s0 };
        let w = c.run(&c.values(true, &s, None), 3 * rate as usize, true, None);
        let o = c.run(&c.values(false, &s, None), 3 * rate as usize, true, None);
        let r = minus(&w.data, &o.data);
        let tail: Pair = [r[0][n + 24000..n + 3 * rate as usize].to_vec(), r[1][n + 24000..n + 3 * rate as usize].to_vec()];
        let nn = tail[0].len();
        let (mut dd, mut ee) = (0.0f64, 0.0f64);
        for ch in 0..2 { for i in 1..nn { dd += (f64::from(tail[ch][i]) - f64::from(tail[ch][i - 1])).powi(2); ee += f64::from(tail[ch][i]).powi(2); } }
        println!("   HF Damping {d:6.0} Hz: brightness of the tail 0.5 to 3 s after the clip {:+.1} dB (first-difference energy over energy; higher = brighter), tail rms {:.1} dBFS", 10.0 * (dd / ee.max(1e-30)).log10(), rms_db(&tail, 0, nn));
    }
    let _ = brightness;

    // ---- (2) off, and Send at the bottom
    println!("\n== (2) switched off, and Send at the bottom of its range: bit for bit the output without it");
    for (label, solo) in [("full mix", None), ("vocals alone", Some(0usize))] {
        let reference = c.run(&c.values(false, &s0, solo), 0, false, None);
        let cases: Vec<(&str, Vec<f32>)> = vec![
            ("On, Send -60 dB (bottom)", c.values(true, &Setting { send: -60.0, ..s0 }, solo)),
            ("On, Send -60 dB, other settings (Hall, 6 s, width 200)", c.values(true, &Setting { send: -60.0, ty: 2, time_ms: 6000.0, width: 200.0, ..s0 }, solo)),
            ("Off, Send 0 dB", c.values(false, &Setting { send: 0.0, ..s0 }, solo)),
            ("Off, as it comes (Send -18 dB)", c.values(false, &s0, solo)),
            ("On, Send -59 dB (just above the bottom)", c.values(true, &Setting { send: -59.0, ..s0 }, solo)),
        ];
        for (name, v) in cases {
            let out = c.run(&v, 0, false, None);
            let (eq, count, worst) = bits_equal(&out.data, &reference.data);
            println!("   {label:12} {name:56}: bit equal {eq}; {count} samples differ, largest {:.1} dBFS", db(worst));
        }
    }
    // the switch and the send pulled down while it rings
    for (name, param, to) in [("On switched off at 1.0 s", "voxVerbOn", 0.0f32), ("Send pulled to -60 dB at 1.0 s", "voxVerbSend", -60.0)] {
        let v = c.values(true, &s0, Some(0));
        let p = c.rig.at(param);
        let at = c.rig.rate as usize;
        let changed = c.run(&v, 0, false, Some((p, to, at)));
        // the first sample after which it is bit equal to the output without the reverb, to the end
        let bad = (at..n).rev().find(|&i| changed.data[0][i].to_bits() != off.data[0][i].to_bits() || changed.data[1][i].to_bits() != off.data[1][i].to_bits());
        println!("   {name}: exactly the output without the reverb from sample {:?} on, i.e. {:.1} ms after the write (block {} samples)", bad.map(|b| b + 1), bad.map_or(0.0, |b| (b + 1 - at) as f32 * 1000.0 / rate), BLOCK);
    }

    // ---- (4) Level, Mute, Solo
    println!("\n== (4) the return follows the vocals' Level, Mute and Solo; nothing of another stem reaches it");
    let level_p = c.rig.at("vocalsLevel");
    println!("   vocals Level range {} .. {} dB", c.rig.params[level_p].min, c.rig.params[level_p].max);
    for lv in [-12.0f32, -24.0, 6.0] {
        if lv < c.rig.params[level_p].min || lv > c.rig.params[level_p].max { continue; }
        let mut v_off = c.values(false, &s0, Some(0));
        v_off[level_p] = lv;
        let mut v_on = c.values(true, &s0, Some(0));
        v_on[level_p] = lv;
        let (o, w) = (c.run(&v_off, 0, false, None), c.run(&v_on, 0, false, None));
        let r = minus(&w.data, &o.data);
        let rref = engine_return(&c.stem_input(&o), rate, &s0);
        println!("   Level {lv:+5.1} dB: return rms {:.2} dBFS (default Level {:.2}: {:+.2} dB, Level moved {lv:+.1}); against the engine alone on the leveled vocals {:.1} dBFS", rms_db(&r, 0, n), rms_db(&r0, 0, n), rms_db(&r, 0, n) - rms_db(&r0, 0, n), db(max_diff(&r, &rref, skip, n)));
    }
    let mute_p = c.rig.at("vocalsMute");
    {
        let mut v_off = c.values(false, &s0, None);
        v_off[mute_p] = 1.0;
        let mut v_on = c.values(true, &s0, None);
        v_on[mute_p] = 1.0;
        let (o, w) = (c.run(&v_off, 0, false, None), c.run(&v_on, 0, false, None));
        let (eq, count, worst) = bits_equal(&w.data, &o.data);
        println!("   vocals muted from the start, full mix: with the send on vs off: bit equal {eq}, {count} samples differ, largest {:.1} dBFS", db(worst));
        let (vo, vw) = (c.values(false, &s0, None), c.values(true, &s0, None));
        let at = c.rig.rate as usize;
        let (o, w) = (c.run(&vo, 0, false, Some((mute_p, 1.0, at))), c.run(&vw, 0, false, Some((mute_p, 1.0, at))));
        let r = minus(&w.data, &o.data);
        let rref = engine_return(&minus(&o.data, &minus(&o.data, &c.run(&c.values(false, &s0, Some(0)), 0, false, None).data)), rate, &s0);
        let _ = rref;
        let before = db(peak_range(&r, at - 4800, at));
        println!("   vocals muted at 1.0 s, full mix: return peak in the 0.1 s before {before:.1} dBFS, in the 0.1 s after {:.1} dBFS, in the last 0.2 s {:.1} dBFS (it rings out; no new sound goes in)", db(peak_range(&r, at, at + 4800)), db(peak_range(&r, n - 9600, n)));
    }
    for q in 1..4 {
        let (o, w) = (c.run(&c.values(false, &s0, Some(q)), 0, false, None), c.run(&c.values(true, &s0, Some(q)), 0, false, None));
        let (eq, count, worst) = bits_equal(&w.data, &o.data);
        println!("   {} alone, send on vs off: bit equal {eq}; {count} samples differ, largest {:.1} dBFS (the engine's own constant of 1.6e-20 is -394 dBFS)", STEMS[q], db(worst));
    }
    {
        let (o, w) = (c.run(&c.values(false, &s0, None), 0, false, None), c.run(&c.values(true, &s0, None), 0, false, None));
        let r_mix = minus(&w.data, &o.data);
        println!("   return in the full mix against the return with the vocals alone: largest difference {:.1} dBFS (float rounding of the sum), return peak {:.1} dBFS", db(max_diff(&r_mix, &r0, 0, n)), db(peak_range(&r_mix, 0, n)));
        let rref = engine_return(&minus(&on.data, &r0), rate, &s0);
        let _ = rref;
    }

    // ---- (5) latency, other stems, residual
    println!("\n== (5) no latency; other stems and the residual untouched");
    let supp_on = c.rig.at("suppOn");
    for (label, extra) in [("nothing else on", vec![]), ("a Suppressor on the vocals (2047)", vec![(supp_on, 1.0f32), (c.rig.at("suppStem"), 0.0)])] {
        let mut vo = c.values(false, &s0, None);
        let mut vw = c.values(true, &s0, None);
        for (i, x) in &extra { vo[*i] = *x; vw[*i] = *x; }
        let (o, w) = (c.run(&vo, 0, false, None), c.run(&vw, 0, false, None));
        println!("   {label}: reported latency without the send {}, with it {} (latency told while the send is off: {})", o.latency, w.latency, latency_off);
        // the full mix less the engine's return of the vocals, against the mix without: stems and residual untouched
        let mut vo_solo = vo.clone();
        vo_solo[c.rig.at("vocalsSolo")] = 1.0;
        let os = c.run(&vo_solo, 0, false, None);
        let rref = engine_return(&c.stem_input(&os), rate, &s0);
        let aligned = |x: &Pair, lat: usize| -> Pair { [0, 1].map(|ch| x[ch][lat..].to_vec()) };
        let (a, b) = (aligned(&w.data, w.latency), aligned(&o.data, o.latency));
        let minus_ref = [0, 1].map(|ch| a[ch].iter().enumerate().map(|(i, v)| v - rref[ch].get(i + o.latency).copied().unwrap_or(0.0)).collect::<Vec<f32>>());
        println!("      full mix with the send, less the engine's return of the vocals, against the mix without: largest difference {:.1} dBFS (stems and residual untouched)", db(max_diff(&minus_ref, &b, skip + w.latency, a[0].len())));
    }

    // ---- (6) the tail and the slot
    println!("\n== (6) the tail after the vocals stop (the clip ends; the transport plays on in silence; return peaks per 10 ms)");
    let window = 480;
    let long = 40 * rate as usize;
    let tail_cases: Vec<(&str, Setting)> = vec![("default (Plate, 1.4 s, Send -18 dB)", s0), ("Time 6 s (Send -18 dB)", Setting { time_ms: 6000.0, ..s0 }), ("Time 6 s, Send 0 dB", Setting { time_ms: 6000.0, send: 0.0, ..s0 }), ("Hall, Time 6 s, Send -18 dB", Setting { ty: 2, time_ms: 6000.0, ..s0 })];
    let silence_off = c.run(&c.values(false, &s0, None), long, true, None);
    for (name, s) in &tail_cases {
        let w = c.run(&c.values(true, s, None), long, true, None);
        let r = minus(&w.data, &silence_off.data);
        let env: Vec<f32> = (n..n + long).step_by(window).map(|i| db(peak_range(&r, i, i + window))).collect();
        let at_stop = db(peak_range(&r, n - 4800, n));
        let last_above = |t: f32| env.iter().rposition(|e| *e >= t).map_or(0.0, |k| (k + 1) as f32 * 10.0);
        let zero_from = (n..n + long).rev().find(|&i| r[0][i].abs() > 1e-15 || r[1][i].abs() > 1e-15).map_or(0, |i| i + 1 - n);
        println!("   {name:40}: return peak in the last 0.1 s of the clip {at_stop:.1} dBFS; below -60 dBFS after {:.0} ms, below -100 dBFS after {:.0} ms, below -120 dBFS after {:.0} ms; under 1e-15 from {:.0} ms", last_above(-60.0), last_above(-100.0), last_above(-120.0), zero_from as f32 * 1000.0 / rate);
        let rel: Vec<String> = [250usize, 500, 1000, 2000, 3000, 4000, 6000, 8000].iter().map(|ms| format!("{ms} ms {:.0}", env[(*ms * rate as usize / 1000) / window])).collect();
        println!("      peak (dBFS) at: {}", rel.join(", "));
    }
    // the same with the transport stopped after the clip
    {
        let w = c.run(&c.values(true, &s0, None), long, false, None);
        let o = c.run(&c.values(false, &s0, None), long, false, None);
        let r = minus(&w.data, &o.data);
        let env: Vec<f32> = (n..n + long).step_by(window).map(|i| db(peak_range(&r, i, i + window))).collect();
        let last_above = |t: f32| env.iter().rposition(|e| *e >= t).map_or(0.0, |k| (k + 1) as f32 * 10.0);
        println!("   default, transport stopped after the clip: below -60 dBFS after {:.0} ms, below -100 dBFS after {:.0} ms", last_above(-60.0), last_above(-100.0));
    }
    println!("\n   the slot switched off while it rings (the chain stops calling the module: the output is the input, no fade; `Chain::set`, `Chain::process`); the step is the return at that sample:");
    let w = c.run(&c.values(true, &s0, None), 0, false, None);
    let o = c.run(&c.values(false, &s0, None), 0, false, None);
    let r = minus(&w.data, &o.data);
    let mix_peak = peak_range(&o.data, 0, n);
    for (label, at) in [("0.30 s", rate as usize * 3 / 10), ("0.60 s", rate as usize * 6 / 10), ("1.00 s", rate as usize), ("1.50 s", rate as usize * 3 / 2), ("1.95 s (vocals at the end of the clip)", n - 4800)] {
        let step = (r[0][at].abs()).max(r[1][at].abs());
        let local = (at - 240..at + 240).fold(0.0f32, |m, i| m.max(o.data[0][i].abs()).max(o.data[1][i].abs()));
        let jump = (at - 240..at + 240).fold(0.0f32, |m, i| m.max((o.data[0][i] - o.data[0][i - 1]).abs()));
        println!("      cut at {label}: step {:.1} dBFS; the mix around it peaks at {:.1} dBFS and changes by up to {:.1} dBFS from one sample to the next; step {:+.1} dB against that change", db(step), db(local), db(jump), db(step) - db(jump));
    }
    println!("      the return over the whole clip: peak {:.1} dBFS, rms {:.1} dBFS (mix peak {:.1} dBFS)", db(peak_range(&r, 0, n)), rms_db(&r, 0, n), db(mix_peak));
    // the step after the vocals have stopped: a tail running into silence
    let wl = c.run(&c.values(true, &s0, None), long / 4, true, None);
    let ol = c.run(&c.values(false, &s0, None), long / 4, true, None);
    let rl = minus(&wl.data, &ol.data);
    for ms in [20usize, 100, 250, 500, 1000] {
        let at = n + ms * rate as usize / 1000;
        println!("      cut {ms} ms after the clip ends (the rest is silent): step {:.1} dBFS", db(rl[0][at].abs().max(rl[1][at].abs())));
    }
    // switched on again: the chain resets the module first
    println!("\n   the slot switched on again (`Chain::set` resets the module first): the clip from 1.3 s on, after a reset, the return alone (send on minus send off, both after the same reset), against the engine started from silence");
    {
        let cut = rate as usize * 13 / 10; // the module has been out of the path
        let mut resumed = Vec::new();
        for verb in [true, false] {
            let v = c.values(verb, &s0, Some(0));
            c.rig.apply(&v);
            let passes: Vec<Pair> = (0..2).map(|_| {
                c.rig.m.reset();
                let (mut l, mut rr) = (c.rig.input[0].clone(), c.rig.input[1].clone());
                for k in (cut..n).step_by(BLOCK) {
                    let e = (k + BLOCK).min(n);
                    c.rig.m.set_transport(true, k as i64);
                    c.rig.m.process(&mut l[k..e], &mut rr[k..e]);
                }
                [l[cut..n].to_vec(), rr[cut..n].to_vec()]
            }).collect();
            resumed.push(passes[1].clone());
        }
        let rret = minus(&resumed[0], &resumed[1]);
        let rref = engine_return(&resumed[1], rate, &s0);
        println!("      return in the first 40 ms after the switch-on: peak {:.1} dBFS (below 1e-9 until sample {:?}); the engine started from silence: {:.1} dBFS in those 40 ms; later against the engine from silence {:.1} dBFS", db(peak_range(&rret, 0, 1920)), (0..n - cut).find(|&i| rret[0][i].abs() > 1e-9 || rret[1][i].abs() > 1e-9), db(peak_range(&rref, 0, 1920)), db(max_diff(&rret, &rref, 2048, n - cut)));
    }

    // ---- (7) Pre-Delay
    println!("\n== (7) Pre-Delay in samples against its setting");
    println!("   through the module on the real vocals: the return at Pre-Delay P against the return at 0 ms, best lag by cross-correlation");
    let r_zero = {
        let s = Setting { pre_ms: 0.0, ..s0 };
        let w = c.run(&c.values(true, &s, Some(0)), 0, false, None);
        minus(&w.data, &off.data)
    };
    let corr = |a: &Pair, b: &Pair, lag: usize| -> f64 { (0..2).map(|c| (lag..a[c].len()).map(|i| f64::from(a[c][i]) * f64::from(b[c][i - lag])).sum::<f64>()).sum::<f64>() };
    for p in [1.0f32, 5.0, 10.0, 20.0, 40.0, 80.0, 120.0, 200.0] {
        let s = Setting { pre_ms: p, ..s0 };
        let w = c.run(&c.values(true, &s, Some(0)), 0, false, None);
        let r = minus(&w.data, &off.data);
        let expect = (p * rate / 1000.0).round() as usize;
        let lo = expect.saturating_sub(64);
        let best = (lo..expect + 65).max_by(|x, y| corr(&r, &r_zero, *x).total_cmp(&corr(&r, &r_zero, *y))).expect("lags");
        println!("      Pre-Delay {p:5.1} ms = {expect:5} samples: best lag {best:5} samples ({:+} against the setting)", best as i64 - expect as i64);
    }
    println!("   the engine alone on a single impulse: first sample of the return above 1e-6 and the loudest sample");
    for (label, ty) in [("Plate", 0usize), ("Chamber", 1), ("Hall", 2), ("Room", 3), ("Ambience", 4)] {
        let mut line = Vec::new();
        for p in [0.0f32, 40.0, 120.0] {
            let s = Setting { pre_ms: p, ty, send: 0.0, ..s0 };
            let mut imp: Pair = [vec![0.0; 96000], vec![0.0; 96000]];
            imp[0][0] = 1.0;
            imp[1][0] = 1.0;
            let out = engine_return(&imp, rate, &s);
            let first = (0..96000).find(|&i| out[0][i].abs() > 1e-6 || out[1][i].abs() > 1e-6).unwrap_or(0);
            let loud = (0..96000).max_by(|&x, &y| out[0][x].abs().max(out[1][x].abs()).total_cmp(&out[0][y].abs().max(out[1][y].abs()))).unwrap_or(0);
            line.push(format!("P {p:3} ms (= {:4} samples): first {first:5}, loudest {loud:5}", (p * rate / 1000.0).round() as usize));
        }
        println!("      {label:9} {}", line.join(" | "));
    }

    println!("   what arrives before the Pre-Delay (engine alone, an impulse, Send 0 dB): peak before it against the peak overall");
    for (label, ty) in [("Plate", 0usize), ("Chamber", 1), ("Hall", 2), ("Room", 3), ("Ambience", 4)] {
        let p = 120.0f32;
        let s = Setting { pre_ms: p, ty, send: 0.0, ..s0 };
        let mut imp: Pair = [vec![0.0; 96000], vec![0.0; 96000]];
        imp[0][0] = 1.0;
        imp[1][0] = 1.0;
        let out = engine_return(&imp, rate, &s);
        let pre = (p * rate / 1000.0).round() as usize;
        let before = peak_range(&out, 0, pre);
        let first = (0..pre).find(|&i| out[0][i].abs() > 1e-6 || out[1][i].abs() > 1e-6);
        println!("      {label:9} Pre-Delay 120 ms: before it peak {:.1} dBFS (first above 1e-6 at sample {:?}), overall peak {:.1} dBFS", db(before), first, db(peak_range(&out, 0, 96000)));
    }
    // the same through the module on the real vocals: the return before the Pre-Delay with Hall at 120 ms
    {
        let s = Setting { pre_ms: 120.0, ty: 2, ..s0 };
        let w = c.run(&c.values(true, &s, Some(0)), 0, false, None);
        let r = minus(&w.data, &off.data);
        println!("      through the module, Hall, Pre-Delay 120 ms: return peak in the first 120 ms {:.1} dBFS, overall {:.1} dBFS", db(peak_range(&r, 0, 5760)), db(peak_range(&r, 0, n)));
    }

    // ---- (8) a parameter moved while it rings
    println!("\n== (8) a parameter written while the reverb rings (at 1.0 s; the return's largest step from one sample to the next in the 20 ms after, against the same stretch without the write)");
    let base_v = c.values(true, &s0, Some(0));
    let base = c.run(&base_v, 0, false, None);
    let r_base = minus(&base.data, &off.data);
    let at = rate as usize;
    let writes: Vec<(&str, &str, f32)> = vec![
        ("Pre-Delay 40 -> 120 ms", "voxVerbPreDelay", 120.0), ("Pre-Delay 40 -> 0 ms", "voxVerbPreDelay", 0.0), ("Type Plate -> Hall", "voxVerbType", 2.0), ("Type Plate -> Room", "voxVerbType", 3.0),
        ("Time 1.4 -> 6 s", "voxVerbTime", 6000.0), ("Time 1.4 -> 0.2 s", "voxVerbTime", 200.0), ("HF Damping 6 k -> 1 kHz", "voxVerbDamping", 1000.0), ("Width 100 -> 0 %", "voxVerbWidth", 0.0), ("Width 100 -> 200 %", "voxVerbWidth", 200.0),
        ("Send -18 -> -6 dB", "voxVerbSend", -6.0), ("Send -18 -> -60 dB (off)", "voxVerbSend", -60.0), ("On 1 -> 0", "voxVerbOn", 0.0),
    ];
    let step_of = |r: &Pair, from: usize, to: usize| (0..2).fold(0.0f32, |m, ch| (from..to).fold(m, |m, i| m.max((r[ch][i] - r[ch][i - 1]).abs())));
    let plain = step_of(&r_base, at, at + 960);
    {
        let p = c.rig.at("voxVerbOn");
        let before = c.rig.m.latency();
        c.rig.m.set_param(p, 1.0);
        println!("   latency read at once after a write of the On switch: {before} before, {} after", c.rig.m.latency());
    }
    println!("   without a write: the return's largest sample-to-sample step in 20 ms after 1.0 s is {:.1} dBFS, the return peak there {:.1} dBFS", db(plain), db(peak_range(&r_base, at, at + 960)));
    for (label, id, to) in writes {
        let p = c.rig.at(id);
        let w = c.run(&base_v, 0, false, Some((p, to, at)));
        let r = minus(&w.data, &off.data);
        let step = step_of(&r, at, at + 960);
        let d = minus(&r, &r_base);
        let late = db(peak_range(&minus(&r, &r_base), at, at + 4800));
        println!("   {label:28}: (in the 100 ms after, the return differs from the unwritten by up to {late:.1} dBFS); largest step {:.1} dBFS ({:+.1} dB against the unwritten return); the written return differs from the unwritten by up to {:.1} dBFS in the 20 ms after; the largest single step in the difference {:.1} dBFS", db(step), db(step) - db(plain), db(peak_range(&d, at, at + 960)), db(step_of(&d, at, at + 960)));
    }
    println!("\nrenders done");
}
