//! The linear-phase crossover: the bands add up to the delayed input at every rate, band count
//! and slope; each split is a zero-phase low-pass of its slope; a frequency change does not
//! click; nothing allocates; and the module with it nulls where the Linkwitz-Riley one cannot.
use multiband::crossover::{Slope, MAX_BANDS};
use multiband::linear::LinearCrossover;
use multiband::{Multiband, PARAMS, P_BAND_COUNT, P_XOVER_BASE, P_XOVER_SLOPE};
use olm_api::Module;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
}

struct Counting;

fn note_allocation() {
    let _ = ALLOCATIONS.try_with(|count| {
        if let Some(value) = count.get() {
            count.set(Some(value + 1));
        }
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note_allocation();
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const SLOPES: [Slope; 3] = [Slope::Db12, Slope::Db24, Slope::Db48];

/// Noise plus a low and a high tone, different per channel.
fn music(n: usize, rate: f32) -> (Vec<f32>, Vec<f32>) {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut noise = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f32 / (1u64 << 24) as f32 - 0.5
    };
    let tone = |i: usize, hz: f64| (std::f64::consts::TAU * hz * i as f64 / f64::from(rate)).sin() as f32;
    let left = (0..n).map(|i| 0.3 * noise() + 0.3 * tone(i, 55.0) + 0.1 * tone(i, 6_100.0)).collect();
    let right = (0..n).map(|i| 0.3 * noise() + 0.2 * tone(i, 55.0) - 0.1 * tone(i, 9_300.0)).collect();
    (left, right)
}

fn bands(n: usize) -> [Vec<f32>; MAX_BANDS] {
    std::array::from_fn(|_| vec![0.0; n])
}

/// Runs the crossover in uneven blocks and returns the bands, left and right.
fn split(x: &mut LinearCrossover, l: &[f32], r: &[f32]) -> ([Vec<f32>; MAX_BANDS], [Vec<f32>; MAX_BANDS]) {
    let (mut out_l, mut out_r) = (bands(l.len()), bands(l.len()));
    let (mut bl, mut br) = (bands(700), bands(700));
    let mut at = 0;
    for size in [1usize, 7, 64, 3, 500, 512, 33, 700].iter().cycle() {
        let n = (*size).min(l.len() - at);
        if n == 0 {
            break;
        }
        x.split_block(&l[at..at + n], &r[at..at + n], &mut bl, &mut br);
        for band in 0..MAX_BANDS {
            out_l[band][at..at + n].copy_from_slice(&bl[band][..n]);
            out_r[band][at..at + n].copy_from_slice(&br[band][..n]);
        }
        at += n;
    }
    (out_l, out_r)
}

/// Error energy over reference energy in dB, and the largest sample error.
fn error(got: &[f32], want: &[f32]) -> (f64, f32) {
    let err: f64 = got.iter().zip(want).map(|(g, w)| (f64::from(*g) - f64::from(*w)).powi(2)).sum();
    let reference: f64 = want.iter().map(|w| f64::from(*w).powi(2)).sum();
    (10.0 * (err / reference).log10(), got.iter().zip(want).map(|(g, w)| (g - w).abs()).fold(0.0, f32::max))
}

#[test]
fn bands_sum_to_the_delayed_input() {
    let (mut worst_db, mut worst_abs) = (f64::NEG_INFINITY, 0.0f32);
    for rate in [22_050.0f32, 44_100.0, 48_000.0, 88_200.0, 96_000.0, 176_400.0, 192_000.0, 352_800.0, 384_000.0] {
        let mut x = LinearCrossover::default();
        x.prepare(rate);
        let lat = x.latency();
        let (l, r) = music(lat + (0.1 * rate) as usize, rate);
        for count in 1..=MAX_BANDS {
            for slope in SLOPES {
                x.set_topology(count, slope);
                x.reset();
                let (out_l, out_r) = split(&mut x, &l, &r);
                for (out, input) in [(&out_l, &l), (&out_r, &r)] {
                    let sum: Vec<f32> = (0..input.len()).map(|i| out[..count].iter().map(|band| band[i]).sum()).collect();
                    // Before the latency the sum is silence too: the low-passes ring ahead, the bands cancel it.
                    let want: Vec<f32> = std::iter::repeat_n(0.0, lat).chain(input[..input.len() - lat].iter().copied()).collect();
                    let (db, abs) = error(&sum, &want);
                    (worst_db, worst_abs) = (worst_db.max(db), worst_abs.max(abs));
                    assert!(db < -130.0, "{rate} Hz, {count} bands, {slope:?}: {db:.1} dB");
                    // Every band carries signal, or the sum would be trivial.
                    if count > 1 {
                        assert!(out[..count].iter().all(|band| band[lat..].iter().any(|v| v.abs() > 1e-4)), "{rate} Hz, {count} bands, {slope:?}");
                    }
                }
            }
        }
        println!("{rate} Hz: latency {lat} samples ({:.1} ms)", 1000.0 * lat as f32 / rate);
    }
    println!("worst reconstruction over 9 rates, 1 to 6 bands, 3 slopes: {worst_db:.1} dB, largest sample error {worst_abs:.1e}");
}

/// A tone through a two-way split: both bands are in phase with the delayed input, and their
/// levels are the Linkwitz-Riley magnitudes of the slope.
#[test]
fn each_split_is_a_zero_phase_low_pass_of_its_slope() {
    let rate = 48_000.0f32;
    let mut x = LinearCrossover::default();
    x.prepare(rate);
    let lat = x.latency();
    for (slope, order) in SLOPES.into_iter().zip([2, 4, 8]) {
        x.set_topology(2, slope);
        x.set_freq(0, 1_000.0);
        for hz in [250.0f64, 1_000.0, 4_000.0] {
            x.reset();
            let tone: Vec<f32> = (0..lat + 9_600).map(|i| (std::f64::consts::TAU * hz * i as f64 / f64::from(rate)).sin() as f32).collect();
            let (out, _) = split(&mut x, &tone, &tone);
            let low = 1.0 / (1.0 + (hz / 1_000.0).powi(order));
            // Past the filter's own length the tone is steady.
            let from = 2 * lat;
            for (band, gain) in [(0, low), (1, 1.0 - low)] {
                let want: Vec<f32> = tone[from - lat..tone.len() - lat].iter().map(|v| v * gain as f32).collect();
                let worst = out[band][from..].iter().zip(&want).map(|(g, w)| (g - w).abs()).fold(0.0, f32::max);
                assert!(worst < 2e-3, "{slope:?}, {hz} Hz, band {band}: off by {worst} from gain {gain:.4} in phase");
            }
        }
    }
}

/// A split jumps from 200 Hz to 5 kHz under a steady 300 Hz tone: the low band grows from almost
/// nothing to almost everything without a step, the sum stays the delayed input, nothing allocates.
#[test]
fn a_frequency_change_does_not_click_or_allocate() {
    let rate = 48_000.0f32;
    let mut x = LinearCrossover::default();
    x.prepare(rate);
    x.set_topology(2, Slope::Db24);
    x.set_freq(0, 200.0);
    let lat = x.latency();
    let n = 6 * lat;
    let tone: Vec<f32> = (0..n).map(|i| 0.5 * (std::f64::consts::TAU * 300.0 * i as f64 / f64::from(rate)).sin() as f32).collect();
    let (mut out_l, mut out_r) = (bands(n), bands(n));
    let (mut bl, mut br) = (bands(256), bands(256));
    ALLOCATIONS.with(|count| count.set(Some(0)));
    for (k, (l, r)) in tone.chunks(256).zip(tone.chunks(256)).enumerate() {
        if k * 256 >= 3 * lat {
            // Moved on every block for a while, then left alone.
            x.set_freq(0, (5_000.0 + (k % 7) as f32).min(5_000.0 + (4 * lat / 256).saturating_sub(k) as f32));
        }
        x.split_block(l, r, &mut bl, &mut br);
        for band in 0..2 {
            out_l[band][k * 256..k * 256 + l.len()].copy_from_slice(&bl[band][..l.len()]);
            out_r[band][k * 256..k * 256 + l.len()].copy_from_slice(&br[band][..l.len()]);
        }
    }
    x.set_topology(5, Slope::Db48);
    x.split_block(&tone[..256], &tone[..256], &mut bl, &mut br);
    x.reset();
    assert_eq!(ALLOCATIONS.with(|count| count.replace(None)), Some(0));

    let sum: Vec<f32> = (0..n).map(|i| out_l[0][i] + out_l[1][i]).collect();
    assert!(error(&sum[lat..], &tone[..n - lat]).0 < -130.0, "the sum holds through the change");
    assert!(out_l[0] == out_r[0]);
    // A 300 Hz tone of amplitude 0.5 moves at most 0.5 * 2 pi * 300 / 48000 = 0.0196 per sample. The
    // low band is a scaled copy of it throughout, so no step may exceed that by more than a little.
    let step = out_l[0].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    println!("largest step of the low band through the change: {step:.4} (the tone's own: 0.0196)");
    assert!(step < 0.0196 * 1.05);
    let level = |range: std::ops::Range<usize>| out_l[0][range].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(level(2 * lat..3 * lat) < 0.1 && level(5 * lat..6 * lat) > 0.49, "the band did change");
}

/// The module with every section off: with the linear-phase crossover the output is the input,
/// `latency()` later; with the Linkwitz-Riley crossover it is the input through all-pass filters.
#[test]
fn the_module_nulls_with_the_linear_phase_crossover() {
    let rate = 48_000.0f32;
    // Every section and the limiter off: what is left is the crossover and the sum of the bands.
    let sections_off = |m: &mut Multiband| {
        for (index, desc) in PARAMS.iter().enumerate().filter(|(_, desc)| desc.id.ends_with(".on")) {
            assert_eq!(desc.min, 0.0);
            m.set_param(index, 0.0);
        }
    };
    for (count, slope) in [(4.0, 1.0), (6.0, 2.0)] {
        let mut result = [0.0f64; 2];
        for (linear, db) in [false, true].into_iter().zip(&mut result) {
            let mut m = Multiband::default();
            m.set_linear_phase(linear);
            m.set_param(P_BAND_COUNT, count - 1.0);
            m.set_param(P_XOVER_SLOPE, slope);
            sections_off(&mut m);
            m.prepare(rate, 512);
            let lat = m.latency();
            let (l, r) = music(lat + 48_000, rate);
            let (mut a, mut b) = (l.clone(), r.clone());
            for (x, y) in a.chunks_mut(512).zip(b.chunks_mut(512)) {
                m.process(x, y);
            }
            *db = error(&a[lat..], &l[..l.len() - lat]).0.max(error(&b[lat..], &r[..r.len() - lat]).0);
            println!("{count} bands, slope {slope}, linear phase {linear}: latency {lat}, output against the delayed input {:.1} dB", *db);
        }
        assert!(result[1] < -120.0 && result[0] > -20.0);
    }
    // Switching it off again gives the released module back: the same output as one never switched.
    let (l, r) = music(8_192, rate);
    let run = |toggle: bool| {
        let mut m = Multiband::default();
        if toggle {
            m.set_linear_phase(true);
            m.set_linear_phase(false);
        }
        m.prepare(rate, 256);
        m.set_param(P_XOVER_BASE, 300.0);
        m.set_param(P_BAND_COUNT, 2.0);
        let (mut a, mut b) = (l.clone(), r.clone());
        for (x, y) in a.chunks_mut(256).zip(b.chunks_mut(256)) {
            m.process(x, y);
        }
        (a, b)
    };
    assert!(run(false) == run(true));
}

/// A key from outside is as late as the bands of the linear-phase split. Every band's compressor
/// goes by an outside key that is silent but for one burst: the output must not turn down before
/// the burst. Before, it did so 2560 samples (53 ms) early, the delay of the split: the key
/// reached the band's sections as given while the bands came out of the split late.
#[test]
fn a_key_from_outside_is_as_late_as_the_bands() {
    const RATE: f32 = 48_000.0;
    const BLOCK: usize = 256;
    /// One period of the 750 Hz the test plays: a level read over it does not ripple.
    const WINDOW: usize = 64;
    let index = |id: String| PARAMS.iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no parameter {id}"));
    let mut m = Multiband::default();
    m.set_linear_phase(true);
    m.set_param(index("limit.on".into()), 0.0);
    // The compressor alone in every band, by the outside key, as hard and fast as it goes, and
    // without look-ahead: what it does, it does from the moment its key says so.
    for band in 1..=MAX_BANDS {
        let set = |m: &mut Multiband, name: &str, value: fn(&olm_api::ParamDesc) -> f32| {
            let at = index(format!("b{band}.{name}"));
            m.set_param(at, value(&PARAMS[at]));
        };
        for off in ["gate.on", "deexp.on", "decomp.on", "comp.autoAttack"] {
            set(&mut m, off, |_| 0.0);
        }
        for least in ["comp.threshold", "comp.attack", "comp.lookahead"] {
            set(&mut m, least, |d| d.min);
        }
        for most in ["comp.on", "comp.keySource", "comp.ratio"] {
            set(&mut m, most, |d| d.max);
        }
    }
    m.prepare(RATE, BLOCK);
    let tone = |i: usize, level: f32| level * (std::f32::consts::TAU * 750.0 * i as f32 / RATE).sin();
    let (n, burst) = (2 * RATE as usize, 60_032..60_992);
    let (mut left, mut right): (Vec<f32>, Vec<f32>) = (0..n).map(|i| (tone(i, 0.1), tone(i, 0.1))).unzip();
    let key: Vec<f32> = (0..n).map(|i| if burst.contains(&i) { tone(i, 0.5) } else { 0.0 }).collect();
    for ((l, r), k) in left.chunks_mut(BLOCK).zip(right.chunks_mut(BLOCK)).zip(key.chunks(BLOCK)) {
        m.process_keyed(l, r, k, k);
    }
    // The output's level over each window, in the time of the input.
    let latency = m.latency();
    let level = |from: usize| (left[latency + from..latency + from + WINDOW].iter().map(|v| v * v).sum::<f32>() / WINDOW as f32).sqrt();
    let before = level(burst.start - 100 * WINDOW);
    let first = (burst.start - 100 * WINDOW..burst.end).step_by(WINDOW).find(|from| level(*from) < 0.5 * before).expect("the burst turned the bands down");
    println!("latency {latency}; a burst in the key at {}: the output is 6 dB down from sample {first}, {} samples from the burst's start", burst.start, first as i64 - burst.start as i64);
    assert!(before > 0.05, "the tone came through: {before}");
    assert!(first >= burst.start, "the bands turned down {} samples before the key's burst", burst.start - first);
}
