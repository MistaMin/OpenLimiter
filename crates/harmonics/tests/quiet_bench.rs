//! Cycles per sample on the material the speed table does not have: silence, quiet tones and
//! noise, a low tone at a normal level. Stereo, 48 kHz, blocks of 512, ADAA and ADAA2.

use harmonics::*;
use olm_api::Module;

#[cfg(target_os = "macos")]
fn counters() -> (u64, u64) {
    extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    }
    let mut buf = [0u64; 64];
    // SAFETY: the buffer is larger than `rusage_info_v4`.
    let ok = unsafe { proc_pid_rusage(std::process::id() as i32, 4, buf.as_mut_ptr()) } == 0;
    if ok {
        (buf[2 + 29], buf[2 + 30])
    } else {
        (0, 0)
    }
}
#[cfg(not(target_os = "macos"))]
fn counters() -> (u64, u64) {
    (0, 0)
}

fn signal(kind: usize, sr: f32, n: usize, mut seed: u32) -> Vec<f32> {
    let tau = std::f32::consts::TAU;
    (0..n)
        .map(|i| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let t = i as f32 / sr;
            let noise = seed as f32 / u32::MAX as f32 - 0.5;
            match kind {
                0 => {
                    let env = if (t * 2.0).fract() < 0.1 { 1.0 } else { 0.35 };
                    env * (0.5 * (t * 55.0 * tau).sin() + 0.25 * (t * 1234.0 * tau).sin() + 0.3 * noise)
                }
                1 => 0.0,
                // -40 dBFS, 1 kHz
                2 => 0.01 * (t * 1000.0 * tau).sin(),
                // noise floor about -66 dBFS
                3 => 0.001 * noise,
                // -6 dBFS, 50 Hz
                4 => 0.5 * (t * 50.0 * tau).sin(),
                // -12 dBFS, 440 Hz
                _ => 0.25 * (t * 440.0 * tau).sin(),
            }
        })
        .collect()
}

#[test]
#[ignore]
fn quiet_table() {
    let (rate, block) = (48_000.0f32, 512usize);
    let n = (rate as usize / block) * block;
    let max = [(P_H2, H_MAX_DB), (P_H3, H_MAX_DB), (P_H4, H_MAX_DB), (P_H5, H_MAX_DB)];
    let mut adaa2_row = vec![(P_ANTI_ALIAS, AA_ADAA2 as f32), (P_DRIVE, 12.0)];
    adaa2_row.extend(max);
    let rows: [(&str, Vec<(usize, f32)>); 3] = [("adaa default", vec![]), ("adaa2 default", vec![(P_ANTI_ALIAS, AA_ADAA2 as f32)]), ("adaa2 row", adaa2_row)];
    let names = ["programme", "silence", "1k -40dB", "noise -66dB", "50Hz -6dB", "440Hz -12dB"];
    let mut text = String::from("row | signal | us/block | instr/sample | cycles/sample | IPC\n");
    for (name, sets) in &rows {
        for (kind, sig) in names.iter().enumerate() {
            let (src_l, src_r) = (signal(kind, rate, n, 0x2545_f491), signal(kind, rate, n, 0x1b87_3593));
            let mut best = (f64::INFINITY, 0.0);
            for _ in 0..3 {
                let mut m = Harmonics::default();
                for (i, v) in sets {
                    m.set_param(*i, *v);
                }
                m.prepare(rate, block);
                let (mut l, mut r) = (src_l.clone(), src_r.clone());
                for (a, b) in l[..n / 4].chunks_mut(block).zip(r[..n / 4].chunks_mut(block)) {
                    m.process(a, b);
                }
                let (mut l, mut r) = (src_l.clone(), src_r.clone());
                let c0 = counters();
                for (a, b) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
                    m.process(a, b);
                }
                let c1 = counters();
                let cyc = (c1.1 - c0.1) as f64 / n as f64;
                if cyc < best.0 {
                    best = (cyc, (c1.0 - c0.0) as f64 / n as f64);
                }
                std::hint::black_box(&l);
            }
            let line = format!("{name} | {sig} | 0 | {:.0} | {:.0} | 0\n", best.1, best.0);
            print!("{line}");
            text.push_str(&line);
        }
    }
    if let Ok(path) = std::env::var("PERF_OUT") {
        std::fs::write(path, text).expect("write table");
    }
}
