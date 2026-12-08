//! The Codec Preview page: what a streaming codec adds to the master and takes away from it,
//! drawn as particles over a frequency axis.
//!
//! How to read the picture: left to right is frequency; height is how loud the codec's change is
//! next to the music in that band (top: as loud as the music, bottom: 60 dB under it). More and
//! brighter particles mean more change; an empty picture means the codec is transparent.
//!
//! The levels come from the module's read-out (`codec_preview::VIEW_DIFFERENCE_DB` and
//! `VIEW_SIGNAL_DB`, 16 bands), measured where the module holds the decoded and the dry signal
//! on the same sample. The audio taps cannot give this: the module is 120 ms late and they hold 85 ms.

use codec_preview as cp;
use openplugin::core::editor::{DamageRect, Tooltip};
use openplugin::dri::goodlookindri::scene::{Point, Rect, Scene};

use crate::ui::kit::{self, Cell};
use crate::ui::page::{Ctx, Live, Merge, Page};
use crate::ui::raster::R;

/// The picture's frequency range, the module's bands, and its level range: the difference from
/// as loud as the music down to 60 dB under it.
const LOW_HZ: f32 = 28.0;
const HIGH_HZ: f32 = 22_000.0;
const SPAN_DB: f32 = 60.0;
/// A difference under this level is not drawn, however loud it is next to silence.
const AUDIBLE_DB: f32 = -100.0;
/// Particles alive at once, at most. 600 small rects cost under a millisecond at 2x.
const MAX_PARTICLES: usize = 600;
/// Particles a band sends up per second when its change is as loud as the music.
const SPAWN_PER_S: f32 = 48.0;
const LIFE_S: f32 = 1.1;

const KEYS_CODEC: &[&str] = &["OPUS", "VORBIS", "MP3", "AAC"];
const KEYS_BITRATE: &[&str] = &["48", "64", "96", "128", "160", "192", "256", "320"];
const KEYS_MONITOR: &[&str] = &["CODEC", "DIFF", "ORIGINAL"];

#[derive(Clone, Copy)]
struct Particle {
    x: f32,
    y: f32,
    /// Points per second, upwards.
    rise: f32,
    age: f32,
    /// 0..=1: how loud the change was next to the music when the particle left.
    heat: f32,
}

struct Codec {
    particles: Vec<Particle>,
    /// Fractions of a particle each band has saved up.
    owed: [f32; cp::VIEW_BANDS],
    seed: u32,
    /// The true peak shown: the newest, falling slowly so it can be read.
    peak_db: f32,
    /// What the read-outs showed at the last repaint.
    shown: [i64; 21],
}

fn plot(cx: &Ctx) -> R {
    let (x, y, _, h) = cx.zones.picture;
    (x + 36.0, y + 8.0, 664.0, h - 32.0)
}

fn side(cx: &Ctx) -> R {
    let (x, y, w, h) = cx.zones.picture;
    (x + 720.0, y + 8.0, w - 720.0, h - 16.0)
}

/// The rows of the read-out panel: codecs on this system, true peak, the two counts, the status plate.
fn chip(cx: &Ctx, codec: usize) -> R {
    let (x, y, w, _) = side(cx);
    let pitch = w / 4.0;
    (x + codec as f32 * pitch, y + 14.0, pitch - 4.0, 18.0)
}

fn status(cx: &Ctx) -> R {
    let (x, y, w, h) = side(cx);
    (x, y + h - 26.0, w, 26.0)
}

/// How loud the change is next to the music in a band: `(dB re the music, 0..=1 of the picture)`,
/// or nothing when the band is silent, transparent or outside the rate's range.
fn change(view: &[f32], band: usize) -> Option<(f32, f32)> {
    let difference = *view.get(cp::VIEW_DIFFERENCE_DB + band)?;
    let signal = *view.get(cp::VIEW_SIGNAL_DB + band)?;
    if difference <= AUDIBLE_DB || !difference.is_finite() || !signal.is_finite() {
        return None;
    }
    let relative = (difference - signal).min(0.0);
    (relative > -SPAN_DB).then(|| (relative, 1.0 + relative / SPAN_DB))
}

/// Where a band lies on the frequency axis: its left and right edge.
fn band_span(p: R, band: usize) -> (f32, f32) {
    let half = (cp::band_frequency(1) / cp::band_frequency(0)).sqrt();
    let f = cp::band_frequency(band);
    let x = |f: f32| kit::freq_x(f, p.0, p.0 + p.2, LOW_HZ, HIGH_HZ);
    (x(f / half), x(f * half))
}

fn count_text(frames: f32) -> String {
    match frames {
        f if f >= 1.0e6 => format!("{:.1} M", f / 1.0e6),
        f if f >= 1.0e4 => format!("{:.0} k", f / 1.0e3),
        f => format!("{f:.0}"),
    }
}

/// What the module has reported about this machine: codec availability and the selected codec's
/// rates. Before the first block the read-out is empty and nothing is called missing.
struct Avail {
    reported: bool,
    codecs: [bool; 4],
    known_codecs: [bool; 4],
    rates: [bool; 8],
    known_rates: [bool; 8],
    /// Which codec the eight rate slots describe; `None` until the selected cell is probed.
    rate_codec: Option<usize>,
    stream_failed: bool,
}

impl Avail {
    fn rate_ready(&self, selected: usize) -> bool {
        self.reported && self.rate_codec == Some(selected)
    }
}

fn availability(cx: &Ctx, view: &[f32]) -> Avail {
    // The rate-codec slot is the explicit readiness tag: 0 until the probe has answered, then
    // codec + 1.
    let reported = view.len() >= cp::VIEW_LEN && view.get(cp::VIEW_RATE_CODEC).copied().unwrap_or(0.0) >= 1.0;
    let codecs = std::array::from_fn(|i| reported && view.get(cp::VIEW_AVAILABILITY + i).copied().unwrap_or(0.0) != 0.0);
    let known_codecs = std::array::from_fn(|i| reported && view.get(cp::VIEW_CODEC_KNOWN + i).copied().unwrap_or(0.0) != 0.0);
    let forced = view.get(cp::VIEW_PLATFORM_CODEC).copied().unwrap_or(0.0) as usize;
    let selected = if reported && forced >= 1 { (forced - 1).min(3) } else { cx.choice(cp::P_CODEC).min(3) };
    let rates = std::array::from_fn(|i| {
        reported
            && view.get(cp::VIEW_AVAILABILITY + selected).copied().unwrap_or(0.0) != 0.0
            && view.get(cp::VIEW_RATE_AVAILABILITY + i).copied().unwrap_or(0.0) != 0.0
    });
    let known_rates = std::array::from_fn(|i| reported && view.get(cp::VIEW_RATE_KNOWN + i).copied().unwrap_or(0.0) != 0.0);
    let rate_codec = reported.then(|| view[cp::VIEW_RATE_CODEC].round() as usize - 1);
    let selected_cell = selected * cp::BITRATES_KBPS.len()
        + cx.choice(cp::P_BITRATE).min(cp::BITRATES_KBPS.len() - 1)
        + 1;
    let stream_failed = reported
        && view.get(cp::VIEW_STREAM_FAILED).copied().unwrap_or(0.0) != 0.0
        && view.get(cp::VIEW_STREAM_CELL).copied().unwrap_or(0.0) as usize == selected_cell;
    Avail { reported, codecs, known_codecs, rates, known_rates, rate_codec, stream_failed }
}

impl Codec {
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    /// What the read-outs would show now, as whole numbers: a change means a repaint.
    fn readouts(&self, view: &[f32]) -> [i64; 21] {
        let v = |i: usize| view.get(i).copied().unwrap_or(0.0);
        [
            (self.peak_db * 10.0).round() as i64,
            v(cp::VIEW_OVER_ZERO) as i64,
            v(cp::VIEW_OVER_MINUS_ONE) as i64,
            v(cp::VIEW_WORKER_LATE) as i64 + 2 * v(cp::VIEW_OFFLINE_INEXACT) as i64,
            v(cp::VIEW_OFFLINE_MISSED_FRAMES) as i64,
            (0..4).map(|i| (v(cp::VIEW_AVAILABILITY + i) as i64) << i).sum(),
            (0..cp::BITRATES_KBPS.len()).map(|i| (v(cp::VIEW_RATE_AVAILABILITY + i) as i64) << i).sum(),
            v(cp::VIEW_RATE_CODEC) as i64,
            v(cp::VIEW_STREAM_FAILED) as i64,
            v(cp::VIEW_STREAM_CELL) as i64,
            (0..4).map(|i| (v(cp::VIEW_CODEC_KNOWN + i) as i64) << i).sum(),
            (0..cp::BITRATES_KBPS.len()).map(|i| (v(cp::VIEW_RATE_KNOWN + i) as i64) << i).sum(),
            v(cp::VIEW_PLATFORM) as i64,
            v(cp::VIEW_PLATFORM_CODEC) as i64,
            v(cp::VIEW_PLATFORM_RATE) as i64,
            v(cp::VIEW_PLATFORM_TARGET_DB) as i64,
            v(cp::VIEW_PLATFORM_MEASURED_DB) as i64,
            v(cp::VIEW_PLATFORM_ELAPSED_S) as i64,
            v(cp::VIEW_PLATFORM_GAIN_DB) as i64,
            v(cp::VIEW_PLATFORM_FLAGS) as i64,
            v(cp::VIEW_EQUAL_TRIM_DB) as i64,
        ]
    }
}

impl Page for Codec {
    fn cells(&self, cx: &Ctx) -> Vec<Cell> {
        let (x, y, _, _) = cx.zones.control;
        vec![
            Cell::segmented(cx.p(cp::P_CODEC), "CODEC", (x, y + 16.0, 300.0, 26.0)).keys(KEYS_CODEC).tip("The custom codec. With a platform entry it shows the stored custom value; the plate shows what is in force"),
            Cell::segmented(cx.p(cp::P_BITRATE), "BITRATE", (x, y + 60.0, 380.0, 26.0)).keys(KEYS_BITRATE).tip("The custom bitrate. With a platform entry it shows the stored custom value; the plate shows what is in force"),
            Cell::segmented(cx.p(cp::P_MONITOR), "MONITOR", (x + 316.0, y + 16.0, 220.0, 26.0))
                .keys(KEYS_MONITOR)
                .tip("Codec: the decoded master. Difference: only what the codec changed. Original: the input delayed by the module"),
            Cell::dropdown(cx.p(cp::P_PLATFORM), "PLATFORM", (x + 552.0, y + 16.0, 408.0, 26.0))
                .tip("A streaming service sets its codec and bitrate. Custom uses the Codec and Bitrate cells"),
            Cell::pill(cx.p(cp::P_PLATFORM_LEVEL), "PLATFORM LEVEL", (x + 396.0, y + 60.0, 260.0, 24.0))
                .tip("Turn the monitor to the service's loudness target, from the measured loudness of your master. Offline renders bypass it"),
            Cell::pill(cx.p(cp::P_LEVEL_MATCH), "EQUAL LOUDNESS", (x + 672.0, y + 60.0, 260.0, 24.0))
                .tip("Trim Original to the Codec signal's loudness, so the comparison is not swayed by level. Offline renders bypass it"),
        ]
    }

    fn paint_static(&self, s: &mut Scene, cx: &Ctx) {
        let t = cx.t;
        let p = plot(cx);
        kit::plot(s, t, p);
        kit::freq_grid(s, t, p, LOW_HZ, HIGH_HZ, 0.0, SPAN_DB, 20.0);
        let (sx, sy, _, _) = side(cx);
        kit::caption(s, t, sx, sy + 4.0, "CODECS ON THIS SYSTEM");
        kit::caption(s, t, sx, sy + 50.0, "TRUE PEAK, DECODED");
        kit::caption(s, t, sx, sy + 102.0, "OVER 0 dBTP");
        kit::caption(s, t, sx, sy + 120.0, "OVER -1 dBTP");
        let (x, y, _, _) = cx.zones.control;
        kit::caption(s, t, x, y + 3.0, "CODEC");
        kit::caption(s, t, x + 316.0, y + 3.0, "MONITOR");
        kit::caption(s, t, x + 552.0, y + 3.0, "PLATFORM");
        kit::caption(s, t, x, y + 47.0, "BITRATE, kb/s");
    }

    fn paint(&self, s: &mut Scene, cx: &Ctx, live: &Live) {
        let t = cx.t;
        let p = plot(cx);
        let level_y = |relative: f32| p.1 + (-relative / SPAN_DB).clamp(0.0, 1.0) * p.3;
        // Where each band stands now: a short line at its level.
        for band in 0..cp::VIEW_BANDS {
            if let Some((relative, heat)) = change(live.view, band) {
                let (x0, x1) = band_span(p, band);
                let y = level_y(relative);
                s.line(Point::new(x0 + 2.0, y), Point::new(x1 - 2.0, y), t.warm.mix(t.over, heat).with_alpha(0.55), 1.5);
            }
        }
        // The particles: small squares, larger and warmer the more the codec changes there.
        for particle in &self.particles {
            let fade = 1.0 - particle.age / LIFE_S;
            let colour = if particle.heat < 0.5 { t.cool.mix(t.warm, particle.heat * 2.0) } else { t.warm.mix(t.over, particle.heat * 2.0 - 1.0) };
            let size = 2.0 + 1.5 * particle.heat;
            let colour = colour.with_alpha(fade * (0.4 + 0.6 * particle.heat));
            s.fill_rect(Rect::new(particle.x - size * 0.5, particle.y - size * 0.5, size, size), colour, colour, true);
        }
        // The title, on a plate. The picture says so itself when the codec cannot be heard.
        let v = |i: usize| live.view.get(i).copied().unwrap_or(0.0);
        let avail = availability(cx, live.view);
        let forced_codec = (v(cp::VIEW_PLATFORM_CODEC) as usize).saturating_sub(1).min(3);
        let forced_rate = (v(cp::VIEW_PLATFORM_RATE) as usize).saturating_sub(1).min(cp::BITRATES_KBPS.len() - 1);
        let platform_index = cx.choice(cp::P_PLATFORM).min(cp::PLATFORMS.len());
        let entry = platform_index.checked_sub(1).and_then(|i| cp::PLATFORMS.get(i));
        let missing = avail.reported && avail.known_codecs[forced_codec] && !avail.codecs[forced_codec];
        let monitor = cx.choice(cp::P_MONITOR).min(2);
        let difference = monitor == 1;
        let title = match monitor {
            1 => "CODEC'S CHANGE NEXT TO THE MUSIC, dB · MONITOR: DIFFERENCE",
            2 => "CODEC'S CHANGE NEXT TO THE MUSIC, dB · MONITOR: ORIGINAL",
            _ => "CODEC'S CHANGE NEXT TO THE MUSIC, dB",
        };
        let plate = |s: &mut Scene, r: R, label: &str, colour| {
            kit::inset(s, t, r, 4.0);
            s.text(Point::new(r.0 + 8.0, r.1 + r.3 * 0.5), label, colour, 9.0, false);
        };
        plate(s, (p.0 + 8.0, p.1 + 8.0, if difference { 348.0 } else { 222.0 }, 18.0), title, t.dim);
        if missing {
            let name = KEYS_CODEC[forced_codec];
            let r = (p.0 + p.2 * 0.5 - 200.0, p.1 + p.3 * 0.5 - 12.0, 400.0, 24.0);
            kit::inset(s, t, r, 4.0);
            s.text(Point::new(r.0 + r.2 * 0.5, r.1 + 12.0), format!("{name} IS NOT AVAILABLE ON THIS SYSTEM · THE INPUT PASSES"), t.over, 9.0, true);
        }

        // The read-outs.
        let (sx, sy, sw, _) = side(cx);
        for (codec, name) in KEYS_CODEC.iter().enumerate() {
            let r = chip(cx, codec);
            let here = avail.reported.then(|| (avail.known_codecs[codec], avail.codecs[codec]));
            kit::inset(s, t, r, 4.0);
            let centre = Point::new(r.0 + r.2 * 0.5, r.1 + r.3 * 0.5);
            match here {
                Some((true, false)) => {
                    s.text(centre, *name, t.over, 8.5, true);
                    s.line(Point::new(r.0 + 5.0, centre.y), Point::new(r.0 + r.2 - 5.0, centre.y), t.over, 1.2);
                }
                Some((true, true)) => s.text(centre, *name, t.text, 8.5, true),
                Some((false, _)) | None => s.text(centre, *name, t.dim, 8.5, true),
            }
        }
        let peak = self.peak_db;
        let peak_colour = if peak > 0.0 { t.over } else if peak > -1.0 { t.warm } else { t.text };
        let peak_text = if peak <= -119.0 { "no signal".to_owned() } else { format!("{peak:+.1} dBTP") };
        s.text(Point::new(sx, sy + 74.0), peak_text, peak_colour, 18.0, false);
        for (row, slot) in [(102.0, cp::VIEW_OVER_ZERO), (120.0, cp::VIEW_OVER_MINUS_ONE)] {
            let frames = v(slot);
            let label = if frames > 0.0 { format!("{} samples", count_text(frames)) } else { "none".to_owned() };
            kit::text_right(s, sx + sw, sy + row, &label, if frames > 0.0 { t.over } else { t.dim }, 9.0);
        }
        let r = status(cx);
        kit::inset(s, t, r, 4.0);
        let centre = Point::new(r.0 + r.2 * 0.5, r.1 + r.3 * 0.5);
        let selected = forced_codec;
        let rate_index = forced_rate;
        let rate_ready = avail.rate_ready(selected);
        let rate_known = rate_ready && avail.known_rates[rate_index];
        let rate_ok = rate_known && avail.rates[rate_index];
        if avail.stream_failed {
            s.text(centre, "STREAM FAILED · THE INPUT PASSES", t.over, 9.0, true);
        } else if missing {
            s.text(centre, format!("{} NOT AVAILABLE · INPUT PASSES", KEYS_CODEC[selected]), t.over, 9.0, true);
        } else if rate_known && !rate_ok {
            s.text(centre, "RATE NOT AVAILABLE · THE INPUT PASSES", t.over, 9.0, true);
        } else if !rate_known {
            s.text(centre, "RATE PENDING · WAITING FOR THE PROBE", t.dim, 9.0, true);
        } else if v(cp::VIEW_OFFLINE_INEXACT) != 0.0 {
            s.text(centre, format!("BOUNCE INEXACT · {} SAMPLES MISSED", count_text(v(cp::VIEW_OFFLINE_MISSED_FRAMES))), t.over, 9.0, true);
        } else if v(cp::VIEW_WORKER_LATE) != 0.0 {
            s.text(centre, "CODEC LATE · THE INPUT PASSED", t.over, 9.0, true);
        } else {
            s.text(centre, "CODEC IN TIME", t.dim, 9.0, true);
        }

        // The rate and codec in force, and what the platform entry sets.
        let (x, y, _, _) = cx.zones.control;
        let plate = (x + 8.0, y + 96.0, 152.0, 17.0);
        kit::inset(s, t, plate, 3.0);
        let label = if rate_known { format!("{} kb/s", cp::BITRATES_KBPS[rate_index]) } else { format!("{} kb/s · PENDING", cp::BITRATES_KBPS[rate_index]) };
        let colour = if !rate_known { t.dim } else if rate_ok { t.text } else { t.over };
        s.text(Point::new(plate.0 + 7.0, plate.1 + 8.5), &label, colour, 8.5, false);
        if rate_known && !rate_ok {
            s.line(Point::new(plate.0 + 4.0, plate.1 + 8.5), Point::new(plate.0 + plate.2 - 4.0, plate.1 + 8.5), t.over, 1.2);
        }
        let flags = v(cp::VIEW_PLATFORM_FLAGS) as u8;
        let assumed = if flags & 2 != 0 { " · CODEC ASSUMED" } else { "" };
        let set_by = entry.map_or("CUSTOM".to_owned(), |e| e.label.to_uppercase());
        let delivers = format!("DELIVERS {} {} kb/s · SET BY {set_by}{assumed}", cp::CODECS[forced_codec], cp::BITRATES_KBPS[forced_rate]);
        s.text(Point::new(x + 168.0, y + 108.0), &delivers, t.text, 8.5, false);
        let target = if flags & 4 != 0 {
            "NO LEVEL PUBLISHED · SWITCH DOES NOTHING".to_owned()
        } else if let Some(t) = entry.and_then(|e| e.target) {
            let confirmed = if flags & 1 != 0 { "CONFIRMED" } else { "UNCONFIRMED" };
            let measured = v(cp::VIEW_PLATFORM_MEASURED_DB);
            if flags & 8 == 0 {
                format!("TARGET {t:.1} LUFS ({confirmed}) · PLATFORM LEVEL OFF")
            } else if measured <= -119.0 {
                format!("TARGET {t:.1} LUFS ({confirmed}) · MEASURING {:.0} s", v(cp::VIEW_PLATFORM_ELAPSED_S))
            } else {
                format!("TARGET {t:.1} LUFS ({confirmed}) · MEASURED {measured:.1} OVER {:.0} s · GAIN {:+.1} dB", v(cp::VIEW_PLATFORM_ELAPSED_S), v(cp::VIEW_PLATFORM_GAIN_DB))
            }
        } else {
            "TARGET NOT PUBLISHED".to_owned()
        };
        s.text(Point::new(x + 8.0, y + 124.0), &target, t.text, 8.5, false);
        let equal = if flags & 16 != 0 {
            format!("EQUAL LOUDNESS TRIM {:+.1} dB", v(cp::VIEW_EQUAL_TRIM_DB))
        } else {
            "EQUAL LOUDNESS OFF".to_owned()
        };
        s.text(Point::new(x + 8.0, y + 138.0), &equal, t.dim, 8.5, false);
        if flags & 32 != 0 {
            s.text(Point::new(x + 520.0, y + 138.0), "OFFLINE RENDER: LEVEL MATCHING OFF", t.over, 8.5, false);
        }
        s.text(Point::new(sx, sy + 138.0), "OUTPUT METERS: AFTER THIS MODULE", t.dim, 8.0, false);
    }

    /// One rect: the plot with its particles and the read-outs beside it.
    fn paint_rects(&self, cx: &Ctx) -> Vec<R> {
        let (p, sd) = (plot(cx), side(cx));
        let (x, y, _, _) = cx.zones.control;
        // The selected-rate plate and its message live under the control, not in the picture.
        vec![(p.0, p.1, sd.0 + sd.2 - p.0, p.3), (x + 8.0, y + 94.0, 952.0, 54.0), (sd.0, sd.1 + 132.0, sd.2, 14.0)]
    }

    fn view_merge(&self) -> &'static [Merge] {
        const RULES: [Merge; cp::VIEW_LEN] = {
            let mut rules = [Merge::Max; cp::VIEW_LEN];
            let mut i = 0;
            while i < 4 {
                rules[cp::VIEW_AVAILABILITY + i] = Merge::Last;
                i += 1;
            }
            i = 0;
            while i < cp::BITRATES_KBPS.len() {
                rules[cp::VIEW_RATE_AVAILABILITY + i] = Merge::Last;
                i += 1;
            }
            rules[cp::VIEW_RATE_CODEC] = Merge::Last;
            rules[cp::VIEW_STREAM_FAILED] = Merge::Last;
            rules[cp::VIEW_STREAM_CELL] = Merge::Last;
            rules[cp::VIEW_PLATFORM] = Merge::Last;
            rules[cp::VIEW_PLATFORM_CODEC] = Merge::Last;
            rules[cp::VIEW_PLATFORM_RATE] = Merge::Last;
            rules[cp::VIEW_PLATFORM_TARGET_DB] = Merge::Last;
            rules[cp::VIEW_PLATFORM_MEASURED_DB] = Merge::Last;
            rules[cp::VIEW_PLATFORM_ELAPSED_S] = Merge::Last;
            rules[cp::VIEW_PLATFORM_GAIN_DB] = Merge::Last;
            rules[cp::VIEW_PLATFORM_FLAGS] = Merge::Last;
            rules[cp::VIEW_EQUAL_TRIM_DB] = Merge::Last;
            i = 0;
            while i < 4 {
                rules[cp::VIEW_CODEC_KNOWN + i] = Merge::Last;
                i += 1;
            }
            i = 0;
            while i < cp::BITRATES_KBPS.len() {
                rules[cp::VIEW_RATE_KNOWN + i] = Merge::Last;
                i += 1;
            }
            rules
        };
        &RULES
    }

    fn tick(&mut self, cx: &Ctx, live: &Live) -> bool {
        let p = plot(cx);
        let dt = live.dt.clamp(0.0, 0.1);
        let before = self.particles.len();
        for particle in &mut self.particles {
            particle.age += dt;
            particle.y -= particle.rise * dt;
        }
        self.particles.retain(|particle| particle.age < LIFE_S && particle.y > p.1 + 2.0);
        for band in 0..cp::VIEW_BANDS {
            let Some((relative, heat)) = change(live.view, band) else {
                self.owed[band] = 0.0;
                continue;
            };
            // The square: a change far under the music sends up very little.
            self.owed[band] += SPAWN_PER_S * heat * heat * dt;
            let (x0, x1) = band_span(p, band);
            while self.owed[band] >= 1.0 && self.particles.len() < MAX_PARTICLES {
                self.owed[band] -= 1.0;
                let (a, b, c) = (self.random(), self.random(), self.random());
                let y = p.1 + ((-relative + 4.0 * (b - 0.5)) / SPAN_DB).clamp(0.02, 0.98) * p.3;
                self.particles.push(Particle { x: (x0 + a * (x1 - x0)).clamp(p.0 + 2.0, p.0 + p.2 - 2.0), y, rise: 8.0 + 18.0 * c, age: 0.0, heat });
            }
            self.owed[band] = self.owed[band].min(1.0);
        }
        // The true peak falls 12 dB a second from its last high, so one decimal can be read.
        let peak = live.view.get(cp::VIEW_TRUE_PEAK_DB).copied().unwrap_or(-120.0);
        self.peak_db = peak.max(self.peak_db - 12.0 * dt).max(-120.0);
        let now = self.readouts(live.view);
        let moved = before > 0 || !self.particles.is_empty() || now != self.shown;
        self.shown = now;
        moved
    }

    /// The decoded signal can pass 0 dBTP, and Difference is a listening mode.
    fn warning(&self, _cx: &Ctx) -> bool {
        true
    }

    fn tips(&self, cx: &Ctx) -> Vec<Tooltip> {
        let tip = |r: R, text: &str| Tooltip { rect: DamageRect::new(r.0, r.1, r.2, r.3), text: text.into() };
        let (sx, sy, sw, _) = side(cx);
        vec![
            tip(plot(cx), "Height: the codec's change next to the music in that band, from as loud as the music (top) to 60 dB under it. More and brighter particles: more change"),
            tip((sx, sy + 12.0, sw, 22.0), "Struck through: this system has no encoder or decoder for it; the input passes"),
            tip((sx, sy + 44.0, sw, 44.0), "The decoded signal's true peak. Codecs overshoot: leave room under 0 dBTP"),
            tip((sx, sy + 94.0, sw, 34.0), "Decoded samples over the level, counted since the codec, the bitrate or the transport last restarted the stream. The module has no reset of its own"),
            tip(status(cx), "Late: the codec did not deliver in time and the delayed input passed. In a bounce the missed samples are silent and counted"),
        ]
    }
}

pub fn page(count: usize) -> Box<dyn Page> {
    let _ = count;
    Box::new(Codec { particles: Vec::with_capacity(MAX_PARTICLES), owed: [0.0; cp::VIEW_BANDS], seed: 0x9e37_79b9, peak_db: -120.0, shown: [0; 21] })
}

/// `(listens to the sidechain key, output can pass its ceiling)`: a decoded signal can overshoot.
pub fn chip_flags(_values: &[f32]) -> (bool, bool) {
    (false, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::page::Zones;
    use crate::ui::tests::{editor, feed};
    use crate::ui::theme::{theme, ThemeId};
    use crate::{INFO, LAYOUT};
    use olm_api::Module;
    use openplugin::core::Editor;
    use std::collections::VecDeque;

    fn slot() -> usize {
        LAYOUT.slots.iter().position(|s| s.key == "codec").expect("the codec slot")
    }

    /// A read-out with every codec available and the given change per band, dB next to a -20 dB signal.
    fn view_with(change: impl Fn(usize) -> f32) -> [f32; cp::VIEW_LEN] {
        let mut view = [0.0; cp::VIEW_LEN];
        view[..4].fill(1.0);
        view[cp::VIEW_RATE_AVAILABILITY..cp::VIEW_RATE_AVAILABILITY + cp::BITRATES_KBPS.len()].fill(1.0);
        view[cp::VIEW_CODEC_KNOWN..cp::VIEW_CODEC_KNOWN + 4].fill(1.0);
        view[cp::VIEW_RATE_KNOWN..cp::VIEW_RATE_KNOWN + cp::BITRATES_KBPS.len()].fill(1.0);
        view[cp::VIEW_RATE_CODEC] = 1.0;
        view[cp::VIEW_TRUE_PEAK_DB] = -3.0;
        for band in 0..cp::VIEW_BANDS {
            view[cp::VIEW_SIGNAL_DB + band] = -20.0;
            view[cp::VIEW_DIFFERENCE_DB + band] = -20.0 + change(band);
        }
        view
    }

    fn run(page: &mut Codec, view: &[f32], ticks: usize) -> bool {
        let values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let info = &LAYOUT.slots[slot()];
        let cx = Ctx { t: theme(ThemeId::Dark), values: &values, slot: Some(slot()), base: info.base, count: info.count, zones: Zones::new(false), more: false, sample_rate: 48_000.0, key_present: false };
        let hist = VecDeque::new();
        let live = Live { view, gr: 0.0, gr_hist: &hist, hist_rate: 30.0, audio: None, key: (false, -120.0), latency: 5760, sample_rate: 48_000.0, dt: 1.0 / 30.0, storage: None, model: None };
        (0..ticks).map(|_| page.tick(&cx, &live)).last().unwrap_or(false)
    }

    fn new_page() -> Codec {
        Codec { particles: Vec::new(), owed: [0.0; cp::VIEW_BANDS], seed: 7, peak_db: -120.0, shown: [0; 21] }
    }

    #[test]
    fn a_rate_the_codec_lacks_is_not_reported_available() {
        let mut view = view_with(|_| -80.0);
        view[cp::VIEW_RATE_CODEC] = 4.0; // codec 3 + 1
        view[cp::VIEW_CODEC_KNOWN..cp::VIEW_CODEC_KNOWN + 4].fill(1.0);
        view[cp::VIEW_RATE_KNOWN..cp::VIEW_RATE_KNOWN + cp::BITRATES_KBPS.len()].fill(1.0);
        let mut values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let info = &LAYOUT.slots[slot()];
        values[info.base + cp::P_CODEC] = 3.0;
        values[info.base + cp::P_BITRATE] = 0.0;
        let cx = Ctx { t: theme(ThemeId::Dark), values: &values, slot: Some(slot()), base: info.base, count: info.count, zones: Zones::new(false), more: false, sample_rate: 48_000.0, key_present: false };
        let avail = availability(&cx, &view);
        assert!(avail.reported);
        assert!(avail.codecs[3]);
        assert!(avail.rate_ready(3));
        assert!(avail.rates[0]);
        let mut missing = view;
        missing[cp::VIEW_RATE_AVAILABILITY] = 0.0;
        let avail = availability(&cx, &missing);
        assert!(avail.reported);
        assert!(avail.codecs[3]);
        assert!(!avail.rates[0]);
    }

    #[test]
    fn a_rate_still_being_probed_is_pending_not_unavailable() {
        let mut view = view_with(|_| -80.0);
        view[cp::VIEW_RATE_KNOWN] = 0.0;
        let mut values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let info = &LAYOUT.slots[slot()];
        values[info.base + cp::P_CODEC] = 0.0;
        values[info.base + cp::P_BITRATE] = 0.0;
        let cx = Ctx { t: theme(ThemeId::Dark), values: &values, slot: Some(slot()), base: info.base, count: info.count, zones: Zones::new(false), more: false, sample_rate: 48_000.0, key_present: false };
        let avail = availability(&cx, &view);
        assert!(avail.reported);
        assert!(avail.rate_ready(0));
        assert!(!avail.known_rates[0], "unknown must not be treated as known");
        assert!(avail.rates[0], "the raw read-out can still say available; known gates it");
    }

    #[test]
    fn a_rate_row_for_another_codec_is_pending() {
        let mut view = view_with(|_| -80.0);
        view[cp::VIEW_RATE_CODEC] = 3.0; // codec 2 + 1, but the page shows codec 3
        view[cp::VIEW_CODEC_KNOWN..cp::VIEW_CODEC_KNOWN + 4].fill(1.0);
        view[cp::VIEW_RATE_KNOWN..cp::VIEW_RATE_KNOWN + cp::BITRATES_KBPS.len()].fill(1.0);
        let mut values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let info = &LAYOUT.slots[slot()];
        values[info.base + cp::P_CODEC] = 3.0;
        values[info.base + cp::P_BITRATE] = 0.0;
        let cx = Ctx { t: theme(ThemeId::Dark), values: &values, slot: Some(slot()), base: info.base, count: info.count, zones: Zones::new(false), more: false, sample_rate: 48_000.0, key_present: false };
        let avail = availability(&cx, &view);
        assert!(avail.reported);
        assert_eq!(avail.rate_codec, Some(2));
        assert!(!avail.rate_ready(3), "the previous codec's row must not be used as codec 3's");
    }

    #[test]
    fn the_platform_forced_codec_drives_the_rate_row() {
        let mut view = view_with(|_| -80.0);
        view[cp::VIEW_PLATFORM_CODEC] = 4.0; // AAC
        view[cp::VIEW_RATE_CODEC] = 4.0;
        let mut values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let info = &LAYOUT.slots[slot()];
        values[info.base + cp::P_CODEC] = 0.0; // custom Opus, not in force
        values[info.base + cp::P_BITRATE] = 3.0;
        let cx = Ctx { t: theme(ThemeId::Dark), values: &values, slot: Some(slot()), base: info.base, count: info.count, zones: Zones::new(false), more: false, sample_rate: 48_000.0, key_present: false };
        let avail = availability(&cx, &view);
        assert!(avail.rate_ready(3), "the page follows the platform's AAC, not the stored Opus");
        assert!(!avail.rate_ready(0));
    }

    #[test]
    fn a_codec_with_one_answered_rate_is_pending_not_struck() {
        let mut view = view_with(|_| -80.0);
        view[cp::VIEW_CODEC_KNOWN] = 0.0;
        view[cp::VIEW_AVAILABILITY] = 0.0;
        view[cp::VIEW_RATE_KNOWN] = 1.0;
        view[cp::VIEW_RATE_AVAILABILITY] = 0.0;
        let info = &LAYOUT.slots[slot()];
        let values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let cx = Ctx { t: theme(ThemeId::Dark), values: &values, slot: Some(slot()), base: info.base, count: info.count, zones: Zones::new(false), more: false, sample_rate: 48_000.0, key_present: false };
        let avail = availability(&cx, &view);
        assert!(!avail.known_codecs[0], "half a row is not a settled codec");
        assert!(!avail.codecs[0]);
    }

    #[test]
    fn a_prior_stream_failure_does_not_tag_a_new_selection() {
        let mut view = view_with(|_| -80.0);
        view[cp::VIEW_RATE_CODEC] = 1.0;
        view[cp::VIEW_STREAM_FAILED] = 1.0;
        view[cp::VIEW_STREAM_CELL] = 2.0; // a different cell
        let info = &LAYOUT.slots[slot()];
        let mut values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        values[info.base + cp::P_BITRATE] = 0.0;
        let cx = Ctx { t: theme(ThemeId::Dark), values: &values, slot: Some(slot()), base: info.base, count: info.count, zones: Zones::new(false), more: false, sample_rate: 48_000.0, key_present: false };
        assert!(!availability(&cx, &view).stream_failed);
        view[cp::VIEW_STREAM_CELL] = 1.0;
        assert!(availability(&cx, &view).stream_failed);
    }

    #[test]
    fn rate_status_is_in_the_damage_and_repaints() {
        let info = &LAYOUT.slots[slot()];
        let values: Vec<f32> = INFO.params.iter().map(|p| p.default).collect();
        let cx = Ctx { t: theme(ThemeId::Dark), values: &values, slot: Some(slot()), base: info.base, count: info.count, zones: Zones::new(false), more: false, sample_rate: 48_000.0, key_present: false };
        let page = new_page();
        let (x, y, _, _) = cx.zones.control;
        assert!(page.paint_rects(&cx).iter().any(|r| r.0 <= x + 8.0 && r.1 <= y + 126.0 && r.0 + r.2 >= x + 160.0 && r.1 + r.3 >= y + 142.0), "the selected-rate status must be in the page damage");
        let unknown = [0.0; cp::VIEW_LEN];
        let mut page = new_page();
        run(&mut page, &unknown, 2); // settle the initial paint
        let mut arrived = view_with(|_| -80.0);
        arrived[cp::VIEW_RATE_AVAILABILITY] = 0.0;
        assert!(run(&mut page, &arrived, 1), "availability arriving while idle must repaint");
    }

    /// Calm when the codec is transparent; particles where it changes the music, more of them and
    /// higher the more it changes; never more than the budget.
    #[test]
    fn particles_follow_the_difference() {
        let p = plot(&Ctx { t: theme(ThemeId::Dark), values: &[], slot: None, base: 0, count: 0, zones: Zones::new(false), more: false, sample_rate: 48_000.0, key_present: false });
        // Transparent (80 dB under the music), and a loud difference in silence under the audible floor.
        let mut page = new_page();
        run(&mut page, &view_with(|_| -80.0), 60);
        assert!(page.particles.is_empty());
        assert!(!run(&mut page, &view_with(|_| -80.0), 1), "nothing moves: no repaint");
        let mut silent = view_with(|_| -10.0);
        silent[cp::VIEW_DIFFERENCE_DB..cp::VIEW_SIGNAL_DB].fill(-110.0);
        silent[cp::VIEW_SIGNAL_DB..cp::VIEW_SIGNAL_DB + cp::VIEW_BANDS].fill(-120.0);
        run(&mut page, &silent, 60);
        assert!(page.particles.is_empty());

        // One band changes: every particle is over that band, around its level, and they repaint.
        let mut page = new_page();
        assert!(run(&mut page, &view_with(|band| if band == 11 { -12.0 } else { -90.0 }), 45));
        let (x0, x1) = band_span(p, 11);
        assert!(page.particles.len() > 20, "{}", page.particles.len());
        assert!(page.particles.iter().all(|q| q.x >= x0 - 0.5 && q.x <= x1 + 0.5));
        let level = p.1 + 12.0 / SPAN_DB * p.3;
        assert!(page.particles.iter().all(|q| q.y <= level + 0.04 * p.3 && q.y > p.1));
        // They leave when the change does.
        run(&mut page, &view_with(|_| -90.0), 45);
        assert!(page.particles.is_empty());

        // More change, more particles; everything at once stays inside the budget.
        let count = |db: f32| {
            let mut page = new_page();
            run(&mut page, &view_with(|_| db), 60);
            page.particles.len()
        };
        let (little, some, much) = (count(-45.0), count(-25.0), count(-3.0));
        assert!(little < some && some < much && much <= MAX_PARTICLES, "{little} {some} {much}");
        println!("particles alive at -45, -25 and -3 dB: {little}, {some}, {much}");
        assert!(little > 0 && much > 150);
    }

    #[test]
    fn readouts_use_whole_numbers_and_one_decimal_for_the_peak() {
        assert_eq!((count_text(0.0), count_text(431.0), count_text(52_300.0), count_text(3_400_000.0)), ("0".into(), "431".into(), "52 k".into(), "3.4 M".into()));
        let mut page = new_page();
        let mut view = view_with(|_| -80.0);
        view[cp::VIEW_TRUE_PEAK_DB] = 0.34;
        assert!(run(&mut page, &view, 1), "a new peak repaints");
        assert_eq!(page.peak_db, 0.34);
        // The peak shown falls slowly, so a repaint follows while it does.
        view[cp::VIEW_TRUE_PEAK_DB] = -30.0;
        assert!(run(&mut page, &view, 1));
        assert!(page.peak_db < 0.34 && page.peak_db > -1.0);
    }

    /// Writes `build/codec/<theme>-<case>.ppm` at 2x with the read-out of the real module on
    /// noise and tones, for each codec at 48 kb/s, one at 256 kb/s, for Difference, for a codec this
    /// system lacks and for a late codec: `cargo test --release --lib dump_codec -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn dump_codec() {
        let dir = format!("{}/build/codec", env!("CARGO_MANIFEST_DIR"));
        std::fs::create_dir_all(&dir).expect("dir");
        // The module's own read-out for each codec, over three seconds of noise and tones.
        let read = |codec: usize, bitrate: f32| {
            let mut module = cp::CodecPreview::default();
            module.set_param(cp::P_CODEC, codec as f32);
            module.set_param(cp::P_BITRATE, bitrate);
            module.prepare(48_000.0, 512);
            module.set_offline(true);
            let mut noise = 0x1234_5678u32;
            let mut view = [0.0; cp::VIEW_LEN];
            for block in 0..280 {
                let mut left: Vec<f32> = (0..512)
                    .map(|i| {
                        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let t = (block * 512 + i) as f32 / 48_000.0;
                        let tones = 0.3 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.15 * (std::f32::consts::TAU * 1_760.0 * t).sin() + 0.05 * (std::f32::consts::TAU * 9_000.0 * t).sin();
                        0.9 * (tones + 0.25 * (noise as f32 / u32::MAX as f32 - 0.5))
                    })
                    .collect();
                let mut right: Vec<f32> = left.iter().rev().copied().collect();
                module.process(&mut left, &mut right);
                module.view(&mut view);
            }
            view
        };
        let mut views: Vec<[f32; cp::VIEW_LEN]> = (0..4).map(|codec| read(codec, 0.0)).collect();
        for view in &mut views {
            // The module's rate slots are not needed by these pictures; fill them for the page.
            view[cp::VIEW_RATE_AVAILABILITY..cp::VIEW_RATE_AVAILABILITY + cp::BITRATES_KBPS.len()].fill(1.0);
        }
        let high_bitrate = cp::BITRATES_KBPS.iter().position(|k| *k == 256).unwrap() as f32;
        let mut high = read(0, high_bitrate);
        high[cp::VIEW_RATE_AVAILABILITY..cp::VIEW_RATE_AVAILABILITY + cp::BITRATES_KBPS.len()].fill(1.0);
        for (codec, view) in views.iter().enumerate() {
            println!("{}: available {:?}, true peak {:.1}, over 0: {}, difference dB {:?}", KEYS_CODEC[codec], &view[..4], view[cp::VIEW_TRUE_PEAK_DB], view[cp::VIEW_OVER_ZERO], view[cp::VIEW_DIFFERENCE_DB..cp::VIEW_SIGNAL_DB].iter().map(|v| v.round()).collect::<Vec<_>>());
        }
        let info = &LAYOUT.slots[slot()];
        for id in ThemeId::ALL {
            let mut cases: Vec<(String, usize, f32, [f32; cp::VIEW_LEN])> = (0..4).map(|codec| (KEYS_CODEC[codec].to_lowercase(), codec, 0.0, views[codec])).collect();
            cases.push(("difference".into(), 0, 1.0, views[0]));
            cases.push(("opus-256".into(), 0, 0.0, high));
            cases.push(("tall".into(), 1, 0.0, views[1]));
            let mut missing = views[3];
            missing[cp::VIEW_AVAILABILITY + 3] = 0.0;
            missing[cp::VIEW_DIFFERENCE_DB..cp::VIEW_SIGNAL_DB + cp::VIEW_BANDS].fill(-120.0);
            missing[cp::VIEW_TRUE_PEAK_DB] = -120.0;
            cases.push(("unavailable".into(), 3, 0.0, missing));
            // The codec is here but this rate is not: Vorbis at 48 kb/s.
            let mut no_rate = views[1];
            no_rate[cp::VIEW_RATE_AVAILABILITY] = 0.0;
            no_rate[cp::VIEW_DIFFERENCE_DB..cp::VIEW_SIGNAL_DB + cp::VIEW_BANDS].fill(-120.0);
            no_rate[cp::VIEW_TRUE_PEAK_DB] = -120.0;
            cases.push(("rate-unavailable".into(), 1, 0.0, no_rate));
            let mut late = views[2];
            late[cp::VIEW_WORKER_LATE] = 1.0;
            late[cp::VIEW_OVER_ZERO] = 431.0;
            late[cp::VIEW_OVER_MINUS_ONE] = 52_300.0;
            late[cp::VIEW_TRUE_PEAK_DB] = 0.7;
            cases.push(("late".into(), 2, 0.0, late));
            for (name, codec, monitor, view) in cases {
                let (mut e, shared) = editor(id);
                e.set_target(3, false);
                feed(&shared, crate::ui::WINDOW);
                e.param_changed(info.on, 1.0);
                e.param_changed(info.base + cp::P_CODEC, codec as f32);
                e.param_changed(info.base + cp::P_MONITOR, monitor);
                e.param_changed(info.base + cp::P_BITRATE, if name == "opus-256" { cp::BITRATES_KBPS.iter().position(|k| *k == 256).unwrap() as f32 } else { 0.0 });
                e.open_page(slot());
                e.set_tall(name == "tall");
                for _ in 0..45 {
                    shared.set_view(slot(), &view);
                    feed(&shared, 7);
                    e.tick(1.0 / 30.0);
                }
                let f = e.render(2.0);
                let mut out = format!("P6\n{} {}\n255\n", f.width, f.height).into_bytes();
                for px in f.pixels {
                    out.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, *px as u8]);
                }
                std::fs::write(format!("{dir}/{}-{name}.ppm", id.name()), out).expect("write");
            }
        }
    }

    /// The frame at 2x with the picture as full as it gets (every band changing as much as the
    /// music): `cargo test --release --lib codec_frame_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn codec_frame_cost() {
        let info = &LAYOUT.slots[slot()];
        for (label, db) in [("calm, no particles", -80.0f32), ("busy", -25.0), ("as full as it gets", -6.0)] {
            let view = view_with(|_| db);
            let (mut e, shared) = editor(ThemeId::Dark);
            feed(&shared, crate::ui::WINDOW);
            e.param_changed(info.on, 1.0);
            e.open_page(slot());
            for _ in 0..60 {
                shared.set_view(slot(), &view);
                e.tick(1.0 / 30.0);
            }
            let _ = e.render(2.0);
            let (mut time, mut worst, frames) = (std::time::Duration::ZERO, std::time::Duration::ZERO, 60);
            for _ in 0..frames {
                shared.set_view(slot(), &view);
                feed(&shared, 7);
                e.tick(1.0 / 30.0);
                let start = std::time::Instant::now();
                let _ = e.render(2.0);
                let took = start.elapsed();
                time += took;
                worst = worst.max(took);
            }
            println!("codec page, {label}: render {:.2} ms per frame at 2x, worst {:.2} ms", time.as_secs_f64() * 1000.0 / frames as f64, worst.as_secs_f64() * 1000.0);
        }
    }
}
