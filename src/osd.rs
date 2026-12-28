//! Volume/backlight OSD with two designs selected by `osd_style`:
//! * `inline_fill` — a 184x28 bottom pill whose light fill splits the icon and text ink.
//! * `micro_blade` — a 26x168 right-edge blade with a bottom-up fill column and notch marks.
//!
//! Both are authored at 1x and drawn at `ZOOM_NUM / ZOOM_DEN` (1.5x) so every constant stays an
//! integer; colours come from theme tokens and icons from the bar's own tiers.

use std::fmt::Write as _;

use crate::{
    canvas::Canvas,
    config::{mix, BarPos, OsdStyle, Settings},
    font::Fonts,
    icons,
    modules::{backlight::pick_bl_icon, vol::pick_vol_icon_pct, StackStr},
    msg::{OsdKind, State},
};

const ZOOM_NUM: i32 = 3;
const ZOOM_DEN: i32 = 2;

const fn sc(v: i32) -> i32 {
    (v * ZOOM_NUM + ZOOM_DEN / 2) / ZOOM_DEN
}

/// Same zoom for `u32` inputs (font sizes are `u32`).
const fn scu(v: u32) -> u32 {
    (v * ZOOM_NUM as u32 + ZOOM_DEN as u32 / 2) / ZOOM_DEN as u32
}

const FRAME: i32 = sc(1);
const ICON_SCALE: i32 = sc(2);

/// Inline pill, authored at 1x: 1px frame + 26px of inner track.
pub const INLINE_W: i32 = sc(184);
pub const INLINE_H: i32 = sc(28);
const INLINE_FILL_X: i32 = FRAME;
const INLINE_FILL_W: i32 = INLINE_W - FRAME * 2;
const INLINE_ICON_X: i32 = sc(8);
const INLINE_ICON_Y: i32 = sc(5);
const VALUE_RIGHT_INSET: i32 = sc(10);

/// Micro-blade, authored at 1x: trough at (4,4,18,128) with a 126px inner column.
pub const BLADE_W: i32 = sc(26);
pub const BLADE_H: i32 = sc(168);
const BLADE_BOX_X: i32 = sc(4);
const BLADE_BOX_Y: i32 = sc(4);
const BLADE_BOX_W: i32 = sc(18);
const BLADE_BOX_H: i32 = sc(128);
const BLADE_FILL_X: i32 = BLADE_BOX_X + FRAME;
const BLADE_FILL_W: i32 = BLADE_BOX_W - FRAME * 2;
const BLADE_INNER_H: i32 = BLADE_BOX_H - FRAME * 2;
const BLADE_BOTTOM: i32 = BLADE_BOX_Y + BLADE_BOX_H - FRAME;
const BLADE_NOTCH_W: i32 = sc(4);
const BLADE_NOTCHES: [i32; 3] = [25, 50, 75];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsdView {
    pub kind: OsdKind,
    pub pct: u8,
    pub muted: bool,
}

/// Logical surface size for a style; the compositor adds the margins in `Surf::create_osd`.
pub const fn osd_size(style: OsdStyle) -> (i32, i32) {
    match style {
        OsdStyle::InlineFill => (INLINE_W, INLINE_H),
        OsdStyle::MicroBlade => (BLADE_W, BLADE_H),
    }
}

/// Screen edge the OSD hugs. It moves to the opposite edge when the bar already owns it, so the
/// OSD never covers the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdEdge {
    Top,
    Right,
    Bottom,
    Left,
}

pub const fn osd_edge(style: OsdStyle, bar_pos: BarPos) -> OsdEdge {
    match style {
        OsdStyle::InlineFill => {
            if matches!(bar_pos, BarPos::Bottom) {
                OsdEdge::Top
            } else {
                OsdEdge::Bottom
            }
        }
        OsdStyle::MicroBlade => {
            if matches!(bar_pos, BarPos::Right) {
                OsdEdge::Left
            } else {
                OsdEdge::Right
            }
        }
    }
}

/// Screen-edge margins `(top, right, bottom, left)` for a style on an edge.
pub const fn osd_margin(style: OsdStyle, edge: OsdEdge) -> (i32, i32, i32, i32) {
    match (style, edge) {
        (OsdStyle::InlineFill, OsdEdge::Top) => (sc(22), 0, 0, 0),
        (OsdStyle::InlineFill, _) => (0, 0, sc(22), 0),
        (OsdStyle::MicroBlade, OsdEdge::Left) => (0, 0, 0, sc(12)),
        (OsdStyle::MicroBlade, _) => (0, sc(12), 0, 0),
    }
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
    match set.osd_style {
        OsdStyle::InlineFill => draw_inline_fill(cv, fonts, set, view, w, h),
        OsdStyle::MicroBlade => draw_micro_blade(cv, fonts, set, view, w, h),
    }
}

fn draw_inline_fill(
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
    let is_mute = kind == OsdKind::Volume && (muted || pct == 0);
    let boosted = kind == OsdKind::Volume && !is_mute && view.pct > 100;
    let fg = if is_mute {
        t.err
    } else if boosted {
        t.warn
    } else {
        t.accent
    };

    // Light track: `accent` is the theme's brightest neutral, `bg` its darkest ink.
    let fill_w = if is_mute { 0 } else { (INLINE_FILL_W * i32::from(pct) + 50) / 100 };
    cv.rect(0, 0, w, h, t.panel);
    if fill_w > 0 {
        cv.rect(INLINE_FILL_X, FRAME, fill_w, h - FRAME * 2, t.accent);
    }
    cv.outline(0, 0, w, h, FRAME, t.border);
    let split_x = INLINE_FILL_X + fill_w;

    let icon = osd_icon(kind, pct, muted);
    // A boosted volume fills the whole pill, so keep the warn tint on both halves instead of
    // letting the inversion hide it.
    let (ink_left, ink_right) = if boosted { (t.warn, t.warn) } else { (t.bg, fg) };
    draw_icon_split(cv, icon, INLINE_ICON_X, INLINE_ICON_Y, split_x, ink_left, ink_right);

    let font_px = scu(set.font_px);
    let (ascent, line_h) = fonts.line_metrics(font_px, cv.scale, set.pixel_font);
    let ty = (h - line_h).max(0) / 2 + ascent;
    let mut value = StackStr::<8>::new();
    if is_mute {
        let _ = value.write_str("MUTE");
    } else {
        let _ = write!(value, "{pct}%");
    }
    let vw = fonts.measure_text(value.as_str(), font_px, cv.scale, set.pixel_font);
    draw_text_split(
        fonts,
        cv,
        &SplitText {
            text: value.as_str(),
            x: w - VALUE_RIGHT_INSET - vw,
            baseline: ty,
            font_px,
            pixel_font: set.pixel_font,
            split_x,
            left: t.bg,
            right: fg,
        },
    );
}

fn draw_micro_blade(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    set: &Settings,
    view: OsdView,
    w: i32,
    h: i32,
) {
    let _ = fonts;
    let t = &set.theme;
    let OsdView { kind, pct, muted } = view;
    let pct = pct.min(100);
    let is_mute = kind == OsdKind::Volume && (muted || pct == 0);
    let boosted = kind == OsdKind::Volume && !is_mute && view.pct > 100;

    cv.rect(0, 0, w, h, t.panel);
    cv.outline(0, 0, w, h, FRAME, t.border);

    // Recessed trough, one shade darker than the panel.
    cv.rect(BLADE_BOX_X, BLADE_BOX_Y, BLADE_BOX_W, BLADE_BOX_H, mix(t.panel, t.bg, 50));
    cv.outline(BLADE_BOX_X, BLADE_BOX_Y, BLADE_BOX_W, BLADE_BOX_H, FRAME, t.border);

    let fill_h = if is_mute { 0 } else { (BLADE_INNER_H * i32::from(pct) + 50) / 100 };
    if fill_h > 0 {
        cv.rect(BLADE_FILL_X, BLADE_BOTTOM - fill_h, BLADE_FILL_W, fill_h, t.accent);
    }

    // 25/50/75 marks brighten once the fill passes them.
    let notch_inv = mix(t.accent, t.bg, 35);
    for p in BLADE_NOTCHES {
        let ny = BLADE_BOTTOM - (BLADE_INNER_H * p + 50) / 100;
        let col = if !is_mute && i32::from(pct) > p { notch_inv } else { t.border };
        cv.rect(BLADE_FILL_X, ny, BLADE_NOTCH_W, FRAME, col);
        cv.rect(BLADE_BOX_X + BLADE_BOX_W - FRAME - BLADE_NOTCH_W, ny, BLADE_NOTCH_W, FRAME, col);
    }

    let ico_col = if is_mute {
        t.err
    } else if boosted {
        t.warn
    } else {
        t.accent
    };
    let icon = osd_icon(kind, pct, muted);
    icons::draw_icon_9x9_canvas(cv, BLADE_BOX_X, h - sc(26), icon, ICON_SCALE, ico_col);
}

/// Draw a 9x9 icon with its ink flipping to `left` on the filled side of `split_x`.
fn draw_icon_split(
    cv: &mut Canvas<'_>,
    icon: &[u16; 9],
    x: i32,
    y: i32,
    split_x: i32,
    left: u32,
    right: u32,
) {
    for (r, &bits) in icon.iter().enumerate() {
        for c in 0..9 {
            if (bits & (1u16 << (8 - c))) == 0 {
                continue;
            }
            for dx in 0..ICON_SCALE {
                let px = x + c * ICON_SCALE + dx;
                let col = if px < split_x { left } else { right };
                cv.rect(px, y + r as i32 * ICON_SCALE, 1, ICON_SCALE, col);
            }
        }
    }
}

struct SplitText<'a> {
    text: &'a str,
    x: i32,
    baseline: i32,
    font_px: u32,
    pixel_font: bool,
    split_x: i32,
    left: u32,
    right: u32,
}

/// Split text per character: the ink flips at `split_x`, like the battery label on the bar.
fn draw_text_split(fonts: &mut Fonts, cv: &mut Canvas<'_>, spec: &SplitText<'_>) {
    // Track the font's pen position so the inter-glyph gap survives: `measure_text` returns the
    // ink width, which would glue `72%` together.
    let mut prefix = StackStr::<32>::new();
    let mut buf = [0u8; 4];
    let mut before = 0;
    for ch in spec.text.chars() {
        let s = ch.encode_utf8(&mut buf);
        let _ = prefix.write_str(s);
        let after = fonts.pen_x(prefix.as_str(), spec.font_px, cv.scale, spec.pixel_font);
        let col = if spec.x + before + (after - before) / 2 < spec.split_x {
            spec.left
        } else {
            spec.right
        };
        fonts.draw_text(cv, s, spec.x + before, spec.baseline, spec.font_px, spec.pixel_font, col);
        before = after;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    const ICON_BOX: i32 = 9 * ICON_SCALE;

    fn render_with_theme(
        style: OsdStyle,
        view: OsdView,
        theme: crate::config::Theme,
    ) -> (Vec<u8>, i32, i32) {
        let (w, h) = osd_size(style);
        let set = Settings { osd_style: style, theme, ..Settings::default() };
        let mut fonts = Fonts::new();
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut cv = Canvas::new(&mut buf, w, h, 1, true).unwrap();
        draw_osd_view(&mut cv, &mut fonts, &set, view, w, h);
        (buf, w, h)
    }

    fn render(style: OsdStyle, view: OsdView) -> (Vec<u8>, i32, i32) {
        render_with_theme(style, view, Settings::default().theme)
    }

    fn rgb(buf: &[u8], w: i32, x: i32, y: i32) -> [u8; 3] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i + 2], buf[i + 1], buf[i]]
    }

    fn theme_rgb(c: u32) -> [u8; 3] {
        [((c >> 16) & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, (c & 0xFF) as u8]
    }

    fn has(buf: &[u8], w: i32, x0: i32, y0: i32, bw: i32, bh: i32, c: u32) -> bool {
        let want = theme_rgb(c);
        (y0..y0 + bh).any(|y| (x0..x0 + bw).any(|x| rgb(buf, w, x, y) == want))
    }

    fn view(kind: OsdKind, pct: u8, muted: bool) -> OsdView {
        OsdView { kind, pct, muted }
    }

    #[test]
    fn styles_use_the_spec_geometry_at_1_5x() {
        assert_eq!(osd_size(OsdStyle::InlineFill), (276, 42));
        assert_eq!(osd_size(OsdStyle::MicroBlade), (39, 252));
        assert_eq!(osd_margin(OsdStyle::InlineFill, OsdEdge::Bottom), (0, 0, 33, 0));
        assert_eq!(osd_margin(OsdStyle::MicroBlade, OsdEdge::Right), (0, 18, 0, 0));
        // Frame, trough and icon keep their 1x proportions.
        assert_eq!((FRAME, ICON_SCALE, ICON_BOX), (2, 3, 27));
        assert_eq!(BLADE_BOX_X * 2 + BLADE_BOX_W, BLADE_W);
        assert_eq!(BLADE_BOX_Y + BLADE_BOX_H, 198);
        assert_eq!(BLADE_H - sc(26), 213);
    }

    #[test]
    fn split_text_matches_the_native_glyph_advance() {
        let mut fonts = Fonts::new();
        let mut split_buf = vec![0u8; (140 * 20 * 4) as usize];
        let mut native_buf = split_buf.clone();
        {
            let mut cv = Canvas::new(&mut split_buf, 140, 20, 1, true).unwrap();
            // One ink colour on both sides: only the advances can differ.
            draw_text_split(
                &mut fonts,
                &mut cv,
                &SplitText {
                    text: "11 72%",
                    x: 2,
                    baseline: 18,
                    font_px: 14,
                    pixel_font: true,
                    split_x: 0,
                    left: 0xFFFF_FFFF,
                    right: 0xFFFF_FFFF,
                },
            );
        }
        {
            let mut cv = Canvas::new(&mut native_buf, 140, 20, 1, true).unwrap();
            fonts.draw_text(&mut cv, "11 72%", 2, 18, 14, true, 0xFFFF_FFFF);
        }
        let lit = |buf: &[u8]| {
            (0..140)
                .filter(|&x| (0..20).any(|y| rgb(buf, 140, x, y) == [255, 255, 255]))
                .collect::<Vec<_>>()
        };
        assert_eq!(lit(&split_buf), lit(&native_buf), "split text drifted from the native advance");
    }

    #[test]
    fn the_osd_edge_moves_away_from_the_bar() {
        use crate::config::BarPos;
        assert_eq!(osd_edge(OsdStyle::MicroBlade, BarPos::Right), OsdEdge::Left);
        assert_eq!(osd_edge(OsdStyle::MicroBlade, BarPos::Left), OsdEdge::Right);
        assert_eq!(osd_edge(OsdStyle::MicroBlade, BarPos::Top), OsdEdge::Right);
        assert_eq!(osd_edge(OsdStyle::MicroBlade, BarPos::Bottom), OsdEdge::Right);
        assert_eq!(osd_edge(OsdStyle::InlineFill, BarPos::Bottom), OsdEdge::Top);
        assert_eq!(osd_edge(OsdStyle::InlineFill, BarPos::Top), OsdEdge::Bottom);
        assert_eq!(osd_edge(OsdStyle::InlineFill, BarPos::Right), OsdEdge::Bottom);
        assert_eq!(osd_margin(OsdStyle::MicroBlade, OsdEdge::Left), (0, 0, 0, 18));
        assert_eq!(osd_margin(OsdStyle::InlineFill, OsdEdge::Top), (33, 0, 0, 0));
    }

    #[test]
    fn inline_fill_splits_the_ink_at_the_fill_edge() {
        let (buf, w, h) = render(OsdStyle::InlineFill, view(OsdKind::Volume, 50, false));
        let t = Settings::default().theme;
        // fill_w = (272 * 50 + 50) / 100 = 136, starting after the 2px frame.
        let split = INLINE_FILL_X + 136;
        assert_eq!(rgb(&buf, w, INLINE_FILL_X, FRAME), theme_rgb(t.accent));
        assert_eq!(rgb(&buf, w, split - 1, 20), theme_rgb(t.accent));
        assert_eq!(rgb(&buf, w, split, 20), theme_rgb(t.panel));
        assert_eq!(rgb(&buf, w, INLINE_FILL_X, h - 1), theme_rgb(t.border));
        assert_eq!(rgb(&buf, w, 0, 0), theme_rgb(t.border));
        // Icon sits on the filled side: dark `bg` ink, not the normal `accent`.
        assert!(has(&buf, w, INLINE_ICON_X, INLINE_ICON_Y, ICON_BOX, ICON_BOX, t.bg));
        // The pill shows the icon plus the right-aligned value, no label text.
        assert!(has(&buf, w, w - 90, 0, 80, h, t.accent));
        assert!(!has(&buf, w, sc(32), 0, sc(30), h, t.dim), "no VOL/BL label");

        // Low volumes keep the value on the panel in the accent colour.
        let (low, w, h) = render(OsdStyle::InlineFill, view(OsdKind::Volume, 10, false));
        assert!(has(&low, w, w - 90, 0, 80, h, t.accent));
        assert!(buf.as_chunks::<4>().0.iter().all(|px| px[3] == 0xFF), "OSD buffer not opaque");
    }

    #[test]
    fn inline_full_fill_inverts_the_value_and_mute_empties_the_track() {
        let t = Settings::default().theme;
        let (full, w, h) = render(OsdStyle::InlineFill, view(OsdKind::Volume, 100, false));
        assert_eq!(rgb(&full, w, w - FRAME - 1, h / 2), theme_rgb(t.accent));
        // At 100% the whole pill is filled, so even the right-aligned value is dark ink.
        assert!(has(&full, w, w - 90, 0, 80, h, t.bg));

        let (mute, w, h) = render(OsdStyle::InlineFill, view(OsdKind::Volume, 80, true));
        assert_eq!(rgb(&mute, w, INLINE_FILL_X + 2, FRAME + 2), theme_rgb(t.panel));
        assert!(has(&mute, w, INLINE_ICON_X, INLINE_ICON_Y, ICON_BOX, ICON_BOX, t.err));
        // "MUTE" carries the same coral tint as the icon.
        assert!(has(&mute, w, w - 110, 0, 90, h, t.err));
    }

    #[test]
    fn blade_fills_from_bottom_and_lights_passed_notches() {
        let t = Settings::default().theme;
        let (buf, w, h) = render(OsdStyle::MicroBlade, view(OsdKind::Volume, 40, false));
        // fill_h = (188 * 40 + 50) / 100 = 75
        assert_eq!(rgb(&buf, w, BLADE_FILL_X, BLADE_BOTTOM - 1), theme_rgb(t.accent));
        assert_eq!(rgb(&buf, w, BLADE_FILL_X, BLADE_BOTTOM - 75), theme_rgb(t.accent));
        assert_eq!(
            rgb(&buf, w, BLADE_FILL_X, BLADE_BOTTOM - 76),
            theme_rgb(mix(t.panel, t.bg, 50))
        );
        // 25% is passed and stays bright inside the fill; 50% and 75% stay dark.
        let notch_y = |p: i32| BLADE_BOTTOM - (BLADE_INNER_H * p + 50) / 100;
        assert_eq!(rgb(&buf, w, BLADE_FILL_X, notch_y(25)), theme_rgb(mix(t.accent, t.bg, 35)));
        assert_eq!(rgb(&buf, w, BLADE_FILL_X, notch_y(50)), theme_rgb(t.border));
        assert_eq!(rgb(&buf, w, BLADE_FILL_X, notch_y(75)), theme_rgb(t.border));
        // Frame, trough border and the icon at the foot.
        assert_eq!(rgb(&buf, w, 0, 0), theme_rgb(t.border));
        assert_eq!(rgb(&buf, w, BLADE_BOX_X, BLADE_BOX_Y), theme_rgb(t.border));
        assert!(has(&buf, w, BLADE_BOX_X, h - sc(26), ICON_BOX, ICON_BOX, t.accent));
        assert!(buf.as_chunks::<4>().0.iter().all(|px| px[3] == 0xFF), "OSD buffer not opaque");
    }

    #[test]
    fn blade_mute_empties_the_column_and_tints_the_icon() {
        let t = Settings::default().theme;
        let (buf, w, h) = render(OsdStyle::MicroBlade, view(OsdKind::Volume, 60, true));
        assert!(!has(&buf, w, BLADE_FILL_X, BLADE_BOX_Y, BLADE_FILL_W, BLADE_INNER_H, t.accent));
        assert!(has(&buf, w, BLADE_BOX_X, h - sc(26), ICON_BOX, ICON_BOX, t.err));
        for p in BLADE_NOTCHES {
            let ny = BLADE_BOTTOM - (BLADE_INNER_H * p + 50) / 100;
            assert_eq!(rgb(&buf, w, BLADE_FILL_X, ny), theme_rgb(t.border));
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
    fn boosted_volume_warns_and_clamps_the_fill() {
        let t = Settings::default().theme;
        let (buf, w, _) = render(OsdStyle::InlineFill, view(OsdKind::Volume, 150, false));
        assert_eq!(rgb(&buf, w, w - FRAME - 1, FRAME), theme_rgb(t.accent));
        assert!(has(&buf, w, INLINE_ICON_X, INLINE_ICON_Y, ICON_BOX, ICON_BOX, t.warn));

        let (blade, w, h) = render(OsdStyle::MicroBlade, view(OsdKind::Volume, 150, false));
        assert!(has(&blade, w, BLADE_BOX_X, h - sc(26), ICON_BOX, ICON_BOX, t.warn));
    }

    #[test]
    fn vesper_theme_uses_accent_not_text_for_normal_osd() {
        let v = crate::config::Theme::vesper();
        assert_ne!(v.accent, v.text);

        let (inline, w, h) =
            render_with_theme(OsdStyle::InlineFill, view(OsdKind::Volume, 20, false), v);
        assert!(has(&inline, w, w - 90, 0, 80, h, v.accent));
        assert!(!has(&inline, w, 0, 0, w, h, v.text));

        let (blade, w, h) =
            render_with_theme(OsdStyle::MicroBlade, view(OsdKind::Volume, 40, false), v);
        assert!(has(&blade, w, BLADE_BOX_X, h - sc(26), ICON_BOX, ICON_BOX, v.accent));
        assert!(!has(&blade, w, 0, 0, w, h, v.text));
    }
}
