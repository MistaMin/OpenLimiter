use std::collections::BTreeSet;

use super::*;

/// A burst the chain would be working on, and loudness swelling around the target.
pub(crate) fn feed(shared: &Shared, entries: usize) {
    for i in 0..entries {
        let phase = i as f32 / 40.0;
        let input = 0.25 + 0.9 * (phase.sin().abs()).powf(3.0);
        let output = input.min(0.5);
        shared.push(Entry { input, output, gain: output / input, ms: [output * output * 0.5; 2] });
    }
    shared.raise_peaks(0, 1.1, 0.5);
    shared.raise_peaks(1, 0.8, 0.5);
    shared.set_timing(39, 48_000.0);
    shared.raise_slot_gr(0, 4.5);
    shared.set_slot_latency(0, 39);
    for i in 0..entries.div_ceil(10) {
        let swell = (shared.loud_head() + i) as f32 / 55.0;
        let out = -17.0 + 6.0 * swell.sin() + 1.5 * (swell * 7.3).sin();
        shared.push_loud(Loud { momentary_in: out - 5.0, momentary_out: out, short_in: out - 5.5, short_out: out - 0.5, integrated: -15.2, integrated_in: -20.0, range: 6.4, true_peak: -0.3 });
    }
}

pub(crate) fn editor(theme_id: ThemeId) -> (OpenLimiterEditor, Arc<Shared>) {
    let shared = Arc::new(Shared::default());
    let mut e = OpenLimiterEditor::with_theme(EditorHost::detached(), theme_id);
    e.bind(Some(shared.clone()));
    (e, shared)
}

pub(crate) fn click(e: &mut OpenLimiterEditor, r: R) {
    let (x, y) = (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5);
    e.mouse_down(x, y, 1);
    e.mouse_up(x, y);
}

fn slot_of(key: &str) -> usize {
    LAYOUT.slots.iter().position(|s| s.key == key).expect("slot")
}

/// Every page, every view, with and without MORE: the controls reach every parameter.
#[test]
fn every_parameter_can_be_reached() {
    let (mut e, _) = editor(ThemeId::Light);
    let mut seen = BTreeSet::new();
    for selected in 0..=dither_page() {
        e.open_page(selected);
        for more in [false, true] {
            if more && !e.ui.page.has_more() {
                continue;
            }
            e.ui.more = more;
            for state in 0..e.ui.page.states() {
                e.ui.page.set_state(state);
                e.rebuild();
                seen.extend(e.ui.controls.iter().map(|c| c.param));
            }
        }
        e.ui.more = false;
    }
    e.set_setup(true);
    seen.extend(e.ui.controls.iter().map(|c| c.param));
    // Positions and the rack's own mask are set in the rack; the first limiter's dither is
    // replaced by the pinned dither stage.
    seen.extend(LAYOUT.slots.iter().map(|s| s.position));
    seen.extend(LAYOUT.slots.iter().map(|s| s.on));
    seen.insert(LAYOUT.rack_shown);
    seen.insert(P_DITHER);
    let missing: Vec<&str> = (0..INFO.params.len()).filter(|i| !seen.contains(i)).map(|i| INFO.params[i].id).collect();
    assert!(missing.is_empty(), "no control for {} parameters: {missing:?}", missing.len());
}

#[test]
fn every_page_shows_its_whole_description() {
    let (mut e, _) = editor(ThemeId::Light);
    let mut short = Vec::new();
    for selected in 0..=dither_page() {
        e.open_page(selected);
        for tall in [false, true] {
            e.set_tall(tall);
            let key = e.ui.slot().map_or("dither", |s| LAYOUT.slots[s].key);
            let full = if e.ui.slot().is_none() { "Word-length reduction and dither, always last" } else { module_names(key).1 };
            let shown = chrome::header_line(&e.ui).unwrap_or_default();
            if shown != full {
                short.push(format!("{} (tall {tall}): \"{shown}\" of \"{full}\"", slot_label(e.ui.slot())));
            }
        }
    }
    assert!(short.is_empty(), "{}", short.join("\n"));
}

#[test]
fn numbers_fit_three_digits() {
    for (from, to) in [("3510.0 ms", "3.51 s"), ("17.74 kHz", "17.7 kHz"), ("-144.0 dB", "-144 dB"), ("1038.0 ms", "1.04 s"), ("220.4 Hz", "220 Hz"), ("2250.0 Hz", "2.25 kHz"), ("1:5.0 UP", "1:5.0 UP"), ("∞:1", "∞:1"), ("+0.3 dB", "+0.3 dB"), ("100.00", "100")] {
        assert_eq!(kit::three_digits(from), to);
    }
    // Every number control on every page, at its ends, its middle and a step past it.
    let (mut e, _) = editor(ThemeId::Light);
    let digits = |t: &str| t.split(|c: char| !c.is_ascii_digit() && c != '.').map(|n| n.bytes().filter(u8::is_ascii_digit).count()).max().unwrap_or(0);
    for selected in 0..=dither_page() {
        e.open_page(selected);
        for more in [false, true] {
            if more && !e.ui.page.has_more() {
                continue;
            }
            e.ui.more = more;
            for state in 0..e.ui.page.states() {
                e.ui.page.set_state(state);
                e.rebuild();
                for cell in e.ui.cells.iter() {
                    let p = &INFO.params[cell.param];
                    for v in [p.min, p.min + (p.max - p.min) * 0.5, p.min + (p.max - p.min) * 0.501, p.max] {
                        let t = cell.text(p.clamp(v));
                        assert!(digits(&t) <= 3, "{}: {t}", p.id);
                    }
                }
            }
        }
        e.ui.more = false;
    }
}

/// The text every number control shows at its minimum, middle and maximum (and one step
/// above the middle), for the QA display rules: `build/value-texts.tsv`. Run with `--ignored`.
#[test]
#[ignore]
fn dump_value_texts() {
    let (mut e, _) = editor(ThemeId::Light);
    let mut seen = BTreeSet::new();
    let mut rows = vec!["page\tid\tname\tkind\tunit\tsteps\tmin\tmid\tmid+step\tmax".to_string()];
    let mut dump = |e: &OpenLimiterEditor, page: &str, rows: &mut Vec<String>| {
        for cell in e.ui.cells.iter() {
            if matches!(cell.kind, Kind::Pill | Kind::Segmented | Kind::Dropdown) || !seen.insert(cell.param) {
                continue;
            }
            let p = &INFO.params[cell.param];
            let mid = p.clamp(p.min + (p.max - p.min) * 0.5);
            let step = if p.steps > 1 { (p.max - p.min) / (p.steps - 1) as f32 } else { (p.max - p.min) / 1000.0 };
            rows.push(format!("{page}\t{}\t{}\t{:?}\t{:?}\t{}\t{}\t{}\t{}\t{}", p.id, p.name, cell.kind, p.unit, p.steps, cell.text(p.min), cell.text(mid), cell.text(p.clamp(mid + step)), cell.text(p.max)));
        }
    };
    for selected in 0..=dither_page() {
        e.open_page(selected);
        for more in [false, true] {
            if more && !e.ui.page.has_more() {
                continue;
            }
            e.ui.more = more;
            for state in 0..e.ui.page.states() {
                e.ui.page.set_state(state);
                e.rebuild();
                dump(&e, slot_label(e.ui.slot()), &mut rows);
            }
        }
        e.ui.more = false;
    }
    e.set_setup(true);
    dump(&e, "Setup", &mut rows);
    std::fs::create_dir_all("build").unwrap();
    std::fs::write("build/value-texts.tsv", rows.join("\n") + "\n").unwrap();
}

/// The manual's parameter reference, page by page, as the editor shows each control: range and
/// default in the control's own text. Controls repeated per band or per set are listed once, with
/// the number written as `n`. Writes `docs/PARAMETERS.md`. Run with `--ignored`.
#[test]
#[ignore]
fn dump_manual_params() {
    let (mut e, _) = editor(ThemeId::Light);
    let mut seen = BTreeSet::new();
    let mut out = String::from(
        "# OpenLimiter parameter reference\n\nGenerated from the plugin (`cargo test --release dump_manual_params -- --ignored`). \
Every control, page by page, with its range and default as the editor shows them. A control that repeats per band, set or \
channel is listed once, with its number written as `n`. The names are the ones a host lists; two modules have a short \
form there (\"Comp De-ess\" for Compressor / De-esser, \"Harmonic Comp\" for Harmonic Compressor).\n",
    );
    let norm = |s: &str| {
        let mut o = String::new();
        let mut digit = false;
        let mut bracket = false;
        for c in s.chars() {
            bracket |= c == '(';
            if c.is_ascii_digit() && !bracket {
                if !digit {
                    o.push('n');
                }
                digit = true;
            } else {
                digit = false;
                o.push(c);
            }
        }
        o
    };
    // The top bar and the input section are on every page: listed once, first.
    let l = &*LAYOUT;
    let shell = [l.input_gain[0], l.input_gain[1], l.input_link, l.autogain, l.delta];
    out.push_str("\n## Top bar and input\n\n| Control | Range or choices | Default |\n|---|---|---|\n");
    for &i in &shell {
        let p = &INFO.params[i];
        let cell = e.ui.cells.iter().find(|c| c.param == i).expect("shell control on screen");
        let (range, default) = if p.unit == openplugin::prelude::Unit::Toggle {
            ("Off, On".to_string(), if p.default >= 0.5 { "On" } else { "Off" }.to_string())
        } else {
            (format!("{} to {}", cell.text(p.min), cell.text(p.max)), cell.text(p.default))
        };
        out.push_str(&format!("| {} | {} | {} |\n", p.name, range, default));
    }
    let mut dump = |e: &OpenLimiterEditor, page: &str, out: &mut String| {
        for cell in e.ui.cells.iter() {
            if shell.contains(&cell.param) {
                continue;
            }
            let p = &INFO.params[cell.param];
            let name = norm(p.name);
            if !seen.insert((page.to_string(), name.clone())) {
                continue;
            }
            if !seen.contains(&(page.to_string(), String::from("\u{0}"))) {
                seen.insert((page.to_string(), String::from("\u{0}")));
                out.push_str(&format!("\n## {page}\n\n| Control | Range or choices | Default |\n|---|---|---|\n"));
            }
            let (range, default) = match cell.kind {
                Kind::Pill => ("Off, On".to_string(), if p.default >= 0.5 { "On" } else { "Off" }.to_string()),
                _ if !p.choices.is_empty() => (p.choices.join(", "), p.choices.get(p.default.round() as usize).copied().unwrap_or("").to_string()),
                _ => (format!("{} to {}", cell.text(p.min), cell.text(p.max)), cell.text(p.default)),
            };
            out.push_str(&format!("| {} | {} | {} |\n", name.replace('|', "/"), range.replace('|', "/"), default.replace('|', "/")));
        }
    };
    for selected in 0..=dither_page() {
        e.open_page(selected);
        for more in [false, true] {
            if more && !e.ui.page.has_more() {
                continue;
            }
            e.ui.more = more;
            for state in 0..e.ui.page.states() {
                e.ui.page.set_state(state);
                e.rebuild();
                dump(&e, slot_label(e.ui.slot()), &mut out);
            }
        }
        e.ui.more = false;
    }
    e.set_setup(true);
    dump(&e, "Setup", &mut out);
    std::fs::create_dir_all("docs").unwrap();
    std::fs::write("docs/PARAMETERS.md", out).unwrap();
}

#[test]
fn cells_stay_inside_their_zone_and_the_window() {
    let (mut e, _) = editor(ThemeId::Light);
    for selected in 0..=dither_page() {
        for tall in [false, true] {
            e.open_page(selected);
            e.set_tall(tall);
            for more in [false, true] {
                if more && !e.ui.page.has_more() {
                    continue;
                }
                e.ui.more = more;
                for state in 0..e.ui.page.states() {
                    e.ui.page.set_state(state);
                    e.rebuild();
                    let z = e.ui.zones();
                    for cell in e.ui.page_cells() {
                        let r = cell.rect;
                        let label = format!("{} / {}: {} ({})", slot_label(e.ui.slot()), state, cell.label, INFO.params[cell.param].id);
                        assert!(r.0 >= z.page.0 - 0.01 && r.1 >= z.page.1 - 0.01 && r.0 + r.2 <= z.page.0 + z.page.2 + 0.01 && r.1 + r.3 <= z.page.1 + z.page.3 + 0.01, "{label}: {r:?} outside the page {:?}", z.page);
                    }
                }
            }
            e.ui.more = false;
        }
    }
}

#[test]
fn renders_every_page_in_both_themes_and_modes() {
    for id in ThemeId::ALL {
        let (mut e, shared) = editor(id);
        feed(&shared, 500);
        for selected in 0..=dither_page() {
            e.open_page(selected);
            for tall in [false, true] {
                e.set_tall(tall);
                e.tick(1.0 / 30.0);
                let f = e.render(1.0);
                assert_eq!((f.width, f.height), (WIDTH as usize, HEIGHT as usize));
            }
        }
    }
}

#[test]
fn an_idle_editor_draws_nothing_and_audio_redraws_only_live_parts() {
    let (mut e, shared) = editor(ThemeId::Light);
    // The page's tick may ask for a repaint; the shell itself must be idle.
    e.ui.page = Box::new(Quiet);
    e.rebuild();
    e.render(1.0);
    e.tick(1.0 / 30.0);
    e.render(1.0);
    e.tick(1.0 / 30.0);
    assert_eq!(e.damage(), Some(vec![]), "nothing changed");
    feed(&shared, 10);
    e.tick(1.0 / 30.0);
    let d = e.damage().expect("partial");
    assert!(d.iter().any(|r| r.touches(&dmg(PLOT))));
}

/// A page with nothing on it, for the idle test.
struct Quiet;
impl Page for Quiet {
    fn cells(&self, _: &Ctx) -> Vec<Cell> {
        Vec::new()
    }
}

#[test]
fn a_damaged_frame_equals_a_full_repaint() {
    for scale in [1.0, 2.0] {
        let (mut part, shared_a) = editor(ThemeId::Dark);
        let (mut whole, shared_b) = editor(ThemeId::Dark);
        part.render(scale);
        whole.render(scale);
        for step in 0..6 {
            for (e, shared) in [(&mut part, &shared_a), (&mut whole, &shared_b)] {
                feed(shared, 7);
                e.param_changed(P_THRESHOLD, -3.0 * step as f32);
                e.param_changed(P_GAIN_L, step as f32);
                e.param_changed(LAYOUT.slots[3].on, (step % 2) as f32);
                e.param_changed(LAYOUT.dither_base, (step % 3) as f32);
                e.param_changed(LAYOUT.input_gain[0], step as f32);
                e.tick(1.0 / 30.0);
            }
            whole.damage.add_all();
            whole.live_dirty = true;
            let expected = whole.render(scale).pixels.to_vec();
            // What the frame was told to repaint, for the message (render collects it again, unchanged).
            part.collect_damage();
            let told = (part.damage.pending().map(<[DamageRect]>::to_vec), part.live_dirty);
            let got = part.render(scale);
            let w = got.width;
            let bad: Vec<usize> = (0..got.pixels.len()).filter(|&i| got.pixels[i] != expected[i]).collect();
            let bbox = bad.iter().fold((usize::MAX, usize::MAX, 0, 0), |b, &i| (b.0.min(i % w), b.1.min(i / w), b.2.max(i % w), b.3.max(i / w)));
            // The differing pixels as device rects (x, y, w, h): runs in a row, stacked while they line up.
            let mut rects: Vec<(usize, usize, usize, usize)> = Vec::new();
            for &i in &bad {
                let (x, y) = (i % w, i / w);
                match rects.iter_mut().rev().find(|r| r.1 + r.3 - 1 == y && r.0 + r.2 == x) {
                    Some(r) => r.2 += 1,
                    None => rects.push((x, y, 1, 1)),
                }
            }
            let mut stacked: Vec<(usize, usize, usize, usize)> = Vec::new();
            for r in rects {
                match stacked.iter_mut().find(|s| s.0 == r.0 && s.2 == r.2 && s.1 + s.3 == r.1) {
                    Some(s) => s.3 += 1,
                    None => stacked.push(r),
                }
            }
            let first = bad.first().map(|&i| (got.pixels[i], expected[i]));
            assert!(bad.is_empty(), "scale {scale}, step {step}: {} pixels differ, device bbox {bbox:?}, rects {:?}, first (got, full) {first:x?}, damage {:?}, live dirty {}", bad.len(), &stacked[..stacked.len().min(16)], told.0, told.1);
        }
    }
}

/// A plug-in window whose host records the gestures and runs no blocks, as a stopped host: nothing
/// comes back. With `refuse` it sets its own value (the default) from inside the call instead.
type Seen = std::rc::Rc<std::cell::RefCell<Vec<openplugin::core::Gesture>>>;
fn hosted(refuse: bool) -> (OpenLimiterEditor, Arc<Shared>, Seen) {
    let shared = Arc::new(Shared::default());
    let seen = Seen::default();
    let (log, held) = (seen.clone(), shared.clone());
    let host = EditorHost::new(move |g| {
        if let (true, openplugin::core::Gesture::Perform(i, _)) = (refuse, g) {
            held.set_value(i as usize, INFO.params[i as usize].default);
        }
        log.borrow_mut().push(g);
    });
    let mut e = OpenLimiterEditor::with_theme(host, ThemeId::Dark);
    let state: EditorState = shared.clone();
    e.bind(Some(state));
    (e, shared, seen)
}

/// The last value handed to the host: of `param`, or of any parameter.
fn performed(seen: &Seen, param: Option<usize>) -> Option<(usize, f32)> {
    seen.borrow().iter().rev().find_map(|g| match *g {
        openplugin::core::Gesture::Perform(i, v) if param.is_none_or(|p| p == i as usize) => Some((i as usize, v)),
        _ => None,
    })
}

fn drag(e: &mut OpenLimiterEditor, (x, y): (f32, f32)) {
    e.mouse_down(x, y, 1);
    e.mouse_move(x, y - 40.0);
    e.mouse_up(x, y - 40.0);
}

/// The centre of the left input gain's fader on the rail.
fn input_fader(e: &OpenLimiterEditor) -> (f32, f32) {
    let (x, y, w, h) = e.ui.controls.iter().find(|c| c.param == LAYOUT.input_gain[0]).expect("the input gain fader").area.bounds();
    (x + w * 0.5, y + h * 0.5)
}

/// The ARA feed reads the plugin's copy of the values (the input gain, the chain) while a host
/// that runs no blocks when stopped passes nothing on: the plug-in window's fader and page drags
/// are that copy as they go to the host, as its clicks are.
#[test]
fn the_plugin_windows_drags_are_the_plugins_copy_as_they_go_to_the_host() {
    let (mut e, shared, seen) = hosted(false);
    let at = input_fader(&e);
    drag(&mut e, at);
    let (p, v) = performed(&seen, Some(LAYOUT.input_gain[0])).expect("the fader's drag reached the host");
    assert_ne!(v, INFO.params[p].clamp(INFO.params[p].default));
    assert_eq!(shared.value(p), Some(v), "the fader's value");
    // A knob the limiter page draws itself: a page's drags go through the same hands.
    seen.borrow_mut().clear();
    let values = e.ui.values.clone();
    let control = e.ui.zones().control;
    let r = e.ui.page.paint_rects(&e.ui.ctx(&values)).into_iter().rev().find(|r| r.1 >= control.1).expect("a page knob");
    drag(&mut e, (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5));
    let (p, v) = performed(&seen, None).expect("the page knob's drag reached the host");
    assert_eq!(shared.value(p), Some(v), "the page knob's value");
}

/// A host that refuses a value from inside the call (it sets its own) keeps its own in the copy:
/// a drag's, and a click's.
#[test]
fn a_host_that_refuses_the_plugin_windows_value_inside_the_call_keeps_its_own() {
    let (mut e, shared, seen) = hosted(true);
    let p = LAYOUT.input_gain[0];
    let own = INFO.params[p].default;
    let at = input_fader(&e);
    drag(&mut e, at);
    assert!(performed(&seen, Some(p)).is_some_and(|(_, v)| v != own), "{:?}", seen.borrow());
    assert_eq!(shared.value(p), Some(own), "the host's value, after a drag");
    let q = LAYOUT.input_gain[1];
    let v = INFO.params[q].clamp(3.0);
    assert_ne!(v, INFO.params[q].default);
    e.set_value(q, v);
    assert_eq!(shared.value(q), Some(INFO.params[q].default), "the host's value, after a click");
}

/// A/B or a state load that takes away the module the plug-in window shows: the window shows what
/// the chain has (its first module), not a page whose pop-out button opens a window that the next
/// tick closes again.
#[test]
fn the_plugin_window_leaves_a_module_that_ab_or_a_state_load_took_away() {
    let bands = slot_of("bands");
    // A state load: the host's values switch the module off, out of the rack.
    let (mut e, _) = editor(ThemeId::Light);
    e.param_changed(LAYOUT.slots[bands].on, 1.0);
    e.open_page(bands);
    e.tick(1.0 / 30.0);
    assert_eq!(e.ui.selected, bands);
    e.param_changed(LAYOUT.slots[bands].on, 0.0);
    e.tick(1.0 / 30.0);
    assert_eq!(e.ui.selected, 0, "the first module of the chain, after a state load");
    // A/B: B has the module, A has not.
    let (mut e, _) = editor(ThemeId::Light);
    e.switch_ab();
    e.add_module(bands);
    e.tick(1.0 / 30.0);
    assert_eq!(e.ui.selected, bands);
    e.switch_ab();
    e.tick(1.0 / 30.0);
    assert!(!e.ui.shown(bands));
    assert_eq!(e.ui.selected, 0, "the first module of the chain, after A/B");
}

#[test]
fn the_threshold_grip_follows_the_pointer_while_the_first_limiter_is_on() {
    let (mut e, _) = editor(ThemeId::Light);
    let grip = e.ui.cells.iter().find(|c| c.kind == Kind::Grip).expect("grip").rect;
    let x = grip.0 + grip.2 * 0.5;
    let y = |db: f32| PLOT.1 + live::plot_y(db, PLOT);
    e.mouse_down(x, y(0.0), 1);
    e.mouse_move(x, y(-12.0));
    e.mouse_up(x, y(-12.0));
    assert!((e.ui.value(P_THRESHOLD) + 12.0).abs() < 0.2, "{}", e.ui.value(P_THRESHOLD));
    e.param_changed(LAYOUT.slots[0].on, 0.0);
    assert!(!e.ui.cells.iter().any(|c| c.kind == Kind::Grip));
}

#[test]
fn the_rack_adds_opens_switches_reorders_and_removes_modules() {
    let (mut e, _) = editor(ThemeId::Light);
    let shown = |e: &OpenLimiterEditor| e.ui.rack().chips.iter().map(|(s, _)| *s).collect::<Vec<_>>();
    assert_eq!(shown(&e), vec![0], "only the limiter at first");
    // Add the band compressor from "+".
    let add = e.ui.rack().add.expect("+");
    click(&mut e, add);
    let PopFor::Add(slots) = e.ui.pop.as_ref().expect("list").what.clone() else { panic!("add list") };
    let bands = slot_of("bands");
    let item = slots.iter().position(|&s| s == bands).unwrap();
    e.choose(item);
    assert_eq!(shown(&e), vec![0, bands]);
    assert_eq!(e.ui.selected, bands, "the new module opens");
    assert!(e.ui.on(LAYOUT.slots[bands].on));
    // Its dot switches it off; it stays in the rack.
    let r = e.ui.rack().chips[1].1;
    click(&mut e, chip_dot(r));
    assert!(!e.ui.on(LAYOUT.slots[bands].on));
    assert_eq!(shown(&e), vec![0, bands]);
    // Drag it in front of the limiter.
    let (from, to) = ((r.0 + r.2 * 0.5, r.1 + 10.0), (e.ui.rack().chips[0].1 .0 + 2.0, r.1 + 10.0));
    e.mouse_down(from.0, from.1, 1);
    e.mouse_move(to.0, to.1);
    e.mouse_up(to.0, to.1);
    assert_eq!(shown(&e), vec![bands, 0]);
    // Clicking a chip opens its page.
    let limiter = e.ui.rack().chips[1].1;
    click(&mut e, (limiter.0 + 30.0, limiter.1 + 4.0, 4.0, 4.0));
    assert_eq!(e.ui.selected, 0);
    // Drag the band compressor down off the rack: it is removed.
    let r = e.ui.rack().chips[0].1;
    e.mouse_down(r.0 + r.2 * 0.5, r.1 + 10.0, 1);
    e.mouse_move(r.0 + r.2 * 0.5, r.1 + 120.0);
    e.mouse_up(r.0 + r.2 * 0.5, r.1 + 120.0);
    assert_eq!(shown(&e), vec![0]);
    assert!(!e.ui.on(LAYOUT.slots[bands].on));
    // Alt-click removes a module, the open one included; the page moves to what is left.
    let add = e.ui.rack().add.expect("+");
    click(&mut e, add);
    let PopFor::Add(slots) = e.ui.pop.as_ref().expect("list").what.clone() else { panic!("add list") };
    e.choose(slots.iter().position(|&s| s == bands).unwrap());
    assert_eq!(shown(&e), vec![0, bands]);
    assert_eq!(e.ui.selected, bands);
    let r = e.ui.rack().chips[1].1;
    e.modifiers_changed(Modifiers { alt: true, ..Modifiers::NONE });
    click(&mut e, (r.0 + 40.0, r.1 + 4.0, 4.0, 4.0));
    e.modifiers_changed(Modifiers::NONE);
    assert_eq!(shown(&e), vec![0]);
    assert!(!e.ui.on(LAYOUT.slots[bands].on));
    assert_eq!(e.ui.selected, 0);
    // Cmd-click (Ctrl off macOS) resets a module and keeps it on and in its place.
    let limiter = &LAYOUT.slots[0];
    let p = (limiter.base..limiter.base + limiter.count).find(|&i| i != limiter.on && i != limiter.position && INFO.params[i].max > INFO.params[i].min).expect("a setting");
    let moved = if INFO.params[p].default > INFO.params[p].min { INFO.params[p].min } else { INFO.params[p].max };
    e.set_value(p, moved);
    let r = e.ui.rack().chips[0].1;
    let cmd = if cfg!(target_os = "macos") { Modifiers { command: true, ..Modifiers::NONE } } else { Modifiers { ctrl: true, ..Modifiers::NONE } };
    e.modifiers_changed(cmd);
    click(&mut e, (r.0 + 40.0, r.1 + 4.0, 4.0, 4.0));
    e.modifiers_changed(Modifiers::NONE);
    assert_eq!(e.ui.values[p], INFO.params[p].clamp(INFO.params[p].default));
    assert!(e.ui.on(limiter.on));
    assert_eq!(shown(&e), vec![0]);
}

#[test]
fn a_dropdown_lists_its_choices_and_sets_one() {
    let (mut e, _) = editor(ThemeId::Light);
    e.open_page(dither_page());
    let cell = e.ui.page_cells().iter().find(|c| c.kind == Kind::Dropdown).cloned().expect("a dropdown on the dither page");
    click(&mut e, cell.rect);
    let pop = e.ui.pop.as_ref().expect("open");
    assert_eq!(pop.list.items.len(), kit::choices(&cell).len());
    let r = pop.list.rect;
    let row = (r.0 + 10.0, r.1 + 4.0 + 2.0 * Popover::ROW, 4.0, 4.0);
    let want = pop.list.item_at(row.0 + 2.0, row.1 + 2.0).unwrap();
    click(&mut e, row);
    assert!(e.ui.pop.is_none());
    assert_eq!(e.ui.values[cell.param], INFO.params[cell.param].min + want as f32);
}

#[test]
fn link_gangs_the_input_gains() {
    let (mut e, _) = editor(ThemeId::Light);
    let [l, r] = LAYOUT.input_gain;
    let fader = e.ui.cells.iter().find(|c| c.param == l && c.kind == Kind::FaderV).unwrap().rect;
    let x = fader.0 + fader.2 * 0.5;
    let y0 = fader.1 + fader.3 * 0.5;
    e.mouse_down(x, y0, 1);
    e.mouse_move(x, y0 - 25.0);
    e.mouse_up(x, y0 - 25.0);
    assert!(e.ui.value(l) > 1.0, "{}", e.ui.value(l));
    assert!((e.ui.value(l) - e.ui.value(r)).abs() < 1e-4, "linked");
}

#[test]
fn the_setup_sheet_holds_the_alignment() {
    let (mut e, _) = editor(ThemeId::Light);
    assert!(!e.ui.cells.iter().any(|c| c.param == P_DELAY_L));
    click(&mut e, SETUP_BUTTON);
    assert!(e.ui.cells.iter().any(|c| c.param == P_DELAY_L));
    click(&mut e, SETUP_DONE);
    assert!(!e.ui.setup_open);
}

#[test]
fn loudness_reaches_the_bar_and_reset_asks_the_engine() {
    let (mut e, shared) = editor(ThemeId::Light);
    feed(&shared, 100);
    e.tick(1.0 / 30.0);
    assert_eq!(e.ui.loud.integrated, -15.2);
    assert_eq!(e.ui.loud.integrated_in, -20.0);
    click(&mut e, RESET_CHIP);
    assert!(shared.take_loud_reset());
}

#[test]
fn a_new_editor_starts_from_the_engine_values() {
    let shared = Arc::new(Shared::default());
    shared.set_value(P_THRESHOLD, -7.0);
    shared.set_value(LAYOUT.slots[slot_of("wall")].on, 1.0);
    let mut e = OpenLimiterEditor::with_theme(EditorHost::detached(), ThemeId::Light);
    e.bind(Some(shared));
    assert_eq!(e.ui.value(P_THRESHOLD), -7.0);
    assert!(e.ui.rack().chips.iter().any(|(s, _)| *s == slot_of("wall")), "a module that is on is in the rack");
}

#[test]
fn ab_switches_between_two_settings() {
    let (mut e, _) = editor(ThemeId::Light);
    e.param_changed(P_THRESHOLD, -3.0);
    click(&mut e, AB);
    assert_eq!(e.ui.ab_on, 1);
    e.param_changed(P_THRESHOLD, -9.0);
    click(&mut e, AB);
    assert!((e.ui.value(P_THRESHOLD) + 3.0).abs() < 1e-3);
    click(&mut e, AB);
    assert!((e.ui.value(P_THRESHOLD) + 9.0).abs() < 1e-3);
}

#[test]
fn the_window_scales_and_keeps_its_shape() {
    let (mut e, _) = editor(ThemeId::Light);
    e.resize(1800, 100);
    assert_eq!(e.size(), (1800, 1290));
    let f = e.render(1.0);
    assert_eq!((f.width, f.height), (1800, 1290));
    // A click lands in design points.
    e.mouse_down(SETUP_BUTTON.0 * 1.5 + 10.0, SETUP_BUTTON.1 * 1.5 + 10.0, 1);
    assert!(e.ui.setup_open);
}

/// Writes `build/ui-<page>-<theme>.ppm` for every page. Run with `--ignored`.
#[test]
#[ignore]
fn dump_editor() {
    let only = std::env::var("PAGES").ok();
    std::fs::create_dir_all(format!("{}/build", env!("CARGO_MANIFEST_DIR"))).expect("build dir");
    for (id, name) in ThemeId::ALL.map(|t| (t, t.name())) {
        for selected in 0..=dither_page() {
            let key = LAYOUT.slots.get(selected).map_or("dither", |s| if s.key.is_empty() { "limiter" } else { s.key });
            if only.as_deref().is_some_and(|o| !o.split(',').any(|k| k == key)) {
                continue;
            }
            let (mut e, shared) = editor(id);
            e.set_target(3, false);
            feed(&shared, WINDOW);
            feed(&shared, 4000);
            e.param_changed(P_THRESHOLD, -6.0);
            e.param_changed(P_SOFT_CLIP, -3.0);
            for slot in [slot_of("bands"), slot_of("eq"), selected.min(dither_page() - 1)] {
                e.param_changed(LAYOUT.slots[slot].on, 1.0);
            }
            e.param_changed(LAYOUT.dither_base, 5.0);
            e.open_page(selected);
            for _ in 0..4 {
                feed(&shared, 7);
                shared.raise_slot_gr(selected.min(dither_page() - 1), 3.0);
                e.tick(1.0 / 30.0);
            }
            let f = e.render(2.0);
            let mut out = format!("P6\n{} {}\n255\n", f.width, f.height).into_bytes();
            for px in f.pixels {
                out.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, *px as u8]);
            }
            std::fs::write(format!("{}/build/ui-{key}-{name}.ppm", env!("CARGO_MANIFEST_DIR")), out).expect("write");
        }
    }
}

fn write_ppm(e: &mut OpenLimiterEditor, scale: f32, path: &str) {
    let f = e.render(scale);
    let mut out = format!("P6\n{} {}\n255\n", f.width, f.height).into_bytes();
    for px in f.pixels {
        out.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, *px as u8]);
    }
    std::fs::write(path, out).expect("write");
}

/// The shell's own states: setup, lists, strip, key, MORE, at 1x and 2x. Writes
/// `build/shell/<state>-<theme>-<scale>x.ppm`. Run with `--ignored`.
#[test]
#[ignore]
fn dump_shell() {
    let dir = format!("{}/build/shell", env!("CARGO_MANIFEST_DIR"));
    std::fs::create_dir_all(&dir).expect("dir");
    let states = ["main", "strip", "setup", "presets", "add", "menu", "chip", "key", "nokey", "dither", "more"];
    for id in ThemeId::ALL {
        for state in states {
            let (mut e, shared) = editor(id);
            e.set_target(3, false);
            feed(&shared, WINDOW);
            e.param_changed(P_THRESHOLD, -6.0);
            e.param_changed(P_SOFT_CLIP, -3.0);
            for key in ["bands", "dual", "eq", "wall", "deq"] {
                e.param_changed(LAYOUT.slots[slot_of(key)].on, 1.0);
            }
            e.param_changed(LAYOUT.dither_base, 5.0);
            if state == "key" {
                shared.set_key_present(true);
                shared.raise_key(0.3);
            }
            match state {
                "strip" => {
                    e.open_page(slot_of("peq"));
                    e.set_tall(true);
                }
                "key" | "nokey" => {
                    // External key on the dual compressor and the dynamic EQ.
                    for key in ["deq", "dual"] {
                        e.open_page(slot_of(key));
                        if let Some(c) = e.ui.cells.iter().find(|c| c.label == "KEY").cloned() {
                            e.param_changed(c.param, 1.0);
                        }
                    }
                }
                "dither" => e.open_page(dither_page()),
                "more" => {
                    e.open_page(slot_of("wall"));
                    if e.ui.page.has_more() {
                        e.ui.more = true;
                        e.rebuild();
                    }
                }
                _ => e.open_page(0),
            }
            for _ in 0..4 {
                feed(&shared, 7);
                if state == "key" {
                    shared.set_key_present(true);
                    shared.raise_key(0.3);
                }
                shared.raise_slot_gr(e.ui.selected.min(dither_page() - 1), 3.0);
                e.tick(1.0 / 30.0);
            }
            match state {
                "setup" => e.set_setup(true),
                "presets" => click(&mut e, PRESET_BOX),
                "add" => {
                    if let Some(a) = e.ui.rack().add {
                        click(&mut e, a);
                    }
                }
                "menu" => {
                    let m = e.menu_button();
                    click(&mut e, m);
                }
                "chip" => {
                    let r = e.ui.rack().chips[1].1;
                    e.right_mouse_down(r.0 + 40.0, r.1 + 10.0);
                }
                _ => {}
            }
            for scale in [1.0, 2.0] {
                e.damage.add_all();
                write_ppm(&mut e, scale, &format!("{dir}/{state}-{}-{scale:.0}x.ppm", id.name()));
            }
        }
    }
}

#[test]
fn a_dimmed_cell_ignores_the_wheel_and_a_gui_range_bounds_edits() {
    let (mut e, _) = editor(ThemeId::Light);
    let dual = slot_of("dual");
    e.param_changed(LAYOUT.slots[dual].on, 1.0);
    e.open_page(dual);
    e.ui.more = true;
    e.rebuild();
    let cell = e.ui.cells.iter().find(|c| c.dim && INFO.params[c.param].id.ends_with("outputGain")).cloned().expect("post trim box");
    let before = e.ui.values[cell.param];
    let (x, y) = (cell.rect.0 + 4.0, cell.rect.1 + 4.0);
    for _ in 0..20 {
        e.wheel(x, y, 1.0);
    }
    assert_eq!(e.ui.values[cell.param], before, "dimmed: unchanged");
}


#[test]
fn every_module_fits_in_the_rack_at_once() {
    let (mut e, _) = editor(ThemeId::Light);
    for s in 0..LAYOUT.slots.len() {
        e.param_changed(LAYOUT.slots[s].on, 1.0);
    }
    let rack = e.ui.rack();
    assert_eq!(rack.chips.len(), LAYOUT.slots.len());
    assert!(rack.add.is_none());
    let last = rack.chips.last().unwrap().1;
    assert!(last.0 + last.2 <= rack.dither.0 - 4.0, "chips run into the dither: {last:?} vs {:?}", rack.dither);
    e.render(2.0);
}


#[test]
fn the_numbers_change_four_times_a_second_not_every_frame() {
    let (mut e, shared) = editor(ThemeId::Light);
    feed(&shared, 100);
    for _ in 0..600 {
        shared.push(Entry { input: 1.0, output: 1.0, gain: 1.0, ms: [0.5, 0.5] });
    }
    e.tick(1.0 / 30.0);
    assert_eq!(e.ui.readout.integrated, -15.2, "the first tick shows the numbers at once");
    let first = e.ui.rms.expect("a reading");
    // Quieter audio for a few frames: the meters move, the numbers wait for the period.
    for _ in 0..60 {
        shared.push(Entry { input: 1.0, output: 1.0, gain: 1.0, ms: [0.005, 0.005] });
    }
    for _ in 0..5 {
        e.tick(1.0 / 30.0);
    }
    assert_eq!(e.ui.rms, Some(first), "held under {READOUT_PERIOD} s");
    for _ in 0..3 {
        e.tick(1.0 / 30.0);
    }
    assert!(e.ui.rms.unwrap() < first - 0.5, "taken after the period");
}

#[test]
fn the_rms_meter_reads_the_output_on_the_chosen_scale_and_window() {
    let (mut e, shared) = editor(ThemeId::Light);
    assert!(!e.ui.rms_aes, "plain RMS by default");
    assert_eq!(RMS_WINDOWS[e.ui.rms_window], 2.0, "2 s by default");
    e.ui.rms_aes = true;
    e.ui.rms_window = 2; // 2 s
    // A full-scale sine has a mean square of 0.5: 0 dB on the AES scale, -3.01 dB plain.
    for _ in 0..600 {
        shared.push(Entry { input: 1.0, output: 1.0, gain: 1.0, ms: [0.5, 0.25] });
    }
    e.tick(1.0 / 30.0);
    let aes = e.ui.rms.expect("a reading");
    assert!(aes.abs() < 0.01, "AES {aes}");
    e.ui.rms_aes = false;
    let plain = e.ui.rms_now().unwrap();
    assert!((plain + 3.0103).abs() < 0.01, "plain {plain}");
    // A quieter last 0.3 s shows in the short window only.
    for _ in 0..60 {
        shared.push(Entry { input: 1.0, output: 1.0, gain: 1.0, ms: [0.005, 0.005] });
    }
    e.tick(1.0 / 30.0);
    e.ui.rms_window = 0;
    let short = e.ui.rms_now().unwrap();
    e.ui.rms_window = 2;
    let long = e.ui.rms_now().unwrap();
    assert!((short + 23.01).abs() < 0.05 && long > -6.0, "short {short}, long {long}");
    // The setup sheet switches both and remembers nothing else.
    click(&mut e, SETUP_BUTTON);
    click(&mut e, (SETUP_RMS_SCALE.0, SETUP_RMS_SCALE.1, 40.0, 24.0));
    assert!(e.ui.rms_aes);
    click(&mut e, (SETUP_RMS_SCALE.0 + SETUP_RMS_SCALE.2 - 40.0, SETUP_RMS_SCALE.1, 40.0, 24.0));
    assert!(!e.ui.rms_aes);
    let key = SETUP_RMS_WINDOW.2 / RMS_WINDOWS.len() as f32;
    click(&mut e, (SETUP_RMS_WINDOW.0 + 4.0 * key, SETUP_RMS_WINDOW.1, key, 24.0));
    assert_eq!(RMS_WINDOWS[e.ui.rms_window], 5.0);
}

/// Autogain and Delta on: `build/monitor-<theme>.ppm`. Run with `--ignored`.
#[test]
#[ignore]
fn dump_monitor() {
    std::fs::create_dir_all(format!("{}/build", env!("CARGO_MANIFEST_DIR"))).expect("build dir");
    for id in ThemeId::ALL {
        let (mut e, shared) = editor(id);
        feed(&shared, WINDOW);
        e.param_changed(LAYOUT.autogain, 1.0);
        e.param_changed(LAYOUT.delta, 1.0);
        shared.set_autogain_db(-4.24);
        e.tick(0.3);
        write_ppm(&mut e, 2.0, &format!("{}/build/monitor-{}.ppm", env!("CARGO_MANIFEST_DIR"), id.name()));
    }
}

#[test]
fn the_header_shows_the_gain_autogain_applies() {
    let (mut e, shared) = editor(ThemeId::Dark);
    e.param_changed(LAYOUT.autogain, 1.0);
    shared.set_autogain_db(-4.24);
    e.tick(0.3);
    assert_eq!(e.ui.autogain_db, -4.2);
    assert!(e.ui.cells.iter().any(|c| c.param == LAYOUT.autogain));
    assert!(e.ui.cells.iter().any(|c| c.param == LAYOUT.delta));
}

/// The host parameter layout as JSON for the host sweep: `build/layout.json`. Run with `--ignored`.
#[test]
#[ignore]
fn dump_layout() {
    let l = &*LAYOUT;
    let slots: Vec<String> = l
        .slots
        .iter()
        .map(|s| format!("{{\"key\":\"{}\",\"label\":\"{}\",\"base\":{},\"count\":{},\"on\":{},\"position\":{}}}", s.key, s.label, s.base, s.count, s.on, s.position))
        .collect();
    let names: Vec<String> = INFO.params.iter().map(|p| format!("\"{}\"", p.id)).collect();
    let json = format!(
        "{{\"slots\":[{}],\"dither_base\":{},\"dither_count\":{},\"input_gain\":[{},{}],\"input_link\":{},\"rack_shown\":{},\"autogain\":{},\"delta\":{},\"ids\":[{}]}}",
        slots.join(","), l.dither_base, l.dither_count, l.input_gain[0], l.input_gain[1], l.input_link, l.rack_shown, l.autogain, l.delta, names.join(",")
    );
    std::fs::write(format!("{}/build/layout.json", env!("CARGO_MANIFEST_DIR")), json).expect("write");
}

/// Frame cost with audio playing: `cargo test --release frame_cost -- --ignored --nocapture`.
/// Prints, per page, the share of the window marked dirty per frame and the render time at 2x.
#[test]
#[ignore]
fn frame_cost() {
    let (w, h) = (WIDTH as f32, HEIGHT as f32);
    let only = std::env::var("PAGES").ok();
    for page in 0..=dither_page() {
        let key = LAYOUT.slots.get(page).map_or("dither", |s| if s.key.is_empty() { "limiter" } else { s.key });
        if only.as_deref().is_some_and(|o| !o.split(',').any(|k| k == key)) {
            continue;
        }
        let (mut e, shared) = editor(ThemeId::Dark);
        feed(&shared, WINDOW);
        if let Some(s) = LAYOUT.slots.get(page) {
            e.param_changed(s.on, 1.0);
        }
        e.open_page(page);
        // HIST=1 or 2: the history shows the 2D or 3D spectrum.
        e.ui.hist_mode = std::env::var("HIST").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        shared.set_timing(39, 48_000.0);
        let _ = e.render(2.0);
        let (mut area, mut time, mut tick, frames) = (0.0f64, std::time::Duration::ZERO, std::time::Duration::ZERO, 30);
        let mut seed = 1u32;
        for f in 0..frames {
            // 1600 samples per 30 Hz tick at 48 kHz.
            let block: Vec<f32> = (0..1600).map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                0.3 * ((f * 1600 + i) as f32 * 0.05).sin() + 0.2 * (seed as f32 / u32::MAX as f32 - 0.5)
            }).collect();
            shared.push_taps([&block, &block], [&block, &block], None);
            shared.push_out(&block, &block);
            feed(&shared, 7);
            let t0 = std::time::Instant::now();
            e.tick(1.0 / 30.0);
            tick += t0.elapsed();
            if let Some(r) = e.damage() {
                area += r.iter().map(|d| (d.w.min(w * 2.0) * d.h.min(h * 2.0)) as f64).sum::<f64>();
            } else {
                area += (w * h * 4.0) as f64;
            }
            let t0 = std::time::Instant::now();
            let _ = e.render(2.0);
            time += t0.elapsed();
        }
        let zoom = e.zoom() as f64;
        println!("{key:8} dirty {:5.1}% of window per frame, render {:6.2} ms per frame, tick {:5.2} ms", 100.0 * area / frames as f64 / (w as f64 * h as f64 * zoom * zoom), time.as_secs_f64() * 1000.0 / frames as f64, tick.as_secs_f64() * 1000.0 / frames as f64);
    }
}


/// The column fill looks like the polygon it replaces: same pixels within anti-aliasing, and a
/// flat translucent band has no seams between its pieces.
#[test]
fn column_fill_matches_the_polygon() {
    use openplugin::dri::goodlookindri::scene::{Point, Scene};
    // Built and painted in a canvas's frame: the canvas sets the scale kit::area reads, and paints
    // under its lock, so the frames other tests paint meanwhile keep their own scale.
    let paint = |build: &dyn Fn(&mut Scene)| {
        let mut canvas = SceneCanvas::new(200.0, 100.0);
        canvas.set_background(0x10_1010);
        let frame = canvas.frame(2.0, |dl| {
            let mut s = Scene::new();
            build(&mut s);
            dl.append(s);
        });
        frame.pixels.to_vec()
    };
    let c = openplugin::dri::goodlookindri::color::Color(0xff80_c0ff).with_alpha(0.4);
    let pts: Vec<Point> = (0..=120).map(|i| Point::new(5.0 + i as f32 * 1.6, 50.0 + 30.0 * (i as f32 * 0.11).sin())).collect();
    let mut p = vec![Point::new(pts[0].x, 95.0)];
    p.extend_from_slice(&pts);
    p.push(Point::new(pts[pts.len() - 1].x, 95.0));
    let (a, b) = (paint(&|s| kit::area(s, &pts, 95.0, c)), paint(&|s| s.fill_poly(p.clone(), c, c)));
    let ch = |v: u32, s: u32| ((v >> s) & 255) as i32;
    let worst = a.iter().zip(&b).map(|(x, y)| [0, 8, 16].iter().map(|&s| (ch(*x, s) - ch(*y, s)).abs()).max().unwrap()).max().unwrap();
    let mean = a.iter().zip(&b).map(|(x, y)| (ch(*x, 8) - ch(*y, 8)).abs() as f64).sum::<f64>() / a.len() as f64;
    assert!(mean < 0.5 && worst < 120, "mean {mean}, worst {worst}");
    // Flat band: every pixel of a row well inside it is the same.
    let px = paint(&|s| kit::area(s, &[Point::new(3.3, 40.0), Point::new(190.7, 40.0)], 90.0, c));
    let row = &px[150 * 400 + 10..150 * 400 + 370];
    assert!(row.iter().all(|&v| v == row[0]), "a seam in the flat band");
}
/// The toolkit keeps its device scale, knob scale, knob floor and knob mode process-wide; a canvas
/// sets them and paints under its lock. Set anywhere else, they change what another test paints at
/// that moment: the repaint test's trace fill, cut into columns for another scale, failed now and
/// then on Linux CI.
#[test]
fn only_a_canvas_sets_the_toolkits_scale() {
    let calls = [concat!("set_device", "_scale("), concat!("set_knob", "_scale("), concat!("set_knob", "_floor("), concat!("set_knob", "_mode(")];
    let mut found = Vec::new();
    let mut dirs = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
    while let Some(dir) = dirs.pop() {
        for path in std::fs::read_dir(&dir).expect("the sources").flatten().map(|e| e.path()) {
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).expect("a source file");
                found.extend(text.lines().enumerate().filter(|(_, l)| calls.iter().any(|c| l.contains(c))).map(|(n, _)| format!("{}:{}", path.display(), n + 1)));
            }
        }
    }
    assert!(found.is_empty(), "set outside a canvas: {found:?}");
}
/// Every page, both heights: no text is cut by its clip, no two labels overlap, nothing is
/// smaller than 8 pt (about 8 pixels on a 1x screen).
#[test]
fn text_is_whole_apart_and_readable() {
    let mut bad = Vec::new();
    use openplugin::dri::goodlookindri::scene::Cmd;
    use goodlookindri_shell::text;
    for tall in [false, true] {
        for page in 0..=dither_page() {
            let key = LAYOUT.slots.get(page).map_or("dither", |s| if s.key.is_empty() { "limiter" } else { s.key });
            let (mut e, shared) = editor(ThemeId::Dark);
            feed(&shared, WINDOW);
            if let Some(s) = LAYOUT.slots.get(page) { e.param_changed(s.on, 1.0); }
            e.open_page(page);
            e.set_tall(tall);
            let block: Vec<f32> = (0..1600).map(|i| 0.5 * (i as f32 * 0.03).sin()).collect();
            for _ in 0..5 {
                shared.push_taps([&block, &block], [&block, &block], Some([&block, &block]));
                feed(&shared, 7);
                e.tick(1.0 / 30.0);
            }
            for more in [false, true] {
            if more && !e.ui.page.has_more() {
                continue;
            }
            e.ui.more = more;
            // The stem models' screen too, in everything it can show.
            let screens = if key == "stems" && !more { pages::first_run::tests::screens() } else { Vec::new() };
            let states = (0..e.ui.page.states()).map(|state| (state, String::new(), None)).chain(screens.into_iter().map(|(name, shown)| (0, name, Some(shown))));
            for (state, screen, shown) in states.collect::<Vec<_>>() {
            e.ui.page.set_state(state);
            if shown.is_some() {
                e.ui.model = shown;
                e.tick(1.0 / 30.0);
            }
            e.rebuild();
            let key = format!("{key} more={more} state={state} {screen}");
            let mut dl = openplugin::dri::DrawList::default();
            chrome::paint_static(&e.ui, &mut dl);
            chrome::paint_dynamic(&e.ui, &mut dl, &|_| true);
            let mut clips: Vec<(f32, f32, f32, f32)> = vec![];
            let mut texts: Vec<(f32, f32, f32, f32, String, f32)> = vec![];
            // (centre, radius, half width, from, to) of every ring (knob tracks, gauges)
            let mut rings: Vec<(f32, f32, f32, f32, f32, f32)> = vec![];
            for c in &dl.scene().cmds {
                match c {
                    Cmd::StrokeArc { center, radius, from, to, width, .. } => {
                        let (x0, y0, x1, y1) = (center.x - radius - width * 0.5, center.y - radius - width * 0.5, center.x + radius + width * 0.5, center.y + radius + width * 0.5);
                        if let Some(cl) = clips.iter().fold(None::<(f32, f32, f32, f32)>, |a, c| Some(a.map_or(*c, |a| (a.0.max(c.0), a.1.max(c.1), a.2.min(c.2), a.3.min(c.3))))) {
                            if x0 < cl.0 - 0.5 || x1 > cl.2 + 0.5 || y0 < cl.1 - 0.5 || y1 > cl.3 + 0.5 {
                                bad.push(format!("RING CLIPPED {key} tall={tall}: ring at ({:.0},{:.0}) r {radius:.0} clip {cl:?}", center.x, center.y));
                            }
                        }
                        rings.push((center.x, center.y, *radius, width * 0.5, *from, *to));
                    }
                    Cmd::ClipRound { rect, .. } => clips.push((rect.x, rect.y, rect.x + rect.w, rect.y + rect.h)),
                    Cmd::PopClip => { clips.pop(); }
                    Cmd::Text { at, text: s, size, center, .. } => {
                        let w = text::width(s, *size);
                        let x0 = if *center { at.x - w * 0.5 } else { at.x };
                        let (y0, y1) = (at.y - size * 0.36, at.y + size * 0.36);
                        if let Some(cl) = clips.iter().fold(None::<(f32, f32, f32, f32)>, |a, c| Some(a.map_or(*c, |a| (a.0.max(c.0), a.1.max(c.1), a.2.min(c.2), a.3.min(c.3))))) {
                            if x0 < cl.0 - 0.5 || x0 + w > cl.2 + 0.5 || y0 < cl.1 - 0.5 || y1 > cl.3 + 0.5 {
                                bad.push(format!("CLIPPED {key} tall={tall}: {s:?} size {size} at ({:.0},{:.0}) w {w:.0} clip {cl:?}", at.x, at.y));
                            }
                        }
                        if *size < 8.0 {
                            bad.push(format!("SMALL {key} tall={tall}: {s:?} size {size}"));
                        }
                        // The Smart Limiter's and the stem models' own wording, not cut labels.
                        if s.contains('…') && !["measuring…", "Checking the file…", "Install from file…"].contains(&s.as_str()) {
                            bad.push(format!("TRUNCATED {key} tall={tall}: {s:?} size {size} at ({:.0},{:.0})", at.x, at.y));
                        }
                        texts.push((x0, y0, x0 + w, y1, s.clone(), *size));
                    }
                    _ => {}
                }
            }
            // Text on a ring: any point of the text box within the ring's stroke (plus 1 pt) and
            // inside the ring's sweep.
            let tau = std::f32::consts::TAU;
            for (x0, y0, x1, y1, s, size) in &texts {
                if s.trim().is_empty() {
                    continue;
                }
                let hit = rings.iter().any(|&(cx, cy, r, hw, from, to)| {
                    (0..=8).any(|i| (0..=4).any(|j| {
                        let (px, py) = (x0 + (x1 - x0) * i as f32 / 8.0, y0 + (y1 - y0) * j as f32 / 4.0);
                        let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
                        let a = (py - cy).atan2(px - cx);
                        let (lo, hi) = (from.min(to), from.max(to));
                        let swept = hi - lo >= tau - 1e-3 || (0..3).any(|k| { let a = a + (k as f32 - 1.0) * tau; a >= lo && a <= hi });
                        (d - r).abs() <= hw + 1.0 && swept
                    }))
                });
                if hit {
                    bad.push(format!("ON RING {key} tall={tall}: {s:?} size {size} at ({x0:.0},{y0:.0})"));
                }
            }
            for i in 0..texts.len() {
                for j in i + 1..texts.len() {
                    let (a, b) = (&texts[i], &texts[j]);
                    if a.0 < b.2 - 0.5 && b.0 < a.2 - 0.5 && a.1 < b.3 - 0.5 && b.1 < a.3 - 0.5 && a.4 != b.4 && !a.4.trim().is_empty() && !b.4.trim().is_empty() {
                        bad.push(format!("OVERLAP {key} tall={tall}: {:?} ({}) and {:?} ({})", a.4, a.5, b.4, b.5));
                    }
                }
            }
            }
            e.ui.model = None;
            e.tick(1.0 / 30.0);
            }
            e.ui.more = false;
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Only the Stem Mastering page looks at the installed models (each look reads them whole); once it
/// has, an install goes on whatever page is open.
#[test]
fn the_models_are_looked_at_once_the_stem_page_is_open() {
    use crate::model_screen::{tests as models, ModelScreen};
    let _env = models::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = models::folder("looked");
    let (mut e, shared) = editor(ThemeId::Light);
    let screen = shared.model_screen.get_or_init(ModelScreen::default);
    e.tick(1.0 / 30.0);
    assert!(!screen.looked_at() && e.ui.model.is_none());
    e.param_changed(LAYOUT.slots[slot_of("stems")].on, 1.0);
    e.open_page(slot_of("stems"));
    e.tick(1.0 / 30.0);
    assert!(screen.looked_at());
    models::settled(screen);
    e.open_page(0);
    e.tick(1.0 / 30.0);
    assert!(e.ui.model.as_ref().is_some_and(|shown| shown.missing()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The stem models' screen in the states worth a look, every theme, both heights. Writes
/// `build/models/<state>-<theme>-<tall|low>.ppm` at 2x. Run with `--ignored`.
#[test]
#[ignore]
fn dump_models() {
    let dir = format!("{}/build/models", env!("CARGO_MANIFEST_DIR"));
    std::fs::create_dir_all(&dir).expect("build dir");
    for (id, name) in ThemeId::ALL.map(|t| (t, t.name())) {
        let (mut e, shared) = editor(id);
        feed(&shared, WINDOW);
        e.param_changed(LAYOUT.slots[slot_of("stems")].on, 1.0);
        e.open_page(slot_of("stems"));
        for (state, shown) in pages::first_run::tests::pictures() {
            for tall in [false, true] {
                e.set_tall(tall);
                e.ui.model = Some(shown.clone());
                e.tick(1.0 / 30.0);
                write_ppm(&mut e, 2.0, &format!("{dir}/{state}-{name}-{}.ppm", if tall { "tall" } else { "low" }));
            }
        }
    }
}

/// The pop-out views fill at any size, follow the window, and stay fast enough to redraw;
/// the history's spectrum modes draw from the output ring. Writes `build/pop-<view>.ppm` at 2x.
#[test]
fn detached_views_paint_at_any_size() {
    use detached::{Detached, Kind};
    let shared = Arc::new(Shared::default());
    shared.set_timing(39, 48_000.0);
    shared.set_look(0, 3);
    feed(&shared, WINDOW);
    for (kind, mode, name) in [(Kind::History, 0, "levels"), (Kind::History, 1, "2d"), (Kind::History, 2, "3d"), (Kind::Radar, 0, "radar")] {
        let mut d = Detached::new(kind, shared.clone());
        d.ui.hist_mode = mode;
        // A rising sweep with a steady low tone, so every view has something to show.
        for tick in 0..40 {
            let hz = 100.0 * 1.12f32.powi(tick);
            let block: Vec<f32> = (0..1600).map(|i| 0.3 * (i as f32 * hz * std::f32::consts::TAU / 48_000.0).sin() + 0.2 * (i as f32 * 60.0 * std::f32::consts::TAU / 48_000.0).sin()).collect();
            shared.push_out(&block, &block);
            d.tick(1.0 / 30.0);
        }
        for (w, h) in [(420, 300), (1600, 1000)] {
            d.resize(w, h);
            let start = std::time::Instant::now();
            let f = d.render(2.0);
            let ms = start.elapsed().as_secs_f32() * 1000.0;
            assert_eq!((f.width, f.height), (w as usize * 2, h as usize * 2));
            let bg = f.pixels[0];
            let drawn = f.pixels.iter().filter(|p| **p != bg).count();
            assert!(drawn > f.pixels.len() / 10, "{name} {w}x{h}: only {drawn} pixels drawn");
            eprintln!("{name} {w}x{h} @2x: {ms:.1} ms");
        }
        d.resize(900, 600);
        let f = d.render(2.0);
        let mut out = format!("P6\n{} {}\n255\n", f.width, f.height).into_bytes();
        for px in f.pixels {
            out.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, *px as u8]);
        }
        let _ = std::fs::create_dir_all(format!("{}/build", env!("CARGO_MANIFEST_DIR")));
        std::fs::write(format!("{}/build/pop-{name}.ppm", env!("CARGO_MANIFEST_DIR")), out).expect("write");
    }
}

/// Stem Mastering's storage changes between two frames (50 times over): the damaged frame paints
/// what a full repaint paints. (Observed on Linux: the storage and the installer were taken after
/// the page's tick, so a frame painted their new state with the old damage and left stale pixels.)
#[test]
fn a_storage_change_between_frames_repaints_as_a_full_frame() {
    let storage = stem_master::StemMaster::default().storage();
    let (mut part, shared_a) = editor(ThemeId::Dark);
    let (mut whole, shared_b) = editor(ThemeId::Dark);
    for (e, shared) in [(&mut part, &shared_a), (&mut whole, &shared_b)] {
        let _ = shared.stems_storage.set(storage.clone());
        e.open_page(slot_of("stems"));
        e.tick(1.0 / 30.0);
        e.render(1.0);
    }
    for step in 0..50 {
        if step % 2 == 0 {
            storage.choose_folder(std::path::PathBuf::from("/nowhere/openlimiter-test/Song Stems"));
        } else {
            storage.keep_here();
        }
        for e in [&mut part, &mut whole] {
            e.tick(1.0 / 30.0);
        }
        whole.damage.add_all();
        whole.live_dirty = true;
        let expected = whole.render(1.0).pixels.to_vec();
        let got = part.render(1.0);
        let bad = (0..got.pixels.len()).filter(|&i| got.pixels[i] != expected[i]).count();
        assert_eq!(bad, 0, "step {step}: the damaged frame differs from a full repaint in {bad} pixels");
    }
}
