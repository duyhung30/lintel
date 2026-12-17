use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{popup_action_for, Module, StackStr, Ui},
    msg::{Act, Rect, State, Vol},
};

pub struct VolMod;

const ICON_SCALE: i32 = 2;
const ICON_W: i32 = 9 * ICON_SCALE;
const ICON_H: i32 = 9 * ICON_SCALE;
const H_GAP: i32 = 5;
const V_GAP: i32 = 2;

fn format_vol(vol: &Vol) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    let _ = write!(s, "{}%", vol.value);
    s
}

pub fn pick_vol_icon_pct(pct: u8, muted: bool) -> &'static [u16; 9] {
    if muted || pct == 0 {
        &icons::ICON_VOL_MUTE
    } else if pct <= 50 {
        &icons::ICON_VOL_LOW
    } else {
        &icons::ICON_VOL_HIGH
    }
}

pub fn pick_vol_icon(vol: &Vol) -> &'static [u16; 9] {
    pick_vol_icon_pct(vol.value, vol.muted)
}

impl Module for VolMod {
    const ID: &'static str = "vol";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        if vertical {
            let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
            return ICON_H + V_GAP + line_h;
        }
        let s = format_vol(&st.vol);
        let tw = f.measure_text(s.as_str(), st.set.font_px, scale, st.set.pixel_font);
        ICON_W + H_GAP + tw
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        let act = popup_action_for(st, Self::ID).unwrap_or(Act::VolMute);
        ui.zones.push(ui.slot, r, act);
        let t = &st.set.theme;
        let icon = pick_vol_icon(&st.vol);
        let (icon_color, text_color) = if st.vol.muted {
            (t.dim, t.dim)
        } else if st.vol.value > 100 {
            (t.warn, t.warn)
        } else {
            (t.text, t.text)
        };

        let s = format_vol(&st.vol);
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);

        if vertical {
            let ix = r.x + (r.w - ICON_W) / 2;
            icons::draw_icon_9x9_canvas(ui.cv, ix, r.y, icon, ICON_SCALE, icon_color);
            let tw = ui.fonts.measure_text(s.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            let tx = r.x + (r.w - tw) / 2;
            ui.fonts.draw_text(
                ui.cv,
                s.as_str(),
                tx,
                r.y + ICON_H + V_GAP + ascent,
                st.set.font_px,
                st.set.pixel_font,
                text_color,
            );
            return;
        }

        let icon_y = r.y + (r.h - ICON_H) / 2;
        let baseline_y = r.y + (r.h - line_h) / 2 + ascent;
        icons::draw_icon_9x9_canvas(ui.cv, r.x, icon_y, icon, ICON_SCALE, icon_color);
        ui.fonts.draw_text(
            ui.cv,
            s.as_str(),
            r.x + ICON_W + H_GAP,
            baseline_y,
            st.set.font_px,
            st.set.pixel_font,
            text_color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_vol(value: u8, muted: bool) -> Vol {
        Vol { value, muted, sink: String::new(), sinks: Vec::new() }
    }

    #[test]
    fn picks_expected_volume_icon_by_level_and_mute() {
        assert_eq!(pick_vol_icon(&mk_vol(60, true)), &icons::ICON_VOL_MUTE);
        assert_eq!(pick_vol_icon(&mk_vol(0, false)), &icons::ICON_VOL_MUTE);
        assert_eq!(pick_vol_icon(&mk_vol(25, false)), &icons::ICON_VOL_LOW);
        assert_eq!(pick_vol_icon(&mk_vol(50, false)), &icons::ICON_VOL_LOW);
        assert_eq!(pick_vol_icon(&mk_vol(51, false)), &icons::ICON_VOL_HIGH);
        assert_eq!(pick_vol_icon(&mk_vol(100, false)), &icons::ICON_VOL_HIGH);
    }
}
