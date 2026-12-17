use crate::{
    font::Fonts,
    modules::{Module, Ui},
    msg::{Rect, State},
};

pub struct SepMod;

impl Module for SepMod {
    const ID: &'static str = "sep";

    fn measure(_st: &State, _out_name: &str, _f: &Fonts, _scale: i32, vertical: bool) -> i32 {
        if vertical {
            3
        } else {
            1
        }
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        let col = st.set.theme.border;
        if vertical {
            let line_w = (r.w - 12).max(8);
            ui.cv.rect(r.x + (r.w - line_w) / 2, r.y + r.h / 2, line_w, 1, col);
        } else {
            let line_h = 16.min(r.h - 8).max(6);
            ui.cv.rect(r.x, r.y + (r.h - line_h) / 2, 1, line_h, col);
        }
    }
}
