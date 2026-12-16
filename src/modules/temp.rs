use std::fmt::Write as _;

use crate::{
    font::Fonts,
    modules::{popup_action_for, Module, StackStr, Ui},
    msg::{Rect, State},
};

pub struct TempMod;

fn format_temp(c: u8) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    let _ = write!(s, "{c}°");
    s
}

impl Module for TempMod {
    const ID: &'static str = "temp";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        let Some(temp) = st.temp else {
            return 0;
        };
        if vertical {
            let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
            return line_h;
        }
        let s = format_temp(temp.celsius);
        f.measure_text(s.as_str(), st.set.font_px, scale, st.set.pixel_font)
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        let Some(temp) = st.temp else {
            return;
        };
        if let Some(act) = popup_action_for(st, Self::ID) {
            ui.zones.push(ui.slot, r, act);
        }
        let t = &st.set.theme;
        let col = if temp.celsius >= 90 {
            t.err
        } else if temp.celsius >= 75 {
            t.warn
        } else {
            t.text
        };
        let s = format_temp(temp.celsius);
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);
        let tx = if vertical {
            let tw = ui.fonts.measure_text(s.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            r.x + (r.w - tw) / 2
        } else {
            r.x
        };
        let baseline_y = r.y + (r.h - line_h) / 2 + ascent;
        ui.fonts.draw_text(
            ui.cv,
            s.as_str(),
            tx,
            baseline_y,
            st.set.font_px,
            st.set.pixel_font,
            col,
        );
    }
}
