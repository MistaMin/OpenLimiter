//! The three reverb-send cures: Type and Pre-Delay writes must ramp, and a Send pulled to its
//! bottom must let the engine's tail ring instead of clearing it.

#[path = "../src/reverb.rs"]
mod reverb;

use olm_api::Module;
use reverb::VocalReverb;
use sp9ce_engine::{Engine, Mode, ParamId};

const BLOCK: usize = 128;
const SR: f32 = 48_000.0;
const SEND_DB: f32 = -12.0;
const PRE_DELAY_MS: f32 = 40.0;

/// A deterministic voice-like phrase: three partials and a little noise, 30 Hz vibrato.
fn voice(frames: usize) -> Vec<f32> {
    let mut phase = 0.0f32;
    let mut noise = 0x1234_5678u32;
    (0..frames)
        .map(|i| {
            let t = i as f32 / SR;
            phase += (std::f32::consts::TAU * 5.0 * 30.0 / SR).sin() * 0.02;
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let n = ((noise >> 9) as f32 / (1u32 << 23) as f32 - 0.5) * 0.02;
            0.16 * (std::f32::consts::TAU * 220.0 * t + phase).sin()
                + 0.08 * (std::f32::consts::TAU * 660.0 * t).sin()
                + 0.04 * (std::f32::consts::TAU * 110.0 * t).sin()
                + n
        })
        .collect()
}

fn module(send_db: f32, pre_ms: f32, kind: f32) -> VocalReverb {
    let mut m = VocalReverb::default();
    m.set_param(0, send_db);
    m.set_param(1, pre_ms);
    m.set_param(2, kind);
    m.set_param(3, 1400.0);
    m.set_param(4, 6000.0);
    m.set_param(5, 100.0);
    m.prepare(SR, BLOCK);
    m
}

/// Render mono input through the wrapper, block by block; return the stereo wet output.
fn render(m: &mut VocalReverb, input: &[f32], at: Option<(usize, usize, f32)>) -> Vec<[f32; 2]> {
    let mut out = Vec::with_capacity(input.len());
    let mut left = [0.0; BLOCK];
    let mut right = [0.0; BLOCK];
    let mut block = 0;
    let mut at = at;
    while block * BLOCK < input.len() {
        if let Some((when, index, value)) = at {
            if block == when {
                m.set_param(index, value);
                at = None;
            }
        }
        let n = BLOCK.min(input.len() - block * BLOCK);
        left[..n].copy_from_slice(&input[block * BLOCK..block * BLOCK + n]);
        right[..n].copy_from_slice(&input[block * BLOCK..block * BLOCK + n]);
        m.process(&mut left[..n], &mut right[..n]);
        out.extend(left[..n].iter().zip(&right[..n]).map(|(&l, &r)| [l, r]));
        block += 1;
    }
    out
}

fn db(x: f64) -> f64 {
    if x <= 1.0e-12 { -240.0 } else { 20.0 * x.log10() }
}

fn own_step(out: &[[f32; 2]], from: usize, to: usize) -> f64 {
    let mut worst = 0.0f64;
    for i in from.max(1)..to.min(out.len()) {
        let (now, before) = (out[i], out[i - 1]);
        worst = worst.max((now[0] - before[0]).abs() as f64).max((now[1] - before[1]).abs() as f64);
    }
    db(worst)
}

fn peak(from: usize, to: usize, out: &[[f32; 2]]) -> f64 {
    let mut peak = 0.0f32;
    for frame in &out[from.min(out.len())..to.min(out.len())] {
        peak = peak.max(frame[0].abs()).max(frame[1].abs());
    }
    db(peak as f64)
}

#[test]
fn a_type_write_is_faded_out_loaded_and_faded_in() {
    let input = voice(SR as usize * 2);
    let write = 20;
    let mut written = module(SEND_DB, PRE_DELAY_MS, 0.0);
    let mut plain = module(SEND_DB, PRE_DELAY_MS, 0.0);
    let a = render(&mut written, &input, Some((write, 2, 2.0))); // Plate -> Hall
    let b = render(&mut plain, &input, None);
    let after = own_step(&a, write * BLOCK - 2, (write + 40) * BLOCK);
    let reference = own_step(&b, write * BLOCK - 2, (write + 40) * BLOCK);
    println!("type write: output step {after:+.1} dBFS, same passage without the write {reference:+.1} dBFS (old wrapper -33.3 dBFS; independent check -36)");
    assert!(after < -40.0, "the Type write still steps: {after:+.1} dBFS");
}

#[test]
fn a_pre_delay_write_crossfades_between_the_old_and_new_taps() {
    let input = voice(SR as usize * 2);
    let write = 40;
    let mut written = module(SEND_DB, PRE_DELAY_MS, 0.0);
    let mut plain = module(SEND_DB, PRE_DELAY_MS, 0.0);
    let a = render(&mut written, &input, Some((write, 1, 160.0)));
    let b = render(&mut plain, &input, None);
    let after = own_step(&a, write * BLOCK - 2, (write + 40) * BLOCK);
    let reference = own_step(&b, write * BLOCK - 2, (write + 40) * BLOCK);
    println!("pre-delay write: output step {after:+.1} dBFS, same passage without the write {reference:+.1} dBFS; old wrapper -43.2 dBFS");
    assert!(after < -44.5, "the Pre-Delay write still steps: {after:+.1} dBFS");
}

#[test]
fn pulling_the_send_down_lets_the_tail_ring_out() {
    let input = voice(SR as usize * 3);
    let write = 30;
    let mut m = module(SEND_DB, PRE_DELAY_MS, 0.0);
    let out = render(&mut m, &input, Some((write, 0, -60.0)));
    let off = write * BLOCK;
    let early = peak(off + BLOCK * 2, off + BLOCK * 12, &out); // 5..32 ms after the write
    let later = peak(off + BLOCK * 30, off + BLOCK * 80, &out); // 80..213 ms
    let much_later = peak(off + BLOCK * 150, off + BLOCK * 300, &out);
    println!("send off: peaks after the write {early:+.1}, {later:+.1}, {much_later:+.1} dBFS");
    assert!(early > -100.0, "the tail was cut at once: {early:+.1} dBFS");
    assert!(later < early + 1.0, "the tail did not fall: {early:+.1} -> {later:+.1} dBFS");
    assert!(much_later < later + 1.0, "the tail rose: {later:+.1} -> {much_later:+.1} dBFS");
}

/// Today's output for a fixed Pre-Delay: the engine's own pre-delay. The new wrapper delays the
/// input instead. Measure how the two differ; the Hall's early reflections are the intended part.
#[test]
fn a_fixed_pre_delay_now_sits_in_front_of_the_engine() {
    let input = voice(SR as usize * 2);
    let send = 10f32.powf(SEND_DB / 20.0);
    let mut old = Engine::new(Mode::Hall);
    old.activate(SR);
    old.load_defaults(Mode::Hall);
    old.set_param(ParamId::Mix, 1.0);
    old.set_param(ParamId::Predelay, 0.100);
    old.set_param(ParamId::ReverbTime, 1.4);
    old.set_param(ParamId::HfDamp, 6000.0);
    old.set_param(ParamId::Width, 1.0);
    let mut new = module(SEND_DB, 100.0, 2.0);
    let mut old_out = Vec::with_capacity(input.len());
    let mut new_out = Vec::with_capacity(input.len());
    let mut left = [0.0f32; BLOCK];
    let mut right = [0.0f32; BLOCK];
    let mut wet_l = [0.0f32; BLOCK];
    let mut wet_r = [0.0f32; BLOCK];
    for block in 0..input.len() / BLOCK {
        for i in 0..BLOCK {
            let x = input[block * BLOCK + i] * send;
            left[i] = x;
            right[i] = x;
        }
        old.process(&left, &right, &mut wet_l, &mut wet_r);
        old_out.extend(wet_l.iter().zip(&wet_r).map(|(&l, &r)| [l, r]));
        let mut l = left;
        let mut r = right;
        new.process(&mut l, &mut r);
        new_out.extend(l.iter().zip(&r).map(|(&l, &r)| [l, r]));
    }
    let mut sum = 0.0f64;
    let mut max = 0.0f64;
    for i in 0..old_out.len() {
        for ch in 0..2 {
            let d = (new_out[i][ch] - old_out[i][ch]).abs() as f64;
            sum += d * d;
            max = max.max(d);
        }
    }
    let rms = (sum / (old_out.len() * 2) as f64).sqrt();
    println!("fixed 100 ms Pre-Delay: new versus today's engine pre-delay, RMS difference {:.1} dB, peak {:.1} dB", db(rms), db(max));
    assert!(max > 1.0e-5, "the two paths are bit-identical, so the measurement is wrong");
}
