//! Calendar panel (`cal`, 248x216).

use std::fmt::Write as _;

use crate::{
    canvas::Canvas,
    font::Fonts,
    icons,
    modules::StackStr,
    msg::{Act, Rect, State},
    zones::Zones,
};

pub const CAL_W: i32 = 248;
pub const CAL_H: i32 = 216;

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
        1 => "JANUARY",
        2 => "FEBRUARY",
        3 => "MARCH",
        4 => "APRIL",
        5 => "MAY",
        6 => "JUNE",
        7 => "JULY",
        8 => "AUGUST",
        9 => "SEPTEMBER",
        10 => "OCTOBER",
        11 => "NOVEMBER",
        12 => "DECEMBER",
        _ => "???",
    }
}

pub(super) fn draw_cal_popup(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &State,
    w: i32,
) {
    let t = &st.set.theme;
    let (year, month) = st
        .popup
        .as_ref()
        .map(|p| (p.cal_year, p.cal_month))
        .unwrap_or((st.clock.year, st.clock.month));
    let (ascent, line_h) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);

    let mut header = StackStr::<24>::new();
    let _ = write!(header, "{} {}", month_name(month), year);
    let hy = 12 + (20 - line_h) / 2 + ascent;
    fonts.draw_text(cv, header.as_str(), 16, hy, st.set.font_px, st.set.pixel_font, t.accent);

    // Subtle month step controls on the right side of header
    let prev_r = Rect { x: w - 48, y: 12, w: 18, h: 20 };
    let next_r = Rect { x: w - 26, y: 12, w: 18, h: 20 };
    cv.blit_icon_1bit(prev_r.x + 3, prev_r.y + 4, &icons::CHEVRON_LEFT, t.dim);
    cv.blit_icon_1bit(next_r.x + 3, next_r.y + 4, &icons::CHEVRON_RIGHT, t.dim);
    zones.push(0, prev_r, Act::CalPrevMonth);
    zones.push(0, next_r, Act::CalNextMonth);

    // 1px hairline divider below header
    cv.rect(12, 38, w - 24, 1, t.border);

    let col_w = 30;
    let x0 = (w - col_w * 7) / 2;
    let weekdays = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    for (col, wd) in weekdays.iter().enumerate() {
        let tw = fonts.measure_text(wd, st.set.font_px, cv.scale, st.set.pixel_font);
        let tx = x0 + (col as i32) * col_w + (col_w - tw) / 2;
        fonts.draw_text(cv, wd, tx, 48 + ascent, st.set.font_px, st.set.pixel_font, t.dim);
    }

    let first_col = i32::from(first_weekday_mon0(year, month));
    let total_days = days_in_month(year, month);
    for day in 1..=total_days {
        let idx = first_col + i32::from(day - 1);
        let col = idx % 7;
        let row = idx / 7;
        let cell_x = x0 + col * col_w;
        let cell_y = 68 + row * 23;

        let is_today = year == st.clock.year && month == st.clock.month && day == st.clock.day;
        let fg = if is_today {
            cv.rect(cell_x + 2, cell_y, col_w - 4, 21, t.accent);
            t.contrast_ink(t.accent)
        } else if col >= 5 {
            t.dim
        } else {
            t.accent
        };

        let mut dstr = StackStr::<4>::new();
        let _ = write!(dstr, "{day}");
        let dw = fonts.measure_text(dstr.as_str(), st.set.font_px, cv.scale, st.set.pixel_font);
        fonts.draw_text(
            cv,
            dstr.as_str(),
            cell_x + (col_w - dw) / 2,
            cell_y + (21 - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            fg,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
