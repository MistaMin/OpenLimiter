//! A module's page in a window of its own. It is the plug-in editor's own code showing that page
//! only (an `OpenLimiterEditor` cut to the page), so its controls, pictures, read-outs and keys
//! behave as they do in the plug-in window. It has a watch channel of its own in the shared
//! state, so it shows its module while the plug-in window shows another. A change made here goes
//! to the host through the instance's open plug-in editor, exactly as a change made there does;
//! while no plug-in editor is open, the page shows its module but takes no changes. When the last
//! plug-in editor closes, it hands on what the page had queued and ends any gesture the page left
//! open; the page ends its own drag and shows the values the host has. A change the page hands
//! on is the shared state's value at once, as one made in the plug-in window is; one that goes
//! nowhere never is, and the page comes back to the shared state's value. A page window that goes
//! during a gesture ends it; one whose module leaves the chain is closed by the plug-in window;
//! one opened while eight others hold every watch channel says it has no meters until one frees.

use super::*;
use openplugin::core::Gesture;

/// Where an editor's change from a page window goes: the shared state's queue, which the plug-in
/// editor empties into the host on its next tick.
/// It notes the gestures begun here, to end them when the window goes.
fn page_host(shared: Arc<Shared>, begun: Begun) -> EditorHost {
    EditorHost::new(move |g| {
        match g {
            Gesture::Begin(i) => begun.borrow_mut().push(i),
            Gesture::End(i) => begun.borrow_mut().retain(|&b| b != i),
            _ => {}
        }
        shared.push_page_gesture(g);
    })
}

type Begun = std::rc::Rc<std::cell::RefCell<Vec<u32>>>;

pub struct PageWindow {
    pub(super) ed: OpenLimiterEditor,
    shared: Arc<Shared>,
    /// The watch channel this window holds, given back when it closes.
    watch: Option<usize>,
    /// Whether a plug-in editor was open at the last tick, and how often the last one had closed.
    live: bool,
    closes: u32,
    /// Gestures begun here and not yet ended.
    begun: Begun,
    out: Vec<u32>,
    glyphs: GlyphCache,
    whole: bool,
}

impl PageWindow {
    /// The page of `selected` (a slot index, or `dither_page()`).
    pub fn new(selected: usize, shared: Arc<Shared>) -> Self {
        let (theme_i, target) = shared.look().unwrap_or((0, load_target()));
        let begun = Begun::default();
        let ed = OpenLimiterEditor::with_theme(page_host(shared.clone(), begun.clone()), ThemeId::from_index(theme_i));
        Self::with(ed, selected, shared, target, begun)
    }

    /// The page of `selected` as the instance's only editor: no plug-in window has to be open.
    pub fn alone(selected: usize, shared: Arc<Shared>, host: EditorHost) -> Self {
        let mut ed = OpenLimiterEditor::new(host);
        ed.ui.alone = true;
        Self::with(ed, selected, shared, load_target(), Begun::default())
    }

    fn with(mut ed: OpenLimiterEditor, selected: usize, shared: Arc<Shared>, target: usize, begun: Begun) -> Self {
        ed.ui.target = target;
        ed.ui.in_window = true;
        // No free channel (all page windows taken): the page shows no read-out, only its controls.
        let watch = shared.take_watch();
        ed.watcher = watch.unwrap_or(usize::MAX);
        let state: EditorState = shared.clone();
        ed.bind(Some(state));
        ed.open_page(selected);
        let (live, closes) = shared.editors();
        Self { ed, shared, watch, live, closes, begun, out: Vec::new(), glyphs: GlyphCache::default(), whole: true }
    }

    pub fn title(selected: usize) -> String {
        let name = if selected >= dither_page() { "Requantise".to_string() } else { module_names(LAYOUT.slots[selected].key).0.to_string() };
        format!("OpenLimiter {name}")
    }

    fn zoom(&self) -> f32 {
        self.ed.zoom()
    }

    /// The page, in the editor's design points.
    fn zone(&self) -> R {
        self.ed.ui.zones().page
    }

    /// Where the window's top left is in the editor's points.
    fn origin(&self) -> (f32, f32) {
        let (z, k) = (self.zone(), self.zoom());
        (z.0 * k, z.1 * k)
    }

    fn to_editor(&self, x: f32, y: f32) -> (f32, f32) {
        let o = self.origin();
        (x + o.0, y + o.1)
    }

    fn moved(&self, r: DamageRect) -> DamageRect {
        let o = self.origin();
        DamageRect::new(r.x - o.0, r.y - o.1, r.w, r.h)
    }

    /// The window's own rect, in its points.
    fn bounds(&self) -> DamageRect {
        let (w, h) = self.size();
        DamageRect::new(0.0, 0.0, w as f32, h as f32)
    }

    /// The editor's accessibility nodes that sit on the page, by their index in the editor.
    fn ax_nodes(&self) -> Vec<usize> {
        let b = self.bounds();
        self.ed.accessibility_nodes().iter().enumerate().filter(|(_, n)| b.touches(&self.moved(n.rect))).map(|(i, _)| i).collect()
    }

    fn ax(&self, node: usize) -> Option<usize> {
        self.ax_nodes().get(node).copied()
    }

    /// The line over the page: why it takes no changes, or why it shows no meters.
    fn note(&self) -> Option<&'static str> {
        if !self.live {
            Some(NO_EDITOR)
        } else if self.watch.is_none() {
            Some(NO_METERS)
        } else {
            None
        }
    }

    /// Changes go nowhere without a plug-in editor: the page takes none then.
    fn takes_input(&self) -> bool {
        self.live
    }

    /// The plug-in editor is gone: a drag still under way here ends (off every control, and what
    /// it sends goes nowhere), and the page shows what the shared state has, which is the host's.
    fn cut_off(&mut self) {
        self.ed.mouse_up(-1.0, -1.0);
        self.follow_shared();
    }

    /// The page shows every value the shared state has: the host's, the plug-in window's and the
    /// changes this page handed on. A change of its own that went nowhere is undone so.
    fn follow_shared(&mut self) {
        for i in 0..INFO.params.len() {
            if let Some(v) = self.shared.value(i).filter(|v| v.to_bits() != self.ed.ui.values[i].to_bits()) {
                self.ed.param_changed(i, v);
            }
        }
    }
}

impl Drop for PageWindow {
    fn drop(&mut self) {
        // A drag or a key held as the window goes: its End, through an open plug-in editor. With
        // none open, the last one to close has ended it already, and this goes nowhere.
        for i in self.begun.take() {
            self.shared.push_page_gesture(Gesture::End(i));
        }
        if let Some(ch) = self.watch {
            self.shared.give_back_watch(ch);
        }
    }
}

const NO_EDITOR: &str = "OPEN THE PLUG-IN WINDOW TO CHANGE SETTINGS HERE";
const NO_METERS: &str = "NO METERS HERE WHILE EIGHT OTHER PAGE WINDOWS ARE OPEN";

impl Editor for PageWindow {
    fn size(&self) -> (u32, u32) {
        let (z, k) = (self.zone(), self.zoom());
        ((z.2 * k).round() as u32, (z.3 * k).round() as u32)
    }

    fn size_range(&self) -> SizeRange {
        let z = self.zone();
        let at = |k: f32| ((z.2 * k).round() as u32, (z.3 * k).round() as u32);
        SizeRange::between(at(0.75), at(2.0)).with_aspect(z.2 as u32, z.3 as u32)
    }

    fn resize(&mut self, width: u32, _height: u32) {
        let k = (width as f32 / self.zone().2).clamp(0.75, 2.0);
        self.ed.resize((WIDTH as f32 * k).round() as u32, (HEIGHT as f32 * k).round() as u32);
        self.whole = true;
    }

    fn param_changed(&mut self, index: usize, plain: f32) {
        self.ed.param_changed(index, plain);
    }

    // The stem page's folder chooser, as in the plug-in window.
    fn take_folder_dialog(&mut self) -> Option<openplugin::core::editor::FolderDialog> {
        self.ed.take_folder_dialog()
    }

    fn folder_dialog_done(&mut self, tag: u32, folder: Option<std::path::PathBuf>) {
        self.ed.folder_dialog_done(tag, folder);
    }

    // Its file chooser too (Install from file).
    fn take_file_dialog(&mut self) -> Option<openplugin::core::editor::FileDialog> {
        self.ed.take_file_dialog()
    }

    fn file_dialog_done(&mut self, tag: u32, paths: Option<Vec<std::path::PathBuf>>) {
        self.ed.file_dialog_done(tag, paths);
    }

    fn tick(&mut self, dt: f32) {
        // The plug-in window's theme and target.
        if let Some((theme_i, target)) = self.shared.look() {
            let id = ThemeId::from_index(theme_i);
            if id != self.ed.ui.theme {
                self.ed.set_theme(id, false);
            }
            if target != self.ed.ui.target {
                self.ed.ui.target = target;
                self.whole = true;
            }
        }
        // Automation, presets and the plug-in window's changes, as the shared state has them.
        self.follow_shared();
        // Every close counts, also one followed by a reopen since the last tick.
        let (live, closes) = self.shared.editors();
        if closes != self.closes {
            self.closes = closes;
            self.cut_off();
        }
        if live != self.live {
            self.live = live;
            self.whole = true;
        }
        // A channel freed by another page window: this one's meters and read-out start.
        if self.watch.is_none() {
            if let Some(ch) = self.shared.take_watch() {
                self.watch = Some(ch);
                self.ed.watcher = ch;
                // Once no control is held: a rebuild now would drop a drag under way.
                self.ed.needs_rebuild = true;
                self.whole = true;
            }
        }
        self.ed.tick(dt);
    }

    fn damage(&mut self) -> Option<Vec<DamageRect>> {
        let rects = self.ed.damage()?;
        if std::mem::take(&mut self.whole) {
            return None;
        }
        let b = self.bounds();
        Some(rects.into_iter().map(|r| self.moved(r)).filter(|r| r.touches(&b)).collect())
    }

    fn render(&mut self, scale: f32) -> Frame<'_> {
        let z = self.zone();
        let frame = self.ed.render(scale);
        let (fw, fh) = (frame.width, frame.height);
        // Device pixels per design point.
        let s = fw as f32 / WIDTH as f32;
        let (x0, y0) = (((z.0 * s).round() as usize).min(fw), ((z.1 * s).round() as usize).min(fh));
        let (w, h) = (((z.2 * s).round() as usize).min(fw - x0).max(1), ((z.3 * s).round() as usize).min(fh - y0).max(1));
        self.out.resize(w * h, 0);
        for row in 0..h.min(fh - y0) {
            let from = (y0 + row) * fw + x0;
            self.out[row * w..row * w + w.min(fw - x0)].copy_from_slice(&frame.pixels[from..from + w.min(fw - x0)]);
        }
        if let Some(note) = self.note() {
            let t = theme(self.ed.ui.theme);
            let mut f = Target { px: &mut self.out, w, h };
            let bar = (22.0 * s) as usize;
            f.fill(0, 0, w, bar.min(h), raster::rgb(t.inset));
            f.text(&mut self.glyphs, w as f32 * 0.5, bar as f32 * 0.5, note, 10.0 * s, t.warm, raster::Align::Centre);
        }
        Frame::new(&self.out, w, h)
    }

    fn modifiers_changed(&mut self, modifiers: Modifiers) {
        self.ed.modifiers_changed(modifiers);
    }

    fn wants_keys(&self) -> bool {
        self.ed.wants_keys()
    }

    fn key_down(&mut self, key: Key, modifiers: Modifiers) -> bool {
        self.takes_input() && self.ed.key_down(key, modifiers)
    }

    fn key_up(&mut self, key: Key, modifiers: Modifiers) -> bool {
        self.takes_input() && self.ed.key_up(key, modifiers)
    }

    fn focus_changed(&mut self, focused: bool) {
        self.ed.focus_changed(focused);
    }

    fn mouse_down(&mut self, x: f32, y: f32, clicks: u32) {
        if self.takes_input() {
            let (x, y) = self.to_editor(x, y);
            self.ed.mouse_down(x, y, clicks);
        }
    }

    fn mouse_move(&mut self, x: f32, y: f32) {
        // The pointer leaving (-1, -1) maps to a point outside the page too.
        let (x, y) = self.to_editor(x, y);
        self.ed.mouse_move(x, y);
    }

    fn mouse_up(&mut self, x: f32, y: f32) {
        let (x, y) = self.to_editor(x, y);
        self.ed.mouse_up(x, y);
    }

    fn wheel(&mut self, x: f32, y: f32, dy: f32) {
        if self.takes_input() {
            let (x, y) = self.to_editor(x, y);
            self.ed.wheel(x, y, dy);
        }
    }

    fn right_mouse_down(&mut self, x: f32, y: f32) -> bool {
        let (x, y) = self.to_editor(x, y);
        self.takes_input() && self.ed.right_mouse_down(x, y)
    }

    fn take_param_menu(&mut self) -> Option<ParamMenu> {
        let o = self.origin();
        self.ed.take_param_menu().map(|mut m| {
            m.x -= o.0;
            m.y -= o.1;
            m
        })
    }

    fn param_menu_action(&mut self, param: u32, action: ParamMenuAction) -> Option<String> {
        // A menu still open when the plug-in window closed: it may copy, not change.
        if !self.takes_input() && !matches!(action, ParamMenuAction::Copy) {
            return None;
        }
        self.ed.param_menu_action(param, action)
    }

    fn take_text_edit(&mut self) -> Option<TextEdit> {
        let mut t = self.ed.take_text_edit()?;
        t.rect = self.moved(t.rect);
        Some(t)
    }

    fn text_edit_commit(&mut self, text: &str) -> bool {
        self.takes_input() && self.ed.text_edit_commit(text)
    }

    fn text_edit_cancel(&mut self) {
        self.ed.text_edit_cancel();
    }

    fn tooltips(&self) -> Vec<Tooltip> {
        let b = self.bounds();
        self.ed
            .tooltips()
            .into_iter()
            .map(|mut t| {
                t.rect = self.moved(t.rect);
                t
            })
            .filter(|t| t.rect.touches(&b))
            .collect()
    }

    fn accessibility_nodes(&self) -> Vec<AccessNode> {
        let all = self.ed.accessibility_nodes();
        self.ax_nodes()
            .into_iter()
            .map(|i| {
                let mut n = all[i].clone();
                n.rect = self.moved(n.rect);
                n
            })
            .collect()
    }

    fn accessibility_action(&mut self, node: usize, action: AccessAction) -> bool {
        self.takes_input() && self.ax(node).is_some_and(|i| self.ed.accessibility_action(i, action))
    }

    fn accessibility_range(&self, node: usize) -> Option<AccessRange> {
        self.ax(node).and_then(|i| self.ed.accessibility_range(i))
    }

    fn accessibility_set_value(&mut self, node: usize, value: f64) -> bool {
        self.takes_input() && self.ax(node).is_some_and(|i| self.ed.accessibility_set_value(i, value))
    }

    fn accessibility_focus(&mut self, node: usize) -> bool {
        self.ax(node).is_some_and(|i| self.ed.accessibility_focus(i))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::super::tests::editor;
    use super::*;

    #[test]
    fn a_page_window_draws_its_page_as_the_plugin_window_does() {
        for selected in 0..=dither_page() {
            let (mut main, shared) = editor(ThemeId::from_index(0));
            // A module's page shows while the module is in the rack: the plug-in window leaves one that is not.
            if selected < LAYOUT.slots.len() {
                main.set_shown(selected, true);
            }
            main.open_page(selected);
            main.tick(0.016);
            let mut win = PageWindow::new(selected, shared.clone());
            let z = main.ui.zones().page;
            assert_eq!(win.size(), (z.2 as u32, z.3 as u32), "page {selected}: the window is the page");
            let pop = page_pop(&main.ui.zones());
            let full = main.render(1.0);
            let (fw, big) = (full.width, full.pixels.to_vec());
            win.tick(0.016);
            let frame = win.render(1.0);
            let (w, h) = (frame.width, frame.height);
            assert_eq!((w, h), (z.2 as usize, z.3 as usize));
            let mut differ = 0;
            for y in 0..h {
                for x in 0..w {
                    let (ex, ey) = (x as f32 + z.0, y as f32 + z.1);
                    // The pop-out button is the plug-in window's own (its window has it pressed).
                    if inside((pop.0 - 2.0, pop.1 - 2.0, pop.2 + 4.0, pop.3 + 4.0), ex, ey) {
                        continue;
                    }
                    if frame.pixels[y * w + x] != big[(y + z.1 as usize) * fw + x + z.0 as usize] {
                        differ += 1;
                    }
                }
            }
            assert_eq!(differ, 0, "page {selected}: {differ} pixels differ from the plug-in window's page");
        }
    }

    #[test]
    fn changes_in_a_page_window_reach_the_host_through_the_plugin_window() {
        let shared = Arc::new(Shared::default());
        let mut win = PageWindow::new(0, shared.clone());
        let (base, _) = win.ed.ui.module_range();
        let p = &INFO.params[base];
        let v = p.clamp(if (p.default - p.max).abs() > 1e-3 { p.max } else { p.min });
        // No plug-in window: the page takes no changes, and what it sends goes nowhere, not into
        // the shared state either; the page comes back to the host's value.
        assert!(!win.takes_input());
        win.ed.host.set(base, v);
        win.ed.set_value(base, v);
        assert!(shared.take_page_gestures().is_empty());
        assert_eq!(shared.value(base), Some(p.default), "a change the host never gets");
        win.tick(0.016);
        assert_eq!(win.ed.ui.values[base], p.default);
        // A plug-in window opens.
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        let mut main = OpenLimiterEditor::with_theme(EditorHost::new(move |g| log.borrow_mut().push(g)), ThemeId::from_index(0));
        let state: EditorState = shared.clone();
        main.bind(Some(state));
        win.tick(0.016);
        assert!(win.takes_input());
        win.ed.set_value(base, v);
        assert_eq!(win.ed.ui.values[base], v);
        assert_eq!(shared.value(base), Some(v), "the shared state's value at once, as a change in the plug-in window is");
        main.tick(0.016);
        win.tick(0.016);
        assert_eq!(*seen.borrow(), [Gesture::Begin(base as u32), Gesture::Perform(base as u32, v), Gesture::End(base as u32)]);
        assert_eq!(shared.value(base), Some(v));
        assert_eq!(main.ui.values[base], v, "the plug-in window shows it too");
        // Automation or a preset: the engine's new value reaches the page window.
        shared.set_value(base, p.default);
        win.tick(0.016);
        assert_eq!(win.ed.ui.values[base], p.default);
        // The plug-in window closes: the page takes no more changes.
        drop(main);
        win.tick(0.016);
        assert!(!win.takes_input());
        assert!(!shared.has_editor());
    }

    #[test]
    fn the_plugin_window_closes_during_a_drag_in_a_page_window() {
        use openplugin::dri::ControlKind;
        let shared = Arc::new(Shared::default());
        let mut win = PageWindow::new(0, shared.clone());
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        let mut main = OpenLimiterEditor::with_theme(EditorHost::new(move |g| log.borrow_mut().push(g)), ThemeId::from_index(0));
        let state: EditorState = shared.clone();
        main.bind(Some(state));
        win.tick(0.016);
        assert!(win.takes_input());
        // A knob on the page, grabbed in the window's own points.
        let (z, knob) = (win.zone(), win.ed.ui.controls.iter().find(|c| c.kind == ControlKind::Knob).expect("a knob on the page").clone());
        let (bx, by, bw, bh) = knob.area.bounds();
        let (x, y) = (bx + bw * 0.5 - z.0, by + bh * 0.5 - z.1);
        let k = knob.param as u32;
        win.mouse_down(x, y, 1);
        win.mouse_move(x, y - 20.0);
        main.tick(0.016);
        assert!(matches!(seen.borrow()[..], [Gesture::Begin(b), Gesture::Perform(p, _)] if b == k && p == k), "{:?}", seen.borrow());
        // More of the drag is queued when the plug-in window closes: it still reaches the host,
        // and the host gets the End it is owed.
        win.mouse_move(x, y - 40.0);
        let queued = win.ed.ui.values[knob.param];
        drop(main);
        assert_eq!(seen.borrow().last(), Some(&Gesture::End(k)), "{:?}", seen.borrow());
        assert_eq!(seen.borrow().iter().filter(|g| matches!(g, Gesture::Begin(_))).count(), 1);
        assert_eq!(seen.borrow().iter().filter(|g| matches!(g, Gesture::End(_))).count(), 1);
        assert_eq!(seen.borrow()[seen.borrow().len() - 2], Gesture::Perform(k, queued));
        assert_eq!(shared.value(knob.param), Some(queued), "the host's value");
        // The rest of the drag, before the page window notices, goes nowhere, and is not the
        // shared state's value.
        win.mouse_move(x, y - 60.0);
        assert!(shared.take_page_gestures().is_empty());
        assert_ne!(win.ed.ui.values[knob.param], queued, "the page moved on");
        assert_eq!(shared.value(knob.param), Some(queued));
        // The page window notices: its drag ends, it shows what the host has and takes no more.
        win.tick(0.016);
        assert!(!win.takes_input());
        assert_eq!(win.ed.ui.values[knob.param], queued);
        win.mouse_move(x, y - 80.0);
        win.mouse_up(x, y - 80.0);
        win.tick(0.016);
        assert_eq!(win.ed.ui.values[knob.param], queued, "the drag is over");
        assert!(shared.take_page_gestures().is_empty());
        // A new plug-in window opens before the page window noticed the last one closing: what is
        // left of a gesture begun under the old one never reaches the new host.
        let mut main = OpenLimiterEditor::with_theme(EditorHost::detached(), ThemeId::from_index(0));
        let state: EditorState = shared.clone();
        main.bind(Some(state));
        win.tick(0.016);
        assert!(win.takes_input());
        win.ed.host.begin(knob.param);
        drop(main);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        let mut main = OpenLimiterEditor::with_theme(EditorHost::new(move |g| log.borrow_mut().push(g)), ThemeId::from_index(0));
        let state: EditorState = shared.clone();
        main.bind(Some(state));
        assert_ne!(queued, knob.info.max);
        win.ed.host.perform(knob.param, knob.info.max);
        win.ed.host.end(knob.param);
        main.tick(0.016);
        assert!(seen.borrow().is_empty(), "{:?}", seen.borrow());
        assert_eq!(shared.value(knob.param), Some(queued), "a value the new host never gets");
        // Two plug-in windows: the one that stays open hands on what the other left queued.
        let mut other = OpenLimiterEditor::with_theme(EditorHost::detached(), ThemeId::from_index(0));
        let state: EditorState = shared.clone();
        other.bind(Some(state));
        win.ed.host.begin(knob.param);
        drop(other);
        assert!(shared.has_editor());
        win.ed.host.end(knob.param);
        main.tick(0.016);
        assert_eq!(*seen.borrow(), [Gesture::Begin(k), Gesture::End(k)]);
    }

    type Log = Rc<RefCell<Vec<Gesture>>>;

    /// A plug-in editor whose host logs what it gets.
    fn logged(shared: &Arc<Shared>) -> (OpenLimiterEditor, Log) {
        let seen: Log = Rc::default();
        let log = seen.clone();
        let mut main = OpenLimiterEditor::with_theme(EditorHost::new(move |g| log.borrow_mut().push(g)), ThemeId::from_index(0));
        let state: EditorState = shared.clone();
        main.bind(Some(state));
        (main, seen)
    }

    /// The page's first knob: its centre in the window's points, and its parameter.
    fn knob(win: &PageWindow) -> (f32, f32, usize) {
        let z = win.zone();
        let k = win.ed.ui.controls.iter().find(|c| c.kind == openplugin::dri::ControlKind::Knob).expect("a knob on the page");
        let (bx, by, bw, bh) = k.area.bounds();
        (bx + bw * 0.5 - z.0, by + bh * 0.5 - z.1, k.param)
    }

    fn count(log: &Log, f: impl Fn(&Gesture) -> bool) -> usize {
        log.borrow().iter().filter(|g| f(g)).count()
    }

    fn balanced(log: &Log, p: usize) {
        let p = p as u32;
        assert_eq!(count(log, |g| *g == Gesture::Begin(p)), 1, "{:?}", log.borrow());
        assert_eq!(count(log, |g| *g == Gesture::End(p)), 1, "{:?}", log.borrow());
        assert_eq!(log.borrow().last(), Some(&Gesture::End(p)));
    }

    /// A module by itself: its page is the whole editor, and its changes reach the host with no
    /// plug-in window open.
    #[test]
    fn a_module_alone_shows_its_page_and_its_changes_reach_the_host() {
        let state = || -> EditorState { Arc::new(Shared::default()) };
        assert!(make_module_editor(dither_page() + 1, state(), EditorHost::detached()).is_none());
        assert!(make_module_editor(0, Arc::new(0u8), EditorHost::detached()).is_none());
        assert!(module_about(dither_page() + 1).is_none());
        for slot in 0..=dither_page() {
            let (group, name, about) = module_about(slot).unwrap();
            assert!(!group.is_empty() && !name.is_empty() && !about.is_empty(), "{slot}");
            let shared = Arc::new(Shared::default());
            let seen: Log = Rc::default();
            let log = seen.clone();
            let mut win = PageWindow::alone(slot, shared.clone(), EditorHost::new(move |g| log.borrow_mut().push(g)));
            let frame = win.render(1.0);
            assert!(frame.width >= 300 && frame.height >= 200, "{name}: {}x{}", frame.width, frame.height);
            assert!(!win.ed.page_menu_items().iter().any(|i| i.contains("Remove")), "{name}");
            // The header has the auto gain switch (not on the dither, whose steps it would undo),
            // clear of the name and of what the page puts beside it.
            let bar = win.ed.ui.zones().page;
            let auto = win.ed.ui.cells.iter().find(|c| c.param == LAYOUT.autogain).unwrap().rect;
            assert_eq!(auto.1 >= bar.1, slot < dither_page(), "{name}");
            if slot < dither_page() {
                let end = super::super::name_left(&win.ed.ui) + super::super::chrome::name_width(&win.ed.ui);
                for (l, r) in super::super::chrome::header_taken(&win.ed.ui) {
                    assert!(l >= end || r <= auto.0, "{name}: {l}..{r} meets the header up to {end}");
                }
            }
            // The menu has the colours of the unit windows.
            for (i, id) in ThemeId::ALL.into_iter().enumerate() {
                win.ed.ui.pop = Some(Pop { list: Popover::list(win.ed.page_menu_items(), (0.0, 0.0, 9.0, 9.0), usize::MAX, 9.0, bar), what: PopFor::PageMenu });
                win.ed.choose(1 + i);
                assert!(win.ed.ui.theme == id, "{name}: colours {}", id.name());
            }
            let (base, v) = other_value(&win);
            win.ed.set_value(base, v);
            win.tick(0.016);
            let sent = Gesture::Perform(base as u32, v);
            assert!(seen.borrow().contains(&sent), "{name}: {:?}", seen.borrow());
        }
    }

    #[test]
    fn a_page_window_closed_during_a_drag_ends_its_gesture() {
        // The plug-in window is open: the End goes through it.
        let shared = Arc::new(Shared::default());
        let (mut main, seen) = logged(&shared);
        let mut win = PageWindow::new(0, shared.clone());
        let (x, y, p) = knob(&win);
        win.mouse_down(x, y, 1);
        win.mouse_move(x, y - 20.0);
        main.tick(0.016);
        drop(win);
        main.tick(0.016);
        balanced(&seen, p);
        drop(main);
        // The page window goes, then the plug-in window before it handed anything on.
        let (main, seen) = logged(&shared);
        let mut win = PageWindow::new(0, shared.clone());
        win.mouse_down(x, y, 1);
        win.mouse_move(x, y - 20.0);
        drop(win);
        drop(main);
        balanced(&seen, p);
        // The plug-in window goes first, then the page window: still one End.
        let (mut main, seen) = logged(&shared);
        let mut win = PageWindow::new(0, shared.clone());
        win.mouse_down(x, y, 1);
        win.mouse_move(x, y - 20.0);
        main.tick(0.016);
        drop(main);
        drop(win);
        balanced(&seen, p);
        // A key held at the close: the same.
        let (mut main, seen) = logged(&shared);
        let win = PageWindow::new(0, shared.clone());
        win.ed.host.begin(p);
        drop(win);
        main.tick(0.016);
        assert_eq!(*seen.borrow(), [Gesture::Begin(p as u32), Gesture::End(p as u32)]);
    }

    /// The page's first parameter, and a value of it other than the default.
    fn other_value(win: &PageWindow) -> (usize, f32) {
        let (base, _) = win.ed.ui.module_range();
        let p = &INFO.params[base];
        (base, p.clamp(if (p.default - p.max).abs() > 1e-3 { p.max } else { p.min }))
    }

    #[test]
    fn a_host_that_puts_its_own_value_back_is_shown_in_the_page_window() {
        // Automation being read: the host takes the change and goes on with its own value, which
        // reaches the plugin (and so the shared state) before the page window's next tick.
        let shared = Arc::new(Shared::default());
        let (mut main, seen) = logged(&shared);
        let mut win = PageWindow::new(0, shared.clone());
        win.tick(0.016);
        let (base, v) = other_value(&win);
        let own = INFO.params[base].default;
        win.ed.set_value(base, v);
        assert_eq!(shared.value(base), Some(v));
        shared.set_value(base, own);
        main.tick(0.016);
        assert_eq!(*seen.borrow(), [Gesture::Begin(base as u32), Gesture::Perform(base as u32, v), Gesture::End(base as u32)]);
        shared.set_value(base, own);
        main.param_changed(base, own);
        win.tick(0.016);
        assert_eq!(shared.value(base), Some(own));
        assert_eq!(win.ed.ui.values[base], own, "the page shows the host's value");
        assert_eq!(main.ui.values[base], own);
    }

    #[test]
    fn a_host_that_refuses_a_page_value_inside_the_call_keeps_its_own() {
        // The host takes the value, then sets its own at once, from inside the call.
        let shared = Arc::new(Shared::default());
        let held = shared.clone();
        let mut main = OpenLimiterEditor::with_theme(
            EditorHost::new(move |g| {
                if let Gesture::Perform(i, _) = g {
                    held.set_value(i as usize, INFO.params[i as usize].default);
                }
            }),
            ThemeId::from_index(0),
        );
        let state: EditorState = shared.clone();
        main.bind(Some(state));
        let mut win = PageWindow::new(0, shared.clone());
        win.tick(0.016);
        let (base, v) = other_value(&win);
        let own = INFO.params[base].default;
        win.ed.set_value(base, v);
        main.tick(0.016);
        win.tick(0.016);
        assert_eq!(shared.value(base), Some(own), "the host's value");
        assert_eq!((win.ed.ui.values[base], main.ui.values[base]), (own, own), "both windows show it");
    }

    #[test]
    fn the_stem_pages_folder_chooser_works_in_its_own_window() {
        let shared = Arc::new(Shared::default());
        // Prepared, as in a host: its worker carries out the page's choice.
        let mut module = stem_master::StemMaster::default();
        olm_api::Module::prepare(&mut module, 48_000.0, 512);
        let storage = module.storage();
        assert!(shared.stems_storage.set(module.storage()).is_ok());
        let (_main, _) = logged(&shared);
        let stems = LAYOUT.slots.iter().position(|s| s.key == "stems").expect("the stem module");
        let mut win = PageWindow::new(stems, shared.clone());
        win.tick(0.016);
        // "Choose folder" on the page asks for the chooser, which the window hands on.
        win.ed.want_folder = true;
        let ask = win.take_folder_dialog().expect("the chooser is asked for");
        let folder = std::env::temp_dir().join(format!("page-window-stems-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        win.folder_dialog_done(ask.tag, Some(folder.clone()));
        let begun = std::time::Instant::now();
        while storage.view().answer != stem_master::Answer::Folder && begun.elapsed() < std::time::Duration::from_secs(10) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let view = storage.view();
        drop(module);
        let _ = std::fs::remove_dir(&folder);
        assert_eq!((view.answer, view.folder), (stem_master::Answer::Folder, Some(folder)), "the chosen folder reaches the storage");
    }

    #[test]
    fn the_stem_pages_file_chooser_works_in_its_own_window() {
        use crate::model_screen::tests::{folder, settled, until, ENV};
        use crate::model_screen::ModelScreen;
        let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder("page-window");
        let shared = Arc::new(Shared::default());
        let screen = shared.model_screen.get_or_init(ModelScreen::default);
        settled(screen);
        screen.accept_terms();
        until(screen, "the tick is written", |shown| shown.facts.accepted);
        let (_main, _) = logged(&shared);
        let stems = LAYOUT.slots.iter().position(|s| s.key == "stems").expect("the stem module");
        let mut win = PageWindow::new(stems, shared.clone());
        win.tick(0.016);
        // "Install from file" on the page asks for the chooser, which the window hands on.
        win.ed.want_file = true;
        let ask = win.take_file_dialog().expect("the chooser is asked for");
        // A small file that is not the model: refused, which shows it reached the installer.
        let picked = dir.join("picked.onnx");
        std::fs::write(&picked, b"not the model").expect("a file");
        win.file_dialog_done(ask.tag, Some(vec![picked]));
        let shown = until(screen, "the picked file is checked", |shown| matches!(shown.state, model_install::State::Failed(_)));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!((shown.state, shown.facts.started), (model_install::State::Failed(model_install::Failure::NotTheModel), Some(crate::ui::pages::first_run::Start::File)));
    }

    #[test]
    fn a_change_queued_when_the_plugin_window_closes_reaches_the_host() {
        let shared = Arc::new(Shared::default());
        let (main, seen) = logged(&shared);
        let mut win = PageWindow::new(0, shared.clone());
        win.tick(0.016);
        let (base, v) = other_value(&win);
        win.ed.set_value(base, v);
        drop(main);
        assert_eq!(*seen.borrow(), [Gesture::Begin(base as u32), Gesture::Perform(base as u32, v), Gesture::End(base as u32)]);
        win.tick(0.016);
        assert!(!win.takes_input());
        assert_eq!((shared.value(base), win.ed.ui.values[base]), (Some(v), v), "the host has it, and the page shows it");
    }

    #[test]
    fn a_value_dropped_from_a_full_queue_is_not_the_shared_states() {
        let shared = Arc::new(Shared::default());
        let (_main, _) = logged(&shared);
        let win = PageWindow::new(0, shared.clone());
        let (base, v) = other_value(&win);
        let own = INFO.params[base].default;
        let i = base as u32;
        // The Begin and 4095 values fill the queue: the next value is dropped.
        shared.push_page_gesture(Gesture::Begin(i));
        for _ in 0..4095 {
            shared.push_page_gesture(Gesture::Perform(i, own));
        }
        shared.push_page_gesture(Gesture::Perform(i, v));
        assert_eq!(shared.value(base), Some(own), "the host never gets it");
        shared.push_page_gesture(Gesture::End(i));
        let queue = shared.take_page_gestures();
        assert_eq!((queue.len(), queue.last()), (4097, Some(&Gesture::End(i))), "Begin and End stay paired");
    }

    #[test]
    fn removing_its_module_leaves_a_page_window_on_its_page() {
        for s in 0..LAYOUT.slots.len() {
            let shared = Arc::new(Shared::default());
            let (_main, _) = logged(&shared);
            let mut win = PageWindow::new(s, shared.clone());
            let before = (win.ed.ui.selected, win.size(), win.watch.and_then(|c| shared.watched_on(c)));
            win.ed.remove_module(s);
            assert_eq!((win.ed.ui.selected, win.size(), win.watch.and_then(|c| shared.watched_on(c))), before, "slot {s}");
            assert!(!win.ed.ui.shown(s), "slot {s}: out of the chain, so the plug-in window closes it");
        }
    }

    #[test]
    fn the_plugin_editor_hands_on_its_last_gestures_before_any_of_its_parts_goes() {
        let shared = Arc::new(Shared::default());
        // The host notes how many hold the shared state when it hears from the editor: the
        // editor's own field is one of them, so a drop in the count means its parts are going.
        let holders = Rc::new(RefCell::new(Vec::new()));
        let (log, held) = (holders.clone(), shared.clone());
        let mut main = OpenLimiterEditor::with_theme(EditorHost::new(move |_| log.borrow_mut().push(Arc::strong_count(&held))), ThemeId::from_index(0));
        let state: EditorState = shared.clone();
        main.bind(Some(state));
        let win = PageWindow::new(0, shared.clone());
        let (base, _) = win.ed.ui.module_range();
        win.ed.host.begin(base);
        let before = Arc::strong_count(&shared);
        drop(main);
        assert!(!holders.borrow().is_empty(), "the host heard the closing gestures");
        assert!(holders.borrow().iter().all(|&n| n == before), "{:?}, {before} before", holders.borrow());
    }

    #[test]
    fn a_quick_reopen_between_two_page_ticks_is_noticed() {
        let shared = Arc::new(Shared::default());
        let (mut main, _) = logged(&shared);
        let mut win = PageWindow::new(0, shared.clone());
        let (x, y, p) = knob(&win);
        win.mouse_down(x, y, 1);
        win.mouse_move(x, y - 20.0);
        main.tick(0.016);
        win.tick(0.016);
        drop(main);
        let (mut main, _) = logged(&shared);
        win.mouse_move(x, y - 60.0);
        win.mouse_up(x, y - 60.0);
        for _ in 0..3 {
            main.tick(0.016);
            win.tick(0.016);
        }
        assert_eq!(Some(win.ed.ui.values[p]), shared.value(p), "the page shows the host's value");
    }

    #[test]
    fn a_page_windows_parameter_menu_takes_no_change_without_a_plugin_window() {
        let shared = Arc::new(Shared::default());
        let (mut main, _) = logged(&shared);
        let mut win = PageWindow::new(0, shared.clone());
        let (x, y, p) = knob(&win);
        win.mouse_down(x, y, 1);
        win.mouse_move(x, y - 30.0);
        win.mouse_up(x, y - 30.0);
        main.tick(0.016);
        win.tick(0.016);
        drop(main);
        win.tick(0.016);
        let before = win.ed.ui.values[p];
        assert_ne!(before, INFO.params[p].default);
        win.param_menu_action(p as u32, ParamMenuAction::Reset);
        win.tick(0.016);
        assert_eq!(win.ed.ui.values[p], before);
        assert_eq!(shared.value(p), Some(before));
    }

    #[test]
    fn accessibility_rects_follow_the_zoom() {
        let shared = Arc::new(Shared::default());
        let nodes = |width: u32| {
            let mut win = PageWindow::new(0, shared.clone());
            win.resize(width, 0);
            win.accessibility_nodes()
        };
        let one = nodes(992);
        for (width, k) in [(744, 0.75), (1984, 2.0)] {
            let at = nodes(width);
            assert_eq!(at.len(), one.len(), "width {width}");
            for (a, b) in at.iter().zip(&one) {
                assert!((a.rect.x - b.rect.x * k).abs() < 1.0 && (a.rect.w - b.rect.w * k).abs() < 1.0, "width {width}: {:?} against {:?}", a.rect, b.rect);
            }
        }
        // The plug-in window too.
        let (mut main, _) = editor(ThemeId::from_index(0));
        let one = main.accessibility_nodes();
        main.resize(WIDTH * 2, HEIGHT * 2);
        let two = main.accessibility_nodes();
        assert_eq!(two.len(), one.len());
        for (a, b) in two.iter().zip(&one) {
            assert!((a.rect.x - b.rect.x * 2.0).abs() < 1.0 && (a.rect.h - b.rect.h * 2.0).abs() < 1.0, "{:?} against {:?}", a.rect, b.rect);
        }
    }

    #[test]
    fn a_channel_taken_again_starts_without_old_peaks_or_taps() {
        let shared = Shared::default();
        let ch = shared.take_watch().expect("a channel");
        shared.watch_on(ch, Some(0));
        let ones = [1.0f32; 64];
        shared.push_taps_on(ch, [&ones[..], &ones[..]], [&ones[..], &ones[..]], Some([&ones[..], &ones[..]]));
        shared.give_back_watch(ch);
        shared.raise_slot_gr(0, 12.0);
        shared.raise_slot_lift(0, 6.0);
        shared.raise_key(0.9);
        assert_eq!(shared.take_watch(), Some(ch));
        assert_eq!(shared.take_slot_on(ch, 0).0, 0.0);
        assert_eq!(shared.take_slot_lift_on(ch, 0), 0.0);
        assert_eq!(shared.take_key_on(ch).1, 0.0);
        let mut tap = vec![1.0; 1024];
        for c in 0..6 {
            shared.read_tap_on(ch, c, &mut tap);
            assert!(tap.iter().all(|&x| x == 0.0), "tap {c}");
        }
    }

    #[test]
    fn a_page_window_without_a_channel_gets_one_when_one_frees() {
        let shared = Arc::new(Shared::default());
        let mut wins: Vec<_> = (0..crate::shared::WATCHES).map(|s| PageWindow::new(s, shared.clone())).collect();
        let last = wins.len() - 1;
        assert_eq!(wins[last].watch, None, "eight page windows hold every channel");
        // A plug-in window, so the note is about the meters.
        let (_main, _) = logged(&shared);
        wins[last].tick(0.016);
        let bar = |w: &mut PageWindow| {
            let f = w.render(1.0);
            f.pixels[..f.width * 22].to_vec()
        };
        let without = bar(&mut wins[last]);
        assert!(wins[last].note() == Some(NO_METERS));
        wins.remove(0);
        let last = wins.len() - 1;
        wins[last].tick(0.016);
        let ch = wins[last].watch.expect("the freed channel");
        assert_eq!(shared.watched_on(ch), Some(crate::shared::WATCHES - 1));
        assert_eq!(wins[last].note(), None);
        assert_ne!(bar(&mut wins[last]), without, "the note is gone");
    }

    #[test]
    fn a_drag_held_while_the_window_gets_a_freed_channel_goes_on() {
        let shared = Arc::new(Shared::default());
        let (mut main, seen) = logged(&shared);
        // The ninth window, on the page with the knob, has no channel.
        let mut wins: Vec<_> = (1..crate::shared::WATCHES).chain([0]).map(|s| PageWindow::new(s, shared.clone())).collect();
        let last = wins.len() - 1;
        assert_eq!(wins[last].watch, None);
        let (x, y, p) = knob(&wins[last]);
        wins[last].mouse_down(x, y, 1);
        wins[last].mouse_move(x, y - 20.0);
        // Another window closes while the drag is held: the channel comes, the drag goes on.
        wins.remove(0);
        let last = wins.len() - 1;
        wins[last].tick(0.016);
        assert!(wins[last].watch.is_some());
        wins[last].mouse_move(x, y - 60.0);
        wins[last].mouse_up(x, y - 60.0);
        main.tick(0.016);
        let p = p as u32;
        assert!(matches!(seen.borrow()[..], [Gesture::Begin(b), Gesture::Perform(q, _), Gesture::Perform(r, _), Gesture::End(e)] if [b, q, r, e] == [p; 4]), "{:?}", seen.borrow());
        // Its meters start once the drag is over.
        wins[last].tick(0.016);
        assert_eq!(wins[last].watch.and_then(|c| shared.watched_on(c)), Some(0));
    }

    #[test]
    fn a_drag_out_above_and_left_of_the_window_keeps_its_place() {
        let shared = Arc::new(Shared::default());
        let (_main, _) = logged(&shared);
        // A smooth knob on some page, dragged finely so the corner is not the end of its range.
        let smooth = |c: &&Control| c.kind == openplugin::dri::ControlKind::Knob && c.info.steps <= 1 && c.info.choices.is_empty();
        let mut win = (0..=dither_page()).map(|s| PageWindow::new(s, shared.clone())).find(|w| w.ed.ui.controls.iter().any(|c| smooth(&c))).expect("a page with a smooth knob");
        let z = win.zone();
        let k = win.ed.ui.controls.iter().find(smooth).expect("a smooth knob").clone();
        let (bx, by, bw, bh) = k.area.bounds();
        let (x, y, p) = (bx + bw * 0.5 - z.0, by + bh * 0.5 - z.1, k.param);
        win.modifiers_changed(Modifiers { shift: true, ..Modifiers::NONE });
        win.mouse_down(x, y, 1);
        win.mouse_move(x, y + 300.0);
        win.mouse_move(1.0, -1.0);
        let above = win.ed.ui.values[p];
        let info = &INFO.params[p];
        assert!(above > info.min && above < info.max, "{above} inside {}..{}", info.min, info.max);
        win.mouse_move(-1.0, -1.0);
        assert_eq!(win.ed.ui.values[p], above, "a vertical drag: the same height, the same value");
        win.mouse_up(-1.0, -1.0);
    }

    #[test]
    fn a_page_window_holds_its_own_watch_channel_until_it_closes() {
        let (mut main, shared) = editor(ThemeId::from_index(0));
        main.open_page(0);
        let dither = PageWindow::new(dither_page(), shared.clone());
        let win = PageWindow::new(1, shared.clone());
        let ch = win.watch.expect("a channel");
        assert_ne!(ch, 0);
        assert_eq!(shared.watched(), Some(0), "the plug-in window still watches its own page");
        assert_eq!(shared.watched_on(ch), Some(1));
        assert_eq!(dither.watch.map(|c| shared.watched_on(c)), Some(None), "the dither page watches no slot");
        drop(win);
        assert_eq!(shared.watched_on(ch), None);
        assert_eq!(shared.take_watch(), Some(ch), "given back");
        // Clicks land on the same control as in the plug-in window: the window's point plus the page's place.
        let w = PageWindow::new(0, shared.clone());
        let z = w.zone();
        assert_eq!(w.to_editor(10.0, 20.0), (z.0 + 10.0, z.1 + 20.0));
        assert_eq!(PageWindow::title(dither_page()), "OpenLimiter Requantise");
    }
}
