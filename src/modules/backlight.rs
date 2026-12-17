use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{Module, StackStr, Ui},
    msg::{Act, Rect, State},
};

pub struct BacklightMod;

const ICON_SCALE: i32 = 2;
const ICON_W: i32 = 9 * ICON_SCALE;
const ICON_H: i32 = 9 * ICON_SCALE;
const H_GAP: i32 = 5;
const V_GAP: i32 = 2;

fn format_bl(pct: u8) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    let _ = write!(s, "{pct}%");
    s
}

pub fn pick_bl_icon(pct: u8) -> &'static [u16; 9] {
    if pct <= 33 {
        &icons::ICON_BL_LOW
    } else if pct <= 66 {
        &icons::ICON_BL_MID
    } else {
        &icons::ICON_BL_HIGH
    }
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
        let icon = pick_bl_icon(bl.pct);
        let s = format_bl(bl.pct);
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);

        if vertical {
            icons::draw_icon_9x9_canvas(
                ui.cv,
                r.x + (r.w - ICON_W) / 2,
                r.y,
                icon,
                ICON_SCALE,
                t.text,
            );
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

        icons::draw_icon_9x9_canvas(ui.cv, r.x, r.y + (r.h - ICON_H) / 2, icon, ICON_SCALE, t.text);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_expected_backlight_icon_by_pct() {
        assert_eq!(pick_bl_icon(0), &icons::ICON_BL_LOW);
        assert_eq!(pick_bl_icon(33), &icons::ICON_BL_LOW);
        assert_eq!(pick_bl_icon(34), &icons::ICON_BL_MID);
        assert_eq!(pick_bl_icon(66), &icons::ICON_BL_MID);
        assert_eq!(pick_bl_icon(67), &icons::ICON_BL_HIGH);
        assert_eq!(pick_bl_icon(100), &icons::ICON_BL_HIGH);
    }
}
