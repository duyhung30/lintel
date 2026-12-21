//! Weather panel (`wx`, 280x266).

use std::fmt::Write as _;

use crate::{canvas::Canvas, font::Fonts, icons, modules::StackStr, msg::State};

pub const WX_W: i32 = 280;
pub const WX_H: i32 = 266;

const WX_PX: u32 = 10; // 3x5 font at 2x
const WX_HERO_PX: u32 = 20; // 3x5 font at 4x
const WX_INNER_X: i32 = 12;
const WX_INNER_W: i32 = 256;
const WX_RIGHT: i32 = 268;

fn weekday_label(weekday: u8) -> &'static str {
    match weekday {
        0 => "T2",
        1 => "T3",
        2 => "T4",
        3 => "T5",
        4 => "T6",
        5 => "T7",
        _ => "CN",
    }
}

fn wx_text(cv: &mut Canvas<'_>, fonts: &mut Fonts, s: &str, x: i32, top: i32, px: u32, col: u32) {
    let (ascent, _) = fonts.line_metrics(px, cv.scale, true);
    fonts.draw_text(cv, s, x, top + ascent, px, true, col);
}

fn wx_text_right(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    s: &str,
    right: i32,
    top: i32,
    px: u32,
    col: u32,
) {
    let w = fonts.measure_text(s, px, cv.scale, true);
    wx_text(cv, fonts, s, right - w, top, px, col);
}

fn wx_text_center(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    s: &str,
    cx: i32,
    top: i32,
    px: u32,
    col: u32,
) {
    let w = fonts.measure_text(s, px, cv.scale, true);
    wx_text(cv, fonts, s, cx - w / 2, top, px, col);
}

fn draw_l_notches(cv: &mut Canvas<'_>, x: i32, y: i32, w: i32, h: i32, col: u32) {
    let (r, b) = (x + w - 1, y + h - 1);
    cv.rect(x, y, 3, 1, col);
    cv.rect(x, y, 1, 3, col);
    cv.rect(r - 2, y, 3, 1, col);
    cv.rect(r, y, 1, 3, col);
    cv.rect(x, b, 3, 1, col);
    cv.rect(x, b - 2, 1, 3, col);
    cv.rect(r - 2, b, 3, 1, col);
    cv.rect(r, b - 2, 1, 3, col);
}

pub(super) fn draw_wx_popup(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, w: i32) {
    let t = &st.set.theme;
    let wx = st.wx;

    // Shell: halo + panel + frame + notches.
    cv.rect(0, 0, w, WX_H, t.bg);
    cv.rect(2, 2, WX_W - 4, WX_H - 4, t.panel);
    cv.outline(2, 2, WX_W - 4, WX_H - 4, 1, t.border);
    draw_l_notches(cv, 2, 2, WX_W - 4, WX_H - 4, t.border);

    // Header: city on the left, freshness on the right.
    cv.rect(3, 3, WX_W - 6, 22, t.panel);
    cv.rect(3, 25, WX_W - 6, 1, t.border);
    let city_raw = crate::weather::city_label(&st.set.weather.city);
    let end = city_raw.iter().rposition(|&b| b != b' ').map_or(0, |i| i + 1);
    let city = std::str::from_utf8(&city_raw[..end]).unwrap_or("?");
    wx_text(cv, fonts, city, WX_INNER_X, 9, WX_PX, t.accent);
    let mut stamp = StackStr::<16>::new();
    match wx {
        Some(snap) if !snap.offline => {
            let _ = write!(stamp, "UPD {:02}:{:02}", snap.updated_hhmm.0, snap.updated_hhmm.1);
            wx_text_right(cv, fonts, stamp.as_str(), WX_RIGHT, 9, WX_PX, t.dim);
        }
        _ => wx_text_right(cv, fonts, "OFFLINE", WX_RIGHT, 9, WX_PX, t.err),
    }

    // Hero block: icon tile + temperature + condition line.
    cv.rect(12, 34, 39, 39, t.panel);
    cv.outline(12, 34, 39, 39, 1, t.border);
    let hero_icon = crate::modules::weather::wx_icon_bitmap(wx.map(|s| s.icon));
    icons::draw_icon_9x9_canvas(cv, 18, 40, hero_icon, 3, t.accent);

    let mut buf = StackStr::<12>::new();
    match wx {
        Some(snap) => {
            let _ = write!(buf, "{}°C", snap.temp_c);
        }
        None => {
            let _ = write!(buf, "--°C");
        }
    }
    wx_text(cv, fonts, buf.as_str(), 60, 36, WX_HERO_PX, t.accent);

    let cond = wx.map_or("NO DATA", |s| s.cond);
    wx_text(cv, fonts, cond, 60, 62, WX_PX, t.dim);
    let mut feels = StackStr::<14>::new();
    match wx {
        Some(snap) => {
            let _ = write!(feels, "FEELS {}°", snap.feels_c);
        }
        None => {
            let _ = write!(feels, "FEELS --°");
        }
    }
    wx_text_right(cv, fonts, feels.as_str(), WX_RIGHT, 62, WX_PX, t.dim);

    // HUM / WIND / RAIN tiles.
    let cells = [("HUM", 0u8, 12), ("WIND", 1, 99), ("RAIN", 2, 186)];
    for (label, kind, x) in cells {
        let hot = kind == 2 && wx.is_some_and(|s| s.rain_pct >= 50);
        let border = if hot { t.accent } else { t.border };
        cv.rect(x, 80, 81, 28, t.panel);
        cv.outline(x, 80, 81, 28, 1, border);
        wx_text_center(cv, fonts, label, x + 40, 84, WX_PX, t.dim);
        let mut v = StackStr::<10>::new();
        let _ = match (kind, wx) {
            (0, Some(s)) => write!(v, "{}%", s.humidity),
            (1, Some(s)) => write!(v, "{} KM", s.wind_kmh),
            (2, Some(s)) => write!(v, "{}%", s.rain_pct),
            (0, None) => write!(v, "--%"),
            (1, None) => write!(v, "-- KM"),
            _ => write!(v, "--%"),
        };
        let col = if hot { t.accent } else { t.text };
        wx_text_center(cv, fonts, v.as_str(), x + 40, 96, WX_PX, col);
    }

    cv.rect(WX_INNER_X, 114, WX_INNER_W, 1, t.border);

    // Five +3h steps; the first column is boxed to mark "now".
    for i in 0..5usize {
        let x = WX_INNER_X + i as i32 * 51;
        let cx = x + 25;
        if i == 0 {
            // Tall enough to enclose the 10px temperature row at y = 155.
            cv.rect(13, 119, 49, 48, t.panel);
            cv.outline(13, 119, 49, 48, 1, t.border);
        }
        let slot = wx.map(|s| s.hourly[i]);
        let mut h = StackStr::<6>::new();
        match slot {
            Some(s) => {
                let _ = write!(h, "{}H", s.hour);
            }
            None => {
                let _ = write!(h, "--H");
            }
        }
        wx_text_center(cv, fonts, h.as_str(), cx, 123, WX_PX, t.dim);
        let icon = crate::modules::weather::wx_icon_bitmap(slot.map(|s| s.icon));
        icons::draw_icon_9x9_canvas(cv, cx - 9, 135, icon, 2, t.text);
        let mut tp = StackStr::<6>::new();
        match slot {
            Some(s) => {
                let _ = write!(tp, "{}°", s.temp_c);
            }
            None => {
                let _ = write!(tp, "--°");
            }
        }
        wx_text_center(cv, fonts, tp.as_str(), cx, 155, WX_PX, t.text);
    }

    cv.rect(WX_INNER_X, 171, WX_INNER_W, 1, t.border);

    // Three day rows with a shared min/max bar.
    let (mut lo_all, mut hi_all) = (0i8, 0i8);
    if let Some(snap) = wx {
        lo_all = snap.daily.iter().map(|d| d.lo_c).min().unwrap_or(0);
        hi_all = snap.daily.iter().map(|d| d.hi_c).max().unwrap_or(0);
    }
    let span = i32::from(hi_all) - i32::from(lo_all);
    let span = span.max(1);
    for (idx, day) in (0..3).map(|i| (i, wx.map(|s| s.daily[i]))) {
        let ry = 179 + idx as i32 * 28;
        cv.rect(WX_INNER_X, ry, WX_INNER_W, 24, t.panel);
        cv.outline(WX_INNER_X, ry, WX_INNER_W, 24, 1, t.border);

        let name = weekday_label(day.map_or(6, |d| d.weekday));
        wx_text(cv, fonts, name, 20, ry + 7, WX_PX, t.text);

        let icon = crate::modules::weather::wx_icon_bitmap(day.map(|d| d.icon));
        icons::draw_icon_9x9_canvas(cv, 46, ry + 3, icon, 2, t.text);

        let mut lo = StackStr::<6>::new();
        let mut hi = StackStr::<6>::new();
        match day {
            Some(d) => {
                let _ = write!(lo, "{}°", d.lo_c);
                let _ = write!(hi, "{}°", d.hi_c);
            }
            None => {
                let _ = write!(lo, "--°");
                let _ = write!(hi, "--°");
            }
        }
        wx_text(cv, fonts, lo.as_str(), 76, ry + 7, WX_PX, t.dim);
        wx_text_right(cv, fonts, hi.as_str(), 262, ry + 7, WX_PX, t.accent);

        // Shared scale bar: the lit span never collapses below 8px.
        let bar_x = 110;
        let bar_w = 112;
        cv.rect(bar_x, ry + 10, bar_w, 4, t.border);
        if let Some(d) = day {
            let x1 = bar_x + (i32::from(d.lo_c) - i32::from(lo_all)) * bar_w / span;
            let mut x2 = bar_x + (i32::from(d.hi_c) - i32::from(lo_all)) * bar_w / span;
            x2 = x2.min(bar_x + bar_w);
            let x1 = x1.min(x2 - 8).max(bar_x);
            let x2 = (x1 + 8).max(x2).min(bar_x + bar_w);
            cv.rect(x1, ry + 10, x2 - x1, 4, t.accent);
            cv.rect(x2 - 2, ry + 9, 2, 6, t.accent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        msg::PopupKind,
        weather::{DailySlot, HourlySlot, WeatherSnapshot, WxIcon},
    };

    use super::super::popup_size;

    fn demo_wx() -> WeatherSnapshot {
        WeatherSnapshot {
            temp_c: 24,
            feels_c: 25,
            humidity: 58,
            wind_kmh: 11,
            rain_pct: 5,
            icon: WxIcon::Clear,
            cond: "CLEAR SKY",
            hourly: [
                HourlySlot { hour: 18, temp_c: 23, icon: WxIcon::Night },
                HourlySlot { hour: 21, temp_c: 21, icon: WxIcon::Night },
                HourlySlot { hour: 0, temp_c: 19, icon: WxIcon::Night },
                HourlySlot { hour: 3, temp_c: 18, icon: WxIcon::Night },
                HourlySlot { hour: 6, temp_c: 18, icon: WxIcon::Cloud },
            ],
            daily: [
                DailySlot { weekday: 4, lo_c: 18, hi_c: 26, icon: WxIcon::Clear },
                DailySlot { weekday: 5, lo_c: 17, hi_c: 24, icon: WxIcon::Cloud },
                DailySlot { weekday: 6, lo_c: 16, hi_c: 21, icon: WxIcon::Rain },
            ],
            updated_hhmm: (17, 31),
            offline: false,
        }
    }

    fn wx_state(wx: Option<WeatherSnapshot>) -> State {
        State { wx, idle_inhibit: true, ..State::default() }
    }

    fn has_color(cv: &Canvas<'_>, x0: i32, y0: i32, x1: i32, y1: i32, col: [u8; 4]) -> bool {
        (y0..y1).any(|y| (x0..x1).any(|x| cv.pixel_at_phys(x, y) == col))
    }

    fn rgba(c: u32) -> [u8; 4] {
        [
            (c & 0xFF) as u8,
            ((c >> 8) & 0xFF) as u8,
            ((c >> 16) & 0xFF) as u8,
            ((c >> 24) & 0xFF) as u8,
        ]
    }

    #[test]
    fn weather_panel_is_280x266_and_draws_data_or_placeholders() {
        let mut fonts = Fonts::new();
        assert_eq!((WX_W, WX_H), (280, 266));
        assert_eq!(weekday_label(4), "T6");
        assert_eq!(weekday_label(6), "CN");

        let st = wx_state(Some(demo_wx()));
        assert_eq!(popup_size(PopupKind::Wx, &st), (WX_W, WX_H));

        let mut buf = vec![0u8; (WX_W * WX_H * 4) as usize];
        let mut cv = Canvas::new(&mut buf, WX_W, WX_H, 1, false).unwrap();
        draw_wx_popup(&mut cv, &mut fonts, &st, WX_W);
        let t = &st.set.theme;
        // 2px halo ring, then the framed panel and its corner notches.
        assert_eq!(cv.pixel_at_phys(0, 0), rgba(t.bg));
        assert_eq!(cv.pixel_at_phys(2, 100), rgba(t.border));
        assert_eq!(cv.pixel_at_phys(2, 2), rgba(t.border));
        // Body stays panel-coloured between the hero and the daily rows.
        assert_eq!(cv.pixel_at_phys(250, 40), rgba(t.panel));
        assert_eq!(cv.pixel_at_phys(105, 182), rgba(t.panel));
        // The "now" hourly column is boxed.
        assert_eq!(cv.pixel_at_phys(13, 119), rgba(t.border));
        // Shared min/max bar: lit span over a dim track, plus the 2x6 tip.
        assert_eq!(cv.pixel_at_phys(120, 191), rgba(t.border));
        assert_eq!(cv.pixel_at_phys(165, 191), rgba(t.accent));
        assert_eq!(cv.pixel_at_phys(220, 188), rgba(t.accent));

        // No data yet: the header falls back to OFFLINE instead of a timestamp.
        let mut empty = wx_state(None);
        empty.set.weather.city = "KYOTO".into();
        let mut buf2 = vec![0u8; (WX_W * WX_H * 4) as usize];
        let mut cv2 = Canvas::new(&mut buf2, WX_W, WX_H, 1, false).unwrap();
        draw_wx_popup(&mut cv2, &mut fonts, &empty, WX_W);
        assert!(has_color(&cv2, 150, 9, WX_RIGHT, 19, rgba(t.err)));
        assert!(!has_color(&cv2, 150, 9, WX_RIGHT, 19, rgba(t.dim)));

        // Heavy rain lights the RAIN tile border and value in accent.
        let mut wet = demo_wx();
        wet.rain_pct = 55;
        let wet_st = wx_state(Some(wet));
        let mut buf3 = vec![0u8; (WX_W * WX_H * 4) as usize];
        let mut cv3 = Canvas::new(&mut buf3, WX_W, WX_H, 1, false).unwrap();
        draw_wx_popup(&mut cv3, &mut fonts, &wet_st, WX_W);
        assert_eq!(cv3.pixel_at_phys(186, 80), rgba(t.accent));
        assert_eq!(cv3.pixel_at_phys(12, 80), rgba(t.border));
    }
}
