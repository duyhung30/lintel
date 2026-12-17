use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{Module, StackStr, Ui},
    msg::{Act, Rect, State, TrayItem},
};

pub struct TrayMod;

const ICON_SZ: i32 = 18;
const ITEM_GAP: i32 = 6;
const CHEV_SCALE: i32 = 2;
/// Caret glyph box: 8x8 bitmap at `CHEV_SCALE`.
const CHEV_SZ: i32 = 8 * CHEV_SCALE;
/// Toggle hit/measure size — the caret box, so the collapsed drawer stays tight.
const TOGGLE_W: i32 = CHEV_SZ;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppletBitmap {
    pub w: u8,
    pub rows: &'static [u16],
}

fn tray_item_size(item: &TrayItem, st: &State) -> (i32, i32) {
    if let Some((bmp, _)) = pick_applet_icon(item, st) {
        (i32::from(bmp.w) * 2, (bmp.rows.len() as i32) * 2)
    } else {
        (ICON_SZ, ICON_SZ)
    }
}

impl Module for TrayMod {
    const ID: &'static str = "tray";

    fn measure(st: &State, _out_name: &str, _f: &Fonts, _scale: i32, vertical: bool) -> i32 {
        if !st.tray_open || st.tray.is_empty() {
            return TOGGLE_W;
        }
        let items_span: i32 = st
            .tray
            .iter()
            .map(|item| {
                let (iw, ih) = tray_item_size(item, st);
                if vertical {
                    ih
                } else {
                    iw
                }
            })
            .sum();
        items_span + (st.tray.len() as i32) * ITEM_GAP + TOGGLE_W
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        if !st.tray_open {
            draw_toggle(ui, st, r, vertical, false);
            return;
        }

        if vertical {
            let mut pos = r.y;
            for (idx, item) in st.tray.iter().enumerate() {
                let (iw, ih) = tray_item_size(item, st);
                let item_r = Rect { x: r.x + (r.w - iw) / 2, y: pos, w: iw, h: ih };
                draw_tray_item(ui, st, item, item_r);
                ui.zones.push(ui.slot, item_r, Act::TrayActivate(idx));
                pos += ih + ITEM_GAP;
            }
            let toggle_r = Rect { x: r.x, y: r.y + r.h - TOGGLE_W, w: r.w, h: TOGGLE_W };
            draw_toggle(ui, st, toggle_r, true, true);
            return;
        }

        let mut pos = r.x;
        for (idx, item) in st.tray.iter().enumerate() {
            let (iw, ih) = tray_item_size(item, st);
            let item_r = Rect { x: pos, y: r.y + (r.h - ih) / 2, w: iw, h: ih };
            draw_tray_item(ui, st, item, item_r);
            ui.zones.push(ui.slot, item_r, Act::TrayActivate(idx));
            pos += iw + ITEM_GAP;
        }

        let toggle_r = Rect { x: r.x + r.w - TOGGLE_W, y: r.y, w: TOGGLE_W, h: r.h };
        draw_toggle(ui, st, toggle_r, false, true);
    }
}

fn draw_toggle(ui: &mut Ui<'_, '_>, st: &State, r: Rect, vertical: bool, open: bool) {
    let t = &st.set.theme;
    let icon = match (vertical, open) {
        (false, false) => &icons::ICON_TRAY_OPEN_SOLID,
        (false, true) => &icons::ICON_TRAY_CLOSE_SOLID,
        (true, false) => &icons::ICON_TRAY_DOWN_SOLID,
        (true, true) => &icons::ICON_TRAY_UP_SOLID,
    };
    let color = if open { t.accent } else { t.text };
    icons::draw_bits_canvas(
        ui.cv,
        r.x + (r.w - CHEV_SZ) / 2,
        r.y + (r.h - CHEV_SZ) / 2,
        8,
        icon,
        CHEV_SCALE,
        color,
    );
    ui.zones.push(ui.slot, r, Act::TrayToggle);
}

pub fn pick_applet_icon(item: &TrayItem, st: &State) -> Option<(AppletBitmap, u32)> {
    let t = &st.set.theme;
    let id = item.id.to_ascii_lowercase();
    let title = item.title.to_ascii_lowercase();
    let label = item.label.trim().to_ascii_lowercase();
    let icon_name = item.icon_name.to_ascii_lowercase();

    let has = |kw: &str| id.contains(kw) || title.contains(kw) || icon_name.contains(kw);

    // NetworkManager / Wi-Fi / Ethernet
    if has("nm-")
        || has("network")
        || has("wifi")
        || has("wireless")
        || has("wired")
        || has("ethernet")
        || icon_name.starts_with("eth")
    {
        if icon_name.contains("wired")
            || icon_name.contains("ethernet")
            || icon_name.starts_with("eth")
        {
            return Some((AppletBitmap { w: 9, rows: &icons::ICON_ETH }, t.text));
        }
        if icon_name.contains("no-connection")
            || icon_name.contains("offline")
            || icon_name.contains("disconnected")
            || icon_name.contains("disabled")
            || icon_name.contains("none")
            || icon_name.contains("error")
        {
            return Some((AppletBitmap { w: 9, rows: &icons::ICON_WIFI_OFF }, t.dim));
        }
        return Some((AppletBitmap { w: 9, rows: &icons::ICON_WIFI }, t.text));
    }

    // Blueman / Bluetooth
    if has("blueman") || has("bluetooth") {
        if icon_name.contains("disabled")
            || icon_name.contains("off")
            || icon_name.contains("offline")
        {
            return Some((AppletBitmap { w: 9, rows: &icons::ICON_BT_OFF }, t.dim));
        }
        if icon_name.contains("active")
            || icon_name.contains("paired")
            || icon_name.contains("connected")
        {
            return Some((AppletBitmap { w: 9, rows: &icons::ICON_BT_CONN }, t.accent));
        }
        return Some((AppletBitmap { w: 9, rows: &icons::ICON_BT_ON }, t.text));
    }

    // Fcitx5 / IBus / IME
    if has("fcitx") || has("ibus") || has("input method") || has("input-keyboard") || has("kbd") {
        let is_vie = icon_name.contains("bamboo")
            || icon_name.contains("unikey")
            || icon_name.contains("viet")
            || icon_name.contains("telex")
            || icon_name.contains("vni")
            || title.contains("bamboo")
            || title.contains("unikey")
            || title.contains("viet")
            || label.contains("bamboo")
            || label.contains("unikey")
            || label.contains("viet")
            || label.contains("telex")
            || label.contains("vni")
            || matches!(label.as_str(), "vi" | "vn" | "vie")
            || (!icon_name.is_empty()
                && !icon_name.contains("keyboard")
                && !icon_name.contains("kbd")
                && !icon_name.ends_with("-us")
                && !icon_name.ends_with("-en")
                && icon_name != "us"
                && icon_name != "en");
        if is_vie {
            return Some((AppletBitmap { w: 13, rows: &icons::ICON_IME_VIE_PILL }, t.accent));
        }
        return Some((AppletBitmap { w: 13, rows: &icons::ICON_IME_ENG_PLAIN }, t.text));
    }

    None
}

fn draw_tray_item(ui: &mut Ui<'_, '_>, st: &State, item: &TrayItem, r: Rect) {
    if let Some((bmp, color)) = pick_applet_icon(item, st) {
        let bw = i32::from(bmp.w) * 2;
        let bh = (bmp.rows.len() as i32) * 2;
        let ix = r.x + (r.w - bw) / 2;
        let iy = r.y + (r.h - bh) / 2;
        icons::draw_bits_canvas(ui.cv, ix, iy, bmp.w, bmp.rows, 2, color);
        return;
    }

    if item.icon_w > 0 && item.icon_h > 0 && !item.icon_argb.is_empty() {
        let dst_sz = 16;
        ui.cv.blit_argb_scaled(
            r.x + (r.w - dst_sz) / 2,
            r.y + (r.h - dst_sz) / 2,
            dst_sz,
            dst_sz,
            item.icon_w,
            item.icon_h,
            &item.icon_argb,
        );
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

    fn mk_item(id: &str, title: &str, icon_name: &str) -> TrayItem {
        TrayItem {
            id: id.into(),
            service: ":1.10".into(),
            path: "/StatusNotifierItem".into(),
            title: title.into(),
            label: String::new(),
            icon_name: icon_name.into(),
            icon_w: 0,
            icon_h: 0,
            icon_argb: Vec::new(),
        }
    }

    #[test]
    fn maps_system_applets_to_pixel_icons() {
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
            wx: None,
            tray_open: true,
            tray: Vec::new(),
        };

        assert_eq!(
            pick_applet_icon(&mk_item("nm-applet", "Network", "nm-signal-75"), &st).unwrap().0.rows,
            &icons::ICON_WIFI
        );
        assert_eq!(
            pick_applet_icon(&mk_item("nm-applet", "Network", "nm-device-wired"), &st)
                .unwrap()
                .0
                .rows,
            &icons::ICON_ETH
        );
        assert_eq!(
            pick_applet_icon(&mk_item("nm-applet", "Network", "nm-no-connection"), &st)
                .unwrap()
                .0
                .rows,
            &icons::ICON_WIFI_OFF
        );

        assert_eq!(
            pick_applet_icon(&mk_item("blueman", "Bluetooth", "blueman-tray"), &st).unwrap().0.rows,
            &icons::ICON_BT_ON
        );
        assert_eq!(
            pick_applet_icon(&mk_item("blueman", "Bluetooth", "blueman-active"), &st)
                .unwrap()
                .0
                .rows,
            &icons::ICON_BT_CONN
        );
        assert_eq!(
            pick_applet_icon(&mk_item("blueman", "Bluetooth", "blueman-disabled"), &st)
                .unwrap()
                .0
                .rows,
            &icons::ICON_BT_OFF
        );

        let ime_default =
            pick_applet_icon(&mk_item("Fcitx", "Input Method", "input-keyboard"), &st).unwrap().0;
        assert_eq!(ime_default.w, 13);
        assert_eq!(ime_default.rows, &icons::ICON_IME_ENG_PLAIN);

        let ime_unikey =
            pick_applet_icon(&mk_item("Fcitx", "Input Method", "fcitx-unikey"), &st).unwrap().0;
        assert_eq!(ime_unikey.w, 13);
        assert_eq!(ime_unikey.rows, &icons::ICON_IME_VIE_PILL);

        let ime_bamboo =
            pick_applet_icon(&mk_item("Fcitx", "Input Method", "fcitx-bamboo"), &st).unwrap().0;
        assert_eq!(ime_bamboo.w, 13);
        assert_eq!(ime_bamboo.rows, &icons::ICON_IME_VIE_PILL);

        let mut ime_label_vi = mk_item("Fcitx", "Input Method", "input-keyboard");
        ime_label_vi.label = "VI".into();
        assert_eq!(pick_applet_icon(&ime_label_vi, &st).unwrap().0.rows, &icons::ICON_IME_VIE_PILL);
    }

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
            wx: None,
            tray_open: false,
            tray: vec![
                TrayItem {
                    id: "antigravity".into(),
                    service: ":1.10".into(),
                    path: "/StatusNotifierItem".into(),
                    title: "Antigravity".into(),
                    label: String::new(),
                    icon_name: String::new(),
                    icon_w: 2,
                    icon_h: 2,
                    icon_argb: vec![
                        0xFF, 0xFF, 0x00, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0x00, 0xFF,
                        0xFF, 0xFF, 0xFF, 0xFF,
                    ],
                },
                mk_item("nm-applet", "Network", "nm-signal-100"),
                mk_item("Fcitx", "Input Method", "fcitx-unikey"),
                mk_item("blueman", "Bluetooth", "blueman-tray"),
            ],
        };

        // Collapsed shows only `<` toggle
        let cw = TrayMod::measure(&st, "DP-1", &fonts, 1, false);
        assert_eq!(cw, TOGGLE_W);
        let mut buf = vec![0u8; 160 * 34 * 4];
        let mut cv = Canvas::new(&mut buf, 160, 34, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut zones = Zones::new();
        zones.begin_slot(0);
        let mut ui = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        TrayMod::draw(&mut ui, &st, "DP-1", Rect { x: 4, y: 0, w: cw, h: 34 }, false);
        assert_eq!(zones.hit((10.0, 17.0)), Some(&Act::TrayToggle));

        // Expanded shows items (18 + 18 + 26 + 18 = 80) + 4 gaps (24) + trailing `>` toggle (14)
        st.tray_open = true;
        let ew = TrayMod::measure(&st, "DP-1", &fonts, 1, false);
        assert_eq!(ew, (18 + 18 + 26 + 18) + 4 * ITEM_GAP + TOGGLE_W);
        zones.clear_all();
        zones.begin_slot(0);
        cv.fill(st.set.theme.bg);
        let mut ui2 = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        TrayMod::draw(&mut ui2, &st, "DP-1", Rect { x: 4, y: 0, w: ew, h: 34 }, false);

        // Item 0: [4, 22), Item 1: [28, 46), Item 2 (13x7@2x=26): [52, 78), Item 3: [84, 102)
        assert_eq!(zones.hit((10.0, 17.0)), Some(&Act::TrayActivate(0)));
        assert_eq!(zones.hit((34.0, 17.0)), Some(&Act::TrayActivate(1)));
        assert_eq!(zones.hit((65.0, 17.0)), Some(&Act::TrayActivate(2)));
        assert_eq!(zones.hit((90.0, 17.0)), Some(&Act::TrayActivate(3)));
        assert_eq!(zones.hit((f64::from(4 + ew - 7), 17.0)), Some(&Act::TrayToggle));
    }
}
