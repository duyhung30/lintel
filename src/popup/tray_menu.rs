//! Applet menu panel (`tray`): one narrow list that grows by row.

use super::fit_label;
use crate::{
    canvas::Canvas,
    font::Fonts,
    icons,
    msg::{Act, Rect, State, TrayMenuEntry, TrayMenuToggle},
    zones::Zones,
};

/// One applet menu: a narrow list that grows by row, so submenu drill-down can resize it.
pub const TRAY_MENU_W: i32 = 220;
pub const TRAY_MENU_MAX_H: i32 = 420;
const TRAY_MENU_PAD: i32 = 6;
const TRAY_MENU_HEADER_H: i32 = 22;
const TRAY_MENU_ROW_H: i32 = 24;
const TRAY_MENU_SEP_H: i32 = 9;
const TRAY_MENU_INDENT: i32 = 34;

fn tray_menu_header(menu: &crate::msg::TrayMenuState) -> bool {
    !menu.nav_stack.is_empty() || !menu.title.is_empty()
}

pub(super) fn size(st: &State) -> (i32, i32) {
    let Some(menu) = st.tray_menu.as_ref() else {
        return (TRAY_MENU_W, TRAY_MENU_PAD * 2 + TRAY_MENU_ROW_H);
    };
    let mut h = TRAY_MENU_PAD * 2;
    if tray_menu_header(menu) {
        h += TRAY_MENU_HEADER_H;
    }
    for entry in menu.level() {
        h += if entry.separator { TRAY_MENU_SEP_H } else { TRAY_MENU_ROW_H };
    }
    let min = TRAY_MENU_PAD * 2 + TRAY_MENU_ROW_H;
    (TRAY_MENU_W, h.clamp(min, TRAY_MENU_MAX_H))
}

pub(super) fn draw_tray_menu_popup(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &mut State,
    w: i32,
    h: i32,
) {
    let Some(menu) = st.tray_menu.as_ref() else {
        return;
    };
    let t = st.set.theme;
    let (ascent, line_h) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);
    let mut y = TRAY_MENU_PAD;
    let bottom = (h - TRAY_MENU_PAD).max(y);

    if tray_menu_header(menu) {
        if menu.nav_stack.is_empty() {
            let title =
                fit_label(&menu.title, w - 24, fonts, st.set.font_px, cv.scale, st.set.pixel_font);
            fonts.draw_text(
                cv,
                title.as_str(),
                12,
                y + (TRAY_MENU_HEADER_H - line_h) / 2 + ascent,
                st.set.font_px,
                st.set.pixel_font,
                t.dim,
            );
        } else {
            fonts.draw_text(
                cv,
                "< BACK",
                12,
                y + (TRAY_MENU_HEADER_H - line_h) / 2 + ascent,
                st.set.font_px,
                st.set.pixel_font,
                t.accent,
            );
            zones.push(0, Rect { x: 0, y, w, h: TRAY_MENU_HEADER_H }, Act::TrayMenuBack);
        }
        y += TRAY_MENU_HEADER_H;
        cv.rect(8, y - 3, w - 16, 1, t.border);
    }

    for entry in menu.level() {
        if entry.separator {
            if y + TRAY_MENU_SEP_H > bottom {
                break;
            }
            cv.rect(8, y + TRAY_MENU_SEP_H / 2, w - 16, 1, t.border);
            y += TRAY_MENU_SEP_H;
            continue;
        }
        if y + TRAY_MENU_ROW_H > bottom {
            break;
        }
        draw_tray_menu_entry(cv, fonts, zones, st, entry, &MenuRow { y, w, ascent, line_h });
        y += TRAY_MENU_ROW_H;
    }
}

/// Row geometry shared by every entry, so the drawing helper stays under clippy's argument limit.
struct MenuRow {
    y: i32,
    w: i32,
    ascent: i32,
    line_h: i32,
}

fn draw_tray_menu_entry(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &State,
    entry: &TrayMenuEntry,
    row: &MenuRow,
) {
    let t = &st.set.theme;
    let (y, w) = (row.y, row.w);
    let text_y = y + (TRAY_MENU_ROW_H - row.line_h) / 2 + row.ascent;

    match entry.toggle {
        TrayMenuToggle::Checkmark(on) => {
            let mark = if on { "[X]" } else { "[ ]" };
            fonts.draw_text(
                cv,
                mark,
                10,
                text_y,
                st.set.font_px,
                st.set.pixel_font,
                if on { t.accent } else { t.dim },
            );
        }
        TrayMenuToggle::Radio(on) => {
            let mark = if on { "(*)" } else { "( )" };
            fonts.draw_text(
                cv,
                mark,
                10,
                text_y,
                st.set.font_px,
                st.set.pixel_font,
                if on { t.accent } else { t.dim },
            );
        }
        TrayMenuToggle::None => {}
    }

    let label_x = TRAY_MENU_INDENT;
    let arrow_w = if entry.children.is_empty() { 0 } else { 14 };
    let label = fit_label(
        &entry.label,
        w - label_x - arrow_w - 10,
        fonts,
        st.set.font_px,
        cv.scale,
        st.set.pixel_font,
    );
    let color = if entry.enabled { t.accent } else { t.dim };
    fonts.draw_text(cv, label.as_str(), label_x, text_y, st.set.font_px, st.set.pixel_font, color);

    if !entry.children.is_empty() {
        cv.blit_icon_1bit(w - 18, y + (TRAY_MENU_ROW_H - 8) / 2, &icons::CHEVRON_RIGHT, color);
    }

    if entry.enabled {
        let r = Rect { x: 0, y, w, h: TRAY_MENU_ROW_H };
        if entry.children.is_empty() {
            zones.push(0, r, Act::TrayMenuClick(entry.id));
        } else {
            zones.push(0, r, Act::TrayMenuSubmenu(entry.id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::popup_size;
    use super::*;
    use crate::msg::PopupKind;

    fn menu_entry(
        id: i32,
        label: &str,
        enabled: bool,
        children: Vec<TrayMenuEntry>,
    ) -> TrayMenuEntry {
        TrayMenuEntry {
            id,
            label: label.into(),
            enabled,
            separator: false,
            toggle: TrayMenuToggle::None,
            children,
        }
    }

    fn menu_state(title: &str, root: Vec<TrayMenuEntry>) -> crate::msg::TrayMenuState {
        crate::msg::TrayMenuState {
            service: ":1.9".into(),
            menu_path: "/MenuBar".into(),
            title: title.into(),
            root,
            nav_stack: Vec::new(),
        }
    }

    #[test]
    fn tray_menu_size_follows_rows_header_and_cap() {
        let mut st = State {
            idle_inhibit: true,
            tray_menu: Some(menu_state(
                "",
                vec![
                    menu_entry(1, "Open", true, Vec::new()),
                    menu_entry(2, "Quit", true, Vec::new()),
                ],
            )),
            ..State::default()
        };
        let (w, h) = popup_size(PopupKind::TrayMenu, &st);
        assert_eq!(w, TRAY_MENU_W);
        assert_eq!(h, TRAY_MENU_PAD * 2 + 2 * TRAY_MENU_ROW_H);

        // A title (or a submenu) adds the header row.
        st.tray_menu.as_mut().unwrap().title = "Antigravity".into();
        let (_, with_title) = popup_size(PopupKind::TrayMenu, &st);
        assert_eq!(with_title, h + TRAY_MENU_HEADER_H);

        // Submenus swap the level and keep the header for `< BACK`.
        let sub = menu_entry(
            10,
            "More",
            true,
            vec![menu_entry(11, "A", true, Vec::new()), menu_entry(12, "B", true, Vec::new())],
        );
        st.tray_menu = Some(menu_state("", vec![sub]));
        let (_, root_h) = popup_size(PopupKind::TrayMenu, &st);
        st.tray_menu.as_mut().unwrap().nav_stack.push(10);
        let (_, sub_h) = popup_size(PopupKind::TrayMenu, &st);
        assert_eq!(sub_h, TRAY_MENU_PAD * 2 + TRAY_MENU_HEADER_H + 2 * TRAY_MENU_ROW_H);
        assert!(sub_h > root_h);

        // A long menu is clipped to the documented maximum instead of running off the screen.
        let many: Vec<TrayMenuEntry> =
            (0..40).map(|id| menu_entry(id, "Row", true, Vec::new())).collect();
        st.tray_menu = Some(menu_state("", many));
        let (_, capped) = popup_size(PopupKind::TrayMenu, &st);
        assert_eq!(capped, TRAY_MENU_MAX_H);
    }

    #[test]
    fn tray_menu_draws_rows_and_routes_actions() {
        let mut fonts = Fonts::new();
        let mut sep = menu_entry(3, "", true, Vec::new());
        sep.separator = true;
        let mut st = State {
            idle_inhibit: true,
            tray_menu: Some(menu_state(
                "",
                vec![
                    menu_entry(1, "Open", true, Vec::new()),
                    menu_entry(2, "Disabled", false, Vec::new()),
                    sep,
                    menu_entry(4, "More", true, vec![menu_entry(5, "Nested", true, Vec::new())]),
                ],
            )),
            ..State::default()
        };

        let (w, h) = popup_size(PopupKind::TrayMenu, &st);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut cv = Canvas::new(&mut buf, w, h, 1, false).unwrap();
        let mut zones = Zones::new();
        zones.begin_slot(0);
        draw_tray_menu_popup(&mut cv, &mut fonts, &mut zones, &mut st, w, h);

        let row = |i: i32| TRAY_MENU_PAD + i * TRAY_MENU_ROW_H + TRAY_MENU_ROW_H / 2;
        let centre = f64::from(w) / 2.0;
        assert_eq!(zones.hit((centre, f64::from(row(0)))), Some(&Act::TrayMenuClick(1)));
        // Disabled rows are inert.
        assert_eq!(zones.hit((centre, f64::from(row(1)))), None);
        // The separator is drawn between row 2 and row 3, and carries no hit zone.
        let sep_y = TRAY_MENU_PAD + 2 * TRAY_MENU_ROW_H + TRAY_MENU_SEP_H / 2;
        assert_eq!(zones.hit((centre, f64::from(sep_y))), None);
        let sub_y = TRAY_MENU_PAD + 2 * TRAY_MENU_ROW_H + TRAY_MENU_SEP_H + TRAY_MENU_ROW_H / 2;
        assert_eq!(zones.hit((centre, f64::from(sub_y))), Some(&Act::TrayMenuSubmenu(4)));

        // Drilling into `More` adds the BACK header and swaps the row set.
        st.tray_menu.as_mut().unwrap().nav_stack.push(4);
        let (w2, h2) = popup_size(PopupKind::TrayMenu, &st);
        let mut buf2 = vec![0u8; (w2 * h2 * 4) as usize];
        let mut cv2 = Canvas::new(&mut buf2, w2, h2, 1, false).unwrap();
        let mut zones2 = Zones::new();
        zones2.begin_slot(0);
        draw_tray_menu_popup(&mut cv2, &mut fonts, &mut zones2, &mut st, w2, h2);
        assert_eq!(
            zones2.hit((centre, f64::from(TRAY_MENU_PAD + TRAY_MENU_HEADER_H / 2))),
            Some(&Act::TrayMenuBack)
        );
        assert_eq!(
            zones2
                .hit((centre, f64::from(TRAY_MENU_PAD + TRAY_MENU_HEADER_H + TRAY_MENU_ROW_H / 2))),
            Some(&Act::TrayMenuClick(5))
        );
    }
}
