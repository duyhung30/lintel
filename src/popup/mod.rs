//! Popup surfaces: shared placement for every panel and the per-kind draw dispatch.

#[cfg(any(feature = "tray", feature = "mpris"))]
use std::fmt::Write as _;

use smithay_client_toolkit::shell::xdg::{XdgPositioner, XdgShell};
use wayland_protocols::xdg::shell::client::xdg_positioner::{
    Anchor as PosAnchor, ConstraintAdjustment, Gravity,
};

use crate::{
    canvas::Canvas,
    config::BarPos,
    font::Fonts,
    msg::{PopupKind, Rect, State},
    zones::Zones,
};

#[cfg(any(feature = "tray", feature = "mpris"))]
use crate::modules::StackStr;

mod cal;
#[cfg(feature = "mpris")]
mod media;
mod settings;
mod sound;
mod sys;
#[cfg(feature = "tray")]
mod tray_menu;
mod wx;

// Panel items keep their `popup::…` paths; a binary crate has no outside reader to count as a use.
#[allow(unused_imports)]
pub use cal::{days_in_month, first_weekday_mon0, is_leap_year, step_month, CAL_H, CAL_W};
#[cfg(feature = "mpris")]
#[allow(unused_imports)]
pub use media::{MEDIA_H, MEDIA_W};
pub use settings::{ModuleFlag, SettingsAct, SettingsTab};
#[allow(unused_imports)]
pub use settings::{SETTINGS_H, SETTINGS_W};
#[allow(unused_imports)]
pub use sound::{slider_pct_from_x, SOUND_W};
#[allow(unused_imports)]
pub use sys::{SYS_H, SYS_W};
#[cfg(feature = "tray")]
#[allow(unused_imports)]
pub use tray_menu::{TRAY_MENU_MAX_H, TRAY_MENU_W};
#[allow(unused_imports)]
pub use wx::{WX_H, WX_W};

use cal::draw_cal_popup;
use sound::draw_sound_popup;
use sys::draw_sys_popup;
#[cfg(feature = "tray")]
use tray_menu::draw_tray_menu_popup;
use wx::draw_wx_popup;

pub fn popup_size(kind: PopupKind, st: &State) -> (i32, i32) {
    match kind {
        PopupKind::Cal => (cal::CAL_W, cal::CAL_H),
        PopupKind::Sys => (sys::SYS_W, sys::SYS_H),
        PopupKind::Wx => (wx::WX_W, wx::WX_H),
        // The control centre keeps one width and drops the MPRIS card when no player answers,
        // which is what moves the footer up by 52px.
        PopupKind::Cc => (
            crate::control_center::CC_W,
            crate::control_center::height(st.cc.probe.media.is_some()),
        ),
        PopupKind::Settings => (settings::SETTINGS_W, settings::SETTINGS_H),
        PopupKind::Sound => sound::size(st),
        #[cfg(feature = "mpris")]
        PopupKind::Media => media::size(st),
        #[cfg(feature = "tray")]
        PopupKind::TrayMenu => tray_menu::size(st),
    }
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
    cv.fill(t.bg);
    cv.outline(0, 0, w, h, 1, t.border);

    let kind = st.popup.as_ref().map(|p| p.kind).unwrap_or(PopupKind::Cal);
    match kind {
        PopupKind::Cal => draw_cal_popup(cv, fonts, zones, st, w),
        PopupKind::Sys => draw_sys_popup(cv, fonts, st, w),
        PopupKind::Sound => draw_sound_popup(cv, fonts, zones, st, w),
        #[cfg(feature = "mpris")]
        PopupKind::Media => media::draw(cv, fonts, zones, st, w),
        PopupKind::Wx => draw_wx_popup(cv, fonts, st, w),
        PopupKind::Cc => crate::control_center::draw(cv, fonts, zones, st),
        PopupKind::Settings => settings::draw_settings_popup(cv, fonts, zones, st),
        #[cfg(feature = "tray")]
        PopupKind::TrayMenu => draw_tray_menu_popup(cv, fonts, zones, st, w, h),
    }
}

/// Truncate to `max_w` with a `..` suffix. Labels come from the app, so the long ones must not
/// escape the row; `StackStr` keeps this allocation-free on the draw path.
#[cfg(any(feature = "tray", feature = "mpris"))]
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::msg::{Act, AudioSink, Clock, Cpu, Ram, SysHistory, Temp, Vol};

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
            PopupKind::Settings => (SETTINGS_W, SETTINGS_H),
            PopupKind::Wx => (WX_W, WX_H),
            PopupKind::Cal => (CAL_W, CAL_H),
            PopupKind::Sys => (SYS_W, SYS_H),
            PopupKind::Sound => (SOUND_W, 164),
            #[cfg(feature = "mpris")]
            PopupKind::Media => (MEDIA_W, MEDIA_H),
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

    const KINDS: &[PopupKind] = &PopupKind::ALL;
    const EDGES: [BarPos; 4] = [BarPos::Top, BarPos::Bottom, BarPos::Left, BarPos::Right];

    #[test]
    fn no_panel_covers_the_bar_on_any_edge() {
        for &kind in KINDS {
            // `Settings` is a centered `Layer::Overlay`, not an edge-anchored `xdg_popup`.
            if kind == PopupKind::Settings {
                continue;
            }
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
        for &kind in KINDS {
            if kind == PopupKind::Settings {
                continue;
            }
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
        let bg = st.set.theme.bg;
        assert_eq!(
            cv.pixel_at_phys(2, 2),
            [
                (bg & 0xFF) as u8,
                ((bg >> 8) & 0xFF) as u8,
                ((bg >> 16) & 0xFF) as u8,
                ((bg >> 24) & 0xFF) as u8,
            ]
        );
        assert_eq!(zones.hit((f64::from(cw - 40), 20.0)), Some(&Act::CalPrevMonth));
        assert_eq!(zones.hit((f64::from(cw - 18), 20.0)), Some(&Act::CalNextMonth));

        let (sysw, sysh) = popup_size(PopupKind::Sys, &st);
        assert_eq!((sysw, sysh), (SYS_W, SYS_H));
        let mut sys_buf = vec![0u8; (sysw * sysh * 4) as usize];
        let mut syscv = Canvas::new(&mut sys_buf, sysw, sysh, 1, false).unwrap();
        draw_sys_popup(&mut syscv, &mut fonts, &st, sysw);

        let (sw, sh) = popup_size(PopupKind::Sound, &st);
        assert!(sh > sound::SOUND_TOP_H + sound::SINK_ROW_H);
        let mut sbuf = vec![0u8; (sw * sh * 4) as usize];
        let mut scv = Canvas::new(&mut sbuf, sw, sh, 1, false).unwrap();
        // Need dummy popup state for slider_rect capture; test via draw_sound_popup directly
        st.popup = None;
        draw_sound_popup(&mut scv, &mut fonts, &mut zones, &mut st, sw);
        assert_eq!(zones.hit((20.0, 20.0)), Some(&Act::VolMute));
        assert_eq!(
            zones.hit((30.0, f64::from(sound::SOUND_TOP_H + 8))),
            Some(&Act::SinkSelect("s1".into()))
        );
    }

    #[cfg(any(feature = "tray", feature = "mpris"))]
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
}
