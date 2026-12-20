//! `sunset` — an on/off chip that owns the lifetime of an external gamma daemon (`wlsunset` by
//! default, see `Settings::sunset`).
//!
//! The bar deliberately does not implement `wlr-gamma-control` itself: it would need a per-output
//! LUT that has to be re-applied on every mode change and hotplug. The chip just spawns the daemon
//! on a left click and sends it `SIGTERM` (which restores the untouched ramp) on the next one.
//! A right click cycles between sun-following and forced-night.

use crate::{
    font::Fonts,
    icons,
    modules::{draw_toggle_chip, toggle_off_ink, Module, Ui, TOGGLE_BOX},
    msg::{Act, Rect, State},
};

pub struct SunsetMod;

impl Module for SunsetMod {
    const ID: &'static str = "sunset";

    fn measure(_st: &State, _out_name: &str, _f: &Fonts, _scale: i32, _vertical: bool) -> i32 {
        TOGGLE_BOX
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, _vertical: bool) {
        let on = st.toggles.sunset;
        ui.zones.push(ui.slot, r, Act::SunsetToggle);
        let t = &st.set.theme;
        // Forced night borrows the warm token so the two live modes stay distinguishable without a
        // second glyph; idle falls back to the shared dim ink.
        let ink = if !on {
            toggle_off_ink(st)
        } else if st.toggles.sunset_night {
            t.warn
        } else {
            t.text
        };
        let icon = if on { &icons::ICON_SUNSET_ON } else { &icons::ICON_SUNSET_OFF };
        draw_toggle_chip(ui, st, r, on, icon, ink);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::{
        canvas::Canvas,
        config::Settings,
        msg::{Clock, SysHistory, Toggles},
        zones::Zones,
    };

    const BAR_H: i32 = 34;

    fn state(sunset: bool, night: bool) -> State {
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
            vol: Default::default(),
            vol_known: false,
            toggles: Toggles { sunset, sunset_night: night, ..Toggles::default() },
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

    fn render(st: &State) -> (Vec<u8>, i32, Zones) {
        let (w, h) = (TOGGLE_BOX, BAR_H);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut fonts = Fonts::new();
        let mut zones = Zones::new();
        {
            let mut cv = Canvas::new(&mut buf, w, h, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            SunsetMod::draw(&mut ui, st, "eDP-1", Rect { x: 0, y: 0, w, h }, false);
        }
        (buf, w, zones)
    }

    fn rgb(argb: u32) -> [u8; 3] {
        [(argb >> 16) as u8, (argb >> 8) as u8, argb as u8]
    }

    fn px(buf: &[u8], w: i32, x: i32, y: i32) -> [u8; 3] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i + 2], buf[i + 1], buf[i]]
    }

    fn box_top() -> i32 {
        (BAR_H - TOGGLE_BOX) / 2
    }

    #[test]
    fn measures_the_same_box_as_the_caffeine_chip() {
        let st = state(false, false);
        assert_eq!(SunsetMod::measure(&st, "eDP-1", &Fonts::new(), 1, false), TOGGLE_BOX);
        assert_eq!(SunsetMod::measure(&st, "eDP-1", &Fonts::new(), 1, true), TOGGLE_BOX);
    }

    #[test]
    fn chip_is_a_square_centred_in_the_module_rect() {
        let off = state(false, false);
        let (buf, w, zones) = render(&off);
        assert_eq!(px(&buf, w, 0, 0), rgb(off.set.theme.bg));
        assert_eq!(px(&buf, w, 0, BAR_H - 1), rgb(off.set.theme.bg));
        assert_eq!(px(&buf, w, 0, box_top()), rgb(off.set.theme.border));
        assert_eq!(px(&buf, w, 0, box_top() + TOGGLE_BOX - 1), rgb(off.set.theme.border));
        assert_eq!(zones.hit((1.0, 1.0)), Some(&Act::SunsetToggle));
    }

    #[test]
    fn frame_lights_up_and_the_ink_marks_a_forced_night() {
        let auto = state(true, false);
        let (buf, w, _) = render(&auto);
        assert_eq!(px(&buf, w, 0, box_top()), rgb(auto.set.theme.accent));

        // Forced night paints the sun in the warm token, the auto mode in plain text.
        let warm = rgb(auto.set.theme.warn);
        let band = |buf: &[u8]| {
            (1..TOGGLE_BOX - 1).any(|x| {
                (box_top() + 1..box_top() + TOGGLE_BOX - 1).any(|y| px(buf, w, x, y) == warm)
            })
        };
        assert!(!band(&buf));

        let night = state(true, true);
        let (night_buf, _, _) = render(&night);
        assert!(band(&night_buf));
    }
}
