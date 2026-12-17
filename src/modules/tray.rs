use std::fmt::Write as _;

use crate::{
    font::{self, Fonts},
    icons,
    modules::{Module, StackStr, Ui},
    msg::{Act, Rect, State, TrayItem},
};

pub struct TrayMod;

const ICON_SZ: i32 = 18;
const ITEM_GAP: i32 = 6;
const TOGGLE_W: i32 = 14;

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
        if !st.tray_open {
            draw_toggle(ui, st, r, false);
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
            draw_toggle(ui, st, toggle_r, true);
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
        draw_toggle(ui, st, toggle_r, true);
    }
}

fn draw_toggle(ui: &mut Ui<'_, '_>, st: &State, r: Rect, open: bool) {
    let t = &st.set.theme;
    let sym = if open { ">" } else { "<" };
    let color = if open { t.accent } else { t.text };
    let gw = font::measure_builtin(sym, st.set.font_px);
    let gh = font::height_builtin(st.set.font_px);
    let gx = r.x + (r.w - gw) / 2;
    let gy = r.y + (r.h - gh) / 2;
    font::draw_builtin_text(ui.cv, sym, gx, gy, st.set.font_px, color);
    ui.zones.push(ui.slot, r, Act::TrayToggle);
}

pub fn pick_applet_icon(item: &TrayItem, st: &State) -> Option<(&'static [u16; 9], u32)> {
    let t = &st.set.theme;
    let id = item.id.to_ascii_lowercase();
    let title = item.title.to_ascii_lowercase();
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
            return Some((&icons::ICON_ETH, t.text));
        }
        if icon_name.contains("no-connection")
            || icon_name.contains("offline")
            || icon_name.contains("disconnected")
            || icon_name.contains("disabled")
            || icon_name.contains("none")
            || icon_name.contains("error")
        {
            return Some((&icons::ICON_WIFI_OFF, t.dim));
        }
        return Some((&icons::ICON_WIFI, t.text));
    }

    // Blueman / Bluetooth
    if has("blueman") || has("bluetooth") {
        if icon_name.contains("disabled")
            || icon_name.contains("off")
            || icon_name.contains("offline")
        {
            return Some((&icons::ICON_BT_OFF, t.dim));
        }
        if icon_name.contains("active")
            || icon_name.contains("paired")
            || icon_name.contains("connected")
        {
            return Some((&icons::ICON_BT_CONN, t.accent));
        }
        return Some((&icons::ICON_BT_ON, t.text));
    }

    // Fcitx5 / IBus / IME
    if has("fcitx") || has("ibus") || has("input method") || has("input-keyboard") || has("kbd") {
        let non_default_layout = !icon_name.is_empty()
            && (icon_name.contains("unikey")
                || icon_name.contains("bamboo")
                || icon_name.contains("viet")
                || icon_name.contains("globe")
                || icon_name.contains("pinyin")
                || icon_name.contains("mozc")
                || icon_name.contains("hangul")
                || (!icon_name.contains("keyboard")
                    && !icon_name.contains("kbd")
                    && !icon_name.ends_with("-us")));
        if non_default_layout {
            return Some((&icons::ICON_IME_GLOBE, t.accent));
        }
        return Some((&icons::ICON_IME_KBD, t.text));
    }

    None
}

fn draw_tray_item(ui: &mut Ui<'_, '_>, st: &State, item: &TrayItem, r: Rect) {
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

    if let Some((icon, color)) = pick_applet_icon(item, st) {
        let ix = r.x + (r.w - 18) / 2;
        let iy = r.y + (r.h - 18) / 2;
        icons::draw_icon_9x9_canvas(ui.cv, ix, iy, icon, 2, color);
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
            icon_name: icon_name.into(),
            icon_w: 0,
            icon_h: 0,
            icon_argb: Vec::new(),
        }
    }

    #[test]
    fn maps_system_applets_to_9x9_icons() {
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
            tray_open: true,
            tray: Vec::new(),
        };

        assert_eq!(
            pick_applet_icon(&mk_item("nm-applet", "Network", "nm-signal-75"), &st).unwrap().0,
            &icons::ICON_WIFI
        );
        assert_eq!(
            pick_applet_icon(&mk_item("nm-applet", "Network", "nm-device-wired"), &st).unwrap().0,
            &icons::ICON_ETH
        );
        assert_eq!(
            pick_applet_icon(&mk_item("nm-applet", "Network", "nm-no-connection"), &st).unwrap().0,
            &icons::ICON_WIFI_OFF
        );

        assert_eq!(
            pick_applet_icon(&mk_item("blueman", "Bluetooth", "blueman-tray"), &st).unwrap().0,
            &icons::ICON_BT_ON
        );
        assert_eq!(
            pick_applet_icon(&mk_item("blueman", "Bluetooth", "blueman-active"), &st).unwrap().0,
            &icons::ICON_BT_CONN
        );
        assert_eq!(
            pick_applet_icon(&mk_item("blueman", "Bluetooth", "blueman-disabled"), &st).unwrap().0,
            &icons::ICON_BT_OFF
        );

        assert_eq!(
            pick_applet_icon(&mk_item("Fcitx", "Input Method", "input-keyboard"), &st).unwrap().0,
            &icons::ICON_IME_KBD
        );
        assert_eq!(
            pick_applet_icon(&mk_item("Fcitx", "Input Method", "fcitx-unikey"), &st).unwrap().0,
            &icons::ICON_IME_GLOBE
        );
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
            tray_open: false,
            tray: vec![
                TrayItem {
                    id: "antigravity".into(),
                    service: ":1.10".into(),
                    path: "/StatusNotifierItem".into(),
                    title: "Antigravity".into(),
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

        // Expanded shows items + trailing `>` toggle
        st.tray_open = true;
        let ew = TrayMod::measure(&st, "DP-1", &fonts, 1, false);
        assert_eq!(ew, 4 * ICON_SZ + 4 * ITEM_GAP + TOGGLE_W);
        zones.clear_all();
        zones.begin_slot(0);
        cv.fill(st.set.theme.bg);
        let mut ui2 = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        TrayMod::draw(&mut ui2, &st, "DP-1", Rect { x: 4, y: 0, w: ew, h: 34 }, false);

        assert_eq!(zones.hit((10.0, 17.0)), Some(&Act::TrayActivate(0)));
        assert_eq!(zones.hit((34.0, 17.0)), Some(&Act::TrayActivate(1)));
        assert_eq!(zones.hit((58.0, 17.0)), Some(&Act::TrayActivate(2)));
        assert_eq!(zones.hit((82.0, 17.0)), Some(&Act::TrayActivate(3)));
        assert_eq!(zones.hit((f64::from(4 + ew - 7), 17.0)), Some(&Act::TrayToggle));
    }
}
