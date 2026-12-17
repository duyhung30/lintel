use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{Module, StackStr, Ui},
    msg::{Act, Rect, State, TrayItem},
};

pub struct TrayMod;

const ICON_SZ: i32 = 16;
const ITEM_GAP: i32 = 4;
const TOGGLE_W: i32 = 16;
const CHEVRON_SZ: i32 = 12;

impl Module for TrayMod {
    const ID: &'static str = "tray";

    fn measure(st: &State, _out_name: &str, _f: &Fonts, _scale: i32, _vertical: bool) -> i32 {
        if !st.tray_open || st.tray.is_empty() {
            return TOGGLE_W;
        }
        let n = st.tray.len() as i32;
        n * ICON_SZ + n * ITEM_GAP + TOGGLE_W
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        let t = &st.set.theme;
        if !st.tray_open {
            let ix = r.x + (r.w - CHEVRON_SZ) / 2;
            let iy = r.y + (r.h - CHEVRON_SZ) / 2;
            ui.cv.blit_icon_1bit(ix, iy, &icons::CHEVRON_LEFT, t.dim);
            ui.zones.push(ui.slot, r, Act::TrayToggle);
            return;
        }

        if vertical {
            let mut pos = r.y;
            for (idx, item) in st.tray.iter().enumerate() {
                let item_r = Rect { x: r.x + (r.w - ICON_SZ) / 2, y: pos, w: ICON_SZ, h: ICON_SZ };
                draw_tray_item(ui, st, item, item_r);
                ui.zones.push(ui.slot, item_r, Act::TrayActivate(idx));
                pos += ICON_SZ + ITEM_GAP;
            }
            let toggle_r = Rect { x: r.x, y: r.y + r.h - TOGGLE_W, w: r.w, h: TOGGLE_W };
            ui.cv.blit_icon_1bit(
                toggle_r.x + (toggle_r.w - CHEVRON_SZ) / 2,
                toggle_r.y + (toggle_r.h - CHEVRON_SZ) / 2,
                &icons::CHEVRON_RIGHT,
                t.accent,
            );
            ui.zones.push(ui.slot, toggle_r, Act::TrayToggle);
            return;
        }

        let mut pos = r.x;
        for (idx, item) in st.tray.iter().enumerate() {
            let item_r = Rect { x: pos, y: r.y + (r.h - ICON_SZ) / 2, w: ICON_SZ, h: ICON_SZ };
            draw_tray_item(ui, st, item, item_r);
            ui.zones.push(ui.slot, item_r, Act::TrayActivate(idx));
            pos += ICON_SZ + ITEM_GAP;
        }

        let toggle_r = Rect { x: r.x + r.w - TOGGLE_W, y: r.y, w: TOGGLE_W, h: r.h };
        ui.cv.blit_icon_1bit(
            toggle_r.x + (toggle_r.w - CHEVRON_SZ) / 2,
            toggle_r.y + (toggle_r.h - CHEVRON_SZ) / 2,
            &icons::CHEVRON_RIGHT,
            t.accent,
        );
        ui.zones.push(ui.slot, toggle_r, Act::TrayToggle);
    }
}

fn draw_tray_item(ui: &mut Ui<'_, '_>, st: &State, item: &TrayItem, r: Rect) {
    if item.icon_w > 0 && item.icon_h > 0 && !item.icon_argb.is_empty() {
        ui.cv.blit_argb_scaled(r.x, r.y, r.w, r.h, item.icon_w, item.icon_h, &item.icon_argb);
        return;
    }

    let t = &st.set.theme;
    ui.cv.rect(r.x, r.y, r.w, r.h, t.panel);
    ui.cv.outline(r.x, r.y, r.w, r.h, 1, t.border);
    let ch = item
        .title
        .chars()
        .chain(item.id.chars())
        .find(|c| c.is_ascii_alphanumeric())
        .unwrap_or('?')
        .to_ascii_uppercase();
    let mut lbl = StackStr::<4>::new();
    let _ = write!(lbl, "{ch}");
    let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);
    let tw = ui.fonts.measure_text(lbl.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
    ui.fonts.draw_text(
        ui.cv,
        lbl.as_str(),
        r.x + (r.w - tw) / 2,
        r.y + (r.h - line_h) / 2 + ascent,
        st.set.font_px,
        st.set.pixel_font,
        t.accent,
    );
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::{canvas::Canvas, config::Settings, msg::Clock, msg::Vol, zones::Zones};

    #[test]
    fn measures_and_draws_collapsed_and_expanded_tray() {
        let mut fonts = Fonts::new();
        let mut st = State {
            set: Settings::default(),
            clock: Clock::default(),
            bat: None,
            cpu: None,
            ram: None,
            temp: None,
            backlight: None,
            sys_hist: crate::msg::SysHistory::default(),
            vol: Vol::default(),
            vol_known: false,
            ws: Vec::new(),
            titles: HashMap::new(),
            popup: None,
            osd: None,
            tray_open: false,
            tray: vec![
                TrayItem {
                    id: "nm".into(),
                    service: ":1.10".into(),
                    path: "/StatusNotifierItem".into(),
                    title: "Network".into(),
                    icon_w: 2,
                    icon_h: 2,
                    icon_argb: vec![
                        0xFF, 0xFF, 0x00, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0x00, 0xFF,
                        0xFF, 0xFF, 0xFF, 0xFF,
                    ],
                },
                TrayItem {
                    id: "fcitx".into(),
                    service: ":1.11".into(),
                    path: "/StatusNotifierItem".into(),
                    title: "Fcitx".into(),
                    icon_w: 0,
                    icon_h: 0,
                    icon_argb: Vec::new(),
                },
            ],
        };

        // Collapsed shows only `<` toggle
        let cw = TrayMod::measure(&st, "DP-1", &fonts, 1, false);
        assert_eq!(cw, TOGGLE_W);
        let mut buf = vec![0u8; 80 * 32 * 4];
        let mut cv = Canvas::new(&mut buf, 80, 32, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut zones = Zones::new();
        zones.begin_slot(0);
        let mut ui = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        TrayMod::draw(&mut ui, &st, "DP-1", Rect { x: 4, y: 0, w: cw, h: 32 }, false);
        assert_eq!(zones.hit((10.0, 16.0)), Some(&Act::TrayToggle));

        // Expanded shows items + trailing `>` toggle
        st.tray_open = true;
        let ew = TrayMod::measure(&st, "DP-1", &fonts, 1, false);
        assert_eq!(ew, 2 * ICON_SZ + 2 * ITEM_GAP + TOGGLE_W);
        zones.clear_all();
        zones.begin_slot(0);
        cv.fill(st.set.theme.bg);
        let mut ui2 = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        TrayMod::draw(&mut ui2, &st, "DP-1", Rect { x: 4, y: 0, w: ew, h: 32 }, false);

        assert_eq!(zones.hit((10.0, 16.0)), Some(&Act::TrayActivate(0)));
        assert_eq!(zones.hit((30.0, 16.0)), Some(&Act::TrayActivate(1)));
        assert_eq!(zones.hit((f64::from(4 + ew - 8), 16.0)), Some(&Act::TrayToggle));
    }
}
