use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{
        pill_box, popup_action_for, popup_open_for, Module, StackStr, Ui, PILL_GAP, PILL_PAD_X,
        STACK_GAP, STACK_PAD,
    },
    msg::{Act, Rect, State, Vol},
};

pub struct VolMod;

const ICON_SCALE: i32 = 2;
const ICON_W: i32 = 9 * ICON_SCALE;
const ICON_H: i32 = 9 * ICON_SCALE;

fn format_vol(vol: &Vol) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    let _ = write!(s, "{}%", vol.value);
    s
}

pub fn pick_vol_icon_pct(pct: u8, muted: bool) -> &'static [u16; 9] {
    if muted || pct == 0 {
        &icons::ICON_VOL_MUTE
    } else if pct <= 50 {
        &icons::ICON_VOL_LOW
    } else {
        &icons::ICON_VOL_HIGH
    }
}

pub fn pick_vol_icon(vol: &Vol) -> &'static [u16; 9] {
    pick_vol_icon_pct(vol.value, vol.muted)
}

impl Module for VolMod {
    const ID: &'static str = "vol";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        if vertical {
            let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
            return 2 * STACK_PAD + ICON_H + STACK_GAP + line_h;
        }
        let s = format_vol(&st.vol);
        let tw = f.measure_text(s.as_str(), st.set.font_px, scale, st.set.pixel_font);
        2 * PILL_PAD_X + ICON_W + PILL_GAP + tw
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        let act = popup_action_for(st, Self::ID).unwrap_or(Act::VolChip);
        ui.zones.push(ui.slot, r, act);
        let t = &st.set.theme;
        let icon = pick_vol_icon(&st.vol);
        let (icon_color, text_color) = if st.vol.muted {
            (t.dim, t.dim)
        } else if st.vol.value > 100 {
            (t.warn, t.warn)
        } else {
            (t.text, t.dim)
        };

        let s = format_vol(&st.vol);
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);

        if vertical {
            let ix = r.x + (r.w - ICON_W) / 2;
            let iy = r.y + STACK_PAD;
            icons::draw_icon_9x9_canvas(ui.cv, ix, iy, icon, ICON_SCALE, icon_color);
            let tw = ui.fonts.measure_text(s.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            let tx = r.x + (r.w - tw) / 2;
            ui.fonts.draw_text(
                ui.cv,
                s.as_str(),
                tx,
                iy + ICON_H + STACK_GAP + ascent,
                st.set.font_px,
                st.set.pixel_font,
                text_color,
            );
            return;
        }

        // Framed pill, same 22px box as the weather pill; the frame lights to `accent` while the
        // sound panel is open, which is the only "active" state this chip has.
        let tw = ui.fonts.measure_text(s.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
        let pill_w = 2 * PILL_PAD_X + ICON_W + PILL_GAP + tw;
        let (py, ph) = pill_box(r);
        let frame = if popup_open_for(st, Self::ID) { t.accent } else { t.border };
        ui.cv.rect(r.x, py, pill_w, ph, t.panel);
        ui.cv.outline(r.x, py, pill_w, ph, 1, frame);
        icons::draw_icon_9x9_canvas(
            ui.cv,
            r.x + PILL_PAD_X,
            py + (ph - ICON_H) / 2,
            icon,
            ICON_SCALE,
            icon_color,
        );
        ui.fonts.draw_text(
            ui.cv,
            s.as_str(),
            r.x + PILL_PAD_X + ICON_W + PILL_GAP,
            py + (ph - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            text_color,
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
        msg::{Clock, PopupKind, SysHistory},
    };

    fn mk_vol(value: u8, muted: bool) -> Vol {
        Vol { value, muted, sink: String::new(), sinks: Vec::new() }
    }

    fn render(st: &State) -> (Vec<u8>, i32) {
        let w = VolMod::measure(st, "eDP-1", &Fonts::new(), 1, false);
        let h = 34;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut fonts = Fonts::new();
        let mut zones = crate::zones::Zones::new();
        {
            let mut cv = Canvas::new(&mut buf, w, h, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            VolMod::draw(&mut ui, st, "eDP-1", Rect { x: 0, y: 0, w, h }, false);
        }
        (buf, w)
    }

    fn rgb(argb: u32) -> [u8; 3] {
        [(argb >> 16) as u8, (argb >> 8) as u8, argb as u8]
    }

    fn px(buf: &[u8], w: i32, x: i32, y: i32) -> [u8; 3] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i + 2], buf[i + 1], buf[i]]
    }

    #[test]
    fn pill_is_22px_tall_and_lights_while_the_sound_panel_is_open() {
        let st = base_state(mk_vol(60, false));
        let (buf, w) = render(&st);
        assert_eq!(px(&buf, w, 0, 6), rgb(st.set.theme.border));
        assert_eq!(px(&buf, w, 0, 6 + 21), rgb(st.set.theme.border));
        assert_eq!(px(&buf, w, 0, 0), rgb(st.set.theme.bg));

        let mut st = base_state(mk_vol(60, false));
        st.popup = Some(crate::modules::test_popup(PopupKind::Sound));
        let (buf, w) = render(&st);
        assert_eq!(px(&buf, w, 0, 6), rgb(st.set.theme.accent));
    }

    fn base_state(vol: Vol) -> State {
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
            vol,
            vol_known: true,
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
    fn chip_is_inert_on_the_left_and_mutes_on_the_right() {
        use std::collections::HashMap;

        use crate::{font::Fonts, msg::State, zones::Zones};

        let mut st = State {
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
            vol: mk_vol(60, false),
            vol_known: true,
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
        };
        let mut fonts = Fonts::new();
        let mut zones = Zones::new();
        let mut buf = vec![0u8; (200 * 34 * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 200, 34, 1, true).unwrap();
        let r = Rect { x: 10, y: 0, w: 80, h: 34 };

        // Without a popup mapping the chip carries `VolChip`: no left-click mute.
        st.set.popup.remove("vol");
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            VolMod::draw(&mut ui, &st, "eDP-1", r, false);
        }
        assert_eq!(zones.hit((30.0, 17.0)), Some(&Act::VolChip));

        // With `vol -> sound` the left click opens the panel; the right click still mutes.
        st.set.popup.insert("vol".to_string(), "sound".to_string());
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            VolMod::draw(&mut ui, &st, "eDP-1", r, false);
        }
        assert_eq!(zones.hit((30.0, 17.0)), Some(&Act::PopupToggle(PopupKind::Sound)));
    }

    #[test]
    fn picks_expected_volume_icon_by_level_and_mute() {
        assert_eq!(pick_vol_icon(&mk_vol(60, true)), &icons::ICON_VOL_MUTE);
        assert_eq!(pick_vol_icon(&mk_vol(0, false)), &icons::ICON_VOL_MUTE);
        assert_eq!(pick_vol_icon(&mk_vol(25, false)), &icons::ICON_VOL_LOW);
        assert_eq!(pick_vol_icon(&mk_vol(50, false)), &icons::ICON_VOL_LOW);
        assert_eq!(pick_vol_icon(&mk_vol(51, false)), &icons::ICON_VOL_HIGH);
        assert_eq!(pick_vol_icon(&mk_vol(100, false)), &icons::ICON_VOL_HIGH);
    }
    fn render_vertical(st: &State) -> (Vec<u8>, i32, i32) {
        let mut fonts = Fonts::new();
        let h = VolMod::measure(st, "eDP-1", &fonts, 1, true);
        let w = 34;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut zones = crate::zones::Zones::new();
        {
            let mut cv = Canvas::new(&mut buf, w, h, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            VolMod::draw(&mut ui, st, "eDP-1", Rect { x: 0, y: 0, w, h }, true);
        }
        (buf, w, h)
    }

    fn row_has_ink(buf: &[u8], w: i32, y: i32, bg: [u8; 3]) -> bool {
        (0..w).any(|x| px(buf, w, x, y) != bg)
    }

    #[test]
    fn vertical_stack_pads_both_ends_and_leaves_air_under_the_icon() {
        let st = base_state(mk_vol(60, false));
        let (buf, w, h) = render_vertical(&st);
        let (_, line_h) = Fonts::new().line_metrics(st.set.font_px, 1, st.set.pixel_font);
        assert_eq!(h, 2 * STACK_PAD + ICON_H + STACK_GAP + line_h);

        let bg = rgb(st.set.theme.bg);
        for y in 0..STACK_PAD {
            assert!(!row_has_ink(&buf, w, y, bg), "top padding row {y} must stay empty");
        }
        for y in STACK_PAD + ICON_H..STACK_PAD + ICON_H + STACK_GAP {
            assert!(!row_has_ink(&buf, w, y, bg), "icon/label gap row {y} must stay empty");
        }
        // Art on the first padded row, label on the last one: the box is exactly as tall as `measure`.
        assert!(row_has_ink(&buf, w, STACK_PAD, bg), "icon starts right after the top pad");
        let label_top = STACK_PAD + ICON_H + STACK_GAP;
        assert!(
            (label_top..h).any(|y| row_has_ink(&buf, w, y, bg)),
            "label sits inside the bottom half of the box"
        );
    }
}
