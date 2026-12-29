//! `bat` / `power` — the inline-fill battery: one fixed `48x22` cell (a `46x22` body plus the
//! `2x8` terminal nub) whose `44x20` inner track fills from the left in whole pixels. The
//! percentage is drawn in reverse video: every glyph pixel left of the fill edge takes the dark
//! "on fill" colour and every pixel right of it the light "on empty" colour, so the boundary cuts
//! straight through the digits instead of needing a mask.
//!
//! The width never changes, so the bar layout cannot jitter, and the module collapses to `0`
//! when the machine reports no battery.

use std::fmt::Write as _;

use crate::{
    config::{mix, Theme},
    font::{self, Fonts, SplitAxis},
    modules::{popup_action_for, popup_open_for, Module, StackStr, Ui},
    msg::{Bat, Rect, State},
};

pub struct BatMod;
pub struct PowerMod;

/// Body of the battery, frame included.
pub const BAT_BODY_W: i32 = 46;
/// Body plus the terminal nub.
pub const BAT_TOTAL_W: i32 = 48;
/// Cell height on a horizontal bar (and cell width on a vertical one).
pub const BAT_H: i32 = 22;
/// Inner track width: the body minus the 1px frame on both sides.
pub const INNER_W: i32 = 44;
/// Terminal nub drawn past the body.
const NUB_W: i32 = 2;
const NUB_H: i32 = 8;
/// `<=` this percentage while discharging counts as low.
pub const LOW_PCT: u8 = 15;
/// Charging signal green (`#7FA563`). The battery owns this colour instead of borrowing a theme
/// role, because `theme.ok` also tints the sys popup's memory bar and the two should be able to
/// disagree. Everything else in the cell still comes from the theme.
pub const CHARGE_GREEN: u32 = 0xFF7F_A563;
/// Label scale: the built-in 3x5 font at `2x` is 10px tall, centred with `6px` of padding.
const TEXT_SCALE: i32 = 2;
const TEXT_PAD_Y: i32 = 6;

/// Colours for one battery state, all derived from the theme so a palette swap carries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BatPalette {
    /// Track background, behind the empty part of the cell.
    pub empty: u32,
    /// 1px frame and (below 100%) the terminal nub.
    pub border: u32,
    /// Filled part of the track.
    pub fill: u32,
    /// Glyph pixels over the filled part.
    pub on_fill: u32,
    /// Glyph pixels over the empty part.
    pub on_empty: u32,
}

#[inline]
fn is_light(argb: u32) -> bool {
    let r = (argb >> 16) & 0xFF;
    let g = (argb >> 8) & 0xFF;
    let b = argb & 0xFF;
    r * 299 + g * 587 + b * 114 >= 128_000
}

/// State priority: charging > low (discharging and `pct <= LOW_PCT`) > normal.
pub fn bat_palette(t: &Theme, bat: Bat) -> BatPalette {
    if bat.charging {
        if is_light(t.bg) {
            BatPalette {
                empty: t.panel,
                border: mix(CHARGE_GREEN, t.text, 55),
                fill: CHARGE_GREEN,
                on_fill: t.text,
                on_empty: mix(CHARGE_GREEN, t.text, 65),
            }
        } else {
            BatPalette {
                empty: t.panel,
                border: mix(CHARGE_GREEN, t.panel, 55),
                fill: CHARGE_GREEN,
                on_fill: t.bg,
                on_empty: CHARGE_GREEN,
            }
        }
    } else if bat.pct <= LOW_PCT {
        BatPalette {
            empty: t.panel,
            border: mix(t.err, t.panel, 55),
            fill: mix(t.err, t.text, 20),
            on_fill: t.bg,
            on_empty: mix(t.err, t.text, 35),
        }
    } else {
        BatPalette {
            empty: t.panel,
            border: t.border,
            fill: t.accent,
            on_fill: t.bg,
            on_empty: t.accent,
        }
    }
}

/// Filled width in pixels for `pct`, rounded to the nearest whole pixel of the `44px` track.
#[inline]
pub fn fill_width(pct: u8) -> i32 {
    let pct = i32::from(pct.min(100));
    (pct * INNER_W + 50) / 100
}

/// Label shown inside the body: always `"{pct}%"`, the widest form being `"100%"` at 30px inside
/// the 46px body. Charging is signalled by the palette alone, so the text never jumps between
/// `84%` and `+84` when the charger is plugged in.
fn bat_label(pct: u8) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    let _ = write!(s, "{}%", pct.min(100));
    s
}

fn measure_bat(st: &State, vertical: bool) -> i32 {
    if st.bat.is_none() {
        return 0;
    }
    // 48 wide on a horizontal bar, 48 tall on a vertical one.
    let _ = vertical;
    BAT_TOTAL_W
}

fn draw_bat(ui: &mut Ui<'_, '_>, st: &State, r: Rect, vertical: bool, id: &str) {
    let Some(bat) = st.bat else {
        return;
    };
    if let Some(act) = popup_action_for(st, id) {
        ui.zones.push(ui.slot, r, act);
    }

    let t = &st.set.theme;
    let mut pal = bat_palette(t, bat);
    // Same cue as the EQ box: the frame lights up while a mapped popup is open.
    if popup_open_for(st, id) {
        pal.border = t.accent;
    }
    let pct = bat.pct.min(100);
    let filled = fill_width(pct);

    let (bw, bh) = if vertical { (BAT_H, BAT_TOTAL_W) } else { (BAT_TOTAL_W, BAT_H) };
    let bx = r.x + (r.w - bw) / 2;
    let by = r.y + (r.h - bh) / 2;

    // On a vertical bar the terminal leads: nub on top, body underneath it, so the cell reads like
    // an upright battery instead of one standing on its terminal.
    let body_y = if vertical { by + NUB_W } else { by };
    // Body: dark track plus the 1px frame.
    let (body_w, body_h) = if vertical { (BAT_H, BAT_BODY_W) } else { (BAT_BODY_W, BAT_H) };
    ui.cv.rect(bx, body_y, body_w, body_h, pal.empty);
    ui.cv.outline(bx, body_y, body_w, body_h, 1, pal.border);

    // Inner track: 44px of charge, growing right on a horizontal bar and upwards on a vertical.
    if filled > 0 {
        if vertical {
            ui.cv.rect(bx + 1, body_y + 1 + (INNER_W - filled), BAT_H - 2, filled, pal.fill);
        } else {
            ui.cv.rect(bx + 1, by + 1, filled, BAT_H - 2, pal.fill);
        }
    }
    let split = if vertical { body_y + 1 + (INNER_W - filled) } else { bx + 1 + filled };

    // Terminal nub: lights up with the fill once the cell is full.
    let nub_col = if pct == 100 { pal.fill } else { pal.border };
    if vertical {
        ui.cv.rect(bx + (BAT_H - NUB_H) / 2, by, NUB_H, NUB_W, nub_col);
    } else {
        ui.cv.rect(bx + BAT_BODY_W, by + (BAT_H - NUB_H) / 2, NUB_W, NUB_H, nub_col);
    }

    // Label. The rotated cell is only 22px wide, so it shows the digits alone (a `100` label is
    // exactly 22px at `2x` and still fits).
    let vertical_label = vertical;
    let label = if vertical_label {
        let mut s = StackStr::<8>::new();
        let _ = write!(s, "{pct}");
        s
    } else {
        bat_label(pct)
    };
    let tw = font::measure(label.as_str(), TEXT_SCALE);
    let tx = if vertical_label { bx + (BAT_H - tw) / 2 } else { bx + (BAT_BODY_W - tw) / 2 };
    let ty = if vertical_label {
        body_y + (BAT_BODY_W - font::height(TEXT_SCALE)) / 2
    } else {
        by + TEXT_PAD_Y
    };

    if st.set.pixel_font {
        // On a vertical bar the track fills from the bottom, so the "over the fill" colour is the
        // one *below* the split: swap the two halves for `SplitAxis::Y`.
        let (above, below) =
            if vertical_label { (pal.on_empty, pal.on_fill) } else { (pal.on_fill, pal.on_empty) };
        font::draw_split(
            ui.cv,
            label.as_str(),
            tx,
            ty,
            TEXT_SCALE,
            split,
            if vertical_label { SplitAxis::Y } else { SplitAxis::X },
            above,
            below,
        );
    } else {
        // The TTF backend has no per-pixel split: keep the label legible in one colour.
        ui.fonts.draw_text(
            ui.cv,
            label.as_str(),
            tx,
            ty,
            st.set.font_px,
            st.set.pixel_font,
            pal.on_empty,
        );
    }
}

impl Module for BatMod {
    const ID: &'static str = "bat";

    fn measure(st: &State, _out_name: &str, _f: &Fonts, _scale: i32, vertical: bool) -> i32 {
        measure_bat(st, vertical)
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        draw_bat(ui, st, r, vertical, Self::ID);
    }
}

impl Module for PowerMod {
    const ID: &'static str = "power";

    fn measure(st: &State, _out_name: &str, _f: &Fonts, _scale: i32, vertical: bool) -> i32 {
        measure_bat(st, vertical)
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        draw_bat(ui, st, r, vertical, Self::ID);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        canvas::{
            test_util::{argb_to_rgb as rgb, px_rgb as px},
            Canvas,
        },
        modules::Ui,
        zones::Zones,
    };

    fn state(bat: Bat) -> State {
        State { bat: Some(bat), idle_inhibit: true, ..State::default() }
    }

    /// Render the cell on a canvas that is exactly the cell size, so canvas pixels map 1:1 to
    /// cell pixels (`x = 0`, `y = 0`).
    fn render(st: &State, vertical: bool) -> (Vec<u8>, i32, i32) {
        let (w, h) = if vertical { (BAT_H, BAT_TOTAL_W) } else { (BAT_TOTAL_W, BAT_H) };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut fonts = Fonts::new();
        let mut zones = Zones::new();
        let mut cv = Canvas::new(&mut buf, w, h, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let r = Rect { x: 0, y: 0, w, h };
        let mut ui = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        draw_bat(&mut ui, st, r, vertical, BatMod::ID);
        (buf, w, h)
    }

    /// Count pixels of `want` colour inside a rectangle.
    fn count(buf: &[u8], w: i32, x0: i32, x1: i32, y0: i32, y1: i32, want: [u8; 3]) -> usize {
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                if px(buf, w, x, y) == want {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn measures_a_fixed_48px_cell_and_collapses_without_a_battery() {
        let st = state(Bat { pct: 50, charging: false });
        assert_eq!(BAT_TOTAL_W, BAT_BODY_W + NUB_W);
        assert_eq!(INNER_W, BAT_BODY_W - 2);
        assert_eq!(measure_bat(&st, false), BAT_TOTAL_W);
        assert_eq!(measure_bat(&st, true), BAT_TOTAL_W);

        let mut empty = state(Bat { pct: 50, charging: false });
        empty.bat = None;
        assert_eq!(measure_bat(&empty, false), 0);
        assert_eq!(measure_bat(&empty, true), 0);
    }

    #[test]
    fn fill_width_rounds_to_whole_pixels() {
        assert_eq!(fill_width(0), 0);
        assert_eq!(fill_width(1), 0); // 0.94px -> 0
        assert_eq!(fill_width(2), 1);
        assert_eq!(fill_width(50), 22);
        assert_eq!(fill_width(99), 44); // 43.56 -> 44
        assert_eq!(fill_width(100), 44);
        assert_eq!(fill_width(150), 44, "percentages above 100 clamp");
    }

    #[test]
    fn empty_cell_draws_a_frame_only_and_keeps_the_label_light() {
        let st = state(Bat { pct: 0, charging: false });
        let pal = bat_palette(&st.set.theme, st.bat.unwrap());
        let (buf, w, h) = render(&st, false);
        assert_eq!((w, h), (BAT_TOTAL_W, BAT_H));

        // Frame and (below 100%) the nub take the border colour.
        assert_eq!(px(&buf, w, 0, 0), rgb(pal.border));
        assert_eq!(px(&buf, w, BAT_BODY_W - 1, BAT_H - 1), rgb(pal.border));
        assert_eq!(px(&buf, w, BAT_BODY_W, BAT_H / 2), rgb(pal.border));
        assert_eq!(px(&buf, w, BAT_BODY_W + 1, BAT_H / 2), rgb(pal.border));
        // No fill anywhere in the inner track.
        assert_eq!(count(&buf, w, 1, BAT_BODY_W - 1, 1, BAT_H - 1, rgb(pal.fill)), 0);
        assert_eq!(px(&buf, w, 1, 1), rgb(pal.empty));
        // The label is entirely on the empty side: light ink only.
        assert!(count(&buf, w, 0, BAT_BODY_W, TEXT_PAD_Y, TEXT_PAD_Y + 10, rgb(pal.on_empty)) > 0);
        assert_eq!(count(&buf, w, 0, BAT_BODY_W, TEXT_PAD_Y, TEXT_PAD_Y + 10, rgb(pal.on_fill)), 0);
    }

    #[test]
    fn half_full_cell_splits_the_label_at_the_fill_edge() {
        let st = state(Bat { pct: 50, charging: false });
        let pal = bat_palette(&st.set.theme, st.bat.unwrap());
        let (buf, w, _) = render(&st, false);

        // fill_w = 22 for 50%: the last filled column and the first empty one.
        let split = 1 + fill_width(50);
        assert_eq!(split, 23);
        assert_eq!(px(&buf, w, split - 1, 1), rgb(pal.fill));
        assert_eq!(px(&buf, w, split, 1), rgb(pal.empty));
        // Count the fill above the label band, where no glyph ink covers it.
        assert_eq!(count(&buf, w, 1, BAT_BODY_W - 1, 1, TEXT_PAD_Y, rgb(pal.fill)), 5 * 22);

        // `50%` is 22px wide, centred at tx = (46 - 22) / 2 = 12, and each glyph pixel is a 2x2
        // block: `5` covers 12..17, `0` 20..25, `%` 28..33. The top row of `0` is a full bar, so
        // its middle pixel (x = 22..23) sits on the fill and its right pixel (24..25) past it.
        assert_eq!(px(&buf, w, 22, TEXT_PAD_Y), rgb(pal.on_fill), "dark ink over the fill");
        assert_eq!(px(&buf, w, 24, TEXT_PAD_Y), rgb(pal.on_empty), "light ink past the split");
    }

    #[test]
    fn full_cell_fills_the_track_and_lights_the_nub() {
        let st = state(Bat { pct: 100, charging: false });
        let pal = bat_palette(&st.set.theme, st.bat.unwrap());
        let (buf, w, _) = render(&st, false);

        // The whole inner track is filled, edge to edge.
        assert_eq!(px(&buf, w, 1, 1), rgb(pal.fill));
        assert_eq!(px(&buf, w, INNER_W, BAT_H - 2), rgb(pal.fill));
        assert_eq!(count(&buf, w, 1, BAT_BODY_W - 1, 1, TEXT_PAD_Y, rgb(pal.fill)), 5 * 44);
        // The nub turns into the fill colour at 100%.
        assert_eq!(px(&buf, w, BAT_BODY_W, BAT_H / 2), rgb(pal.fill));
        assert_eq!(px(&buf, w, BAT_BODY_W + 1, BAT_H / 2), rgb(pal.fill));
        // `100%` is 30px wide at `2x`, centred at tx = 8 and fully inside the filled track, so the
        // `1` (columns 8..13, top-row stem at 10..11) is dark ink all the way.
        assert_eq!(px(&buf, w, 10, TEXT_PAD_Y), rgb(pal.on_fill), "the label is dark at 100%");
        assert!(count(&buf, w, 0, BAT_BODY_W, TEXT_PAD_Y, TEXT_PAD_Y + 10, rgb(pal.on_fill)) > 0);
    }

    #[test]
    fn low_and_charging_states_use_their_own_palette() {
        let low = state(Bat { pct: 15, charging: false });
        let low_pal = bat_palette(&low.set.theme, low.bat.unwrap());
        assert_eq!(low_pal.border, mix(low.set.theme.err, low.set.theme.panel, 55));
        let (low_buf, w, _) = render(&low, false);
        assert_eq!(px(&low_buf, w, 0, 0), rgb(low_pal.border));
        assert_eq!(px(&low_buf, w, 1, 1), rgb(low_pal.fill));
        // Still discharging: the nub stays dark.
        assert_eq!(px(&low_buf, w, BAT_BODY_W, BAT_H / 2), rgb(low_pal.border));

        // The same 15% while charging switches to the green signal palette; the label is
        // unchanged, so the cell only recolours when the charger goes in.
        let chg = state(Bat { pct: 15, charging: true });
        let chg_pal = bat_palette(&chg.set.theme, chg.bat.unwrap());
        assert_eq!(chg_pal.fill, CHARGE_GREEN);
        assert_eq!(chg_pal.on_empty, CHARGE_GREEN);
        assert_eq!(chg_pal.border, mix(CHARGE_GREEN, chg.set.theme.panel, 55));
        let (chg_buf, w, _) = render(&chg, false);
        assert_eq!(px(&chg_buf, w, 1, 1), [0x7F, 0xA5, 0x63], "charger fill is #7FA563");
        assert_eq!(px(&chg_buf, w, 0, 0), rgb(chg_pal.border), "frame is a dimmed green");
        // Normal discharging borrows `theme.accent` so swaps like `vesper` carry cleanly.
        let vesper = Theme::vesper();
        let norm_pal = bat_palette(&vesper, Bat { pct: 50, charging: false });
        assert_eq!(norm_pal.fill, vesper.accent);
        assert_eq!(norm_pal.on_empty, vesper.accent);

        // On light themes, charging keeps dark digits and a darker frame instead of washed-out
        // pale-on-green contrast.
        let light = Theme::seoulbones_light();
        let light_chg = bat_palette(&light, Bat { pct: 100, charging: true });
        assert_eq!(light_chg.fill, CHARGE_GREEN);
        assert_eq!(light_chg.on_fill, light.text);
        assert!(!is_light(light_chg.on_fill));
        let lum = |c: u32| ((c >> 16) & 0xFF) * 299 + ((c >> 8) & 0xFF) * 587 + (c & 0xFF) * 114;
        assert!(lum(light_chg.border) < lum(CHARGE_GREEN));

        // The label never changes shape: charging is a colour cue only.
        assert_eq!(bat_label(0).as_str(), "0%");
        assert_eq!(bat_label(15).as_str(), "15%");
        assert_eq!(bat_label(99).as_str(), "99%");
        assert_eq!(bat_label(100).as_str(), "100%");
        assert_eq!(bat_label(150).as_str(), "100%", "labels clamp like the fill");
    }

    #[test]
    fn vertical_cell_grows_upwards_with_the_nub_on_top() {
        let st = state(Bat { pct: 50, charging: false });
        let pal = bat_palette(&st.set.theme, st.bat.unwrap());
        let (buf, w, h) = render(&st, true);
        assert_eq!((w, h), (BAT_H, BAT_TOTAL_W));

        // Nub 8x2 leads the cell, body sits below it, frame on all sides.
        let body_y = NUB_W;
        assert_eq!(px(&buf, w, BAT_H / 2, 0), rgb(pal.border), "nub on the first row");
        assert_eq!(px(&buf, w, 0, body_y), rgb(pal.border));
        assert_eq!(px(&buf, w, BAT_H - 1, BAT_TOTAL_W - 1), rgb(pal.border));
        // Fill grows from the bottom: the last inner row is filled, the first one empty.
        assert_eq!(px(&buf, w, 1, BAT_TOTAL_W - 2), rgb(pal.fill));
        assert_eq!(px(&buf, w, 1, body_y + 1), rgb(pal.empty));
        // `50` is 14px wide, centred at tx = (22 - 14) / 2 = 4, and ty = 2 + (46 - 10) / 2 = 20:
        // `5` covers 4..9, `0` 12..17. The split sits at the first filled row (y = 25), so the `0`
        // stem is light above it (y = 24) and dark inside the fill (y = 26).
        let split_y = body_y + 1 + (INNER_W - fill_width(50));
        assert_eq!(split_y, 25);
        assert_eq!(px(&buf, w, 12, split_y - 1), rgb(pal.on_empty), "light ink above the fill");
        assert_eq!(px(&buf, w, 12, split_y + 1), rgb(pal.on_fill), "dark ink inside the fill");
    }
}
