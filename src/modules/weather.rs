//! `weather` — the bar pill: a 54x22 framed box with a 9x9 weather icon and the current
//! temperature. Left click toggles the `wx` panel, right/middle click forces a refresh.

use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{pill_box, Module, StackStr, Ui, STACK_GAP},
    msg::{Act, PopupKind, Rect, State},
    weather::WxIcon,
};

pub struct WeatherMod;

const PILL_W: i32 = 54;
const ICON_SCALE: i32 = 2;
const ICON_BOX: i32 = 9 * ICON_SCALE;
const ICON_X: i32 = 5;
const TEMP_X: i32 = 27;
/// Air between the 1px frame and the art on a vertical bar. Same rule as `TOGGLE_PAD`: the
/// weather glyphs light their outermost column, so anything below 2px reads as spilling over.
const V_PILL_PAD: i32 = 2;
/// Rotated pill: frame + pad + a 18px glyph + pad + frame.
const V_PILL_W: i32 = ICON_BOX + 2 * V_PILL_PAD + 2;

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
            // The same pill, stood on end: frame + pad + 18px glyph + `STACK_GAP` + readout +
            // pad + frame. Same air as `vol`/`backlight`, which use `STACK_GAP` too.
            return ICON_BOX + STACK_GAP + line_h + 2 * V_PILL_PAD + 2;
        }
        PILL_W
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        if !st.set.weather.is_configured() {
            return;
        }
        let t = &st.set.theme;
        let open = st.popup.as_ref().is_some_and(|p| p.kind == PopupKind::Wx);
        // Icon keeps the pill's foreground; the temperature sits one step darker so the glyphs
        // never compete with the icon.
        let (frame, icon_col, temp_col) =
            if open { (t.accent, t.accent, t.dim) } else { (t.border, t.text, t.dim) };
        let label = temp_label(st);
        let icon = wx_icon_bitmap(st.wx.map(|w| w.icon));
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);

        if vertical {
            // Framed pill stood on end: `V_PILL_W` wide, as tall as its own stack, centred in the
            // bar band the way `eq` rotates its 46x22 box.
            let pw = V_PILL_W.min(r.w);
            let ph = ICON_BOX + STACK_GAP + line_h + 2 * V_PILL_PAD + 2;
            let px = r.x + (r.w - pw) / 2;
            let py = r.y + (r.h - ph) / 2;
            ui.cv.rect(px, py, pw, ph, t.panel);
            ui.cv.outline(px, py, pw, ph, 1, frame);

            let ix = px + (pw - ICON_BOX) / 2;
            let iy = py + 1 + V_PILL_PAD;
            let tmp_w =
                ui.fonts.measure_text(label.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            icons::draw_icon_9x9_canvas(ui.cv, ix, iy, icon, ICON_SCALE, icon_col);
            ui.fonts.draw_text(
                ui.cv,
                label.as_str(),
                px + (pw - tmp_w) / 2,
                iy + ICON_BOX + STACK_GAP + ascent,
                st.set.font_px,
                st.set.pixel_font,
                temp_col,
            );
            ui.zones.push(ui.slot, r, Act::PopupToggle(PopupKind::Wx));
            return;
        }

        // Framed pill: theme panel with a border that lights up to `accent` while open.
        let (y, h) = pill_box(r);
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
        ui.zones.push(
            ui.slot,
            Rect { x: r.x, y: r.y, w: PILL_W, h: r.h },
            Act::PopupToggle(PopupKind::Wx),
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
        msg::{Clock, SysHistory, Vol},
        zones::Zones,
    };

    fn state() -> State {
        State {
            set: Settings::default(),
            clock: Clock::default(),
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
        assert!(matches!(zones.hit((30.0, 17.0)), Some(Act::PopupToggle(PopupKind::Wx))));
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
    fn vertical_pill_frames_the_stack_and_keeps_the_gap() {
        let mut fonts = Fonts::new();
        let st = state();
        let line_h = 10; // built-in 3x5 at 2x
        let ph = ICON_BOX + STACK_GAP + line_h + 2 * V_PILL_PAD + 2;
        assert_eq!(WeatherMod::measure(&st, "DP-1", &fonts, 1, true), ph);

        let mut buf = vec![0u8; (34 * ph * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 34, ph, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut zones = Zones::new();
        let r = Rect { x: 0, y: 0, w: 34, h: ph };
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            WeatherMod::draw(&mut ui, &st, "DP-1", r, true);
        }
        let t = &st.set.theme;
        let px = (34 - V_PILL_W) / 2;

        // 1px frame around a panel fill, centred in the bar band like a rotated pill.
        assert_eq!(cv.pixel_at_phys(px, 0), rgba(t.border));
        assert_eq!(cv.pixel_at_phys(px + 1, 1), rgba(t.panel));
        assert_eq!(cv.pixel_at_phys(px + V_PILL_W - 1, ph - 1), rgba(t.border));
        // Left of the frame the bar shows through.
        assert_eq!(cv.pixel_at_phys(px - 1, 5), rgba(t.bg));

        // The `STACK_GAP` band between the 18px bitmap and the readout holds no ink at all.
        let icon_bottom = 1 + V_PILL_PAD + ICON_BOX;
        let band = (px + 1..px + V_PILL_W - 1).all(|x| {
            (icon_bottom..icon_bottom + STACK_GAP).all(|y| cv.pixel_at_phys(x, y) == rgba(t.panel))
        });
        assert!(band, "the icon must not touch the readout");
        let readout = (px + 1..px + V_PILL_W - 1)
            .any(|x| (icon_bottom + STACK_GAP..ph).any(|y| cv.pixel_at_phys(x, y) == rgba(t.dim)));
        assert!(readout, "the readout must sit below the gap");
        assert!(matches!(zones.hit((17.0, 5.0)), Some(Act::PopupToggle(PopupKind::Wx))));
    }

    #[test]
    fn vertical_pill_frame_lights_up_while_the_panel_is_open() {
        let mut fonts = Fonts::new();
        let mut st = state();
        st.popup = Some(crate::modules::test_popup(PopupKind::Wx));
        let ph = WeatherMod::measure(&st, "DP-1", &fonts, 1, true);
        let mut buf = vec![0u8; (34 * ph * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 34, ph, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut zones = Zones::new();
        let r = Rect { x: 0, y: 0, w: 34, h: ph };
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            WeatherMod::draw(&mut ui, &st, "DP-1", r, true);
        }
        let px = (34 - V_PILL_W) / 2;
        assert_eq!(cv.pixel_at_phys(px, 0), rgba(st.set.theme.accent));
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
