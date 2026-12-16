use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{Module, StackStr, Ui},
    msg::{Act, Rect, State},
};

pub struct BacklightMod;

const ICON_W: i32 = icons::BRIGHTNESS.w as i32;
const ICON_H: i32 = icons::BRIGHTNESS.h as i32;
const H_GAP: i32 = 5;
const V_GAP: i32 = 2;

fn format_bl(pct: u8) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    let _ = write!(s, "{pct}%");
    s
}

impl Module for BacklightMod {
    const ID: &'static str = "backlight";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        let Some(bl) = st.backlight else {
            return 0;
        };
        if vertical {
            let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
            return ICON_H + V_GAP + line_h;
        }
        let s = format_bl(bl.pct);
        ICON_W + H_GAP + f.measure_text(s.as_str(), st.set.font_px, scale, st.set.pixel_font)
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        let Some(bl) = st.backlight else {
            return;
        };
        ui.zones.push(ui.slot, r, Act::BacklightStep(0));
        let t = &st.set.theme;
        let s = format_bl(bl.pct);
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);

        if vertical {
            ui.cv.blit_icon_1bit(r.x + (r.w - ICON_W) / 2, r.y, &icons::BRIGHTNESS, t.text);
            let tw = ui.fonts.measure_text(s.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            ui.fonts.draw_text(
                ui.cv,
                s.as_str(),
                r.x + (r.w - tw) / 2,
                r.y + ICON_H + V_GAP + ascent,
                st.set.font_px,
                st.set.pixel_font,
                t.text,
            );
            return;
        }

        ui.cv.blit_icon_1bit(r.x, r.y + (r.h - ICON_H) / 2, &icons::BRIGHTNESS, t.text);
        ui.fonts.draw_text(
            ui.cv,
            s.as_str(),
            r.x + ICON_W + H_GAP,
            r.y + (r.h - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            t.text,
        );
    }
}
