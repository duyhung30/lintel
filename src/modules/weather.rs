//! `weather` — the bar pill: a 54x22 framed box with a 9x9 weather icon and the current
//! temperature. Left click toggles the `wx` panel, right/middle click forces a refresh.

use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{Module, StackStr, Ui},
    msg::{Act, Rect, State},
    weather::WxIcon,
};

pub struct WeatherMod;

const PILL_W: i32 = 54;
const PILL_H: i32 = 22;
const ICON_SCALE: i32 = 2;
const ICON_BOX: i32 = 9 * ICON_SCALE;
const ICON_X: i32 = 5;
const TEMP_X: i32 = 27;
const V_GAP: i32 = 2;

pub fn wx_icon_bitmap(icon: Option<WxIcon>) -> &'static [u16; 9] {
    match icon {
        Some(WxIcon::Clear) => &icons::ICON_WX_CLEAR,
        Some(WxIcon::Rain) => &icons::ICON_WX_RAIN,
        Some(WxIcon::Storm) => &icons::ICON_WX_STORM,
        Some(WxIcon::Night) => &icons::ICON_WX_NIGHT,
        Some(WxIcon::Cloud) | None => &icons::ICON_WX_CLOUD,
    }
}

fn temp_label(st: &State) -> StackStr<6> {
    let mut s = StackStr::<6>::new();
    match st.wx {
        Some(w) => {
            let _ = write!(s, "{}°", w.temp_c);
        }
        None => {
            let _ = write!(s, "--°");
        }
    }
    s
}

impl Module for WeatherMod {
    const ID: &'static str = "weather";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        if !st.set.weather.is_configured() {
            return 0;
        }
        if vertical {
            let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
            return ICON_BOX + V_GAP + line_h;
        }
        PILL_W
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        if !st.set.weather.is_configured() {
            return;
        }
        let t = &st.set.theme;
        let open = st.popup.as_ref().is_some_and(|p| p.kind == "wx");
        // Icon keeps the pill's foreground; the temperature sits one step darker so the glyphs
        // never compete with the icon.
        let (frame, icon_col, temp_col) =
            if open { (t.accent, t.accent, t.dim) } else { (t.border, t.text, t.dim) };
        let label = temp_label(st);
        let icon = wx_icon_bitmap(st.wx.map(|w| w.icon));
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);

        if vertical {
            let ix = r.x + (r.w - ICON_BOX) / 2;
            let tmp_w =
                ui.fonts.measure_text(label.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            icons::draw_icon_9x9_canvas(ui.cv, ix, r.y, icon, ICON_SCALE, icon_col);
            ui.fonts.draw_text(
                ui.cv,
                label.as_str(),
                r.x + (r.w - tmp_w) / 2,
                r.y + ICON_BOX + V_GAP + ascent,
                st.set.font_px,
                st.set.pixel_font,
                temp_col,
            );
            ui.zones.push(ui.slot, r, Act::PopupToggle("wx"));
            return;
        }

        // Framed pill: theme panel with a border that lights up to `accent` while open.
        let h = PILL_H.min(r.h - 4).max(18);
        let y = r.y + (r.h - h) / 2;
        ui.cv.rect(r.x, y, PILL_W, h, t.panel);
        ui.cv.outline(r.x, y, PILL_W, h, 1, frame);
        icons::draw_icon_9x9_canvas(
            ui.cv,
            r.x + ICON_X,
            y + (h - ICON_BOX) / 2,
            icon,
            ICON_SCALE,
            icon_col,
        );
        ui.fonts.draw_text(
            ui.cv,
            label.as_str(),
            r.x + TEMP_X,
            y + (h - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            temp_col,
        );
        ui.zones.push(ui.slot, Rect { x: r.x, y: r.y, w: PILL_W, h: r.h }, Act::PopupToggle("wx"));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::{
        canvas::Canvas,
        config::Settings,
        msg::{Clock, SysHistory, Vol},
        zones::Zones,
    };

    fn state() -> State {
        State {
            set: Settings::default(),
            clock: Clock::default(),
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
            popup: None,
            osd: None,
            wx: None,
            #[cfg(feature = "tray")]
            tray_open: false,
            #[cfg(feature = "tray")]
            tray: Vec::new(),
        }
    }

    #[test]
    fn pill_is_54_wide_and_registers_a_toggle_zone() {
        let mut fonts = Fonts::new();
        let st = state();
        assert_eq!(WeatherMod::measure(&st, "eDP-1", &fonts, 1, false), 54);

        let mut buf = vec![0u8; (200 * 34 * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 200, 34, 1, true).unwrap();
        let mut zones = Zones::new();
        let r = Rect { x: 10, y: 0, w: 54, h: 34 };
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            WeatherMod::draw(&mut ui, &st, "eDP-1", r, false);
        }
        assert!(matches!(zones.hit((30.0, 17.0)), Some(Act::PopupToggle("wx"))));
        // Pill frame uses the theme border while the panel is closed.
        let t = &st.set.theme;
        assert_eq!(cv.pixel_at_phys(10, 6), rgba(t.border));
        assert_eq!(cv.pixel_at_phys(20, 17), rgba(t.panel));
    }

    #[test]
    fn icon_keeps_the_foreground_and_the_temperature_is_darker() {
        let mut fonts = Fonts::new();
        let st = state();
        let t = &st.set.theme;
        let mut buf = vec![0u8; (200 * 34 * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 200, 34, 1, true).unwrap();
        let mut zones = Zones::new();
        let r = Rect { x: 10, y: 0, w: 54, h: 34 };
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            WeatherMod::draw(&mut ui, &st, "eDP-1", r, false);
        }
        let hit = |cv: &Canvas<'_>, x0: i32, x1: i32, want: [u8; 4]| {
            (x0..x1).any(|x| (6..28).any(|y| cv.pixel_at_phys(x, y) == want))
        };
        // Icon slot: 18x18 at x + 5.
        assert!(hit(&cv, 15, 33, rgba(t.text)), "icon must stay text-coloured");
        // Temperature glyphs: from x + 27 rightwards, one step darker.
        assert!(hit(&cv, 37, 60, rgba(t.dim)), "temperature must be dim");
        assert!(!hit(&cv, 37, 60, rgba(t.text)), "temperature must not use text colour");
    }

    #[test]
    fn collapses_when_coordinates_are_unset() {
        let fonts = Fonts::new();
        let mut st = state();
        st.set.weather.lat = 0.0;
        st.set.weather.lon = 0.0;
        assert_eq!(WeatherMod::measure(&st, "eDP-1", &fonts, 1, false), 0);
    }

    #[test]
    fn icon_follows_the_snapshot() {
        assert_eq!(wx_icon_bitmap(Some(WxIcon::Storm)), &icons::ICON_WX_STORM);
        assert_eq!(wx_icon_bitmap(Some(WxIcon::Night)), &icons::ICON_WX_NIGHT);
        assert_eq!(wx_icon_bitmap(None), &icons::ICON_WX_CLOUD);
    }

    fn rgba(c: u32) -> [u8; 4] {
        [
            (c & 0xFF) as u8,
            ((c >> 8) & 0xFF) as u8,
            ((c >> 16) & 0xFF) as u8,
            ((c >> 24) & 0xFF) as u8,
        ]
    }
}
