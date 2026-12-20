use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{
        pill_box, popup_open_for, Module, StackStr, Ui, PILL_GAP, PILL_PAD_X, STACK_GAP, STACK_PAD,
    },
    msg::{Act, Rect, State},
};

pub struct BacklightMod;

const ICON_SCALE: i32 = 2;
const ICON_W: i32 = 9 * ICON_SCALE;
const ICON_H: i32 = 9 * ICON_SCALE;

fn format_bl(pct: u8) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    let _ = write!(s, "{pct}%");
    s
}

pub fn pick_bl_icon(pct: u8) -> &'static [u16; 9] {
    if pct <= 33 {
        &icons::ICON_BL_LOW
    } else if pct <= 66 {
        &icons::ICON_BL_MID
    } else {
        &icons::ICON_BL_HIGH
    }
}

impl Module for BacklightMod {
    const ID: &'static str = "backlight";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        let Some(bl) = st.backlight else {
            return 0;
        };
        if vertical {
            let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
            return 2 * STACK_PAD + ICON_H + STACK_GAP + line_h;
        }
        let s = format_bl(bl.pct);
        2 * PILL_PAD_X
            + ICON_W
            + PILL_GAP
            + f.measure_text(s.as_str(), st.set.font_px, scale, st.set.pixel_font)
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        let Some(bl) = st.backlight else {
            return;
        };
        ui.zones.push(
            ui.slot,
            Rect { x: r.x, y: r.y, w: Self::measure(st, "", ui.fonts, ui.scale, vertical), h: r.h },
            Act::BacklightStep(0),
        );
        let t = &st.set.theme;
        let icon = pick_bl_icon(bl.pct);
        let s = format_bl(bl.pct);
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);

        if vertical {
            icons::draw_icon_9x9_canvas(
                ui.cv,
                r.x + (r.w - ICON_W) / 2,
                r.y + STACK_PAD,
                icon,
                ICON_SCALE,
                t.text,
            );
            let tw = ui.fonts.measure_text(s.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            ui.fonts.draw_text(
                ui.cv,
                s.as_str(),
                r.x + (r.w - tw) / 2,
                r.y + STACK_PAD + ICON_H + STACK_GAP + ascent,
                st.set.font_px,
                st.set.pixel_font,
                t.dim,
            );
            return;
        }

        // Framed pill matching `vol` and `weather`; `backlight` has no panel of its own, but a
        // configured popup mapping still lights the frame while it is open.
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
            t.text,
        );
        ui.fonts.draw_text(
            ui.cv,
            s.as_str(),
            r.x + PILL_PAD_X + ICON_W + PILL_GAP,
            py + (ph - line_h) / 2 + ascent,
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
        msg::{Backlight, Clock, SysHistory},
        zones::Zones,
    };

    fn state(pct: u8) -> State {
        State {
            set: Settings::default(),
            clock: Clock::default(),
            clock_date: false,
            timer: Default::default(),
            bat: None,
            cpu: None,
            ram: None,
            temp: None,
            backlight: Some(Backlight { pct }),
            sys_hist: SysHistory::default(),
            vol: Default::default(),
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

    fn render(st: &State) -> (Vec<u8>, i32) {
        let w = BacklightMod::measure(st, "eDP-1", &Fonts::new(), 1, false);
        let h = 34;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut fonts = Fonts::new();
        let mut zones = Zones::new();
        {
            let mut cv = Canvas::new(&mut buf, w, h, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            BacklightMod::draw(&mut ui, st, "eDP-1", Rect { x: 0, y: 0, w, h }, false);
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
    fn pill_is_22px_tall_centred_in_the_module_rect() {
        let st = state(70);
        let (buf, w) = render(&st);
        let (top, h) = pill_box(Rect { x: 0, y: 0, w, h: 34 });
        assert_eq!(h, 22);
        assert_eq!(top, 6);
        assert_eq!(px(&buf, w, 0, 0), rgb(st.set.theme.bg));
        assert_eq!(px(&buf, w, 0, top), rgb(st.set.theme.border));
        assert_eq!(px(&buf, w, 0, top + h - 1), rgb(st.set.theme.border));
        assert_eq!(px(&buf, w, w - 1, top + 1), rgb(st.set.theme.border));
    }

    #[test]
    fn draw_fills_exactly_the_measured_width() {
        // `measure` is what the layout reserves, so the pill's frame has to land on its last
        // column: one pixel short would clip the frame, one pixel over would bleed into the gap.
        let st = state(100);
        let (buf, w) = render(&st);
        let (top, h) = pill_box(Rect { x: 0, y: 0, w, h: 34 });
        assert_eq!(px(&buf, w, w - 1, top), rgb(st.set.theme.border));
        assert_eq!(px(&buf, w, w - 1, top + h - 1), rgb(st.set.theme.border));
    }

    #[test]
    fn picks_expected_backlight_icon_by_pct() {
        assert_eq!(pick_bl_icon(0), &icons::ICON_BL_LOW);
        assert_eq!(pick_bl_icon(33), &icons::ICON_BL_LOW);
        assert_eq!(pick_bl_icon(34), &icons::ICON_BL_MID);
        assert_eq!(pick_bl_icon(66), &icons::ICON_BL_MID);
        assert_eq!(pick_bl_icon(67), &icons::ICON_BL_HIGH);
        assert_eq!(pick_bl_icon(100), &icons::ICON_BL_HIGH);
    }
    fn render_vertical(st: &State) -> (Vec<u8>, i32, i32) {
        let mut fonts = Fonts::new();
        let h = BacklightMod::measure(st, "eDP-1", &fonts, 1, true);
        let w = 34;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut zones = Zones::new();
        {
            let mut cv = Canvas::new(&mut buf, w, h, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            BacklightMod::draw(&mut ui, st, "eDP-1", Rect { x: 0, y: 0, w, h }, true);
        }
        (buf, w, h)
    }

    fn row_has_ink(buf: &[u8], w: i32, y: i32, bg: [u8; 3]) -> bool {
        (0..w).any(|x| px(buf, w, x, y) != bg)
    }

    #[test]
    fn vertical_stack_matches_measure_and_keeps_the_icon_label_gap_empty() {
        let st = state(70);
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
        assert!(row_has_ink(&buf, w, STACK_PAD, bg), "icon starts right after the top pad");
        let label_top = STACK_PAD + ICON_H + STACK_GAP;
        assert!(
            (label_top..h).any(|y| row_has_ink(&buf, w, y, bg)),
            "label sits inside the bottom half of the box"
        );
    }
}
