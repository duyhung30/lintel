use std::fmt::Write as _;

use smithay_client_toolkit::shell::xdg::{XdgPositioner, XdgShell};
use wayland_protocols::xdg::shell::client::xdg_positioner::{
    Anchor as PosAnchor, ConstraintAdjustment, Gravity,
};

use crate::{
    canvas::Canvas,
    config::BarPos,
    font::Fonts,
    icons,
    modules::{vol::pick_vol_icon, StackStr},
    msg::{Act, Rect, State},
    zones::Zones,
};

pub const CAL_W: i32 = 248;
pub const CAL_H: i32 = 218;
pub const SOUND_W: i32 = 264;
const SOUND_TOP_H: i32 = 76;
const SINK_ROW_H: i32 = 26;
const SOUND_PAD_B: i32 = 10;

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Returns Monday=0..Sunday=6 for the 1st of `(year, month)`.
pub fn first_weekday_mon0(year: i32, month: u8) -> u8 {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = usize::from(month.clamp(1, 12));
    let mut y = year;
    if m < 3 {
        y -= 1;
    }
    let sun0 = (y + y / 4 - y / 100 + y / 400 + t[m - 1] + 1).rem_euclid(7) as u8;
    (sun0 + 6) % 7
}

pub fn step_month(year: i32, month: u8, delta: i8) -> (i32, u8) {
    let m = month.clamp(1, 12) as i32 + i32::from(delta);
    if m < 1 {
        (year - 1, 12)
    } else if m > 12 {
        (year + 1, 1)
    } else {
        (year, m as u8)
    }
}

fn month_name(month: u8) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "???",
    }
}

pub fn popup_size(kind: &str, st: &State) -> (i32, i32) {
    match kind {
        "cal" => (CAL_W, CAL_H),
        "sound" => {
            let rows = st.vol.sinks.len().max(1) as i32;
            (SOUND_W, SOUND_TOP_H + rows * SINK_ROW_H + SOUND_PAD_B)
        }
        _ => (200, 120),
    }
}

pub fn build_positioner(
    xdg_shell: &XdgShell,
    bar_pos: BarPos,
    anchor_rect: Rect,
    w: i32,
    h: i32,
) -> Result<XdgPositioner, smithay_client_toolkit::error::GlobalError> {
    let pos = XdgPositioner::new(xdg_shell)?;
    pos.set_size(w.max(1), h.max(1));
    pos.set_anchor_rect(anchor_rect.x, anchor_rect.y, anchor_rect.w.max(1), anchor_rect.h.max(1));
    match bar_pos {
        BarPos::Top => {
            pos.set_anchor(PosAnchor::Bottom);
            pos.set_gravity(Gravity::Bottom);
            pos.set_offset(0, 6);
        }
        BarPos::Bottom => {
            pos.set_anchor(PosAnchor::Top);
            pos.set_gravity(Gravity::Top);
            pos.set_offset(0, -6);
        }
        BarPos::Left => {
            pos.set_anchor(PosAnchor::Right);
            pos.set_gravity(Gravity::Right);
            pos.set_offset(6, 0);
        }
        BarPos::Right => {
            pos.set_anchor(PosAnchor::Left);
            pos.set_gravity(Gravity::Left);
            pos.set_offset(-6, 0);
        }
    }
    pos.set_constraint_adjustment(
        ConstraintAdjustment::SlideX
            | ConstraintAdjustment::SlideY
            | ConstraintAdjustment::FlipX
            | ConstraintAdjustment::FlipY,
    );
    Ok(pos)
}

pub fn draw_popup(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &mut State,
    w: i32,
    h: i32,
) {
    zones.clear_all();
    zones.begin_slot(0);

    let t = &st.set.theme;
    cv.fill(0x0000_0000);
    cv.rounded_rect(0, 0, w, h, 8, t.panel);
    cv.outline(0, 0, w, h, 1, t.dim);

    let kind = st.popup.as_ref().map(|p| p.kind).unwrap_or("cal");
    match kind {
        "cal" => draw_cal_popup(cv, fonts, zones, st, w),
        "sound" => draw_sound_popup(cv, fonts, zones, st, w),
        _ => {}
    }
}

fn draw_cal_popup(cv: &mut Canvas<'_>, fonts: &mut Fonts, zones: &mut Zones, st: &State, w: i32) {
    let t = &st.set.theme;
    let (year, month) = st
        .popup
        .as_ref()
        .map(|p| (p.cal_year, p.cal_month))
        .unwrap_or((st.clock.year, st.clock.month));
    let (ascent, line_h) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);

    let prev_r = Rect { x: 12, y: 12, w: 24, h: 24 };
    let next_r = Rect { x: w - 36, y: 12, w: 24, h: 24 };
    cv.rounded_rect(prev_r.x, prev_r.y, prev_r.w, prev_r.h, 4, t.bg);
    cv.rounded_rect(next_r.x, next_r.y, next_r.w, next_r.h, 4, t.bg);
    cv.blit_icon_1bit(prev_r.x + 6, prev_r.y + 6, &icons::CHEVRON_LEFT, t.text);
    cv.blit_icon_1bit(next_r.x + 6, next_r.y + 6, &icons::CHEVRON_RIGHT, t.text);
    zones.push(0, prev_r, Act::CalPrevMonth);
    zones.push(0, next_r, Act::CalNextMonth);

    let mut header = StackStr::<24>::new();
    let _ = write!(header, "{} {}", month_name(month), year);
    let hw = fonts.measure_text(header.as_str(), st.set.font_px, cv.scale, st.set.pixel_font);
    let hx = (w - hw) / 2;
    let hy = 12 + (24 - line_h) / 2 + ascent;
    fonts.draw_text(cv, header.as_str(), hx, hy, st.set.font_px, st.set.pixel_font, t.text);

    let col_w = 32;
    let x0 = (w - col_w * 7) / 2;
    let weekdays = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
    for (col, wd) in weekdays.iter().enumerate() {
        let tw = fonts.measure_text(wd, st.set.font_px, cv.scale, st.set.pixel_font);
        let tx = x0 + (col as i32) * col_w + (col_w - tw) / 2;
        fonts.draw_text(cv, wd, tx, 42 + ascent, st.set.font_px, st.set.pixel_font, t.dim);
    }

    let first_col = i32::from(first_weekday_mon0(year, month));
    let total_days = days_in_month(year, month);
    for day in 1..=total_days {
        let idx = first_col + i32::from(day - 1);
        let col = idx % 7;
        let row = idx / 7;
        let cell_x = x0 + col * col_w;
        let cell_y = 64 + row * 24;

        let is_today = year == st.clock.year && month == st.clock.month && day == st.clock.day;
        let fg = if is_today {
            cv.rounded_rect(cell_x + 2, cell_y, col_w - 4, 22, 4, t.accent);
            t.bg
        } else if col >= 5 {
            t.dim
        } else {
            t.text
        };

        let mut dstr = StackStr::<4>::new();
        let _ = write!(dstr, "{day}");
        let dw = fonts.measure_text(dstr.as_str(), st.set.font_px, cv.scale, st.set.pixel_font);
        fonts.draw_text(
            cv,
            dstr.as_str(),
            cell_x + (col_w - dw) / 2,
            cell_y + (22 - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            fg,
        );
    }
}

fn draw_sound_popup(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &mut State,
    w: i32,
) {
    let t = st.set.theme;
    let (ascent, line_h) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);

    // Mute button
    let mute_r = Rect { x: 12, y: 12, w: 86, h: 24 };
    cv.rounded_rect(mute_r.x, mute_r.y, mute_r.w, mute_r.h, 4, t.bg);
    let icon = pick_vol_icon(&st.vol);
    let icon_col = if st.vol.muted { t.err } else { t.accent };
    cv.blit_icon_1bit(mute_r.x + 6, mute_r.y + 6, icon, icon_col);
    let mute_lbl = if st.vol.muted { "Muted" } else { "Mute" };
    fonts.draw_text(
        cv,
        mute_lbl,
        mute_r.x + 22,
        mute_r.y + (mute_r.h - line_h) / 2 + ascent,
        st.set.font_px,
        st.set.pixel_font,
        if st.vol.muted { t.err } else { t.text },
    );
    zones.push(0, mute_r, Act::VolMute);

    // Volume % label
    let mut pct_s = StackStr::<8>::new();
    let _ = write!(pct_s, "{}%", st.vol.value);
    let pw = fonts.measure_text(pct_s.as_str(), st.set.font_px, cv.scale, st.set.pixel_font);
    fonts.draw_text(
        cv,
        pct_s.as_str(),
        w - 12 - pw,
        12 + (24 - line_h) / 2 + ascent,
        st.set.font_px,
        st.set.pixel_font,
        t.text,
    );

    // Slider track
    let track_r = Rect { x: 12, y: 46, w: w - 24, h: 12 };
    let hit_r = Rect { x: 12, y: 40, w: w - 24, h: 24 };
    if let Some(p) = st.popup.as_mut() {
        p.slider_rect = Some(track_r);
    }
    cv.rounded_rect(track_r.x, track_r.y, track_r.w, track_r.h, 4, t.bg);
    let fill_pct = i32::from(st.vol.value.min(100));
    let fill_w = (track_r.w * fill_pct / 100).max(if fill_pct > 0 { 4 } else { 0 });
    let fill_col = if st.vol.muted {
        t.dim
    } else if st.vol.value > 100 {
        t.warn
    } else {
        t.accent
    };
    if fill_w > 0 {
        cv.rounded_rect(track_r.x, track_r.y, fill_w, track_r.h, 4, fill_col);
    }
    let knob_x = (track_r.x + fill_w - 3).clamp(track_r.x, track_r.x + track_r.w - 6);
    cv.rounded_rect(knob_x, track_r.y - 2, 6, track_r.h + 4, 2, t.text);
    zones.push(0, hit_r, Act::VolSet(st.vol.value));

    // Sink list
    let mut y = SOUND_TOP_H;
    if st.vol.sinks.is_empty() {
        fonts.draw_text(
            cv,
            "No output sinks",
            12,
            y + (SINK_ROW_H - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            t.dim,
        );
        return;
    }

    for sink in &st.vol.sinks {
        let row_r = Rect { x: 12, y, w: w - 24, h: SINK_ROW_H - 2 };
        if sink.is_default {
            cv.rounded_rect(row_r.x, row_r.y, row_r.w, row_r.h, 4, t.bg);
            cv.blit_icon_1bit(row_r.x + 4, row_r.y + 6, &icons::SINK_CHECK, t.ok);
        }

        let text_x = row_r.x + 20;
        let max_tw = (row_r.w - 24).max(20);
        let mut label = StackStr::<48>::new();
        let src = if sink.desc.is_empty() { sink.name.as_str() } else { sink.desc.as_str() };
        for (idx, ch) in src.char_indices() {
            let end = idx + ch.len_utf8();
            if end > 44 {
                let _ = label.write_str("...");
                break;
            }
            if fonts.measure_text(&src[..end], st.set.font_px, cv.scale, st.set.pixel_font) > max_tw
            {
                let _ = label.write_str("...");
                break;
            }
            let _ = label.write_char(ch);
        }

        fonts.draw_text(
            cv,
            label.as_str(),
            text_x,
            row_r.y + (row_r.h - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            if sink.is_default { t.text } else { t.dim },
        );
        zones.push(0, row_r, Act::SinkSelect(sink.name.clone()));
        y += SINK_ROW_H;
    }
}

pub fn slider_pct_from_x(track: Rect, pointer_x: f64) -> u8 {
    if track.w <= 0 {
        return 0;
    }
    let rel = (pointer_x - f64::from(track.x)) / f64::from(track.w);
    (rel.clamp(0.0, 1.0) * 100.0).round() as u8
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::{
        config::Settings,
        msg::{AudioSink, Clock, Vol},
    };

    const TEST_FONT: &str = "/usr/share/fonts/TTF/DejaVuSansMono.ttf";

    #[test]
    fn calendar_math_and_leap_years() {
        assert!(is_leap_year(2000));
        assert!(!is_leap_year(1900));
        assert!(is_leap_year(2024));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        // 2026-12-01 is a Tuesday (Mon=0 -> 1)
        assert_eq!(first_weekday_mon0(2026, 12), 1);
        assert_eq!(step_month(2026, 1, -1), (2025, 12));
        assert_eq!(step_month(2026, 12, 1), (2027, 1));
    }

    #[test]
    fn draws_cal_and_sound_popups_cleanly() {
        let mut fonts = Fonts::load(TEST_FONT, &[]);
        let mut st = State {
            set: Settings::default(),
            clock: Clock { year: 2026, month: 12, day: 16, weekday: 3, h: 23, m: 10, s: 0 },
            bat: None,
            cpu: None,
            vol: Vol {
                value: 45,
                muted: false,
                sink: "s1".into(),
                sinks: vec![
                    AudioSink {
                        name: "s1".into(),
                        desc: "Built-in Audio".into(),
                        is_default: true,
                    },
                    AudioSink { name: "s2".into(), desc: "HDMI Output".into(), is_default: false },
                ],
            },
            vol_known: true,
            ws: Vec::new(),
            titles: HashMap::new(),
            popup: None,
            osd: None,
            #[cfg(feature = "tray")]
            tray: Vec::new(),
        };

        let (cw, ch) = popup_size("cal", &st);
        let mut buf = vec![0u8; (cw * ch * 4) as usize];
        let mut cv = Canvas::new(&mut buf, cw, ch, 1, false).unwrap();
        let mut zones = Zones::new();
        draw_popup(&mut cv, &mut fonts, &mut zones, &mut st, cw, ch);
        assert_eq!(zones.hit((20.0, 20.0)), Some(&Act::CalPrevMonth));
        assert_eq!(zones.hit((f64::from(cw - 20), 20.0)), Some(&Act::CalNextMonth));

        let (sw, sh) = popup_size("sound", &st);
        assert!(sh > SOUND_TOP_H + SINK_ROW_H);
        let mut sbuf = vec![0u8; (sw * sh * 4) as usize];
        let mut scv = Canvas::new(&mut sbuf, sw, sh, 1, false).unwrap();
        // Need dummy popup state for slider_rect capture; test via draw_sound_popup directly
        st.popup = None;
        draw_sound_popup(&mut scv, &mut fonts, &mut zones, &mut st, sw);
        assert_eq!(zones.hit((20.0, 20.0)), Some(&Act::VolMute));
        assert_eq!(
            zones.hit((30.0, f64::from(SOUND_TOP_H + 8))),
            Some(&Act::SinkSelect("s1".into()))
        );
    }
}
