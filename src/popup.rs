use std::fmt::Write as _;

use smithay_client_toolkit::shell::xdg::{XdgPositioner, XdgShell};
use wayland_protocols::xdg::shell::client::xdg_positioner::{
    Anchor as PosAnchor, ConstraintAdjustment, Gravity,
};

use crate::{
    canvas::Canvas,
    config::BarPos,
    font::Fonts,
    icons,
    modules::{vol::pick_vol_icon, StackStr},
    msg::{Act, PopupKind, Ram, Rect, State},
    zones::Zones,
};

#[cfg(feature = "tray")]
use crate::msg::{TrayMenuEntry, TrayMenuToggle};

pub const CAL_W: i32 = 248;
pub const CAL_H: i32 = 216;
pub const SYS_W: i32 = 272;
pub const SYS_H: i32 = 228;
pub const SOUND_W: i32 = 264;
pub const WX_W: i32 = 280;
pub const WX_H: i32 = 266;
/// One applet menu: a narrow list that grows by row, so submenu drill-down can resize it.
#[cfg(feature = "tray")]
pub const TRAY_MENU_W: i32 = 220;
#[cfg(feature = "tray")]
pub const TRAY_MENU_MAX_H: i32 = 420;
#[cfg(feature = "tray")]
const TRAY_MENU_PAD: i32 = 6;
#[cfg(feature = "tray")]
const TRAY_MENU_HEADER_H: i32 = 22;
#[cfg(feature = "tray")]
const TRAY_MENU_ROW_H: i32 = 24;
#[cfg(feature = "tray")]
const TRAY_MENU_SEP_H: i32 = 9;
#[cfg(feature = "tray")]
const TRAY_MENU_INDENT: i32 = 34;
const SOUND_TOP_H: i32 = 76;
const SINK_ROW_H: i32 = 26;
const SOUND_PAD_B: i32 = 10;

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Returns Monday=0..Sunday=6 for the 1st of `(year, month)`.
pub fn first_weekday_mon0(year: i32, month: u8) -> u8 {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = usize::from(month.clamp(1, 12));
    let mut y = year;
    if m < 3 {
        y -= 1;
    }
    let sun0 = (y + y / 4 - y / 100 + y / 400 + t[m - 1] + 1).rem_euclid(7) as u8;
    (sun0 + 6) % 7
}

pub fn step_month(year: i32, month: u8, delta: i8) -> (i32, u8) {
    let m = month.clamp(1, 12) as i32 + i32::from(delta);
    if m < 1 {
        (year - 1, 12)
    } else if m > 12 {
        (year + 1, 1)
    } else {
        (year, m as u8)
    }
}

fn month_name(month: u8) -> &'static str {
    match month {
        1 => "JANUARY",
        2 => "FEBRUARY",
        3 => "MARCH",
        4 => "APRIL",
        5 => "MAY",
        6 => "JUNE",
        7 => "JULY",
        8 => "AUGUST",
        9 => "SEPTEMBER",
        10 => "OCTOBER",
        11 => "NOVEMBER",
        12 => "DECEMBER",
        _ => "???",
    }
}

pub fn popup_size(kind: PopupKind, st: &State) -> (i32, i32) {
    match kind {
        PopupKind::Cal => (CAL_W, CAL_H),
        PopupKind::Sys => (SYS_W, SYS_H),
        PopupKind::Wx => (WX_W, WX_H),
        // The control centre keeps one width and drops the MPRIS card when no player answers,
        // which is what moves the footer up by 52px.
        PopupKind::Cc => (
            crate::control_center::CC_W,
            crate::control_center::height(st.cc.probe.media.is_some()),
        ),
        PopupKind::Sound => {
            let rows = st.vol.sinks.len().max(1) as i32;
            (SOUND_W, SOUND_TOP_H + rows * SINK_ROW_H + SOUND_PAD_B)
        }
        #[cfg(feature = "tray")]
        PopupKind::TrayMenu => tray_menu_size(st),
    }
}

#[cfg(feature = "tray")]
fn tray_menu_header(menu: &crate::msg::TrayMenuState) -> bool {
    !menu.nav_stack.is_empty() || !menu.title.is_empty()
}

#[cfg(feature = "tray")]
fn tray_menu_size(st: &State) -> (i32, i32) {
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

/// Air between the bar's inner edge and every popup surface: `cal`, `sys`, `sound`, `wx` and `cc`
/// all hang `POPUP_GAP` px away from the bar so they share one visual baseline.
pub const POPUP_GAP: i32 = 8;

/// Offset that pushes a popup `POPUP_GAP` px away from the bar, per bar edge.
pub fn popup_gap_offset(bar_pos: BarPos) -> (i32, i32) {
    match bar_pos {
        BarPos::Top => (0, POPUP_GAP),
        BarPos::Bottom => (0, -POPUP_GAP),
        BarPos::Left => (POPUP_GAP, 0),
        BarPos::Right => (-POPUP_GAP, 0),
    }
}

/// Anchor point of the parent rect and the direction the popup grows from it, per bar edge.
///
/// One rule for every panel: centred along the bar, `POPUP_GAP` px off it across the bar. The
/// anchor names the point of the anchor rect, the gravity names the *direction* the popup extends
/// from it, and an edge gravity also centres the popup on the axis that has no gravity
/// (xdg-shell, stable `xdg_positioner.set_gravity`).
pub(crate) fn placement(bar_pos: BarPos) -> (PosAnchor, Gravity) {
    match bar_pos {
        BarPos::Top => (PosAnchor::Bottom, Gravity::Bottom),
        BarPos::Bottom => (PosAnchor::Top, Gravity::Top),
        BarPos::Left => (PosAnchor::Right, Gravity::Right),
        BarPos::Right => (PosAnchor::Left, Gravity::Left),
    }
}

/// Widen an applet's icon box to the bar's full cross-axis extent, so a panel opens with the same
/// anchor as a chip's module rect: bar-aligned across, centred on the trigger along the bar.
#[cfg(feature = "tray")]
pub fn aligned_anchor(rect: Rect, surface_w: i32, surface_h: i32, bar_pos: BarPos) -> Rect {
    if bar_pos.is_vertical() {
        Rect { x: 0, y: rect.y, w: surface_w, h: rect.h }
    } else {
        Rect { x: rect.x, y: 0, w: rect.w, h: surface_h }
    }
}

pub fn build_positioner(
    xdg_shell: &XdgShell,
    bar_pos: BarPos,
    anchor_rect: Rect,
    w: i32,
    h: i32,
) -> Result<XdgPositioner, smithay_client_toolkit::error::GlobalError> {
    let pos = XdgPositioner::new(xdg_shell)?;
    pos.set_size(w.max(1), h.max(1));
    pos.set_anchor_rect(anchor_rect.x, anchor_rect.y, anchor_rect.w.max(1), anchor_rect.h.max(1));

    let (anchor, gravity) = placement(bar_pos);
    pos.set_anchor(anchor);
    pos.set_gravity(gravity);

    let (gap_x, gap_y) = popup_gap_offset(bar_pos);
    pos.set_offset(gap_x, gap_y);
    pos.set_constraint_adjustment(
        ConstraintAdjustment::SlideX
            | ConstraintAdjustment::SlideY
            | ConstraintAdjustment::FlipX
            | ConstraintAdjustment::FlipY,
    );
    Ok(pos)
}

pub fn draw_popup(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &mut State,
    w: i32,
    h: i32,
) {
    zones.clear_all();
    zones.begin_slot(0);

    let t = &st.set.theme;
    cv.fill(t.panel);
    cv.outline(0, 0, w, h, 1, t.border);

    let kind = st.popup.as_ref().map(|p| p.kind).unwrap_or(PopupKind::Cal);
    match kind {
        PopupKind::Cal => draw_cal_popup(cv, fonts, zones, st, w),
        PopupKind::Sys => draw_sys_popup(cv, fonts, st, w),
        PopupKind::Sound => draw_sound_popup(cv, fonts, zones, st, w),
        PopupKind::Wx => draw_wx_popup(cv, fonts, st, w),
        PopupKind::Cc => crate::control_center::draw(cv, fonts, zones, st),
        #[cfg(feature = "tray")]
        PopupKind::TrayMenu => draw_tray_menu_popup(cv, fonts, zones, st, w, h),
    }
}

fn draw_cal_popup(cv: &mut Canvas<'_>, fonts: &mut Fonts, zones: &mut Zones, st: &State, w: i32) {
    let t = &st.set.theme;
    let (year, month) = st
        .popup
        .as_ref()
        .map(|p| (p.cal_year, p.cal_month))
        .unwrap_or((st.clock.year, st.clock.month));
    let (ascent, line_h) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);

    let mut header = StackStr::<24>::new();
    let _ = write!(header, "{} {}", month_name(month), year);
    let hy = 12 + (20 - line_h) / 2 + ascent;
    fonts.draw_text(cv, header.as_str(), 16, hy, st.set.font_px, st.set.pixel_font, t.text);

    // Subtle month step controls on the right side of header
    let prev_r = Rect { x: w - 48, y: 12, w: 18, h: 20 };
    let next_r = Rect { x: w - 26, y: 12, w: 18, h: 20 };
    cv.blit_icon_1bit(prev_r.x + 3, prev_r.y + 4, &icons::CHEVRON_LEFT, t.dim);
    cv.blit_icon_1bit(next_r.x + 3, next_r.y + 4, &icons::CHEVRON_RIGHT, t.dim);
    zones.push(0, prev_r, Act::CalPrevMonth);
    zones.push(0, next_r, Act::CalNextMonth);

    // 1px hairline divider below header
    cv.rect(12, 38, w - 24, 1, t.border);

    let col_w = 30;
    let x0 = (w - col_w * 7) / 2;
    let weekdays = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    for (col, wd) in weekdays.iter().enumerate() {
        let tw = fonts.measure_text(wd, st.set.font_px, cv.scale, st.set.pixel_font);
        let tx = x0 + (col as i32) * col_w + (col_w - tw) / 2;
        fonts.draw_text(cv, wd, tx, 48 + ascent, st.set.font_px, st.set.pixel_font, t.dim);
    }

    let first_col = i32::from(first_weekday_mon0(year, month));
    let total_days = days_in_month(year, month);
    for day in 1..=total_days {
        let idx = first_col + i32::from(day - 1);
        let col = idx % 7;
        let row = idx / 7;
        let cell_x = x0 + col * col_w;
        let cell_y = 68 + row * 23;

        let is_today = year == st.clock.year && month == st.clock.month && day == st.clock.day;
        let fg = if is_today {
            cv.rect(cell_x + 2, cell_y, col_w - 4, 21, t.accent);
            t.bg
        } else if col >= 5 {
            t.dim
        } else {
            t.text
        };

        let mut dstr = StackStr::<4>::new();
        let _ = write!(dstr, "{day}");
        let dw = fonts.measure_text(dstr.as_str(), st.set.font_px, cv.scale, st.set.pixel_font);
        fonts.draw_text(
            cv,
            dstr.as_str(),
            cell_x + (col_w - dw) / 2,
            cell_y + (21 - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            fg,
        );
    }
}

struct SysCard<'a> {
    x: i32,
    y: i32,
    w: i32,
    title: &'a str,
    val: &'a str,
    samples: &'a [u8; 20],
    max_val: u8,
    bar_col: u32,
}

fn draw_sys_card(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, c: &SysCard<'_>) {
    let card_h = 64;
    let t = &st.set.theme;
    cv.rect(c.x, c.y, c.w, card_h, t.bg);
    cv.outline(c.x, c.y, c.w, card_h, 1, t.border);

    let (ascent, _) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);
    let ty = c.y + 9 + ascent;
    fonts.draw_text(cv, c.title, c.x + 10, ty, st.set.font_px, st.set.pixel_font, t.dim);
    let vw = fonts.measure_text(c.val, st.set.font_px, cv.scale, st.set.pixel_font);
    fonts.draw_text(cv, c.val, c.x + c.w - 10 - vw, ty, st.set.font_px, st.set.pixel_font, t.text);

    let bar_w = 7;
    let gap = 5;
    let chart_w = 20 * bar_w + 19 * gap;
    let bx0 = c.x + (c.w - chart_w) / 2;
    let base_y = c.y + card_h - 10;
    let max_h = 22;
    let denom = i32::from(c.max_val.max(1));

    for (i, &sample) in c.samples.iter().enumerate() {
        let bx = bx0 + (i as i32) * (bar_w + gap);
        let bh = ((i32::from(sample.min(c.max_val)) * max_h) / denom).clamp(3, max_h);
        cv.rect(bx, base_y - bh, bar_w, bh, c.bar_col);
    }
}

/// `MEMORY` card readout: percentage first, then used/total in GB.
fn ram_label(ram: Option<Ram>) -> StackStr<24> {
    let mut s = StackStr::<24>::new();
    match ram {
        Some(r) => {
            let used_tenths = (r.used_mb.min(999_999) * 10 + 512) / 1024;
            let tot_gb = (r.total_mb + 512) / 1024;
            let _ =
                write!(s, "{}%  {}.{}/{} GB", r.pct, used_tenths / 10, used_tenths % 10, tot_gb);
        }
        None => {
            let _ = s.write_str("--");
        }
    }
    s
}

fn draw_sys_popup(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, w: i32) {
    let t = &st.set.theme;
    let card_x = 10;
    let card_w = w - 20;

    let mut cpu_s = StackStr::<8>::new();
    match st.cpu {
        Some(c) => {
            let _ = write!(cpu_s, "{}%", c.pct);
        }
        None => {
            let _ = cpu_s.write_str("--");
        }
    }
    draw_sys_card(
        cv,
        fonts,
        st,
        &SysCard {
            x: card_x,
            y: 10,
            w: card_w,
            title: "CPU",
            val: cpu_s.as_str(),
            samples: &st.sys_hist.cpu,
            max_val: 100,
            bar_col: t.accent,
        },
    );

    let ram_s = ram_label(st.ram);
    draw_sys_card(
        cv,
        fonts,
        st,
        &SysCard {
            x: card_x,
            y: 82,
            w: card_w,
            title: "MEMORY",
            val: ram_s.as_str(),
            samples: &st.sys_hist.ram,
            max_val: 100,
            bar_col: t.ok,
        },
    );

    let mut temp_s = StackStr::<8>::new();
    let temp_col = match st.temp {
        Some(tp) => {
            let _ = write!(temp_s, "{}°C", tp.celsius);
            if tp.celsius >= 85 {
                t.err
            } else if tp.celsius >= 75 {
                t.warn
            } else {
                t.text
            }
        }
        None => {
            let _ = temp_s.write_str("--");
            t.dim
        }
    };
    draw_sys_card(
        cv,
        fonts,
        st,
        &SysCard {
            x: card_x,
            y: 154,
            w: card_w,
            title: "TEMP",
            val: temp_s.as_str(),
            samples: &st.sys_hist.temp,
            max_val: 100,
            bar_col: temp_col,
        },
    );
}

fn draw_sound_popup(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &mut State,
    w: i32,
) {
    let t = st.set.theme;
    let (ascent, line_h) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);

    // Mute button
    let mute_r = Rect { x: 12, y: 12, w: 96, h: 24 };
    cv.rect(mute_r.x, mute_r.y, mute_r.w, mute_r.h, t.bg);
    cv.outline(mute_r.x, mute_r.y, mute_r.w, mute_r.h, 1, t.border);
    let icon = pick_vol_icon(&st.vol);
    let icon_col = if st.vol.muted { t.err } else { t.accent };
    icons::draw_icon_9x9_canvas(
        cv,
        mute_r.x + 5,
        mute_r.y + (mute_r.h - 18) / 2,
        icon,
        2,
        icon_col,
    );
    let mute_lbl = if st.vol.muted { "MUTED" } else { "MUTE" };
    fonts.draw_text(
        cv,
        mute_lbl,
        mute_r.x + 28,
        mute_r.y + (mute_r.h - line_h) / 2 + ascent,
        st.set.font_px,
        st.set.pixel_font,
        if st.vol.muted { t.err } else { t.text },
    );
    zones.push(0, mute_r, Act::VolMute);

    // Volume % label
    let mut pct_s = StackStr::<8>::new();
    let _ = write!(pct_s, "{}%", st.vol.value);
    let pw = fonts.measure_text(pct_s.as_str(), st.set.font_px, cv.scale, st.set.pixel_font);
    fonts.draw_text(
        cv,
        pct_s.as_str(),
        w - 12 - pw,
        12 + (24 - line_h) / 2 + ascent,
        st.set.font_px,
        st.set.pixel_font,
        t.text,
    );

    // Slider track
    let track_r = Rect { x: 12, y: 46, w: w - 24, h: 12 };
    let hit_r = Rect { x: 12, y: 40, w: w - 24, h: 24 };
    if let Some(p) = st.popup.as_mut() {
        p.slider_rect = Some(track_r);
    }
    cv.rect(track_r.x, track_r.y, track_r.w, track_r.h, t.bg);
    cv.outline(track_r.x, track_r.y, track_r.w, track_r.h, 1, t.border);
    let fill_pct = i32::from(st.vol.value.min(100));
    let fill_w = (track_r.w * fill_pct / 100).max(if fill_pct > 0 { 4 } else { 0 });
    let fill_col = if st.vol.muted {
        t.dim
    } else if st.vol.value > 100 {
        t.warn
    } else {
        t.accent
    };
    if fill_w > 0 {
        cv.rect(track_r.x, track_r.y, fill_w, track_r.h, fill_col);
    }
    let knob_x = (track_r.x + fill_w - 2).clamp(track_r.x, track_r.x + track_r.w - 4);
    cv.rect(knob_x, track_r.y - 2, 4, track_r.h + 4, t.text);
    zones.push(0, hit_r, Act::VolSet(st.vol.value));

    // Sink list
    let mut y = SOUND_TOP_H;
    if st.vol.sinks.is_empty() {
        fonts.draw_text(
            cv,
            "NO OUTPUT SINKS",
            12,
            y + (SINK_ROW_H - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            t.dim,
        );
        return;
    }

    for sink in &st.vol.sinks {
        let row_r = Rect { x: 12, y, w: w - 24, h: SINK_ROW_H - 2 };
        if sink.is_default {
            cv.rect(row_r.x, row_r.y, row_r.w, row_r.h, t.bg);
            cv.outline(row_r.x, row_r.y, row_r.w, row_r.h, 1, t.border);
            cv.blit_icon_1bit(row_r.x + 4, row_r.y + 6, &icons::SINK_CHECK, t.accent);
        }

        let text_x = row_r.x + 20;
        let max_tw = (row_r.w - 24).max(20);
        let mut label = StackStr::<48>::new();
        let src = if sink.desc.is_empty() { sink.name.as_str() } else { sink.desc.as_str() };
        for (idx, ch) in src.char_indices() {
            let end = idx + ch.len_utf8();
            if end > 44 {
                let _ = label.write_str("...");
                break;
            }
            if fonts.measure_text(&src[..end], st.set.font_px, cv.scale, st.set.pixel_font) > max_tw
            {
                let _ = label.write_str("...");
                break;
            }
            let _ = label.write_char(ch);
        }

        fonts.draw_text(
            cv,
            label.as_str(),
            text_x,
            row_r.y + (row_r.h - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            if sink.is_default { t.text } else { t.dim },
        );
        zones.push(0, row_r, Act::SinkSelect(sink.name.clone()));
        y += SINK_ROW_H;
    }
}

pub fn slider_pct_from_x(track: Rect, pointer_x: f64) -> u8 {
    if track.w <= 0 {
        return 0;
    }
    let rel = (pointer_x - f64::from(track.x)) / f64::from(track.w);
    (rel.clamp(0.0, 1.0) * 100.0).round() as u8
}

// --- Weather panel (`wx`, 280x266) ------------------------------------------------------

const WX_PX: u32 = 10; // 3x5 font at 2x
const WX_HERO_PX: u32 = 20; // 3x5 font at 4x
const WX_INNER_X: i32 = 12;
const WX_INNER_W: i32 = 256;
const WX_RIGHT: i32 = 268;

fn weekday_label(weekday: u8) -> &'static str {
    match weekday {
        0 => "T2",
        1 => "T3",
        2 => "T4",
        3 => "T5",
        4 => "T6",
        5 => "T7",
        _ => "CN",
    }
}

fn wx_text(cv: &mut Canvas<'_>, fonts: &mut Fonts, s: &str, x: i32, top: i32, px: u32, col: u32) {
    let (ascent, _) = fonts.line_metrics(px, cv.scale, true);
    fonts.draw_text(cv, s, x, top + ascent, px, true, col);
}

fn wx_text_right(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    s: &str,
    right: i32,
    top: i32,
    px: u32,
    col: u32,
) {
    let w = fonts.measure_text(s, px, cv.scale, true);
    wx_text(cv, fonts, s, right - w, top, px, col);
}

fn wx_text_center(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    s: &str,
    cx: i32,
    top: i32,
    px: u32,
    col: u32,
) {
    let w = fonts.measure_text(s, px, cv.scale, true);
    wx_text(cv, fonts, s, cx - w / 2, top, px, col);
}

fn draw_l_notches(cv: &mut Canvas<'_>, x: i32, y: i32, w: i32, h: i32, col: u32) {
    let (r, b) = (x + w - 1, y + h - 1);
    cv.rect(x, y, 3, 1, col);
    cv.rect(x, y, 1, 3, col);
    cv.rect(r - 2, y, 3, 1, col);
    cv.rect(r, y, 1, 3, col);
    cv.rect(x, b, 3, 1, col);
    cv.rect(x, b - 2, 1, 3, col);
    cv.rect(r - 2, b, 3, 1, col);
    cv.rect(r, b - 2, 1, 3, col);
}

fn draw_wx_popup(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, w: i32) {
    let t = &st.set.theme;
    let wx = st.wx;

    // Shell: halo + panel + frame + notches.
    cv.rect(0, 0, w, WX_H, t.bg);
    cv.rect(2, 2, WX_W - 4, WX_H - 4, t.panel);
    cv.outline(2, 2, WX_W - 4, WX_H - 4, 1, t.border);
    draw_l_notches(cv, 2, 2, WX_W - 4, WX_H - 4, t.border);

    // Header: city on the left, freshness on the right.
    cv.rect(3, 3, WX_W - 6, 22, t.panel);
    cv.rect(3, 25, WX_W - 6, 1, t.border);
    let city_raw = crate::weather::city_label(&st.set.weather.city);
    let end = city_raw.iter().rposition(|&b| b != b' ').map_or(0, |i| i + 1);
    let city = std::str::from_utf8(&city_raw[..end]).unwrap_or("?");
    wx_text(cv, fonts, city, WX_INNER_X, 9, WX_PX, t.accent);
    let mut stamp = StackStr::<16>::new();
    match wx {
        Some(snap) if !snap.offline => {
            let _ = write!(stamp, "UPD {:02}:{:02}", snap.updated_hhmm.0, snap.updated_hhmm.1);
            wx_text_right(cv, fonts, stamp.as_str(), WX_RIGHT, 9, WX_PX, t.dim);
        }
        _ => wx_text_right(cv, fonts, "OFFLINE", WX_RIGHT, 9, WX_PX, t.err),
    }

    // Hero block: icon tile + temperature + condition line.
    cv.rect(12, 34, 39, 39, t.panel);
    cv.outline(12, 34, 39, 39, 1, t.border);
    let hero_icon = crate::modules::weather::wx_icon_bitmap(wx.map(|s| s.icon));
    icons::draw_icon_9x9_canvas(cv, 18, 40, hero_icon, 3, t.accent);

    let mut buf = StackStr::<12>::new();
    match wx {
        Some(snap) => {
            let _ = write!(buf, "{}°C", snap.temp_c);
        }
        None => {
            let _ = write!(buf, "--°C");
        }
    }
    wx_text(cv, fonts, buf.as_str(), 60, 36, WX_HERO_PX, t.accent);

    let cond = wx.map_or("NO DATA", |s| s.cond);
    wx_text(cv, fonts, cond, 60, 62, WX_PX, t.dim);
    let mut feels = StackStr::<14>::new();
    match wx {
        Some(snap) => {
            let _ = write!(feels, "FEELS {}°", snap.feels_c);
        }
        None => {
            let _ = write!(feels, "FEELS --°");
        }
    }
    wx_text_right(cv, fonts, feels.as_str(), WX_RIGHT, 62, WX_PX, t.dim);

    // HUM / WIND / RAIN tiles.
    let cells = [("HUM", 0u8, 12), ("WIND", 1, 99), ("RAIN", 2, 186)];
    for (label, kind, x) in cells {
        let hot = kind == 2 && wx.is_some_and(|s| s.rain_pct >= 50);
        let border = if hot { t.accent } else { t.border };
        cv.rect(x, 80, 81, 28, t.panel);
        cv.outline(x, 80, 81, 28, 1, border);
        wx_text_center(cv, fonts, label, x + 40, 84, WX_PX, t.dim);
        let mut v = StackStr::<10>::new();
        let _ = match (kind, wx) {
            (0, Some(s)) => write!(v, "{}%", s.humidity),
            (1, Some(s)) => write!(v, "{} KM", s.wind_kmh),
            (2, Some(s)) => write!(v, "{}%", s.rain_pct),
            (0, None) => write!(v, "--%"),
            (1, None) => write!(v, "-- KM"),
            _ => write!(v, "--%"),
        };
        let col = if hot { t.accent } else { t.text };
        wx_text_center(cv, fonts, v.as_str(), x + 40, 96, WX_PX, col);
    }

    cv.rect(WX_INNER_X, 114, WX_INNER_W, 1, t.border);

    // Five +3h steps; the first column is boxed to mark "now".
    for i in 0..5usize {
        let x = WX_INNER_X + i as i32 * 51;
        let cx = x + 25;
        if i == 0 {
            // Tall enough to enclose the 10px temperature row at y = 155.
            cv.rect(13, 119, 49, 48, t.panel);
            cv.outline(13, 119, 49, 48, 1, t.border);
        }
        let slot = wx.map(|s| s.hourly[i]);
        let mut h = StackStr::<6>::new();
        match slot {
            Some(s) => {
                let _ = write!(h, "{}H", s.hour);
            }
            None => {
                let _ = write!(h, "--H");
            }
        }
        wx_text_center(cv, fonts, h.as_str(), cx, 123, WX_PX, t.dim);
        let icon = crate::modules::weather::wx_icon_bitmap(slot.map(|s| s.icon));
        icons::draw_icon_9x9_canvas(cv, cx - 9, 135, icon, 2, t.text);
        let mut tp = StackStr::<6>::new();
        match slot {
            Some(s) => {
                let _ = write!(tp, "{}°", s.temp_c);
            }
            None => {
                let _ = write!(tp, "--°");
            }
        }
        wx_text_center(cv, fonts, tp.as_str(), cx, 155, WX_PX, t.text);
    }

    cv.rect(WX_INNER_X, 171, WX_INNER_W, 1, t.border);

    // Three day rows with a shared min/max bar.
    let (mut lo_all, mut hi_all) = (0i8, 0i8);
    if let Some(snap) = wx {
        lo_all = snap.daily.iter().map(|d| d.lo_c).min().unwrap_or(0);
        hi_all = snap.daily.iter().map(|d| d.hi_c).max().unwrap_or(0);
    }
    let span = i32::from(hi_all) - i32::from(lo_all);
    let span = span.max(1);
    for (idx, day) in (0..3).map(|i| (i, wx.map(|s| s.daily[i]))) {
        let ry = 179 + idx as i32 * 28;
        cv.rect(WX_INNER_X, ry, WX_INNER_W, 24, t.panel);
        cv.outline(WX_INNER_X, ry, WX_INNER_W, 24, 1, t.border);

        let name = weekday_label(day.map_or(6, |d| d.weekday));
        wx_text(cv, fonts, name, 20, ry + 7, WX_PX, t.text);

        let icon = crate::modules::weather::wx_icon_bitmap(day.map(|d| d.icon));
        icons::draw_icon_9x9_canvas(cv, 46, ry + 3, icon, 2, t.text);

        let mut lo = StackStr::<6>::new();
        let mut hi = StackStr::<6>::new();
        match day {
            Some(d) => {
                let _ = write!(lo, "{}°", d.lo_c);
                let _ = write!(hi, "{}°", d.hi_c);
            }
            None => {
                let _ = write!(lo, "--°");
                let _ = write!(hi, "--°");
            }
        }
        wx_text(cv, fonts, lo.as_str(), 76, ry + 7, WX_PX, t.dim);
        wx_text_right(cv, fonts, hi.as_str(), 262, ry + 7, WX_PX, t.accent);

        // Shared scale bar: the lit span never collapses below 8px.
        let bar_x = 110;
        let bar_w = 112;
        cv.rect(bar_x, ry + 10, bar_w, 4, t.border);
        if let Some(d) = day {
            let x1 = bar_x + (i32::from(d.lo_c) - i32::from(lo_all)) * bar_w / span;
            let mut x2 = bar_x + (i32::from(d.hi_c) - i32::from(lo_all)) * bar_w / span;
            x2 = x2.min(bar_x + bar_w);
            let x1 = x1.min(x2 - 8).max(bar_x);
            let x2 = (x1 + 8).max(x2).min(bar_x + bar_w);
            cv.rect(x1, ry + 10, x2 - x1, 4, t.accent);
            cv.rect(x2 - 2, ry + 9, 2, 6, t.accent);
        }
    }
}

/// Truncate to `max_w` with a `..` suffix. Labels come from the app, so the long ones must not
/// escape the row; `StackStr` keeps this allocation-free on the draw path.
#[cfg(feature = "tray")]
fn fit_label(
    label: &str,
    max_w: i32,
    fonts: &Fonts,
    px: u32,
    scale: i32,
    pixel: bool,
) -> StackStr<64> {
    let mut out = StackStr::<64>::new();
    if max_w <= 0 {
        return out;
    }
    if fonts.measure_text(label, px, scale, pixel) <= max_w {
        let _ = write!(out, "{label}");
        return out;
    }
    // Measure each glyph as `c + ".."` minus `".."`: that difference is exactly the glyph's
    // contribution (advance plus the inter-glyph gap) for whatever backend is active, instead of
    // assuming how `scale` maps to pixels.
    let dots = fonts.measure_text("..", px, scale, pixel);
    let budget = max_w - dots;
    let mut used = 0;
    for c in label.chars() {
        let mut probe = StackStr::<8>::new();
        if write!(probe, "{c}..").is_err() {
            continue;
        }
        let cw = fonts.measure_text(probe.as_str(), px, scale, pixel) - dots;
        if used + cw > budget {
            break;
        }
        if write!(out, "{c}").is_err() {
            break;
        }
        used += cw;
    }
    let _ = write!(out, "..");
    out
}

#[cfg(feature = "tray")]
fn draw_tray_menu_popup(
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

#[cfg(feature = "tray")]
/// Row geometry shared by every entry, so the drawing helper stays under clippy's argument limit.
#[cfg(feature = "tray")]
struct MenuRow {
    y: i32,
    w: i32,
    ascent: i32,
    line_h: i32,
}

#[cfg(feature = "tray")]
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
    let color = if entry.enabled { t.text } else { t.dim };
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
    use super::*;
    use crate::msg::{AudioSink, Clock, Cpu, Ram, SysHistory, Temp, Vol};

    #[test]
    fn popups_hang_eight_px_off_the_bar() {
        assert_eq!(popup_gap_offset(BarPos::Top), (0, 8));
        assert_eq!(popup_gap_offset(BarPos::Bottom), (0, -8));
        assert_eq!(popup_gap_offset(BarPos::Left), (8, 0));
        assert_eq!(popup_gap_offset(BarPos::Right), (-8, 0));
        assert_eq!(POPUP_GAP, 8);
    }

    const SCREEN_W: i32 = 1920;
    const SCREEN_H: i32 = 1080;
    const BAR_T: i32 = 34;

    /// What a compositor does with an `xdg_positioner` before constraint adjustments: resolve the
    /// anchor point, then grow the popup in the gravity direction. Lets every panel's placement be
    /// asserted without a running Wayland session.
    fn resolve(bar_pos: BarPos, anchor_rect: Rect, w: i32, h: i32) -> Rect {
        let (anchor, gravity) = placement(bar_pos);
        let (gap_x, gap_y) = popup_gap_offset(bar_pos);

        let ax = match anchor {
            PosAnchor::TopLeft | PosAnchor::BottomLeft | PosAnchor::Left => anchor_rect.x,
            PosAnchor::TopRight | PosAnchor::BottomRight | PosAnchor::Right => {
                anchor_rect.x + anchor_rect.w
            }
            // `non_exhaustive` only forces the wildcard; the protocol has no other value.
            PosAnchor::Top | PosAnchor::Bottom | _ => anchor_rect.x + anchor_rect.w / 2,
        } + gap_x;
        let ay = match anchor {
            PosAnchor::TopLeft | PosAnchor::TopRight | PosAnchor::Top => anchor_rect.y,
            PosAnchor::BottomLeft | PosAnchor::BottomRight | PosAnchor::Bottom => {
                anchor_rect.y + anchor_rect.h
            }
            PosAnchor::Left | PosAnchor::Right | _ => anchor_rect.y + anchor_rect.h / 2,
        } + gap_y;

        let x = match gravity {
            Gravity::BottomLeft | Gravity::TopLeft | Gravity::Left => ax - w,
            Gravity::BottomRight | Gravity::TopRight | Gravity::Right => ax,
            // `non_exhaustive` only forces the wildcard; the protocol has no other value.
            Gravity::Top | Gravity::Bottom | _ => ax - w / 2,
        };
        let y = match gravity {
            Gravity::BottomLeft | Gravity::BottomRight | Gravity::Bottom => ay,
            Gravity::TopLeft | Gravity::TopRight | Gravity::Top => ay - h,
            Gravity::Left | Gravity::Right | _ => ay - h / 2,
        };
        Rect { x, y, w, h }
    }

    fn panel_size(kind: PopupKind) -> (i32, i32) {
        match kind {
            PopupKind::Cc => (crate::control_center::CC_W, crate::control_center::CC_H_MEDIA),
            PopupKind::Wx => (WX_W, WX_H),
            PopupKind::Cal => (CAL_W, CAL_H),
            PopupKind::Sys => (SYS_W, SYS_H),
            PopupKind::Sound => (SOUND_W, 164),
            #[cfg(feature = "tray")]
            PopupKind::TrayMenu => (TRAY_MENU_W, 64),
        }
    }

    fn bar_rect(bar_pos: BarPos) -> Rect {
        match bar_pos {
            BarPos::Top => Rect { x: 0, y: 0, w: SCREEN_W, h: BAR_T },
            BarPos::Bottom => Rect { x: 0, y: SCREEN_H - BAR_T, w: SCREEN_W, h: BAR_T },
            BarPos::Left => Rect { x: 0, y: 0, w: BAR_T, h: SCREEN_H },
            BarPos::Right => Rect { x: SCREEN_W - BAR_T, y: 0, w: BAR_T, h: SCREEN_H },
        }
    }

    /// Module rect of a trigger sitting mid-screen, which is where most of them live.
    fn module_rect(bar_pos: BarPos) -> Rect {
        match bar_pos {
            BarPos::Top => Rect { x: 946, y: 0, w: 48, h: BAR_T },
            BarPos::Bottom => Rect { x: 946, y: SCREEN_H - BAR_T, w: 48, h: BAR_T },
            BarPos::Left => Rect { x: 0, y: 400, w: BAR_T, h: 34 },
            BarPos::Right => Rect { x: SCREEN_W - BAR_T, y: 400, w: BAR_T, h: 34 },
        }
    }

    const KINDS: [PopupKind; 5] = PopupKind::ALL;
    const EDGES: [BarPos; 4] = [BarPos::Top, BarPos::Bottom, BarPos::Left, BarPos::Right];

    #[test]
    fn no_panel_covers_the_bar_on_any_edge() {
        for kind in KINDS {
            let (w, h) = panel_size(kind);
            for bar_pos in EDGES {
                let bar = bar_rect(bar_pos);
                let r = resolve(bar_pos, module_rect(bar_pos), w, h);
                let overlaps = r.x < bar.x + bar.w
                    && bar.x < r.x + r.w
                    && r.y < bar.y + bar.h
                    && bar.y < r.y + r.h;
                assert!(!overlaps, "{kind} on {bar_pos:?} covers the bar: {r:?} vs {bar:?}");
                // ... and stays inside the screen, which is what a mid-bar trigger has room for.
                assert!(r.x >= 0 && r.y >= 0, "{kind} on {bar_pos:?} starts off screen: {r:?}");
                assert!(
                    r.x + r.w <= SCREEN_W && r.y + r.h <= SCREEN_H,
                    "{kind} on {bar_pos:?} runs off screen: {r:?}"
                );
            }
        }
    }

    #[test]
    fn every_panel_is_centred_on_its_trigger() {
        for kind in KINDS {
            let (w, h) = panel_size(kind);
            for bar_pos in EDGES {
                let m = module_rect(bar_pos);
                let r = resolve(bar_pos, m, w, h);
                match bar_pos {
                    // Horizontal bar: centred on the module along x, `POPUP_GAP` below/above it.
                    BarPos::Top => {
                        assert_eq!(r.x + r.w / 2, m.x + m.w / 2, "{kind} off-centre on Top: {r:?}");
                        assert_eq!(r.y, BAR_T + POPUP_GAP, "{kind} gap on Top: {r:?}");
                    }
                    BarPos::Bottom => {
                        assert_eq!(
                            r.x + r.w / 2,
                            m.x + m.w / 2,
                            "{kind} off-centre on Bottom: {r:?}"
                        );
                        assert_eq!(r.y + r.h, SCREEN_H - BAR_T - POPUP_GAP, "{kind} gap: {r:?}");
                    }
                    // Vertical bar: centred on the module along y, `POPUP_GAP` beside the rail.
                    BarPos::Left => {
                        assert_eq!(
                            r.y + r.h / 2,
                            m.y + m.h / 2,
                            "{kind} off-centre on Left: {r:?}"
                        );
                        assert_eq!(r.x, BAR_T + POPUP_GAP, "{kind} gap on Left: {r:?}");
                    }
                    BarPos::Right => {
                        assert_eq!(
                            r.y + r.h / 2,
                            m.y + m.h / 2,
                            "{kind} off-centre on Right: {r:?}"
                        );
                        assert_eq!(
                            r.x + r.w,
                            SCREEN_W - BAR_T - POPUP_GAP,
                            "{kind} gap on Right: {r:?}"
                        );
                    }
                }
            }
        }
    }

    /// Tray applets are drawn as a small icon box centred in the bar, not a full-height module
    /// rect. Their menu must still land exactly where a chip's panel does.
    #[cfg(feature = "tray")]
    #[test]
    fn tray_menu_anchor_matches_a_chip() {
        for bar_pos in EDGES {
            let (w, h) = panel_size(PopupKind::TrayMenu);
            // `xdg_popup` anchors are parent-surface local: a chip's rect is full bar extent.
            let bar = bar_rect(bar_pos);
            let m = module_rect(bar_pos);
            let chip = Rect { x: m.x - bar.x, y: m.y - bar.y, w: m.w, h: m.h };
            let applet =
                Rect { x: chip.x + (chip.w - 16) / 2, y: chip.y + (chip.h - 16) / 2, w: 16, h: 16 };
            let want = resolve(bar_pos, chip, w, h);
            let got = resolve(bar_pos, aligned_anchor(applet, bar.w, bar.h, bar_pos), w, h);
            assert_eq!(got, want, "tray menu placement on {bar_pos:?}");
        }
    }

    #[test]
    fn control_centre_shares_the_guest_axis_with_the_small_panels() {
        // The exact x of the weather panel and the control centre must match `cal` on the same
        // trigger: that is the whole point of dropping the per-panel placement.
        let cell = Rect { x: 1700, y: 0, w: 48, h: BAR_T };
        let cal = resolve(BarPos::Top, cell, CAL_W, CAL_H);
        let cc = resolve(
            BarPos::Top,
            cell,
            crate::control_center::CC_W,
            crate::control_center::CC_H_MEDIA,
        );
        let wx = resolve(BarPos::Top, cell, WX_W, WX_H);
        assert_eq!(cal.x + cal.w / 2, cell.x + cell.w / 2);
        assert_eq!(cc.x + cc.w / 2, cal.x + cal.w / 2);
        assert_eq!(wx.x + wx.w / 2, cal.x + cal.w / 2);
        assert_eq!(cc.y, cal.y);
        assert_eq!(wx.y, cal.y);

        // Same on a left rail: `cal` sits at 309, the taller panels centre on the module.
        let rail = module_rect(BarPos::Left);
        let cal = resolve(BarPos::Left, rail, CAL_W, CAL_H);
        let cc = resolve(
            BarPos::Left,
            rail,
            crate::control_center::CC_W,
            crate::control_center::CC_H_MEDIA,
        );
        assert_eq!(cc.x, cal.x);
        assert_eq!(cc.y + cc.h / 2, rail.y + rail.h / 2);
    }

    #[test]
    fn calendar_math_and_leap_years() {
        assert!(is_leap_year(2000));
        assert!(!is_leap_year(1900));
        assert!(is_leap_year(2024));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        // 2026-12-01 is a Tuesday (Mon=0 -> 1)
        assert_eq!(first_weekday_mon0(2026, 12), 1);
        assert_eq!(step_month(2026, 1, -1), (2025, 12));
        assert_eq!(step_month(2026, 12, 1), (2027, 1));
    }

    #[test]
    fn memory_card_leads_with_the_percentage() {
        assert_eq!(
            ram_label(Some(Ram { pct: 42, used_mb: 8000, total_mb: 16000 })).as_str(),
            "42%  7.8/16 GB"
        );
        assert_eq!(
            ram_label(Some(Ram { pct: 100, used_mb: 32768, total_mb: 32768 })).as_str(),
            "100%  32.0/32 GB"
        );
        assert_eq!(ram_label(None).as_str(), "--");
    }

    #[test]
    fn draws_cal_sys_and_sound_popups_cleanly() {
        let mut fonts = Fonts::new();
        let mut sys_hist = SysHistory::default();
        for i in 0..20 {
            sys_hist.push_cpu((i * 4 + 5) as u8);
            sys_hist.push_ram(42);
            sys_hist.push_temp(35);
        }
        let mut st = State {
            clock: Clock { year: 2026, month: 12, day: 16, weekday: 3, h: 23, m: 10, s: 0 },
            cpu: Some(Cpu { pct: 12 }),
            ram: Some(Ram { pct: 42, used_mb: 4200, total_mb: 31744 }),
            temp: Some(Temp { celsius: 35 }),
            sys_hist,
            vol: Vol {
                value: 45,
                muted: false,
                sink: "s1".into(),
                sinks: vec![
                    AudioSink {
                        name: "s1".into(),
                        desc: "Built-in Audio".into(),
                        is_default: true,
                    },
                    AudioSink { name: "s2".into(), desc: "HDMI Output".into(), is_default: false },
                ],
            },
            vol_known: true,
            idle_inhibit: true,
            ..State::default()
        };

        let (cw, ch) = popup_size(PopupKind::Cal, &st);
        let mut buf = vec![0u8; (cw * ch * 4) as usize];
        let mut cv = Canvas::new(&mut buf, cw, ch, 1, false).unwrap();
        let mut zones = Zones::new();
        draw_popup(&mut cv, &mut fonts, &mut zones, &mut st, cw, ch);
        assert_eq!(zones.hit((f64::from(cw - 40), 20.0)), Some(&Act::CalPrevMonth));
        assert_eq!(zones.hit((f64::from(cw - 18), 20.0)), Some(&Act::CalNextMonth));

        let (sysw, sysh) = popup_size(PopupKind::Sys, &st);
        assert_eq!((sysw, sysh), (SYS_W, SYS_H));
        let mut sys_buf = vec![0u8; (sysw * sysh * 4) as usize];
        let mut syscv = Canvas::new(&mut sys_buf, sysw, sysh, 1, false).unwrap();
        draw_sys_popup(&mut syscv, &mut fonts, &st, sysw);

        let (sw, sh) = popup_size(PopupKind::Sound, &st);
        assert!(sh > SOUND_TOP_H + SINK_ROW_H);
        let mut sbuf = vec![0u8; (sw * sh * 4) as usize];
        let mut scv = Canvas::new(&mut sbuf, sw, sh, 1, false).unwrap();
        // Need dummy popup state for slider_rect capture; test via draw_sound_popup directly
        st.popup = None;
        draw_sound_popup(&mut scv, &mut fonts, &mut zones, &mut st, sw);
        assert_eq!(zones.hit((20.0, 20.0)), Some(&Act::VolMute));
        assert_eq!(
            zones.hit((30.0, f64::from(SOUND_TOP_H + 8))),
            Some(&Act::SinkSelect("s1".into()))
        );
    }

    fn demo_wx() -> crate::weather::WeatherSnapshot {
        use crate::weather::{DailySlot, HourlySlot, WeatherSnapshot, WxIcon};
        WeatherSnapshot {
            temp_c: 24,
            feels_c: 25,
            humidity: 58,
            wind_kmh: 11,
            rain_pct: 5,
            icon: WxIcon::Clear,
            cond: "CLEAR SKY",
            hourly: [
                HourlySlot { hour: 18, temp_c: 23, icon: WxIcon::Night },
                HourlySlot { hour: 21, temp_c: 21, icon: WxIcon::Night },
                HourlySlot { hour: 0, temp_c: 19, icon: WxIcon::Night },
                HourlySlot { hour: 3, temp_c: 18, icon: WxIcon::Night },
                HourlySlot { hour: 6, temp_c: 18, icon: WxIcon::Cloud },
            ],
            daily: [
                DailySlot { weekday: 4, lo_c: 18, hi_c: 26, icon: WxIcon::Clear },
                DailySlot { weekday: 5, lo_c: 17, hi_c: 24, icon: WxIcon::Cloud },
                DailySlot { weekday: 6, lo_c: 16, hi_c: 21, icon: WxIcon::Rain },
            ],
            updated_hhmm: (17, 31),
            offline: false,
        }
    }

    fn wx_state(wx: Option<crate::weather::WeatherSnapshot>) -> State {
        State { wx, idle_inhibit: true, ..State::default() }
    }

    fn has_color(cv: &Canvas<'_>, x0: i32, y0: i32, x1: i32, y1: i32, col: [u8; 4]) -> bool {
        (y0..y1).any(|y| (x0..x1).any(|x| cv.pixel_at_phys(x, y) == col))
    }

    fn rgba(c: u32) -> [u8; 4] {
        [
            (c & 0xFF) as u8,
            ((c >> 8) & 0xFF) as u8,
            ((c >> 16) & 0xFF) as u8,
            ((c >> 24) & 0xFF) as u8,
        ]
    }

    #[cfg(feature = "tray")]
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

    #[cfg(feature = "tray")]
    fn menu_state(title: &str, root: Vec<TrayMenuEntry>) -> crate::msg::TrayMenuState {
        crate::msg::TrayMenuState {
            service: ":1.9".into(),
            menu_path: "/MenuBar".into(),
            title: title.into(),
            root,
            nav_stack: Vec::new(),
        }
    }

    #[cfg(feature = "tray")]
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

    #[cfg(feature = "tray")]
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

    #[cfg(feature = "tray")]
    #[test]
    fn fit_label_truncates_with_a_suffix_and_never_exceeds_the_budget() {
        let fonts = Fonts::new();
        let px = 14;
        let full = fit_label("Open", 200, &fonts, px, 1, true);
        assert_eq!(full.as_str(), "Open");
        let clipped = fit_label("A very long menu entry label", 40, &fonts, px, 1, true);
        assert!(clipped.as_str().ends_with(".."));
        let width = fonts.measure_text(clipped.as_str(), px, 1, true);
        assert!(width <= 40, "{width} must fit the 40px budget");
    }

    #[test]
    fn weather_panel_is_280x266_and_draws_data_or_placeholders() {
        let mut fonts = Fonts::new();
        assert_eq!((WX_W, WX_H), (280, 266));
        assert_eq!(weekday_label(4), "T6");
        assert_eq!(weekday_label(6), "CN");

        let st = wx_state(Some(demo_wx()));
        assert_eq!(popup_size(PopupKind::Wx, &st), (WX_W, WX_H));

        let mut buf = vec![0u8; (WX_W * WX_H * 4) as usize];
        let mut cv = Canvas::new(&mut buf, WX_W, WX_H, 1, false).unwrap();
        draw_wx_popup(&mut cv, &mut fonts, &st, WX_W);
        let t = &st.set.theme;
        // 2px halo ring, then the framed panel and its corner notches.
        assert_eq!(cv.pixel_at_phys(0, 0), rgba(t.bg));
        assert_eq!(cv.pixel_at_phys(2, 100), rgba(t.border));
        assert_eq!(cv.pixel_at_phys(2, 2), rgba(t.border));
        // Body stays panel-coloured between the hero and the daily rows.
        assert_eq!(cv.pixel_at_phys(250, 40), rgba(t.panel));
        assert_eq!(cv.pixel_at_phys(105, 182), rgba(t.panel));
        // The "now" hourly column is boxed.
        assert_eq!(cv.pixel_at_phys(13, 119), rgba(t.border));
        // Shared min/max bar: lit span over a dim track, plus the 2x6 tip.
        assert_eq!(cv.pixel_at_phys(120, 191), rgba(t.border));
        assert_eq!(cv.pixel_at_phys(165, 191), rgba(t.accent));
        assert_eq!(cv.pixel_at_phys(220, 188), rgba(t.accent));

        // No data yet: the header falls back to OFFLINE instead of a timestamp.
        let mut empty = wx_state(None);
        empty.set.weather.city = "KYOTO".into();
        let mut buf2 = vec![0u8; (WX_W * WX_H * 4) as usize];
        let mut cv2 = Canvas::new(&mut buf2, WX_W, WX_H, 1, false).unwrap();
        draw_wx_popup(&mut cv2, &mut fonts, &empty, WX_W);
        assert!(has_color(&cv2, 150, 9, WX_RIGHT, 19, rgba(t.err)));
        assert!(!has_color(&cv2, 150, 9, WX_RIGHT, 19, rgba(t.dim)));

        // Heavy rain lights the RAIN tile border and value in accent.
        let mut wet = demo_wx();
        wet.rain_pct = 55;
        let wet_st = wx_state(Some(wet));
        let mut buf3 = vec![0u8; (WX_W * WX_H * 4) as usize];
        let mut cv3 = Canvas::new(&mut buf3, WX_W, WX_H, 1, false).unwrap();
        draw_wx_popup(&mut cv3, &mut fonts, &wet_st, WX_W);
        assert_eq!(cv3.pixel_at_phys(186, 80), rgba(t.accent));
        assert_eq!(cv3.pixel_at_phys(12, 80), rgba(t.border));
    }
}
