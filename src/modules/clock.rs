use std::fmt::Write as _;

use crate::{
    font::Fonts,
    modules::{popup_action_for, popup_open_for, Module, StackStr, Ui, PILL_H},
    msg::{Rect, State},
};

pub struct ClockMod;

const PAD_X: i32 = 10;
const BOX_H: i32 = 22;
/// Air between the stacked lines of the vertical clock. `4` (= two 2x2 pixel cells) keeps the
/// pill as tall as it is wide-looking: the glyphs already carry their own leading, so `2` read as
/// one solid block of digits.
const V_LINE_GAP: i32 = 4;

fn format_time(st: &State) -> StackStr<12> {
    let mut s = StackStr::<12>::new();
    if st.set.show_seconds {
        let _ = write!(s, "{:02}:{:02}:{:02}", st.clock.h, st.clock.m, st.clock.s);
    } else {
        let _ = write!(s, "{:02}:{:02}", st.clock.h, st.clock.m);
    }
    s
}

fn format_date(st: &State) -> StackStr<12> {
    let mut s = StackStr::<12>::new();
    let _ =
        write!(s, "{:02}.{:02}.{:02}", st.clock.day, st.clock.month, st.clock.year.rem_euclid(100));
    s
}

/// `dd` / `mm` / `yy`, one field per stacked line of the vertical date view.
fn date_labels(c: &crate::msg::Clock) -> [StackStr<4>; 3] {
    [format_two(c.day), format_two(c.month), format_two(c.year.rem_euclid(100) as u8)]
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
            let lines = if st.clock_date || st.set.show_seconds { 3 } else { 2 };
            return line_h * lines + V_LINE_GAP * (lines - 1) + 8;
        }
        let t_s = format_time(st);
        let d_s = format_date(st);
        let tw = f.measure_text(t_s.as_str(), st.set.font_px, scale, st.set.pixel_font);
        let dw = f.measure_text(d_s.as_str(), st.set.font_px, scale, st.set.pixel_font);
        PAD_X + tw + 6 + 2 + 6 + dw + PAD_X
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        if let Some(act) = popup_action_for(st, Self::ID) {
            ui.zones.push(ui.slot, r, act);
        }
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);
        let t = &st.set.theme;
        // Same cue as the weather pill: the frame lights up while its popup is open.
        let frame = if popup_open_for(st, Self::ID) { t.accent } else { t.border };

        if vertical {
            // Rotated pill: every framed element on the bar is `PILL_H` thick, so the clock's
            // box is 22px wide and centred in the rail instead of insetting from its edges
            // (which made it the widest box in the column).
            let pw = PILL_H.min(r.w);
            let px = r.x + (r.w - pw) / 2;
            ui.cv.rect(px, r.y, pw, r.h, t.panel);
            ui.cv.outline(px, r.y, pw, r.h, 1, frame);

            // Three 10px lines at most: `HH`/`MM`/`SS` or `dd`/`mm`/`yy`.
            let mut texts = [format_two(0), format_two(0), format_two(0)];
            let count;
            let inks;
            if st.clock_date {
                texts = date_labels(&st.clock);
                inks = [t.accent, t.dim, t.dim];
                count = 3;
            } else if st.set.show_seconds {
                texts[0] = format_two(st.clock.h);
                texts[1] = format_two(st.clock.m);
                texts[2] = format_two(st.clock.s);
                inks = [t.accent, t.dim, t.dim];
                count = 3;
            } else {
                texts[0] = format_two(st.clock.h);
                texts[1] = format_two(st.clock.m);
                inks = [t.accent, t.dim, t.dim];
                count = 2;
            }

            let mut y = r.y + 4;
            for i in 0..count {
                let label = texts[i].as_str();
                let w = ui.fonts.measure_text(label, st.set.font_px, ui.scale, st.set.pixel_font);
                ui.fonts.draw_text(
                    ui.cv,
                    label,
                    px + (pw - w) / 2,
                    y + ascent,
                    st.set.font_px,
                    st.set.pixel_font,
                    inks[i],
                );
                y += line_h + V_LINE_GAP;
            }
            return;
        }

        let bh = BOX_H.min(r.h - 4).max(line_h + 4);
        let by = r.y + (r.h - bh) / 2;
        ui.cv.rect(r.x, by, r.w, bh, t.panel);
        ui.cv.outline(r.x, by, r.w, bh, 1, frame);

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
            t.accent,
        );
        x += 6;
        // Crisp 2x2 pixel dot separator
        ui.cv.rect(x, by + (bh - 2) / 2, 2, 2, t.dim);
        x += 2 + 6;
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

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::{
        canvas::Canvas,
        config::Settings,
        msg::{Act, Clock, PopupKind, State, SysHistory, Vol},
        zones::Zones,
    };

    fn state() -> State {
        State {
            set: Settings::default(),
            clock: Clock { year: 2026, month: 12, day: 17, weekday: 3, h: 21, m: 15, s: 0 },
            clock_date: false,
            timer: Default::default(),
            bat: None,
            cpu: None,
            ram: None,
            temp: None,
            backlight: None,
            sys_hist: SysHistory::default(),
            vol: Vol::default(),
            vol_known: false,
            toggles: Default::default(),
            idle_inhibit: true,
            ws: Vec::new(),
            titles: HashMap::new(),
            cc: Default::default(),
            popup: None,
            osd: None,
            wx: None,
            #[cfg(feature = "tray")]
            tray_open: false,
            #[cfg(feature = "tray")]
            tray: Vec::new(),
        }
    }

    fn rgba(c: u32) -> [u8; 4] {
        [
            (c & 0xFF) as u8,
            ((c >> 8) & 0xFF) as u8,
            ((c >> 16) & 0xFF) as u8,
            ((c >> 24) & 0xFF) as u8,
        ]
    }

    fn frame_pixel(st: &State) -> [u8; 4] {
        let mut fonts = Fonts::new();
        let mut buf = vec![0u8; (200 * 34 * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 200, 34, 1, true).unwrap();
        let mut zones = Zones::new();
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            ClockMod::draw(&mut ui, st, "eDP-1", Rect { x: 10, y: 0, w: 120, h: 34 }, false);
        }
        cv.pixel_at_phys(10, 6)
    }

    #[test]
    fn date_view_formats_day_month_and_two_digit_year() {
        let st = state(); // 2026-12-17
        let labels = date_labels(&st.clock);
        assert_eq!(labels[0].as_str(), "17");
        assert_eq!(labels[1].as_str(), "12");
        assert_eq!(labels[2].as_str(), "26");
        // Single digits keep their leading zero, and the century is dropped.
        let old = Clock { year: 2005, month: 3, day: 9, ..st.clock };
        let labels = date_labels(&old);
        assert_eq!(labels[0].as_str(), "09");
        assert_eq!(labels[1].as_str(), "03");
        assert_eq!(labels[2].as_str(), "05");
    }

    #[test]
    fn date_view_adds_a_third_line_and_keeps_the_pill_width() {
        let mut fonts = Fonts::new();
        let mut st = state();
        let (_, line_h) = fonts.line_metrics(st.set.font_px, 1, st.set.pixel_font);
        assert_eq!(ClockMod::measure(&st, "eDP-1", &fonts, 1, true), line_h * 2 + V_LINE_GAP + 8);

        st.clock_date = true;
        let h = ClockMod::measure(&st, "eDP-1", &fonts, 1, true);
        assert_eq!(h, line_h * 3 + V_LINE_GAP * 2 + 8);

        let rail_w = 34;
        let mut buf = vec![0u8; (rail_w * h * 4) as usize];
        let mut cv = Canvas::new(&mut buf, rail_w, h, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut zones = Zones::new();
        let r = Rect { x: 0, y: 0, w: rail_w, h };
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            ClockMod::draw(&mut ui, &st, "eDP-1", r, true);
        }

        // Three stacked lines, each 10px tall, 1px frame apart, day in accent, rest dim.
        let t = &st.set.theme;
        let px = (rail_w - PILL_H) / 2;
        for (i, want) in [t.accent, t.dim, t.dim].iter().enumerate() {
            let top = 4 + i as i32 * (line_h + V_LINE_GAP);
            let ink_rows = (0..line_h)
                .filter(|dy| {
                    (px + 1..px + PILL_H - 1).any(|x| cv.pixel_at_phys(x, top + dy) == rgba(*want))
                })
                .count();
            assert_eq!(ink_rows, line_h as usize, "line {i} should be a full 10px row band");
        }
        // Nothing spills outside the 22px pill.
        let outside = (0..h).all(|y| {
            (0..px).chain(px + PILL_H..rail_w).all(|x| cv.pixel_at_phys(x, y) == rgba(t.bg))
        });
        assert!(outside);
        assert!(matches!(zones.hit((17.0, 5.0)), Some(&Act::PopupToggle(PopupKind::Cal))));
    }

    #[test]
    fn vertical_pill_is_as_thick_as_every_other_framed_element() {
        let mut fonts = Fonts::new();
        let st = state();
        let (_, line_h) = fonts.line_metrics(st.set.font_px, 1, st.set.pixel_font);
        let h = ClockMod::measure(&st, "eDP-1", &fonts, 1, true);
        assert_eq!(h, line_h * 2 + V_LINE_GAP + 8);

        let rail_w = 34;
        let mut buf = vec![0u8; (rail_w * h * 4) as usize];
        let mut cv = Canvas::new(&mut buf, rail_w, h, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut zones = Zones::new();
        let r = Rect { x: 0, y: 0, w: rail_w, h };
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            ClockMod::draw(&mut ui, &st, "eDP-1", r, true);
        }

        let px = (rail_w - PILL_H) / 2;
        let t = &st.set.theme;
        assert_eq!(px, 6);
        // The frame spans exactly `PILL_H`, the width every rotated pill uses.
        assert_eq!(cv.pixel_at_phys(px, 0), rgba(t.border));
        assert_eq!(cv.pixel_at_phys(px + PILL_H - 1, 0), rgba(t.border));
        // Nothing is painted outside the box, so it cannot be wider than 22.
        let outside = (0..h).all(|y| {
            (0..px).chain(px + PILL_H..rail_w).all(|x| cv.pixel_at_phys(x, y) == rgba(t.bg))
        });
        assert!(outside, "the clock pill must be {}px wide", PILL_H);
        assert!(matches!(zones.hit((17.0, 5.0)), Some(Act::PopupToggle(PopupKind::Cal))));
    }

    #[test]
    fn frame_lights_up_only_while_the_cal_popup_is_open() {
        let mut st = state();
        assert_eq!(frame_pixel(&st), rgba(st.set.theme.border));
        st.popup = Some(crate::modules::test_popup(PopupKind::Cal));
        assert_eq!(frame_pixel(&st), rgba(st.set.theme.accent));
        st.popup = Some(crate::modules::test_popup(PopupKind::Sys));
        assert_eq!(frame_pixel(&st), rgba(st.set.theme.border));
    }
}
