//! Edge-rail OSD for volume and backlight: a tall panel pinned to the right screen edge with a
//! 20-rung ladder, a value readout and a 9x9 icon, all drawn from theme tokens.

use std::fmt::Write as _;

use crate::{
    canvas::Canvas,
    config::Settings,
    font::Fonts,
    icons,
    modules::{backlight::pick_bl_icon, vol::pick_vol_icon_pct, StackStr},
    msg::{OsdKind, State},
};

/// The rail is authored on a 42x180 grid and multiplied by `ZOOM_NUM / ZOOM_DEN` (1.2x) so every
/// constant stays an integer and the pixel art never lands on a half pixel.
const ZOOM_NUM: i32 = 6;
const ZOOM_DEN: i32 = 5;

const fn sc(v: i32) -> i32 {
    (v * ZOOM_NUM + ZOOM_DEN / 2) / ZOOM_DEN
}

/// Same zoom for `u32` inputs (font sizes are `u32`).
const fn scu(v: u32) -> u32 {
    (v * ZOOM_NUM as u32 + ZOOM_DEN as u32 / 2) / ZOOM_DEN as u32
}

pub const OSD_W: i32 = sc(42);
pub const OSD_H: i32 = sc(180);

/// Panel frame inside the outer halo.
const FRAME_X: i32 = sc(2);
const FRAME_Y: i32 = sc(2);
// Derived from the surface size so the halo margin stays symmetric at any zoom.
const FRAME_W: i32 = OSD_W - FRAME_X * 2;
const FRAME_H: i32 = OSD_H - FRAME_Y * 2;
const NOTCH: i32 = sc(3);

/// Value readout band.
const VALUE_TOP: i32 = sc(12);
const VALUE_BAND_H: i32 = sc(10);

/// Horizontal divider under the readout.
const DIV_X: i32 = sc(8);
const DIV_Y: i32 = sc(28);
const DIV_W: i32 = sc(26);

/// 20-step ladder: rung 0 at the bottom, bottom-up, every 5th rung wider.
const RUNGS: usize = 20;
const RUNG_H: i32 = sc(3);
const RUNG_PITCH: i32 = sc(5);
const RUNG_BASE_Y: i32 = sc(135);
const RUNG_W: i32 = sc(14);
const RUNG_W_MAJOR: i32 = sc(18);
const RUNG_MAJOR_EVERY: usize = 5;

/// 9x9 icon in the bottom slot.
const ICON_SCALE: i32 = sc(2);
const ICON_X: i32 = sc(12);
const ICON_Y: i32 = sc(150);

// Compile-time layout guards: rungs never touch each other, the ladder clears the divider and
// the icon slot stays inside the frame at the current zoom.
const _: () = assert!(RUNG_PITCH > RUNG_H);
const _: () = assert!(RUNG_PITCH - RUNG_H >= 2);
const _: () = assert!(RUNG_BASE_Y - (RUNGS as i32 - 1) * RUNG_PITCH > DIV_Y);
const _: () = assert!(ICON_Y > RUNG_BASE_Y + RUNG_H);
const _: () = assert!(ICON_X * 2 + 9 * ICON_SCALE <= OSD_W);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsdView {
    pub kind: OsdKind,
    pub pct: u8,
    pub muted: bool,
}

pub fn osd_icon(kind: OsdKind, pct: u8, muted: bool) -> &'static [u16; 9] {
    match kind {
        OsdKind::Volume => pick_vol_icon_pct(pct, muted),
        OsdKind::Backlight => pick_bl_icon(pct),
    }
}

fn view_of(st: &State) -> OsdView {
    match st.osd.as_ref() {
        Some(o) => OsdView { kind: o.kind, pct: o.pct, muted: o.muted },
        None => OsdView { kind: OsdKind::Volume, pct: st.vol.value, muted: st.vol.muted },
    }
}

pub fn draw_osd(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, w: i32, h: i32) {
    draw_osd_view(cv, fonts, &st.set, view_of(st), w, h);
}

pub fn draw_osd_view(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    set: &Settings,
    view: OsdView,
    w: i32,
    h: i32,
) {
    let t = &set.theme;
    let OsdView { kind, pct, muted } = view;
    let pct = pct.min(100);
    // Boosted volume (>100%) keeps its warning tint; mute takes over everything else.
    let boosted = kind == OsdKind::Volume && !muted && view.pct > 100;
    let accent = if muted {
        t.err
    } else if boosted {
        t.warn
    } else {
        t.accent
    };

    // 1. Outer halo covers the whole surface so the buffer can stay Xrgb8888.
    cv.rect(0, 0, w, h, t.bg);

    // 2. Panel background + 1px frame.
    cv.rect(FRAME_X, FRAME_Y, FRAME_W, FRAME_H, t.panel);
    cv.outline(FRAME_X, FRAME_Y, FRAME_W, FRAME_H, 1, t.border);

    // 3. Four L-shaped corner notches. One dark neutral grey shared with the popup panels, so the
    // corners never change with mute / boost state and never read brighter than the frame.
    let notch = t.border;
    let right = FRAME_X + FRAME_W - 1;
    let bottom = FRAME_Y + FRAME_H - 1;
    cv.rect(FRAME_X, FRAME_Y, NOTCH, 1, notch);
    cv.rect(FRAME_X, FRAME_Y, 1, NOTCH, notch);
    cv.rect(right - NOTCH + 1, FRAME_Y, NOTCH, 1, notch);
    cv.rect(right, FRAME_Y, 1, NOTCH, notch);
    cv.rect(FRAME_X, bottom, NOTCH, 1, notch);
    cv.rect(FRAME_X, bottom - NOTCH + 1, 1, NOTCH, notch);
    cv.rect(right - NOTCH + 1, bottom, NOTCH, 1, notch);
    cv.rect(right, bottom - NOTCH + 1, 1, NOTCH, notch);

    // 4. Value readout ("MT" while muted, otherwise the bare percentage).
    let mut lbl = StackStr::<4>::new();
    if muted {
        let _ = lbl.write_str("MT");
    } else {
        let _ = write!(lbl, "{pct}");
    }
    let font_px = scu(set.font_px);
    let (ascent, line_h) = fonts.line_metrics(font_px, cv.scale, set.pixel_font);
    let tw = fonts.measure_text(lbl.as_str(), font_px, cv.scale, set.pixel_font);
    let tx = FRAME_X + (FRAME_W - tw) / 2;
    let ty = VALUE_TOP + (VALUE_BAND_H - line_h).max(0) / 2;
    fonts.draw_text(cv, lbl.as_str(), tx, ty + ascent, font_px, set.pixel_font, accent);

    // 5. Divider rule.
    cv.rect(DIV_X, DIV_Y, DIV_W, 1, t.border);

    // 6. Ladder of 20 rungs, bottom-up; every 5th rung is wider.
    let lit = if muted { 0 } else { usize::from((pct + 2) / 5) }.min(RUNGS);
    for i in 0..RUNGS {
        let rw = rung_w(i);
        let rx = rung_x(i);
        let ry = rung_y(i);
        let col = if i + 1 == lit {
            accent // cap highlight on the topmost lit rung
        } else if i < lit {
            t.text
        } else {
            t.border
        };
        cv.rect(rx, ry, rw, RUNG_H, col);
    }

    // 7. Icon slot: volume and backlight share the 9x9 grid used on the bar.
    let icon = osd_icon(kind, pct, muted);
    icons::draw_icon_9x9_canvas(cv, ICON_X, ICON_Y, icon, ICON_SCALE, accent);
}

fn rung_y(i: usize) -> i32 {
    RUNG_BASE_Y - i as i32 * RUNG_PITCH
}

fn rung_w(i: usize) -> i32 {
    if (i + 1).is_multiple_of(RUNG_MAJOR_EVERY) {
        RUNG_W_MAJOR
    } else {
        RUNG_W
    }
}

fn rung_x(i: usize) -> i32 {
    FRAME_X + (FRAME_W - rung_w(i)) / 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    const W: i32 = OSD_W;
    const H: i32 = OSD_H;

    fn render(set: &Settings, view: OsdView) -> Vec<u8> {
        let mut fonts = Fonts::new();
        let mut buf = vec![0u8; (W * H * 4) as usize];
        let mut cv = Canvas::new(&mut buf, W, H, 1, true).unwrap();
        draw_osd_view(&mut cv, &mut fonts, set, view, W, H);
        buf
    }

    fn rgb(buf: &[u8], x: i32, y: i32) -> [u8; 3] {
        let i = ((y * W + x) * 4) as usize;
        [buf[i + 2], buf[i + 1], buf[i]]
    }

    fn theme_rgb(c: u32) -> [u8; 3] {
        [((c >> 16) & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, (c & 0xFF) as u8]
    }

    fn view(kind: OsdKind, pct: u8, muted: bool) -> OsdView {
        OsdView { kind, pct, muted }
    }

    /// Midpoint of rung `i`, useful for colour probes.
    fn rung_px(i: usize) -> (i32, i32) {
        (rung_x(i) + rung_w(i) / 2, rung_y(i) + RUNG_H / 2)
    }

    #[test]
    fn zoom_keeps_the_design_grid_integer() {
        assert_eq!((OSD_W, OSD_H), (50, 216));
        // Frame stays centred inside the halo with equal margins.
        assert_eq!(FRAME_X * 2 + FRAME_W, OSD_W);
        assert_eq!(FRAME_Y * 2 + FRAME_H, OSD_H);
        // Ladder sits between the divider and the icon slot.
        assert!(rung_y(RUNGS - 1) > DIV_Y);
        // Zoomed steps stay integral and even: exactly one pitch per rung.
        assert_eq!(rung_y(0) - rung_y(1), RUNG_PITCH);
        // Zoomed steps follow the design proportions (3px*1.2 -> 4, 5px*1.2 -> 6, 3px*1.2 -> 4).
        assert_eq!((RUNG_H, RUNG_PITCH, NOTCH), (4, 6, 4));
    }

    #[test]
    fn draws_rail_frame_ladder_and_icon() {
        let set = Settings::default();
        let t = &set.theme;
        let buf = render(&set, view(OsdKind::Volume, 5, false));

        // Halo, panel and notches.
        assert_eq!(rgb(&buf, 0, 0), theme_rgb(t.bg));
        assert_eq!(rgb(&buf, FRAME_X + 2, FRAME_Y + 40), theme_rgb(t.panel));
        assert_eq!(rgb(&buf, FRAME_X, FRAME_Y), theme_rgb(t.border));
        let (brx, bry) = (FRAME_X + FRAME_W - 1, FRAME_Y + FRAME_H - 1);
        assert_eq!(rgb(&buf, brx, bry), theme_rgb(t.border));

        // 5% -> exactly one lit rung, drawn as the bright cap at the bottom.
        assert_eq!(rgb(&buf, rung_px(0).0, rung_px(0).1), theme_rgb(t.accent));
        assert_eq!(rgb(&buf, rung_px(1).0, rung_px(1).1), theme_rgb(t.border));

        // 100% -> all 20 rungs lit, top major rung is the cap.
        let full = render(&set, view(OsdKind::Volume, 100, false));
        assert_eq!(rgb(&full, rung_px(19).0, rung_px(19).1), theme_rgb(t.accent));
        assert_eq!(rgb(&full, rung_px(18).0, rung_px(18).1), theme_rgb(t.text));
        // Major rungs are wider: their left edge is filled, normal rungs are inset.
        assert_eq!(rgb(&full, rung_x(19), rung_px(19).1), theme_rgb(t.accent));
        assert_eq!(rgb(&full, rung_x(19), rung_px(18).1), theme_rgb(t.panel));

        // Icon slot is painted.
        let icon_col = theme_rgb(t.accent);
        assert!((ICON_Y..ICON_Y + 9 * ICON_SCALE)
            .any(|y| (ICON_X..ICON_X + 9 * ICON_SCALE).any(|x| rgb(&buf, x, y) == icon_col)));

        // The rail ships as Xrgb8888, so no pixel may stay transparent.
        assert!(buf.as_chunks::<4>().0.iter().all(|px| px[3] == 0xFF), "OSD buffer not opaque");
    }

    #[test]
    fn mute_tints_value_and_empties_the_ladder() {
        let set = Settings::default();
        let t = &set.theme;
        let buf = render(&set, view(OsdKind::Volume, 80, true));
        // Corners stay the shared dark grey even while muted.
        assert_eq!(rgb(&buf, FRAME_X, FRAME_Y), theme_rgb(t.border));
        let (brx, bry) = (FRAME_X + FRAME_W - 1, FRAME_Y + FRAME_H - 1);
        assert_eq!(rgb(&buf, brx, bry), theme_rgb(t.border));
        // The "MT" readout still carries the mute tint.
        let err = theme_rgb(t.err);
        assert!(
            (FRAME_X..FRAME_X + FRAME_W)
                .any(|x| (VALUE_TOP..VALUE_TOP + VALUE_BAND_H).any(|y| rgb(&buf, x, y) == err)),
            "muted readout must be tinted err"
        );
        // No lit rung anywhere in the ladder band.
        for i in 0..RUNGS {
            let (x, y) = rung_px(i);
            assert_eq!(rgb(&buf, x, y), theme_rgb(t.border), "rung {i} must stay unlit");
        }
    }

    #[test]
    fn backlight_uses_the_bar_icon_tiers() {
        assert_eq!(osd_icon(OsdKind::Backlight, 20, false), &icons::ICON_BL_LOW);
        assert_eq!(osd_icon(OsdKind::Backlight, 50, false), &icons::ICON_BL_MID);
        assert_eq!(osd_icon(OsdKind::Backlight, 85, false), &icons::ICON_BL_HIGH);
        assert_eq!(osd_icon(OsdKind::Backlight, 0, false), &icons::ICON_BL_LOW);
        assert_eq!(osd_icon(OsdKind::Volume, 0, false), &icons::ICON_VOL_MUTE);
        assert_eq!(osd_icon(OsdKind::Volume, 30, false), &icons::ICON_VOL_LOW);
        assert_eq!(osd_icon(OsdKind::Volume, 90, false), &icons::ICON_VOL_HIGH);
        assert_eq!(osd_icon(OsdKind::Volume, 90, true), &icons::ICON_VOL_MUTE);
    }

    #[test]
    fn pumped_volume_keeps_the_warn_tint_and_clamps_the_ladder() {
        let set = Settings::default();
        let t = &set.theme;
        let buf = render(&set, view(OsdKind::Volume, 150, false));
        assert_eq!(rgb(&buf, FRAME_X, FRAME_Y), theme_rgb(t.border));
        // Ladder clamps at 20 lit rungs.
        assert_eq!(rgb(&buf, rung_px(19).0, rung_px(19).1), theme_rgb(t.warn));
        assert_eq!(rgb(&buf, rung_px(18).0, rung_px(18).1), theme_rgb(t.text));
    }
}
