//! `caffeine` — an on/off chip that holds a `zwp_idle_inhibitor_v1` on the bar surface.
//!
//! The inhibitor is the whole feature: while it exists the compositor stops reporting idleness, so
//! `hypridle` / `swayidle` never reach their lock, DPMS or suspend timers. Nothing is spawned and
//! nothing is polled, which keeps the bar at two threads whether the chip is lit or not.

use crate::{
    font::Fonts,
    icons,
    modules::{draw_toggle_chip, toggle_off_ink, Module, Ui, TOGGLE_BOX},
    msg::{Act, Rect, State},
};

pub struct CaffeineMod;

/// Only shown once the compositor exposed `zwp_idle_inhibit_manager_v1` (niri and Hyprland both
/// do); otherwise the chip would be a dead button, so it collapses like a missing battery.
pub fn is_supported(st: &State) -> bool {
    st.idle_inhibit
}

impl Module for CaffeineMod {
    const ID: &'static str = "caffeine";

    fn measure(st: &State, _out_name: &str, _f: &Fonts, _scale: i32, _vertical: bool) -> i32 {
        if is_supported(st) {
            TOGGLE_BOX
        } else {
            0
        }
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, _vertical: bool) {
        if !is_supported(st) {
            return;
        }
        let on = st.toggles.caffeine;
        ui.zones.push(ui.slot, r, Act::CaffeineToggle);
        let t = &st.set.theme;
        let ink = if on { t.accent } else { toggle_off_ink(st) };
        let icon = if on { &icons::ICON_CAF_ON } else { &icons::ICON_CAF_OFF };
        draw_toggle_chip(ui, st, r, on, icon, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::Canvas, modules::TOGGLE_PAD, msg::Toggles, zones::Zones};

    /// A horizontal bar hands each module the full bar thickness; the chip must centre inside it.
    const BAR_H: i32 = 34;

    fn state(caffeine: bool, supported: bool) -> State {
        State {
            toggles: Toggles { caffeine, ..Toggles::default() },
            idle_inhibit: supported,
            ..State::default()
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
            CaffeineMod::draw(&mut ui, st, "eDP-1", Rect { x: 0, y: 0, w, h }, false);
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
    fn collapses_when_the_compositor_has_no_idle_inhibit() {
        let st = state(false, false);
        assert_eq!(CaffeineMod::measure(&st, "eDP-1", &Fonts::new(), 1, false), 0);
        assert_eq!(CaffeineMod::measure(&st, "eDP-1", &Fonts::new(), 1, true), 0);
    }

    #[test]
    fn measures_the_fixed_chip_box_in_both_orientations() {
        let st = state(false, true);
        assert_eq!(CaffeineMod::measure(&st, "eDP-1", &Fonts::new(), 1, false), TOGGLE_BOX);
        assert_eq!(CaffeineMod::measure(&st, "eDP-1", &Fonts::new(), 1, true), TOGGLE_BOX);
        assert_eq!(TOGGLE_BOX, 22);
    }

    #[test]
    fn chip_is_a_square_centred_in_the_module_rect() {
        let off = state(false, true);
        let (buf, w, _) = render(&off);
        // The bar edges stay empty: framing the whole rect left the empty band above/below.
        assert_eq!(px(&buf, w, 0, 0), rgb(off.set.theme.bg));
        assert_eq!(px(&buf, w, 0, BAR_H - 1), rgb(off.set.theme.bg));
        // The frame spans exactly the centred square.
        let top = box_top();
        assert_eq!(px(&buf, w, 0, top), rgb(off.set.theme.border));
        assert_eq!(px(&buf, w, 0, top + TOGGLE_BOX - 1), rgb(off.set.theme.border));
        for y in top + 1..top + TOGGLE_BOX - 1 {
            assert_eq!(px(&buf, w, 0, y), rgb(off.set.theme.border), "left frame at y={y}");
            assert_eq!(px(&buf, w, TOGGLE_BOX - 1, y), rgb(off.set.theme.border));
        }
    }

    #[test]
    fn frame_lights_up_while_the_inhibitor_is_held() {
        let off = state(false, true);
        let (buf, w, _) = render(&off);
        assert_eq!(px(&buf, w, 0, box_top()), rgb(off.set.theme.border));

        let on = state(true, true);
        let (buf, w, _) = render(&on);
        assert_eq!(px(&buf, w, 0, box_top()), rgb(on.set.theme.accent));
    }

    #[test]
    fn art_switches_with_the_state_and_stays_inside_the_pad() {
        let mut off = state(false, true);
        off.set.theme = crate::config::Theme::vesper();
        let (buf, w, zones) = render(&off);
        let accent = rgb(off.set.theme.accent);
        let text = rgb(off.set.theme.text);
        let lo = 1 + TOGGLE_PAD;
        let band = |buf: &[u8], color: [u8; 3]| {
            (lo..TOGGLE_BOX - lo).any(|x| {
                (box_top() + lo..box_top() + TOGGLE_BOX - lo).any(|y| px(buf, w, x, y) == color)
            })
        };
        assert!(!band(&buf, accent));

        let mut on = state(true, true);
        on.set.theme = crate::config::Theme::vesper();
        let (on_buf, _, _) = render(&on);
        assert!(band(&on_buf, accent));
        assert!(!band(&on_buf, text));

        assert_eq!(zones.hit((1.0, 1.0)), Some(&Act::CaffeineToggle));
    }
}
