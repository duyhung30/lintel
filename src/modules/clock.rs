use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{Module, StackStr, Ui},
    msg::{Act, Rect, State},
};

pub struct ClockMod;

const ICON_W: i32 = 12;
const ICON_GAP: i32 = 5;
const V_LINE_GAP: i32 = 2;

fn format_clock(st: &State) -> StackStr<16> {
    let mut s = StackStr::<16>::new();
    if st.set.show_seconds {
        let _ = write!(s, "{:02}:{:02}:{:02}", st.clock.h, st.clock.m, st.clock.s);
    } else {
        let _ = write!(s, "{:02}:{:02}", st.clock.h, st.clock.m);
    }
    s
}

fn format_two(val: u8) -> StackStr<4> {
    let mut s = StackStr::<4>::new();
    let _ = write!(s, "{val:02}");
    s
}

impl Module for ClockMod {
    const ID: &'static str = "clock";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        if vertical {
            let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
            let lines = if st.set.show_seconds { 3 } else { 2 };
            return line_h * lines + V_LINE_GAP * (lines - 1);
        }
        let s = format_clock(st);
        let tw = f.measure_text(s.as_str(), st.set.font_px, scale, st.set.pixel_font);
        ICON_W + ICON_GAP + tw
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        ui.zones.push(ui.slot, r, Act::PopupToggle("cal"));
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);
        let t = &st.set.theme;

        if vertical {
            let hh = format_two(st.clock.h);
            let mm = format_two(st.clock.m);
            let mut y = r.y;

            let hw =
                ui.fonts.measure_text(hh.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            ui.fonts.draw_text(
                ui.cv,
                hh.as_str(),
                r.x + (r.w - hw) / 2,
                y + ascent,
                st.set.font_px,
                st.set.pixel_font,
                t.text,
            );
            y += line_h + V_LINE_GAP;

            let mw =
                ui.fonts.measure_text(mm.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            ui.fonts.draw_text(
                ui.cv,
                mm.as_str(),
                r.x + (r.w - mw) / 2,
                y + ascent,
                st.set.font_px,
                st.set.pixel_font,
                t.accent,
            );

            if st.set.show_seconds {
                y += line_h + V_LINE_GAP;
                let ss = format_two(st.clock.s);
                let sw =
                    ui.fonts.measure_text(ss.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
                ui.fonts.draw_text(
                    ui.cv,
                    ss.as_str(),
                    r.x + (r.w - sw) / 2,
                    y + ascent,
                    st.set.font_px,
                    st.set.pixel_font,
                    t.dim,
                );
            }
            return;
        }

        let s = format_clock(st);
        let icon_y = r.y + (r.h - ICON_W) / 2;
        let baseline_y = r.y + (r.h - line_h) / 2 + ascent;
        ui.cv.blit_icon_1bit(r.x, icon_y, &icons::CLOCK, t.accent);
        ui.fonts.draw_text(
            ui.cv,
            s.as_str(),
            r.x + ICON_W + ICON_GAP,
            baseline_y,
            st.set.font_px,
            st.set.pixel_font,
            t.text,
        );
    }
}
