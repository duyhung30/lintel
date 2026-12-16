use std::fmt::Write as _;

use crate::{
    font::Fonts,
    modules::{popup_action_for, Module, StackStr, Ui},
    msg::{Rect, State},
};

pub struct ClockMod;

const PAD_X: i32 = 10;
const BOX_H: i32 = 22;
const V_LINE_GAP: i32 = 2;

fn weekday_abbr(wd: u8) -> &'static str {
    match wd {
        0 => "SU",
        1 => "MO",
        2 => "TU",
        3 => "WE",
        4 => "TH",
        5 => "FR",
        6 => "SA",
        _ => "--",
    }
}

fn format_time(st: &State) -> StackStr<12> {
    let mut s = StackStr::<12>::new();
    if st.set.show_seconds {
        let _ = write!(s, "{:02}:{:02}:{:02}", st.clock.h, st.clock.m, st.clock.s);
    } else {
        let _ = write!(s, "{:02}:{:02}", st.clock.h, st.clock.m);
    }
    s
}

fn format_date(st: &State) -> StackStr<16> {
    let mut s = StackStr::<16>::new();
    let _ =
        write!(s, " {} {:02}.{:02}", weekday_abbr(st.clock.weekday), st.clock.day, st.clock.month);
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
            return line_h * lines + V_LINE_GAP * (lines - 1) + 8;
        }
        let t_s = format_time(st);
        let d_s = format_date(st);
        let tw = f.measure_text(t_s.as_str(), st.set.font_px, scale, st.set.pixel_font);
        let dw = f.measure_text(d_s.as_str(), st.set.font_px, scale, st.set.pixel_font);
        PAD_X + tw + 6 + 2 + 4 + dw + PAD_X
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        if let Some(act) = popup_action_for(st, Self::ID) {
            ui.zones.push(ui.slot, r, act);
        }
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);
        let t = &st.set.theme;

        if vertical {
            ui.cv.rect(r.x + 3, r.y, r.w - 6, r.h, 0xFF12_1212);
            ui.cv.outline(r.x + 3, r.y, r.w - 6, r.h, 1, t.border);

            let hh = format_two(st.clock.h);
            let mm = format_two(st.clock.m);
            let mut y = r.y + 4;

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
                t.dim,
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

        let bh = BOX_H.min(r.h - 4).max(line_h + 4);
        let by = r.y + (r.h - bh) / 2;
        ui.cv.rect(r.x, by, r.w, bh, 0xFF12_1212);
        ui.cv.outline(r.x, by, r.w, bh, 1, 0xFF33_3333);

        let t_s = format_time(st);
        let d_s = format_date(st);
        let baseline_y = by + (bh - line_h) / 2 + ascent;
        let mut x = r.x + PAD_X;
        x += ui.fonts.draw_text(
            ui.cv,
            t_s.as_str(),
            x,
            baseline_y,
            st.set.font_px,
            st.set.pixel_font,
            t.text,
        );
        x += 6;
        // Crisp 2x2 pixel dot separator
        ui.cv.rect(x, by + (bh - 2) / 2, 2, 2, t.dim);
        x += 2 + 4;
        ui.fonts.draw_text(
            ui.cv,
            d_s.as_str(),
            x,
            baseline_y,
            st.set.font_px,
            st.set.pixel_font,
            t.dim,
        );
    }
}
