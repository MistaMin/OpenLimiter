//! replay STATE.bin SIGNAL.f32 [index=plain | index~normalised ...]: the saved state, with the
//! overrides, over the signal (interleaved stereo f32, 48 kHz) in blocks of 512. Prints the output
//! peak and rms, the latency, and the peak difference to the latency-aligned input, dBFS.
//! replay dump: every parameter as "index id normalised-default unit steps".
use openlimiter::{OpenLimiter, INFO};
use openplugin::core::state::{decode_session, restore_params};
use openplugin::prelude::*;

fn db(x: f64) -> f64 {
    if x > 0.0 { 20.0 * x.log10() } else { -999.0 }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let first = args.next().expect("state or dump");
    if first == "dump" {
        for (i, p) in INFO.params.iter().enumerate() {
            println!("{i} {} {} {:?} {} {} {}", p.id, p.to_normalized(p.default), p.unit, p.steps, p.min, p.max);
        }
        return;
    }
    // replay plain STATE.bin overrides...: every value the overrides give, plain, space separated.
    let only_plain = first == "plain";
    let first = if only_plain { args.next().expect("state") } else { first };
    let state = std::fs::read(first).expect("read state");
    let signal: Vec<f32> = if only_plain {
        Vec::new()
    } else {
        let raw = std::fs::read(args.next().expect("signal")).expect("read signal");
        raw.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect()
    };
    let mut values = decode_session(&INFO, &state).expect("state decodes").values;
    for pair in args {
        if let Some((index, value)) = pair.split_once('~') {
            let index: usize = index.parse().unwrap();
            values[index] = INFO.params[index].from_normalized(value.parse().unwrap());
        } else {
            let (index, value) = pair.split_once('=').expect("index=value or index~normalised");
            values[index.parse::<usize>().unwrap()] = value.parse().unwrap();
        }
    }
    if only_plain {
        println!("{}", values.iter().map(f32::to_string).collect::<Vec<_>>().join(" "));
        return;
    }
    let mut plugin = OpenLimiter::default();
    assert!(restore_params(&mut plugin, &values), "restore");
    plugin.prepare(48_000.0, 512, 2);
    let (mut peak, mut sum, mut n) = (0.0f64, 0.0f64, 0usize);
    let mut out = Vec::with_capacity(signal.len());
    for block in signal.chunks(1024) {
        let mut left: Vec<f32> = block.iter().step_by(2).copied().collect();
        let mut right: Vec<f32> = block.iter().skip(1).step_by(2).copied().collect();
        let frames = left.len();
        plugin.process(&mut [left.as_mut_slice(), right.as_mut_slice()], frames);
        for &v in left.iter().chain(&right) {
            peak = peak.max(f64::from(v.abs()));
            sum += f64::from(v) * f64::from(v);
            n += 1;
        }
        for (&l, &r) in left.iter().zip(&right) {
            out.push(l);
            out.push(r);
        }
    }
    let late = plugin.latency() * 2;
    let diff = out.iter().skip(late).zip(&signal).fold(0.0f64, |m, (a, b)| m.max(f64::from((a - b).abs())));
    println!("peak {:.1} rms {:.1} latency {} diff {:.1}", db(peak), db((sum / n as f64).sqrt()), plugin.latency(), db(diff));
}
