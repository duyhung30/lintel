use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{Module, StackStr, Ui},
    msg::{Bat, Rect, State},
};

pub struct BatMod;
pub struct PowerMod;

const ICON_SCALE: i32 = 2;
const ICON_W: i32 = 12 * ICON_SCALE;
const ICON_H: i32 = 7 * ICON_SCALE;
const H_GAP: i32 = 5;
const V_GAP: i32 = 2;

fn format_bat(bat: Bat) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    let _ = write!(s, "{}%", bat.pct);
    s
}

pub fn pick_bat_icon(bat: Bat) -> &'static [u16; 7] {
    if bat.charging {
        &icons::ICON_BAT_CHG
    } else if bat.pct <= 10 {
        &icons::ICON_BAT_CRIT
    } else if bat.pct <= 35 {
        &icons::ICON_BAT_1
    } else if bat.pct <= 60 {
        &icons::ICON_BAT_2
    } else if bat.pct <= 85 {
        &icons::ICON_BAT_3
    } else {
        &icons::ICON_BAT_4
    }
}

fn bat_colors(bat: Bat, st: &State) -> (u32, u32) {
    let t = &st.set.theme;
    if bat.charging {
        (t.ok, t.text)
    } else if bat.pct <= 10 {
        (t.err, t.err)
    } else if bat.pct <= 25 {
        (t.warn, t.warn)
    } else {
        (t.text, t.text)
    }
}

fn measure_bat(st: &State, f: &Fonts, scale: i32, vertical: bool) -> i32 {
    let Some(bat) = st.bat else {
        return 0;
    };
    if vertical {
        let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
        return ICON_H + V_GAP + line_h;
    }
    let s = format_bat(bat);
    ICON_W + H_GAP + f.measure_text(s.as_str(), st.set.font_px, scale, st.set.pixel_font)
}

fn draw_bat(ui: &mut Ui<'_, '_>, st: &State, r: Rect, vertical: bool) {
    let Some(bat) = st.bat else {
        return;
    };
    let s = format_bat(bat);
    let icon = pick_bat_icon(bat);
    let (icon_col, text_col) = bat_colors(bat, st);
    let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);

    if vertical {
        let ix = r.x + (r.w - ICON_W) / 2;
        icons::draw_bits_canvas(ui.cv, ix, r.y, 12, icon, ICON_SCALE, icon_col);
        let tw = ui.fonts.measure_text(s.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
        ui.fonts.draw_text(
            ui.cv,
            s.as_str(),
            r.x + (r.w - tw) / 2,
            r.y + ICON_H + V_GAP + ascent,
            st.set.font_px,
            st.set.pixel_font,
            text_col,
        );
        return;
    }

    let iy = r.y + (r.h - ICON_H) / 2;
    icons::draw_bits_canvas(ui.cv, r.x, iy, 12, icon, ICON_SCALE, icon_col);
    ui.fonts.draw_text(
        ui.cv,
        s.as_str(),
        r.x + ICON_W + H_GAP,
        r.y + (r.h - line_h) / 2 + ascent,
        st.set.font_px,
        st.set.pixel_font,
        text_col,
    );
}

impl Module for BatMod {
    const ID: &'static str = "bat";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        measure_bat(st, f, scale, vertical)
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        draw_bat(ui, st, r, vertical);
    }
}

impl Module for PowerMod {
    const ID: &'static str = "power";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        measure_bat(st, f, scale, vertical)
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        draw_bat(ui, st, r, vertical);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_expected_battery_icon_for_all_states() {
        assert_eq!(pick_bat_icon(Bat { pct: 50, charging: true }), &icons::ICON_BAT_CHG);
        assert_eq!(pick_bat_icon(Bat { pct: 5, charging: false }), &icons::ICON_BAT_CRIT);
        assert_eq!(pick_bat_icon(Bat { pct: 10, charging: false }), &icons::ICON_BAT_CRIT);
        assert_eq!(pick_bat_icon(Bat { pct: 25, charging: false }), &icons::ICON_BAT_1);
        assert_eq!(pick_bat_icon(Bat { pct: 35, charging: false }), &icons::ICON_BAT_1);
        assert_eq!(pick_bat_icon(Bat { pct: 50, charging: false }), &icons::ICON_BAT_2);
        assert_eq!(pick_bat_icon(Bat { pct: 60, charging: false }), &icons::ICON_BAT_2);
        assert_eq!(pick_bat_icon(Bat { pct: 75, charging: false }), &icons::ICON_BAT_3);
        assert_eq!(pick_bat_icon(Bat { pct: 85, charging: false }), &icons::ICON_BAT_3);
        assert_eq!(pick_bat_icon(Bat { pct: 86, charging: false }), &icons::ICON_BAT_4);
        assert_eq!(pick_bat_icon(Bat { pct: 100, charging: false }), &icons::ICON_BAT_4);
    }
}
