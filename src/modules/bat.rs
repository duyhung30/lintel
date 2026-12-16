use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons::{self, Icon1Bit},
    modules::{Module, StackStr, Ui},
    msg::{Bat, Rect, State},
};

pub struct BatMod;

const ICON_W: i32 = 12;
const H_GAP: i32 = 4;
const V_GAP: i32 = 3;

fn format_bat(bat: Bat) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    let _ = write!(s, "{}%", bat.pct);
    s
}

fn pick_icon_and_color(bat: Bat, st: &State) -> (&'static Icon1Bit, u32) {
    let t = &st.set.theme;
    if bat.charging {
        return (&icons::BAT_CHARGING, t.ok);
    }
    if bat.pct <= 15 {
        (&icons::BAT_EMPTY, t.err)
    } else if bat.pct <= 35 {
        (&icons::BAT_LOW, t.warn)
    } else if bat.pct <= 75 {
        (&icons::BAT_MED, t.text)
    } else {
        (&icons::BAT_FULL, t.ok)
    }
}

impl Module for BatMod {
    const ID: &'static str = "bat";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        let Some(bat) = st.bat else {
            return 0;
        };
        if vertical {
            let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
            return ICON_W + V_GAP + line_h;
        }
        let s = format_bat(bat);
        let tw = f.measure_text(s.as_str(), st.set.font_px, scale, st.set.pixel_font);
        ICON_W + H_GAP + tw
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        let Some(bat) = st.bat else {
            return;
        };
        let (icon, color) = pick_icon_and_color(bat, st);
        let s = format_bat(bat);
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);

        if vertical {
            let ix = r.x + (r.w - ICON_W) / 2;
            ui.cv.blit_icon_1bit(ix, r.y, icon, color);
            let tw = ui.fonts.measure_text(s.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            let tx = r.x + (r.w - tw) / 2;
            ui.fonts.draw_text(
                ui.cv,
                s.as_str(),
                tx,
                r.y + ICON_W + V_GAP + ascent,
                st.set.font_px,
                st.set.pixel_font,
                st.set.theme.text,
            );
            return;
        }

        let icon_y = r.y + (r.h - ICON_W) / 2;
        let baseline_y = r.y + (r.h - line_h) / 2 + ascent;
        ui.cv.blit_icon_1bit(r.x, icon_y, icon, color);
        ui.fonts.draw_text(
            ui.cv,
            s.as_str(),
            r.x + ICON_W + H_GAP,
            baseline_y,
            st.set.font_px,
            st.set.pixel_font,
            st.set.theme.text,
        );
    }
}
