use crate::{
    font::Fonts,
    modules::{Module, StackStr, Ui},
    msg::{Act, Rect, State, TrayItem},
};
use std::fmt::Write as _;

pub struct TrayMod;

const ICON_SZ: i32 = 16;
const ITEM_GAP: i32 = 4;

impl Module for TrayMod {
    const ID: &'static str = "tray";

    fn measure(st: &State, _out_name: &str, _f: &Fonts, _scale: i32, _vertical: bool) -> i32 {
        let n = st.tray.len() as i32;
        if n <= 0 {
            return 0;
        }
        n * ICON_SZ + (n - 1) * ITEM_GAP
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        if st.tray.is_empty() {
            return;
        }
        let mut pos = if vertical { r.y } else { r.x };

        for (idx, item) in st.tray.iter().enumerate() {
            let item_r = if vertical {
                Rect { x: r.x + (r.w - ICON_SZ) / 2, y: pos, w: ICON_SZ, h: ICON_SZ }
            } else {
                Rect { x: pos, y: r.y + (r.h - ICON_SZ) / 2, w: ICON_SZ, h: ICON_SZ }
            };

            draw_tray_item(ui, st, item, item_r);
            ui.zones.push(ui.slot, item_r, Act::TrayActivate(idx));
            pos += ICON_SZ + ITEM_GAP;
        }
    }
}

fn draw_tray_item(ui: &mut Ui<'_, '_>, st: &State, item: &TrayItem, r: Rect) {
    if item.icon_w > 0 && item.icon_h > 0 && !item.icon_argb.is_empty() {
        ui.cv.blit_argb_scaled(r.x, r.y, r.w, r.h, item.icon_w, item.icon_h, &item.icon_argb);
        return;
    }

    // Fallback: compact monogram badge when item provides no IconPixmap.
    let t = &st.set.theme;
    ui.cv.rounded_rect(r.x, r.y, r.w, r.h, 4, t.panel);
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

    const TEST_FONT: &str = "/usr/share/fonts/TTF/DejaVuSansMono.ttf";

    #[test]
    fn measures_and_draws_tray_items() {
        let mut fonts = Fonts::load(TEST_FONT, &[]);
        let st = State {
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

        let w = TrayMod::measure(&st, "DP-1", &fonts, 1, false);
        assert_eq!(w, 16 * 2 + 4);

        let mut buf = vec![0u8; 64 * 32 * 4];
        let mut cv = Canvas::new(&mut buf, 64, 32, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut zones = Zones::new();
        zones.begin_slot(0);
        let mut ui = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        TrayMod::draw(&mut ui, &st, "DP-1", Rect { x: 4, y: 0, w, h: 32 }, false);

        assert_eq!(zones.hit((10.0, 16.0)), Some(&Act::TrayActivate(0)));
        assert_eq!(zones.hit((30.0, 16.0)), Some(&Act::TrayActivate(1)));
    }
}
