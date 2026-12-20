use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{Module, StackStr, Ui},
    msg::{Act, Rect, State, TrayItem},
};

pub struct TrayMod;

/// Smallest applet slot on the bar: raster `IconPixmap`s and the letter fallback fit it.
const APPLET_SZ: i32 = 12;
/// Applet bitmaps are drawn at `3/2` of their `1x` geometry — `9x9` becomes `14x14` and the
/// `13x7` IME badge `20x11` — a clear step up from `1x` that still stays below the `2x` bulk.
const APPLET_NUM: i32 = 3;
const APPLET_DEN: i32 = 2;
const ITEM_GAP: i32 = 6;
const CHEV_SCALE: i32 = 2;
/// Caret glyph box: 8x8 bitmap at `CHEV_SCALE`.
const CHEV_SZ: i32 = 8 * CHEV_SCALE;
/// Toggle hit/measure size — the caret box, so the collapsed drawer stays tight.
const TOGGLE_W: i32 = CHEV_SZ;

/// Applet bitmap size in pixels for a `1x` dimension.
#[inline]
fn applet_px(v: i32) -> i32 {
    (v.saturating_mul(APPLET_NUM) + APPLET_DEN / 2) / APPLET_DEN
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppletBitmap {
    pub w: u8,
    pub rows: &'static [u16],
    /// `true` when the art is already drawn at its final size (the `16x13` IME badges), so it is
    /// blitted `1:1` instead of being scaled by `APPLET_NUM / APPLET_DEN`.
    pub native: bool,
}

fn applet_art_size(bmp: &AppletBitmap) -> (i32, i32) {
    let (w, h) = (i32::from(bmp.w), bmp.rows.len() as i32);
    if bmp.native {
        (w, h)
    } else {
        (applet_px(w), applet_px(h))
    }
}

/// Ink bounds of an applet bitmap in destination pixels: `(left, top, w, h)`.
///
/// Bitmaps carry empty padding rows (the wifi glyph starts on row 1, for instance), so centring
/// the bitmap box makes the icons look vertically misaligned. Centring this box instead keeps
/// every applet sitting on the same visual line.
fn ink_box(bmp: &AppletBitmap) -> (i32, i32, i32, i32) {
    let (aw, ah) = applet_art_size(bmp);
    let sw = i32::from(bmp.w);
    let sh = bmp.rows.len() as i32;
    if sw <= 0 || sh <= 0 || aw <= 0 || ah <= 0 {
        return (0, 0, aw, ah);
    }
    let (mut left, mut top, mut right, mut bottom) = (aw, ah, -1, -1);
    for dy in 0..ah {
        let row = bmp.rows[((dy * sh) / ah).min(sh - 1) as usize];
        for dx in 0..aw {
            let sx = ((dx * sw) / aw).min(sw - 1) as u8;
            if (row & (1u16 << (bmp.w - 1 - sx))) != 0 {
                if dx < left {
                    left = dx;
                }
                if dx > right {
                    right = dx;
                }
                if dy < top {
                    top = dy;
                }
                if dy > bottom {
                    bottom = dy;
                }
            }
        }
    }
    if right < 0 {
        (0, 0, aw, ah)
    } else {
        (left, top, right - left + 1, bottom - top + 1)
    }
}

fn tray_item_size(item: &TrayItem, st: &State) -> (i32, i32) {
    if let Some((bmp, _)) = pick_applet_icon(item, st) {
        let (w, h) = applet_art_size(&bmp);
        (APPLET_SZ.max(w), APPLET_SZ.max(h))
    } else {
        (APPLET_SZ, APPLET_SZ)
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
                let cell = Rect { x: r.x, y: pos, w: r.w, h: ih };
                let item_r = Rect { x: r.x + (r.w - iw) / 2, y: pos, w: iw, h: ih };
                draw_tray_item(ui, st, item, cell);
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
            let cell = Rect { x: pos, y: r.y, w: iw, h: r.h };
            let item_r = Rect { x: pos, y: r.y + (r.h - ih) / 2, w: iw, h: ih };
            draw_tray_item(ui, st, item, cell);
            ui.zones.push(ui.slot, item_r, Act::TrayActivate(idx));
            pos += iw + ITEM_GAP;
        }

        let toggle_r = Rect { x: r.x + r.w - TOGGLE_W, y: r.y, w: TOGGLE_W, h: r.h };
        draw_toggle(ui, st, toggle_r, false, true);
    }
}

/// Ink extent `(top, height)` of a 1-bit caret drawn at `CHEV_SCALE`.
fn bits_ink(rows: &[u16], px: i32) -> (i32, i32) {
    let sh = rows.len() as i32;
    if sh == 0 || px <= 0 {
        return (0, px.max(0));
    }
    let (mut top, mut bottom) = (px, -1);
    for dy in 0..px {
        if rows[((dy * sh) / px).min(sh - 1) as usize] != 0 {
            if dy < top {
                top = dy;
            }
            bottom = dy;
        }
    }
    if bottom < 0 {
        (0, px)
    } else {
        (top, bottom - top + 1)
    }
}

fn draw_toggle(ui: &mut Ui<'_, '_>, st: &State, r: Rect, vertical: bool, open: bool) {
    let t = &st.set.theme;
    let icon = match (vertical, open) {
        (false, false) => &icons::ICON_TRAY_OPEN_SOLID,
        (false, true) => &icons::ICON_TRAY_CLOSE_SOLID,
        // On a vertical bar the drawer grows *upwards* out of the caret (the items stack above the
        // toggle), so the closed caret points the way it will expand — up — and the open one points
        // back down at the bar edge, mirroring the `<` / `>` pair on a horizontal bar.
        (true, false) => &icons::ICON_TRAY_UP_SOLID,
        (true, true) => &icons::ICON_TRAY_DOWN_SOLID,
    };
    let color = if open { t.accent } else { t.text };
    let (ink_t, ink_h) = bits_ink(icon, CHEV_SZ);
    icons::draw_bits_canvas(
        ui.cv,
        r.x + (r.w - CHEV_SZ) / 2,
        r.y + (r.h - ink_h).div_euclid(2) - ink_t,
        8,
        icon,
        CHEV_SCALE,
        color,
    );
    ui.zones.push(ui.slot, r, Act::TrayToggle);
}

#[inline]
fn eq_ci(hay: &str, needle: &str) -> bool {
    hay.eq_ignore_ascii_case(needle)
}

#[inline]
fn starts_with_ci(hay: &str, prefix: &str) -> bool {
    let hb = hay.as_bytes();
    let pb = prefix.as_bytes();
    hb.len() >= pb.len() && hb[..pb.len()].eq_ignore_ascii_case(pb)
}

#[inline]
fn ends_with_ci(hay: &str, suffix: &str) -> bool {
    let hb = hay.as_bytes();
    let sb = suffix.as_bytes();
    hb.len() >= sb.len() && hb[hb.len() - sb.len()..].eq_ignore_ascii_case(sb)
}

#[inline]
fn contains_ci(hay: &str, needle: &str) -> bool {
    let hb = hay.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() {
        return true;
    }
    hb.windows(nb.len()).any(|w| w.eq_ignore_ascii_case(nb))
}

pub fn pick_applet_icon(item: &TrayItem, st: &State) -> Option<(AppletBitmap, u32)> {
    let t = &st.set.theme;
    let id = item.id.as_str();
    let title = item.title.as_str();
    let label = item.label.trim();
    let icon_name = item.icon_name.as_str();

    let has =
        |kw: &str| contains_ci(id, kw) || contains_ci(title, kw) || contains_ci(icon_name, kw);

    // NetworkManager / Wi-Fi / Ethernet
    if has("nm-")
        || has("network")
        || has("wifi")
        || has("wireless")
        || has("wired")
        || has("ethernet")
        || starts_with_ci(icon_name, "eth")
    {
        if contains_ci(icon_name, "wired")
            || contains_ci(icon_name, "ethernet")
            || starts_with_ci(icon_name, "eth")
        {
            return Some((AppletBitmap { w: 9, rows: &icons::ICON_ETH, native: false }, t.text));
        }
        if contains_ci(icon_name, "no-connection")
            || contains_ci(icon_name, "offline")
            || contains_ci(icon_name, "disconnected")
            || contains_ci(icon_name, "disabled")
            || contains_ci(icon_name, "none")
            || contains_ci(icon_name, "error")
        {
            return Some((
                AppletBitmap { w: 9, rows: &icons::ICON_WIFI_OFF, native: false },
                t.dim,
            ));
        }
        return Some((AppletBitmap { w: 9, rows: &icons::ICON_WIFI, native: false }, t.text));
    }

    // Blueman / Bluetooth
    if has("blueman") || has("bluetooth") {
        if contains_ci(icon_name, "disabled")
            || contains_ci(icon_name, "off")
            || contains_ci(icon_name, "offline")
        {
            return Some((AppletBitmap { w: 9, rows: &icons::ICON_BT_OFF, native: false }, t.dim));
        }
        if contains_ci(icon_name, "active")
            || contains_ci(icon_name, "paired")
            || contains_ci(icon_name, "connected")
        {
            return Some((
                AppletBitmap { w: 9, rows: &icons::ICON_BT_CONN, native: false },
                t.accent,
            ));
        }
        return Some((AppletBitmap { w: 9, rows: &icons::ICON_BT_ON, native: false }, t.text));
    }

    // Fcitx5 / IBus / IME
    if has("fcitx") || has("ibus") || has("input method") || has("input-keyboard") || has("kbd") {
        let is_vie = contains_ci(icon_name, "bamboo")
            || contains_ci(icon_name, "unikey")
            || contains_ci(icon_name, "viet")
            || contains_ci(icon_name, "telex")
            || contains_ci(icon_name, "vni")
            || contains_ci(title, "bamboo")
            || contains_ci(title, "unikey")
            || contains_ci(title, "viet")
            || contains_ci(label, "bamboo")
            || contains_ci(label, "unikey")
            || contains_ci(label, "viet")
            || contains_ci(label, "telex")
            || contains_ci(label, "vni")
            || eq_ci(label, "vi")
            || eq_ci(label, "vn")
            || eq_ci(label, "vie")
            || (!icon_name.is_empty()
                && !contains_ci(icon_name, "keyboard")
                && !contains_ci(icon_name, "kbd")
                && !ends_with_ci(icon_name, "-us")
                && !ends_with_ci(icon_name, "-en")
                && !eq_ci(icon_name, "us")
                && !eq_ci(icon_name, "en"));
        if is_vie {
            return Some((
                AppletBitmap { w: 16, rows: &icons::ICON_IME_VI_BOX, native: true },
                t.accent,
            ));
        }
        return Some((AppletBitmap { w: 16, rows: &icons::ICON_IME_EN_BOX, native: true }, t.text));
    }

    None
}

/// Draw one applet inside `r`, centred on the pixels that actually carry ink so every applet
/// shares the same visual baseline.
fn draw_tray_item(ui: &mut Ui<'_, '_>, st: &State, item: &TrayItem, r: Rect) {
    if let Some((bmp, color)) = pick_applet_icon(item, st) {
        let (bw, bh) = applet_art_size(&bmp);
        let (ink_l, ink_t, ink_w, ink_h) = ink_box(&bmp);
        let ix = r.x + (r.w - ink_w).div_euclid(2) - ink_l;
        let iy = r.y + (r.h - ink_h).div_euclid(2) - ink_t;
        if bmp.native {
            icons::draw_bits_canvas(ui.cv, ix, iy, bmp.w, bmp.rows, 1, color);
        } else {
            icons::draw_bits_scaled(ui.cv, ix, iy, bmp.w, bmp.rows, bw, bh, color);
        }
        return;
    }

    if item.icon_w > 0 && item.icon_h > 0 && !item.icon_argb.is_empty() {
        let dst_sz = APPLET_SZ;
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
            clock_date: false,
            timer: Default::default(),
            bat: None,
            cpu: None,
            ram: None,
            temp: None,
            backlight: None,
            sys_hist: crate::msg::SysHistory::default(),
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
        assert_eq!(ime_default.w, 16);
        assert_eq!(ime_default.rows, &icons::ICON_IME_EN_BOX);

        let ime_unikey =
            pick_applet_icon(&mk_item("Fcitx", "Input Method", "fcitx-unikey"), &st).unwrap().0;
        assert_eq!(ime_unikey.w, 16);
        assert_eq!(ime_unikey.rows, &icons::ICON_IME_VI_BOX);

        let ime_bamboo =
            pick_applet_icon(&mk_item("Fcitx", "Input Method", "fcitx-bamboo"), &st).unwrap().0;
        assert_eq!(ime_bamboo.w, 16);
        assert_eq!(ime_bamboo.rows, &icons::ICON_IME_VI_BOX);

        let mut ime_label_vi = mk_item("Fcitx", "Input Method", "input-keyboard");
        ime_label_vi.label = "VI".into();
        assert_eq!(pick_applet_icon(&ime_label_vi, &st).unwrap().0.rows, &icons::ICON_IME_VI_BOX);
    }

    #[test]
    fn matches_applet_keywords_case_insensitively() {
        let st = caret_state(true);

        assert!(eq_ci("Vi", "vi"));
        assert!(!eq_ci("Vie", "vi"));
        assert!(starts_with_ci("ETH0", "eth"));
        assert!(!starts_with_ci("en", "eth"));
        assert!(ends_with_ci("Input-US", "-us"));
        assert!(!ends_with_ci("us", "-us"));
        assert!(contains_ci("Nm-Signal-75", "nm-"));
        assert!(contains_ci("foo", ""));

        assert_eq!(
            pick_applet_icon(&mk_item("NM-Applet", "NETWORK", "Eth0"), &st).unwrap().0.rows,
            &icons::ICON_ETH
        );
        assert_eq!(
            pick_applet_icon(&mk_item("BlueMan", "BlueTooth", "Blueman-ACTIVE"), &st)
                .unwrap()
                .0
                .rows,
            &icons::ICON_BT_CONN
        );
        assert_eq!(
            pick_applet_icon(&mk_item("FCITX", "Input Method", "Input-US"), &st).unwrap().0.rows,
            &icons::ICON_IME_EN_BOX
        );
        assert_eq!(
            pick_applet_icon(&mk_item("FCITX", "Input Method", "EN"), &st).unwrap().0.rows,
            &icons::ICON_IME_EN_BOX
        );
        assert_eq!(
            pick_applet_icon(&mk_item("FCITX", "Input Method", "FcItX-UnIkEy"), &st)
                .unwrap()
                .0
                .rows,
            &icons::ICON_IME_VI_BOX
        );
        let mut ime_vn = mk_item("iBus", "INPUT METHOD", "input-keyboard");
        ime_vn.label = " Vn ".into();
        assert_eq!(pick_applet_icon(&ime_vn, &st).unwrap().0.rows, &icons::ICON_IME_VI_BOX);
    }

    #[test]
    fn measures_and_draws_collapsed_and_expanded_tray() {
        let mut fonts = Fonts::new();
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
            sys_hist: crate::msg::SysHistory::default(),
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

        // Expanded: raster 12px, wifi 9x9 -> 14px, IME 16x13 native, blueman 9x9 -> 14px.
        st.tray_open = true;
        let ew = TrayMod::measure(&st, "DP-1", &fonts, 1, false);
        let expected: i32 = st.tray.iter().map(|it| tray_item_size(it, &st).0).sum::<i32>()
            + (st.tray.len() as i32) * ITEM_GAP
            + TOGGLE_W;
        assert_eq!(ew, expected);
        assert_eq!(ew, (APPLET_SZ + 14 + 16 + 14) + 4 * ITEM_GAP + TOGGLE_W);
        zones.clear_all();
        zones.begin_slot(0);
        cv.fill(st.set.theme.bg);
        let mut ui2 = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        TrayMod::draw(&mut ui2, &st, "DP-1", Rect { x: 4, y: 0, w: ew, h: 34 }, false);

        let mut x = 4;
        for (idx, item) in st.tray.iter().enumerate() {
            let (iw, _) = tray_item_size(item, &st);
            let cx = f64::from(x) + f64::from(iw) / 2.0;
            assert_eq!(zones.hit((cx, 17.0)), Some(&Act::TrayActivate(idx)), "item {idx} at {cx}");
            x += iw + ITEM_GAP;
        }
        assert_eq!(zones.hit((f64::from(4 + ew - 7), 17.0)), Some(&Act::TrayToggle));
    }
    fn caret_state(open: bool) -> State {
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
            sys_hist: crate::msg::SysHistory::default(),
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
            tray_open: open,
            tray: Vec::new(),
        }
    }

    fn render_vertical(st: &State) -> (Vec<u8>, i32, i32) {
        let mut fonts = Fonts::new();
        let h = TrayMod::measure(st, "eDP-1", &fonts, 1, true);
        let w = 34;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut zones = Zones::new();
        {
            let mut cv = Canvas::new(&mut buf, w, h, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            TrayMod::draw(&mut ui, st, "eDP-1", Rect { x: 0, y: 0, w, h }, true);
        }
        (buf, w, h)
    }

    /// Lit pixels per row of the caret, top to bottom.
    fn row_widths(buf: &[u8], w: i32, h: i32, bg: [u8; 3]) -> Vec<usize> {
        (0..h).map(|y| (0..w).filter(|&x| px(buf, w, x, y) != bg).count()).collect()
    }

    fn px(buf: &[u8], w: i32, x: i32, y: i32) -> [u8; 3] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i + 2], buf[i + 1], buf[i]]
    }

    fn rgb(argb: u32) -> [u8; 3] {
        [(argb >> 16) as u8, (argb >> 8) as u8, argb as u8]
    }

    #[test]
    fn closed_vertical_caret_points_up_so_it_opens_the_way_the_drawer_grows() {
        let st = caret_state(false);
        let (buf, w, h) = render_vertical(&st);
        assert_eq!((w, h), (34, TOGGLE_W));

        let widths = row_widths(&buf, w, h, rgb(st.set.theme.bg));
        let first = widths.iter().position(|&c| c > 0).expect("caret has ink");
        let last = widths.iter().rposition(|&c| c > 0).expect("caret has ink");
        // A triangle pointing up is narrow at the top and widest at the bottom.
        assert!(widths[first] < widths[last], "wide end must sit at the bottom: {widths:?}");
    }

    #[test]
    fn open_vertical_caret_points_down_and_lights_up() {
        let mut st = caret_state(true);
        st.tray = vec![mk_item("nm-applet", "Network", "nm-signal-75")];
        let (buf, w, h) = render_vertical(&st);
        assert_eq!(h, TrayMod::measure(&st, "eDP-1", &Fonts::new(), 1, true));

        // The toggle owns the last `TOGGLE_W` rows of the open drawer.
        let top = h - TOGGLE_W;
        let widths: Vec<usize> = (0..TOGGLE_W)
            .map(|y| (0..w).filter(|&x| px(&buf, w, x, top + y) != rgb(st.set.theme.bg)).count())
            .collect();
        let first = widths.iter().position(|&c| c > 0).expect("caret has ink");
        let last = widths.iter().rposition(|&c| c > 0).expect("caret has ink");
        assert!(widths[first] > widths[last], "wide end must sit on top: {widths:?}");
        // Open caret takes the accent, so the drawer visibly points back where it came from.
        let bg = rgb(st.set.theme.bg);
        let y = (0..TOGGLE_W).find(|&y| widths[y as usize] > 0).unwrap();
        let x = (0..w).find(|&x| px(&buf, w, x, top + y) != bg).unwrap();
        assert_eq!(px(&buf, w, x, top + y), rgb(st.set.theme.accent));
    }
}
