//! Control centre panel geometry, interaction helpers, and software renderer.

use std::fmt::Write as _;

use super::{CcAct, CcData, CcMedia, PowerProfile};
use crate::{
    canvas::Canvas,
    font::{self, Fonts, SplitAxis},
    icons,
    modules::{backlight::pick_bl_icon, bat::bat_palette, vol::pick_vol_icon, StackStr},
    msg::{Act, Bat, Rect, State},
    zones::Zones,
};

// --- Panel geometry -------------------------------------------------------------------------

/// Panel width. Every child rect below is expressed against this one number.
pub const CC_W: i32 = 296;
/// Panel height while an MPRIS player is publishing metadata.
pub const CC_H_MEDIA: i32 = 425;
/// Panel height without the MPRIS card; the footer slides up with it.
pub const CC_H_PLAIN: i32 = 373;

/// Outer air on every side of the panel.
pub const CC_PAD: i32 = 10;
/// Width of every full-bleed row inside the pad (`276`).
const CC_INNER_W: i32 = CC_W - 2 * CC_PAD;

// Header: `CONTROL · HH:MM` on the left, three 34x22 session buttons on the right.
const HEADER_Y: i32 = 10;
const HEADER_H: i32 = 22;
const HEADER_TEXT_DY: i32 = 6;
const BTN_W: i32 = 34;
const BTN_H: i32 = 22;
const BTN_X: [i32; 3] = [176, 214, 252];
const DIV_Y: i32 = 40;

// 2x2 toggle tiles.
const TOG_Y: i32 = 49;
const TOG_W: i32 = 135;
const TOG_H: i32 = 38;
const TOG_STEP_X: i32 = 141;
const TOG_STEP_Y: i32 = 44;
const TOG_ART_X: i32 = 9;
const TOG_ART_PX: i32 = 18;
const TOG_TEXT_X: i32 = 32;
const TOG_NAME_DY: i32 = 7;
const TOG_SUB_DY: i32 = 21;
/// Widest label the tile can hold before it runs into the frame (`135 - 32 - 6`).
const TOG_TEXT_W: i32 = TOG_W - TOG_TEXT_X - 6;

// Slider box: one 22px row per channel, 8px of air between them.
const SLD_BOX_Y: i32 = 139;
const SLD_BOX_H: i32 = 66;
const SLD_ROW_Y: [i32; 2] = [146, 176];
const SLD_ROW_H: i32 = 22;
const SLD_ICON_X: i32 = 17;
const SLD_ICON_BOX_W: i32 = 24;
const LADDER_X: i32 = 47;
const LADDER_W: i32 = 138;
const RUNGS: i32 = 20;
const RUNG_W: i32 = 5;
const RUNG_GAP: i32 = 2;
const RUNG_H: i32 = 12;
const RUNG_H_MAJOR: i32 = 16;
/// Value readout slot; right-aligned so `100%` and `MUTE` share one edge.
const SLD_VAL_X: i32 = 193;
const SLD_VAL_W: i32 = 44;
const SINK_X: i32 = 240;
const SINK_W: i32 = 39;

// Power-profile switch.
const PROF_Y: i32 = 213;
const PROF_H: i32 = 24;
const PROF_CELL_Y: i32 = 214;
const PROF_CELL_H: i32 = 22;
const PROF_CELL_X: [i32; 3] = [11, 102, 193];
const PROF_CELL_W: [i32; 3] = [91, 91, 92];

// Battery card: label row, inline-fill cell, three telemetry cells.
const BAT_Y: i32 = 245;
const BAT_CARD_H: i32 = 88;
const BAT_LABEL_Y: i32 = 252;
const BAR_X: i32 = 18;
const BAR_Y: i32 = 268;
const BAR_W: i32 = 258;
const BAR_H: i32 = 22;
/// Inner track of the inline cell: the outer width minus its 1px frame.
const BAR_INNER_W: i32 = BAR_W - 2;
const NUB_W: i32 = 2;
const NUB_H: i32 = 8;
const CELL_Y: i32 = 296;
const CELL_H: i32 = 30;
const CELL_W: i32 = 84;
const CELL_X: [i32; 3] = [18, 106, 194];

// MPRIS card.
const MEDIA_Y: i32 = 341;
const MEDIA_H: i32 = 44;
const MEDIA_BTN_W: i32 = 22;
const MEDIA_BTN_X: [i32; 3] = [206, 231, 256];

// Footer.
const FOOT_H: i32 = 22;
const FOOT_Y_MEDIA: i32 = 393;
const FOOT_Y_PLAIN: i32 = 341;
const DND_X: i32 = 228;
const DND_W: i32 = 58;
/// Clickable band of the telemetry line (it opens the system monitor).
const FOOT_INFO_W: i32 = 180;

// Compile-time layout guards: the rows never overlap, every box stays inside the pad, and both
// panel heights end with the same 10px of air under the footer.
const _: () = assert!(BTN_X[2] + BTN_W == CC_W - CC_PAD);
const _: () = assert!(HEADER_Y + HEADER_H < DIV_Y);
const _: () = assert!(TOG_Y + TOG_H < SLD_BOX_Y);
const _: () = assert!(PROF_CELL_X[2] + PROF_CELL_W[2] == CC_W - CC_PAD - 1);
const _: () = assert!(PROF_Y + PROF_H < BAT_Y);
const _: () = assert!(BAR_X + BAR_W + NUB_W < CC_W - CC_PAD);
const _: () = assert!(CELL_X[2] + CELL_W <= CC_W - CC_PAD);
const _: () = assert!(CELL_Y + CELL_H < BAT_Y + BAT_CARD_H);
const _: () = assert!(BAT_Y + BAT_CARD_H < MEDIA_Y);
const _: () = assert!(MEDIA_Y + MEDIA_H < FOOT_Y_MEDIA);
const _: () = assert!(FOOT_Y_MEDIA + FOOT_H + CC_PAD == CC_H_MEDIA);
const _: () = assert!(FOOT_Y_PLAIN + FOOT_H + CC_PAD == CC_H_PLAIN);
const _: () = assert!(DND_X + DND_W == CC_W - CC_PAD);

/// Panel height for the current MPRIS presence.
pub fn height(with_media: bool) -> i32 {
    if with_media {
        CC_H_MEDIA
    } else {
        CC_H_PLAIN
    }
}

// --- Interaction helpers --------------------------------------------------------------------

/// Ladder hit rect of row `0` (volume) or `1` (backlight).
pub fn ladder_rect(row: usize) -> Rect {
    let y = SLD_ROW_Y[row.min(1)];
    Rect { x: LADDER_X, y, w: LADDER_W, h: SLD_ROW_H }
}

/// 5% step under `x` on a ladder: the panel never asks the backend for an off-grid value.
pub fn percent_from_x(track: Rect, x: f64) -> u8 {
    if track.w <= 0 {
        return 0;
    }
    let rel = ((x - f64::from(track.x)) / f64::from(track.w)).clamp(0.0, 1.0);
    let steps = (rel * f64::from(RUNGS)).round() as i32;
    (steps * 5).clamp(0, 100) as u8
}

/// Filled width of an inline cell `pct` percent full, rounded to the nearest pixel.
pub fn fill_px(pct: u8, track_w: i32) -> i32 {
    let pct = i32::from(pct.min(100));
    (pct * track_w + 50) / 100
}

// --- Drawing --------------------------------------------------------------------------------

fn text(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, s: &str, x: i32, top: i32, col: u32) {
    if s.is_empty() {
        return;
    }
    let (ascent, _) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);
    fonts.draw_text(cv, s, x, top + ascent, st.set.font_px, st.set.pixel_font, col);
}

fn text_w(fonts: &Fonts, cv: &Canvas<'_>, st: &State, s: &str) -> i32 {
    fonts.measure_text(s, st.set.font_px, cv.scale, st.set.pixel_font)
}

fn text_right(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    st: &State,
    s: &str,
    right: i32,
    top: i32,
    col: u32,
) {
    let w = text_w(fonts, cv, st, s);
    text(cv, fonts, st, s, right - w, top, col);
}

fn text_center(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    st: &State,
    s: &str,
    r: Rect,
    top: i32,
    col: u32,
) {
    let w = text_w(fonts, cv, st, s);
    text(cv, fonts, st, s, r.x + (r.w - w) / 2, top, col);
}

/// Longest prefix of `s` that fits `max_px` and `max_chars`, cut on a char boundary.
fn clip<'a>(
    fonts: &Fonts,
    st: &State,
    scale: i32,
    s: &'a str,
    max_chars: usize,
    max_px: i32,
) -> &'a str {
    let mut end = 0;
    for (n, (i, ch)) in s.char_indices().enumerate() {
        if n >= max_chars {
            break;
        }
        let next = i + ch.len_utf8();
        if fonts.measure_text(&s[..next], st.set.font_px, scale, st.set.pixel_font) > max_px {
            break;
        }
        end = next;
    }
    &s[..end]
}

fn uptime_label(uptime_s: u32) -> StackStr<12> {
    let mut s = StackStr::<12>::new();
    let h = (uptime_s / 3600).min(99);
    let m = (uptime_s % 3600) / 60;
    let _ = write!(s, "{h:02}:{m:02}");
    s
}

fn contains_ci(haystack: &str, needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.as_bytes().windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
}

fn starts_with_ci(haystack: &str, needle: &[u8]) -> bool {
    haystack.as_bytes().get(..needle.len()).is_some_and(|p| p.eq_ignore_ascii_case(needle))
}

/// `SPK` / `BT` / `HDMI` / `USB` badge for the current default sink.
pub fn sink_label(name: &str) -> &'static str {
    if contains_ci(name, b"bluez")
        || contains_ci(name, b"bluetooth")
        || starts_with_ci(name, b"blue")
    {
        "BT"
    } else if contains_ci(name, b"hdmi") {
        "HDMI"
    } else if contains_ci(name, b"usb") {
        "USB"
    } else {
        "SPK"
    }
}

pub fn draw(cv: &mut Canvas<'_>, fonts: &mut Fonts, zones: &mut Zones, st: &State) {
    let cc = &st.cc;
    draw_header(cv, fonts, st, zones, cc);
    cv.rect(CC_PAD, DIV_Y, CC_INNER_W, 1, st.set.theme.border);
    draw_toggles(cv, fonts, st, zones, cc);
    draw_sliders(cv, fonts, st, zones);
    draw_profile(cv, fonts, st, zones, cc);
    draw_battery(cv, fonts, st, cc);
    if let Some(media) = cc.probe.media.as_ref() {
        draw_media(cv, fonts, st, zones, media);
    }
    draw_footer(cv, fonts, st, zones, cc);
}

fn draw_header(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, zones: &mut Zones, cc: &CcData) {
    let t = &st.set.theme;
    text(cv, fonts, st, "CONTROL", CC_PAD, HEADER_Y + HEADER_TEXT_DY, t.text);
    let w = text_w(fonts, cv, st, "CONTROL");
    let dot_x = CC_PAD + w + 6;
    text(cv, fonts, st, "·", dot_x, HEADER_Y + HEADER_TEXT_DY, t.dim);
    let up = uptime_label(cc.uptime_s);
    text(cv, fonts, st, up.as_str(), dot_x + 8, HEADER_Y + HEADER_TEXT_DY, t.dim);

    let acts = [CcAct::Lock, CcAct::Sleep, CcAct::Power];
    let labels = ["LCK", "SLP", "PWR"];
    for (i, act) in acts.iter().enumerate() {
        let r = Rect { x: BTN_X[i], y: HEADER_Y, w: BTN_W, h: BTN_H };
        // Second press of `PWR` inside the 3s window: coral, `OK?`.
        let confirm = *act == CcAct::Power && cc.pwr_confirm;
        let (fill, frame, ink, label) =
            if confirm { (t.err, t.err, t.bg, "OK?") } else { (t.bg, t.border, t.text, labels[i]) };
        cv.rect(r.x, r.y, r.w, r.h, fill);
        cv.outline(r.x, r.y, r.w, r.h, 1, frame);
        text_center(cv, fonts, st, label, r, r.y + (r.h - 10) / 2, ink);
        zones.push(0, r, Act::Cc(*act));
    }
}

#[derive(Clone, Copy)]
enum Art {
    Bits9(&'static [u16; 9]),
    Bits8(&'static [u8; 8]),
}

/// One toggle tile: label, secondary line and the state-selected glyph.
struct Tile<'a> {
    name: &'a str,
    sub: &'a str,
    art: Art,
    on: bool,
}

fn draw_tile(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, r: Rect, tile: &Tile<'_>) {
    let Tile { name, sub, art, on } = *tile;
    let t = &st.set.theme;
    let (fill, frame) = if on { (t.accent, t.accent) } else { (t.bg, t.border) };
    let ink = if on { t.bg } else { t.text };
    let sub_ink = if on { t.bg } else { t.dim };
    cv.rect(r.x, r.y, r.w, r.h, fill);
    cv.outline(r.x, r.y, r.w, r.h, 1, frame);

    let art_y = r.y + (r.h - TOG_ART_PX) / 2;
    match art {
        Art::Bits9(rows) => {
            icons::draw_icon_9x9_canvas(cv, r.x + TOG_ART_X, art_y + 1, rows, 2, ink);
        }
        Art::Bits8(rows) => {
            let mut wide = [0u16; 8];
            for (dst, src) in wide.iter_mut().zip(rows.iter()) {
                *dst = u16::from(*src);
            }
            icons::draw_bits_canvas(cv, r.x + TOG_ART_X, art_y + 1, 8, &wide, 2, ink);
        }
    }

    let scale = cv.scale;
    let name = clip(fonts, st, scale, name, 12, TOG_TEXT_W);
    let sub = clip(fonts, st, scale, sub, 12, TOG_TEXT_W);
    text(cv, fonts, st, name, r.x + TOG_TEXT_X, r.y + TOG_NAME_DY, ink);
    text(cv, fonts, st, sub, r.x + TOG_TEXT_X, r.y + TOG_SUB_DY, sub_ink);
}

fn draw_toggles(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    st: &State,
    zones: &mut Zones,
    cc: &CcData,
) {
    let probe = &cc.probe;
    let cells = [
        (0, 0, CcAct::Wifi, "WIFI", probe.wifi_on),
        (1, 0, CcAct::Bt, "BT", probe.bt_on),
        (0, 1, CcAct::Caf, "CAF", st.toggles.caffeine),
        (1, 1, CcAct::Sun, "SUN", st.toggles.sunset),
    ];

    let mut sun_sub = StackStr::<12>::new();
    let _ = write!(sun_sub, "{}K", st.set.sunset.night_temp);
    let off = "OFF";
    let wifi_sub =
        if probe.wifi_on && !probe.wifi_ssid.is_empty() { probe.wifi_ssid.as_str() } else { off };
    let bt_sub =
        if probe.bt_on && !probe.bt_device.is_empty() { probe.bt_device.as_str() } else { off };
    let subs = [
        wifi_sub,
        bt_sub,
        if st.toggles.caffeine { "IDLE" } else { off },
        if st.toggles.sunset { sun_sub.as_str() } else { off },
    ];

    let wifi_art = if probe.wifi_on { &icons::ICON_WIFI } else { &icons::ICON_WIFI_OFF };
    let bt_art = if probe.bt_on { &icons::ICON_BT_ON } else { &icons::ICON_BT_OFF };
    let caf_art = if st.toggles.caffeine { &icons::ICON_CAF_ON } else { &icons::ICON_CAF_OFF };
    let sun_art = if st.toggles.sunset { &icons::ICON_SUNSET_ON } else { &icons::ICON_SUNSET_OFF };

    for (step, (col, row, act, name, on)) in cells.iter().enumerate() {
        let r = Rect {
            x: CC_PAD + *col * TOG_STEP_X,
            y: TOG_Y + *row * TOG_STEP_Y,
            w: TOG_W,
            h: TOG_H,
        };
        // The tile picks its glyph by state, never a shared "on" shape, so the monochrome panel
        // still shows which half of a pair is live.
        let art = match step {
            0 => Art::Bits9(wifi_art),
            1 => Art::Bits9(bt_art),
            2 => Art::Bits8(caf_art),
            _ => Art::Bits8(sun_art),
        };
        draw_tile(cv, fonts, st, r, &Tile { name, sub: subs[step], art, on: *on });
        zones.push(0, r, Act::Cc(*act));
    }
}

fn draw_ladder(cv: &mut Canvas<'_>, st: &State, row: usize, pct: u8, muted: bool) {
    let t = &st.set.theme;
    let vy = SLD_ROW_Y[row.min(1)];
    let lit = (i32::from(pct.min(100)) + 4) / 5;
    let col = if muted {
        t.err
    } else if pct > 100 {
        t.warn
    } else {
        t.accent
    };
    for i in 0..RUNGS {
        let major = (i + 1).rem_euclid(5) == 0;
        let rh = if major { RUNG_H_MAJOR } else { RUNG_H };
        let x = LADDER_X + i * (RUNG_W + RUNG_GAP);
        let y = vy + (SLD_ROW_H - rh) / 2;
        cv.rect(x, y, RUNG_W, rh, if i < lit { col } else { t.border });
    }
}

fn draw_sliders(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, zones: &mut Zones) {
    let t = &st.set.theme;
    cv.rect(CC_PAD, SLD_BOX_Y, CC_INNER_W, SLD_BOX_H, t.bg);
    cv.outline(CC_PAD, SLD_BOX_Y, CC_INNER_W, SLD_BOX_H, 1, t.border);

    // Row 0: volume.
    let vy = SLD_ROW_Y[0];
    let vol_icon = pick_vol_icon(&st.vol);
    let vol_ink = if st.vol.muted { t.err } else { t.accent };
    icons::draw_icon_9x9_canvas(cv, SLD_ICON_X + 3, vy + 2, vol_icon, 2, vol_ink);
    let icon_r = Rect { x: SLD_ICON_X, y: vy, w: SLD_ICON_BOX_W, h: SLD_ROW_H };
    zones.push(0, icon_r, Act::Cc(CcAct::Mute));

    draw_ladder(cv, st, 0, st.vol.value, st.vol.muted);
    let vol_track = ladder_rect(0);
    zones.push(0, vol_track, Act::Cc(CcAct::DragVol));
    zones.push(
        0,
        Rect { x: SLD_VAL_X, y: vy, w: SLD_VAL_W, h: SLD_ROW_H },
        Act::Cc(CcAct::DragVol),
    );

    let mut pct_s = StackStr::<8>::new();
    if st.vol.muted {
        let _ = pct_s.write_str("MUTE");
    } else {
        let _ = write!(pct_s, "{}%", st.vol.value);
    }
    text_right(
        cv,
        fonts,
        st,
        pct_s.as_str(),
        SLD_VAL_X + SLD_VAL_W,
        vy + 6,
        if st.vol.muted { t.err } else { t.text },
    );

    let sink_r = Rect { x: SINK_X, y: vy, w: SINK_W, h: SLD_ROW_H };
    cv.rect(sink_r.x, sink_r.y, sink_r.w, sink_r.h, t.panel);
    cv.outline(sink_r.x, sink_r.y, sink_r.w, sink_r.h, 1, t.border);
    text_center(cv, fonts, st, sink_label(&st.vol.sink), sink_r, vy + 6, t.dim);
    zones.push(0, sink_r, Act::Cc(CcAct::Sink));

    // Row 1: backlight.
    let by = SLD_ROW_Y[1];
    let bl = st.backlight.map_or(0, |b| b.pct);
    icons::draw_icon_9x9_canvas(cv, SLD_ICON_X + 3, by + 2, pick_bl_icon(bl), 2, t.accent);
    draw_ladder(cv, st, 1, bl, false);
    zones.push(0, ladder_rect(1), Act::Cc(CcAct::DragBl));
    zones.push(0, Rect { x: SLD_VAL_X, y: by, w: SLD_VAL_W, h: SLD_ROW_H }, Act::Cc(CcAct::DragBl));
    let mut bl_s = StackStr::<8>::new();
    if st.backlight.is_some() {
        let _ = write!(bl_s, "{bl}%");
    } else {
        let _ = bl_s.write_str("--");
    }
    text_right(cv, fonts, st, bl_s.as_str(), SLD_VAL_X + SLD_VAL_W, by + 6, t.text);
}

fn draw_profile(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    st: &State,
    zones: &mut Zones,
    cc: &CcData,
) {
    let t = &st.set.theme;
    cv.rect(CC_PAD, PROF_Y, CC_INNER_W, PROF_H, t.bg);
    cv.outline(CC_PAD, PROF_Y, CC_INNER_W, PROF_H, 1, t.border);

    // Hairlines between the three cells, painted before the selected fill covers the ones it
    // shares a border with.
    for x in [PROF_CELL_X[1], PROF_CELL_X[2]] {
        cv.rect(x - 1, PROF_CELL_Y + 3, 1, PROF_CELL_H - 6, t.border);
    }

    let profiles = [PowerProfile::Eco, PowerProfile::Balanced, PowerProfile::Perf];
    for (i, p) in profiles.iter().enumerate() {
        let r = Rect { x: PROF_CELL_X[i], y: PROF_CELL_Y, w: PROF_CELL_W[i], h: PROF_CELL_H };
        let selected = cc.probe.profile_ok && cc.probe.profile == *p;
        let ink = if selected {
            cv.rect(r.x, r.y, r.w, r.h, t.accent);
            t.bg
        } else if cc.probe.profile_ok {
            t.text
        } else {
            t.dim
        };
        text_center(cv, fonts, st, p.label(), r, r.y + (r.h - 10) / 2, ink);
        zones.push(0, r, Act::Cc(CcAct::Profile(*p)));
    }
}

fn draw_battery(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, cc: &CcData) {
    let t = &st.set.theme;
    let bat = &cc.bat;
    cv.rect(CC_PAD, BAT_Y, CC_INNER_W, BAT_CARD_H, t.bg);
    cv.outline(CC_PAD, BAT_Y, CC_INNER_W, BAT_CARD_H, 1, t.border);

    let name = if bat.name.is_empty() { "BAT" } else { bat.name.as_str() };
    text(cv, fonts, st, name, BAR_X, BAT_LABEL_Y, t.dim);
    let status_col = if bat.status.is_charging() {
        crate::modules::bat::CHARGE_GREEN
    } else if bat.pct <= crate::modules::bat::LOW_PCT && !bat.plugged() {
        t.err
    } else {
        t.dim
    };
    text_right(cv, fonts, st, bat.status.label(), CC_W - BAR_X, BAT_LABEL_Y, status_col);

    // Inline-fill cell: same palette rules as the bar's battery, one track that never resizes.
    let pal = bat_palette(t, Bat { pct: bat.pct.min(100), charging: bat.plugged() });
    cv.rect(BAR_X, BAR_Y, BAR_W, BAR_H, pal.empty);
    cv.outline(BAR_X, BAR_Y, BAR_W, BAR_H, 1, pal.border);
    let filled = fill_px(bat.pct, BAR_INNER_W);
    if filled > 0 {
        cv.rect(BAR_X + 1, BAR_Y + 1, filled, BAR_H - 2, pal.fill);
    }
    let nub_col = if bat.pct >= 100 { pal.fill } else { pal.border };
    cv.rect(BAR_X + BAR_W, BAR_Y + (BAR_H - NUB_H) / 2, NUB_W, NUB_H, nub_col);

    let mut label = StackStr::<8>::new();
    let _ = write!(label, "{}%", bat.pct.min(100));
    let tw = font::measure(label.as_str(), 2);
    let tx = BAR_X + (BAR_W - tw) / 2;
    let ty = BAR_Y + 6;
    if st.set.pixel_font {
        font::draw_split(
            cv,
            label.as_str(),
            tx,
            ty,
            2,
            BAR_X + 1 + filled,
            SplitAxis::X,
            pal.on_fill,
            pal.on_empty,
        );
    } else {
        text(cv, fonts, st, label.as_str(), tx, ty, pal.on_empty);
    }

    let watts = bat.watts_label();
    let remain = bat.remain_label();
    let health = bat.health_label();
    let labels = ["IN", "FULL", "HLTH"];
    let values = [watts.as_str(), remain.as_str(), health.as_str()];
    for i in 0..3 {
        let r = Rect { x: CELL_X[i], y: CELL_Y, w: CELL_W, h: CELL_H };
        cv.rect(r.x, r.y, r.w, r.h, t.panel);
        cv.outline(r.x, r.y, r.w, r.h, 1, t.border);
        text(cv, fonts, st, labels[i], r.x + 6, r.y + 4, t.dim);
        text(cv, fonts, st, values[i], r.x + 6, r.y + 17, t.text);
    }
}

fn draw_media(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    st: &State,
    zones: &mut Zones,
    media: &CcMedia,
) {
    let t = &st.set.theme;
    cv.rect(CC_PAD, MEDIA_Y, CC_INNER_W, MEDIA_H, t.bg);
    cv.outline(CC_PAD, MEDIA_Y, CC_INNER_W, MEDIA_H, 1, t.border);

    let scale = cv.scale;
    let text_x = CC_PAD + 8;
    let max_px = MEDIA_BTN_X[0] - text_x - 6;
    let title = clip(fonts, st, scale, &media.title, 18, max_px);
    let artist = clip(fonts, st, scale, &media.artist, 20, max_px);
    text(cv, fonts, st, title, text_x, MEDIA_Y + 10, t.text);
    text(cv, fonts, st, artist, text_x, MEDIA_Y + 24, t.dim);

    let btn_y = MEDIA_Y + (MEDIA_H - MEDIA_BTN_W) / 2;
    let actions = [CcAct::MediaPrev, CcAct::MediaPlayPause, CcAct::MediaNext];
    let glyphs = [
        &icons::ICON_MEDIA_PREV,
        if media.playing { &icons::ICON_MEDIA_PAUSE } else { &icons::ICON_MEDIA_PLAY },
        &icons::ICON_MEDIA_NEXT,
    ];
    for (i, act) in actions.iter().enumerate() {
        let r = Rect { x: MEDIA_BTN_X[i], y: btn_y, w: MEDIA_BTN_W, h: MEDIA_BTN_W };
        cv.rect(r.x, r.y, r.w, r.h, t.panel);
        cv.outline(r.x, r.y, r.w, r.h, 1, t.border);
        let art = 16;
        // `draw_bits_canvas` reads `u16` rows; the transport glyphs are `u8` like the toggles.
        let mut rows = [0u16; 8];
        for (dst, src) in rows.iter_mut().zip(glyphs[i].iter()) {
            *dst = u16::from(*src);
        }
        icons::draw_bits_canvas(
            cv,
            r.x + (r.w - art) / 2,
            r.y + (r.h - art) / 2,
            8,
            &rows,
            2,
            t.text,
        );
        zones.push(0, r, Act::Cc(*act));
    }
}

fn draw_footer(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, zones: &mut Zones, cc: &CcData) {
    let t = &st.set.theme;
    let y = if cc.probe.media.is_some() { FOOT_Y_MEDIA } else { FOOT_Y_PLAIN };

    let mut info = StackStr::<32>::new();
    match (st.cpu, st.temp) {
        (Some(c), Some(tp)) => {
            let _ = write!(info, "CPU {}% · {}°C", c.pct, tp.celsius);
        }
        (Some(c), None) => {
            let _ = write!(info, "CPU {}%", c.pct);
        }
        (None, Some(tp)) => {
            let _ = write!(info, "TEMP {}°C", tp.celsius);
        }
        (None, None) => {
            let _ = info.write_str("--");
        }
    }
    text(cv, fonts, st, info.as_str(), CC_PAD, y + 6, t.dim);
    zones.push(0, Rect { x: CC_PAD, y, w: FOOT_INFO_W, h: FOOT_H }, Act::Cc(CcAct::Monitor));

    let dnd_r = Rect { x: DND_X, y, w: DND_W, h: FOOT_H };
    cv.rect(dnd_r.x, dnd_r.y, dnd_r.w, dnd_r.h, t.bg);
    cv.outline(
        dnd_r.x,
        dnd_r.y,
        dnd_r.w,
        dnd_r.h,
        1,
        if cc.probe.dnd { t.accent } else { t.border },
    );
    text_center(
        cv,
        fonts,
        st,
        if cc.probe.dnd { "DND ON" } else { "DND" },
        dnd_r,
        y + 6,
        if cc.probe.dnd { t.accent } else { t.dim },
    );
    zones.push(0, dnd_r, Act::Cc(CcAct::Dnd));
}

#[cfg(test)]
mod tests {
    use super::super::demo;
    use super::*;
    use crate::{config::Settings, msg::PopupKind};

    fn state(cc: CcData) -> State {
        let mut st = State {
            set: Settings::default(),
            clock: crate::msg::Clock::default(),
            clock_date: false,
            timer: Default::default(),
            bat: Some(Bat { pct: 84, charging: true }),
            cpu: Some(crate::msg::Cpu { pct: 7 }),
            ram: None,
            temp: Some(crate::msg::Temp { celsius: 42 }),
            backlight: Some(crate::msg::Backlight { pct: 70 }),
            sys_hist: Default::default(),
            vol: crate::msg::Vol {
                value: 35,
                muted: false,
                sink: "alsa_output.hdmi".into(),
                sinks: Vec::new(),
            },
            vol_known: true,
            toggles: Default::default(),
            idle_inhibit: true,
            ws: Vec::new(),
            titles: Default::default(),
            popup: None,
            osd: None,
            wx: None,
            cc,
            #[cfg(feature = "tray")]
            tray_open: false,
            #[cfg(feature = "tray")]
            tray: Vec::new(),
        };
        st.popup = Some(crate::modules::test_popup(PopupKind::Cc));
        st
    }

    fn render(st: &State) -> (Vec<u8>, Zones) {
        let h = height(st.cc.probe.media.is_some());
        let mut buf = vec![0u8; (CC_W * h * 4) as usize];
        let mut zones = Zones::new();
        let mut fonts = Fonts::new();
        {
            let mut cv = Canvas::new(&mut buf, CC_W, h, 1, false).unwrap();
            cv.fill(st.set.theme.panel);
            cv.outline(0, 0, CC_W, h, 1, st.set.theme.border);
            draw(&mut cv, &mut fonts, &mut zones, st);
        }
        (buf, zones)
    }

    fn rgba(c: u32) -> [u8; 4] {
        [
            (c & 0xFF) as u8,
            ((c >> 8) & 0xFF) as u8,
            ((c >> 16) & 0xFF) as u8,
            ((c >> 24) & 0xFF) as u8,
        ]
    }

    fn pixel(buf: &[u8], x: i32, y: i32) -> [u8; 4] {
        let i = ((y * CC_W + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn panel_heights_match_the_two_layouts() {
        assert_eq!(height(true), 425);
        assert_eq!(height(false), 373);
        // Nothing overlaps and the footer keeps its 10px of air.
        assert_eq!(FOOT_Y_MEDIA, MEDIA_Y + MEDIA_H + 8);
    }

    #[test]
    fn every_clickable_region_is_registered() {
        let st = state(demo());
        let (_buf, zones) = render(&st);

        let track0 = ladder_rect(0);
        let track1 = ladder_rect(1);
        let media_y = MEDIA_Y + (MEDIA_H - MEDIA_BTN_W) / 2;
        let cases: [(CcAct, Rect); 16] = [
            (CcAct::Lock, Rect { x: BTN_X[0], y: HEADER_Y, w: BTN_W, h: BTN_H }),
            (CcAct::Sleep, Rect { x: BTN_X[1], y: HEADER_Y, w: BTN_W, h: BTN_H }),
            (CcAct::Power, Rect { x: BTN_X[2], y: HEADER_Y, w: BTN_W, h: BTN_H }),
            (CcAct::Wifi, Rect { x: CC_PAD, y: TOG_Y, w: TOG_W, h: TOG_H }),
            (CcAct::Bt, Rect { x: CC_PAD + TOG_STEP_X, y: TOG_Y, w: TOG_W, h: TOG_H }),
            (CcAct::Caf, Rect { x: CC_PAD, y: TOG_Y + TOG_STEP_Y, w: TOG_W, h: TOG_H }),
            (
                CcAct::Sun,
                Rect { x: CC_PAD + TOG_STEP_X, y: TOG_Y + TOG_STEP_Y, w: TOG_W, h: TOG_H },
            ),
            (CcAct::Mute, Rect { x: SLD_ICON_X, y: track0.y, w: SLD_ICON_BOX_W, h: SLD_ROW_H }),
            (CcAct::DragVol, track0),
            (CcAct::Sink, Rect { x: SINK_X, y: track0.y, w: SINK_W, h: SLD_ROW_H }),
            (CcAct::DragBl, track1),
            (
                CcAct::Profile(PowerProfile::Eco),
                Rect { x: PROF_CELL_X[0], y: PROF_CELL_Y, w: PROF_CELL_W[0], h: PROF_CELL_H },
            ),
            (
                CcAct::Profile(PowerProfile::Balanced),
                Rect { x: PROF_CELL_X[1], y: PROF_CELL_Y, w: PROF_CELL_W[1], h: PROF_CELL_H },
            ),
            (
                CcAct::MediaPrev,
                Rect { x: MEDIA_BTN_X[0], y: media_y, w: MEDIA_BTN_W, h: MEDIA_BTN_W },
            ),
            (
                CcAct::MediaNext,
                Rect { x: MEDIA_BTN_X[2], y: media_y, w: MEDIA_BTN_W, h: MEDIA_BTN_W },
            ),
            (CcAct::Dnd, Rect { x: DND_X, y: FOOT_Y_MEDIA, w: DND_W, h: FOOT_H }),
        ];
        for (act, r) in cases {
            let p = (f64::from(r.x) + f64::from(r.w) / 2.0, f64::from(r.y) + f64::from(r.h) / 2.0);
            assert_eq!(zones.hit(p), Some(&Act::Cc(act)), "no zone for {act:?}");
        }
        // Play/pause sits between the two arrows.
        let p = (
            f64::from(MEDIA_BTN_X[1]) + f64::from(MEDIA_BTN_W) / 2.0,
            f64::from(media_y) + f64::from(MEDIA_BTN_W) / 2.0,
        );
        assert_eq!(zones.hit(p), Some(&Act::Cc(CcAct::MediaPlayPause)));
        // The telemetry line opens the system monitor, and never fights the DND button.
        assert_eq!(
            zones.hit((CC_PAD as f64 + 20.0, FOOT_Y_MEDIA as f64 + 11.0)),
            Some(&Act::Cc(CcAct::Monitor))
        );
        // The per-cell profile hit is the only one on `PERF`.
        assert_eq!(
            zones.hit((f64::from(PROF_CELL_X[2]) + 45.0, f64::from(PROF_CELL_Y) + 11.0)),
            Some(&Act::Cc(CcAct::Profile(PowerProfile::Perf)))
        );
    }

    #[test]
    fn paints_the_five_bands_on_the_right_rows() {
        let st = state(demo());
        let (buf, _) = render(&st);
        let t = &st.set.theme;

        // WIFI is on -> accent tile; BT is on too; CAF/SUN are off -> box fill.
        assert_eq!(pixel(&buf, CC_PAD + 4, TOG_Y + 4), rgba(t.accent));
        assert_eq!(pixel(&buf, CC_PAD + TOG_STEP_X + 4, TOG_Y + 4), rgba(t.accent));
        assert_eq!(pixel(&buf, CC_PAD + 4, TOG_Y + TOG_STEP_Y + 4), rgba(t.bg));
        // Divider under the header.
        assert_eq!(pixel(&buf, CC_PAD + 100, DIV_Y), rgba(t.border));
        // Slider box is the darker well, the ladder's unlit rungs are the frame colour.
        assert_eq!(pixel(&buf, CC_PAD, SLD_BOX_Y + 2), rgba(t.border));
        assert_eq!(pixel(&buf, LADDER_X + 19 * 7 + 2, SLD_ROW_Y[0] + 5), rgba(t.border));
        // 35% -> 7 rungs lit, the last one starts at index 6.
        assert_eq!(pixel(&buf, LADDER_X + 6 * 7 + 2, SLD_ROW_Y[0] + 5), rgba(t.accent));
        // Backlight 70% -> 14 lit rungs, index 13 lit and index 14 dark.
        assert_eq!(pixel(&buf, LADDER_X + 13 * 7 + 2, SLD_ROW_Y[1] + 5), rgba(t.accent));
        assert_eq!(pixel(&buf, LADDER_X + 14 * 7 + 2, SLD_ROW_Y[1] + 5), rgba(t.border));
        // Battery: charging green fills the whole track at 84% on the left edge.
        assert_eq!(pixel(&buf, BAR_X + 3, BAR_Y + 3), rgba(crate::modules::bat::CHARGE_GREEN));
        // And the card cells keep their own panel fill.
        assert_eq!(pixel(&buf, CELL_X[0] + 3, CELL_Y + 3), rgba(t.panel));
        // Footer moved up because the MPRIS card is present.
        assert_eq!(pixel(&buf, DND_X + 2, FOOT_Y_MEDIA + 2), rgba(t.bg));
    }

    #[test]
    fn without_a_player_the_panel_shrinks_and_the_footer_moves_up() {
        let mut cc = demo();
        cc.probe.media = None;
        let st = state(cc);
        let (buf, zones) = render(&st);
        assert_eq!(buf.len(), (CC_W * CC_H_PLAIN * 4) as usize);

        let dnd = Rect { x: DND_X, y: FOOT_Y_PLAIN, w: DND_W, h: FOOT_H };
        let mid = ((f64::from(dnd.x) + 30.0), (f64::from(dnd.y) + 10.0));
        assert_eq!(zones.hit(mid), Some(&Act::Cc(CcAct::Dnd)));
        // The MPRIS row is gone, not just covered: nothing claims its old hit boxes.
        assert!(zones.hit((210.0, 360.0)).is_none());
        assert!(zones.hit((200.0, 330.0)).is_none());
    }

    #[test]
    fn pwr_needs_a_second_click_and_paints_coral() {
        let mut cc = demo();
        let plain = state(cc.clone());
        let (before, _) = render(&plain);
        assert_eq!(pixel(&before, BTN_X[2] + 4, HEADER_Y + 4), rgba(plain.set.theme.bg));

        cc.pwr_confirm = true;
        let armed = state(cc);
        let (after, _) = render(&armed);
        assert_eq!(pixel(&after, BTN_X[2] + 4, HEADER_Y + 4), rgba(armed.set.theme.err));
    }

    #[test]
    fn battery_click_opens_the_panel_even_without_a_popup_map_entry() {
        use crate::modules::popup_action_for;
        let mut st = state(demo());
        // A pre-existing `config.json` map that never heard of the panel.
        st.set.popup.retain(|k, _| k != "bat" && k != "power");
        assert_eq!(popup_action_for(&st, "power"), Some(Act::PopupToggle(PopupKind::Cc)));
        assert_eq!(popup_action_for(&st, "bat"), Some(Act::PopupToggle(PopupKind::Cc)));
        // An explicit entry still wins, and an unknown kind stays inert.
        st.set.popup.insert("power".to_string(), "sys".to_string());
        assert_eq!(popup_action_for(&st, "power"), Some(Act::PopupToggle(PopupKind::Sys)));
        st.set.popup.insert("power".to_string(), "bogus".to_string());
        assert_eq!(popup_action_for(&st, "power"), None);
    }

    #[test]
    fn ladder_steps_by_five_and_never_leaves_the_track() {
        let track = ladder_rect(0);
        assert_eq!(percent_from_x(track, f64::from(track.x)), 0);
        assert_eq!(percent_from_x(track, f64::from(track.x) - 20.0), 0);
        assert_eq!(percent_from_x(track, f64::from(track.x + track.w)), 100);
        assert_eq!(percent_from_x(track, f64::from(track.x + track.w) + 20.0), 100);
        // Every sample lands on a multiple of 5.
        for i in 0..=track.w {
            let pct = percent_from_x(track, f64::from(track.x + i));
            assert_eq!(pct % 5, 0, "i={i} pct={pct}");
        }
        assert_eq!(ladder_rect(1).y, SLD_ROW_Y[1]);
        assert_eq!(ladder_rect(9).y, SLD_ROW_Y[1]);
    }

    #[test]
    fn inline_fill_rounds_to_the_nearest_pixel() {
        assert_eq!(fill_px(0, BAR_INNER_W), 0);
        assert_eq!(fill_px(100, BAR_INNER_W), BAR_INNER_W);
        assert_eq!(fill_px(50, BAR_INNER_W), 128);
        assert_eq!(fill_px(150, BAR_INNER_W), BAR_INNER_W);
        assert_eq!(fill_px(1, BAR_INNER_W), 3);
    }

    #[test]
    fn uptime_is_written_as_hh_mm() {
        assert_eq!(uptime_label(0).as_str(), "00:00");
        assert_eq!(uptime_label(59).as_str(), "00:00");
        assert_eq!(uptime_label(60).as_str(), "00:01");
        assert_eq!(uptime_label(4 * 3600 + 18 * 60 + 30).as_str(), "04:18");
        // Past 99h the field stops growing instead of overflowing the header.
        assert_eq!(uptime_label(500 * 3600).as_str(), "99:00");
    }

    #[test]
    fn sink_badges_match_the_default_output() {
        assert_eq!(sink_label("alsa_output.pci-0000_00_1f.3.analog-stereo"), "SPK");
        assert_eq!(sink_label("bluez_output.90_0F_0C.1"), "BT");
        assert_eq!(sink_label("BlueZ_Output.90_0F_0C.1"), "BT");
        assert_eq!(sink_label("ALSA.Bluetooth_Headset"), "BT");
        assert_eq!(sink_label("BLUE_sink"), "BT");
        assert_eq!(sink_label("alsa_output.pci-0000_01_00.1.hdmi-stereo"), "HDMI");
        assert_eq!(sink_label("alsa_output.pci-0000_01_00.1.HDMI-Stereo"), "HDMI");
        assert_eq!(sink_label("alsa_output.usb-Generic_USB_Audio-00"), "USB");
        assert_eq!(sink_label("alsa_output.UsB-DAC-00"), "USB");
        assert_eq!(sink_label(""), "SPK");
    }
}
