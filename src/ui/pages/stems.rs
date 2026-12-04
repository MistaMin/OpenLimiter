//! The page for the "stems" module. On the generic grid until its own page is built; only the
//! vocal compressor's ratios get their own text, as on the compressor's own page.
use super::Generic;
use crate::ui::kit::Cell;
use crate::ui::page::{Ctx, Io, Live, Page, Pointer, Response};
use crate::ui::raster::R;
use crate::INFO;
use openplugin::dri::goodlookindri::scene::Scene;

struct Stems(Generic);

pub fn page(count: usize) -> Box<dyn Page> {
    Box::new(Stems(Generic::new(count, &[])))
}

/// `(listens to the sidechain key, output can pass its ceiling)`: the tools on the stems can add level.
pub fn chip_flags(_values: &[f32]) -> (bool, bool) {
    (false, true)
}

/// The ratio as `src/ui/pages/dual.rs` writes it: its top end is a limiter, and under 1:1 it expands.
fn ratio_text(v: f32) -> String {
    if v >= 999.0 {
        "∞:1".into()
    } else if v >= 1.0 {
        format!("{v:.1}:1")
    } else {
        format!("1:{:.1} UP", 1.0 / v.max(1e-3))
    }
}

impl Page for Stems {
    fn cells(&self, cx: &Ctx) -> Vec<Cell> {
        let ratio = |cell: &Cell| INFO.params.get(cell.param).is_some_and(|p| p.id.starts_with("stems.voxCompRatio"));
        self.0.cells(cx).into_iter().map(|cell| if ratio(&cell) { cell.format(ratio_text) } else { cell }).collect()
    }

    fn paint_static(&self, s: &mut Scene, cx: &Ctx) {
        self.0.paint_static(s, cx);
    }

    fn paint(&self, s: &mut Scene, cx: &Ctx, live: &Live) {
        self.0.paint(s, cx, live);
    }

    fn paint_rects(&self, cx: &Ctx) -> Vec<R> {
        self.0.paint_rects(cx)
    }

    fn tick(&mut self, cx: &Ctx, live: &Live) -> bool {
        self.0.tick(cx, live)
    }

    fn states(&self) -> usize {
        self.0.states()
    }

    fn set_state(&mut self, i: usize) {
        self.0.set_state(i);
    }

    fn pointer(&mut self, ev: Pointer, cx: &Ctx, io: &mut Io) -> Response {
        self.0.pointer(ev, cx, io)
    }
}
