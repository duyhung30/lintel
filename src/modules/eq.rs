//! `eq` — the EQ 3-bar system meter: one fixed 46x22 box with three vertical bars (CPU, RAM,
//! TEMP), each 8px wide on a 5px gap with 6px padding, five 2px rungs on a 3px rise.
//!
//! The width never changes with load, so the bar layout cannot jitter. All six levels are derived
//! from `theme.accent` (and `theme.err` when the CPU temperature is hot) by [`mix`], which keeps
//! the box inside the palette instead of hardcoding hexes.

use crate::{
    config::{mix, BarPos, Theme},
    font::Fonts,
    modules::{popup_action_for, popup_open_for, Module, Ui},
    msg::{Rect, State},
};

pub struct EqMod;

/// Box width on a horizontal bar.
pub const EQ_W: i32 = 46;
/// Box height on a horizontal bar.
pub const EQ_H: i32 = 22;

/// Column width (= band height when rotated for a vertical bar).
const COL_W: i32 = 8;
/// Column pitch: 8px column + 5px gap.
const COL_STEP: i32 = 13;
/// Left/top padding inside the 1px frame.
const PAD: i32 = 6;
/// Rungs per column.
const RUNGS: i32 = 5;
/// Rung thickness.
const RUNG: i32 = 2;
/// Vertical rise between two rungs (2px rung + 1px gap).
const RISE: i32 = 3;
/// Bottom-most rung offset inside the box, per the spec's `ry = 16 - r * 3`.
const BASE: i32 = 16;
/// Above this temperature the frame and the temperature column turn red.
const HOT_C: u8 = 75;

/// Percentage -> lit rungs: `0%` -> 0, `1..=29%` -> 1 ... `90..=100%` -> 5.
#[inline]
pub fn pct_to_rungs(pct: u8) -> u8 {
    if pct == 0 {
        0
    } else {
        (((pct.min(100) as u32) + 10) / 20).clamp(1, 5) as u8
    }
}

/// Temperature band `30..=95°C` squashed onto `0..=100%`, so `pct_to_rungs` can drive the third
/// bar. The curve is `sqrt`, not linear: a linear band left 31..48°C all on one rung, which read
/// as an empty gauge on an idle machine.
#[inline]
pub fn temp_to_norm_pct(temp_c: u8) -> u8 {
    let clamped = temp_c.clamp(30, 95) - 30;
    let ratio = (u32::from(clamped) * 100) / 65; // 0..=100 across the band
    isqrt(ratio * 100).min(100) as u8
}

/// Integer square root (Newton), so the curve needs no floats.
#[inline]
fn isqrt(n: u32) -> u32 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

/// The three bars as `(lit rungs, body colour, cap colour)`, plus the frame colour.
pub fn eq_palette(t: &Theme, cpu: u8, ram: u8, temp_c: u8) -> ([(u8, u32, u32); 3], u32) {
    let bg = t.panel;
    let hot = temp_c >= HOT_C;
    // Frames and rungs stay neutral unless the CPU runs hot.
    let border = if hot { mix(t.err, bg, 55) } else { t.border };
    let cpu_tier = (pct_to_rungs(cpu), mix(t.accent, bg, 85), t.accent);
    let ram_tier = (pct_to_rungs(ram), mix(t.accent, bg, 58), mix(t.accent, bg, 72));
    let temp_tier = if hot {
        (pct_to_rungs(temp_to_norm_pct(temp_c)), mix(t.err, bg, 72), t.err)
    } else {
        (pct_to_rungs(temp_to_norm_pct(temp_c)), mix(t.accent, bg, 36), mix(t.accent, bg, 48))
    };
    ([cpu_tier, ram_tier, temp_tier], border)
}

/// Rung-level state: `(cpu_rungs, ram_rungs, temp_rungs, hot)`.
///
/// `App` marks the bar dirty only when this tuple changes, so CPU jitter inside one rung
/// (`12% -> 14%`) does not repaint the surface.
pub fn rung_signature(st: &State) -> (u8, u8, u8, bool) {
    let cpu = st.cpu.map_or(0, |c| c.pct);
    let ram = st.ram.map_or(0, |r| r.pct);
    let temp_c = st.temp.map_or(0, |t| t.celsius);
    (
        pct_to_rungs(cpu),
        pct_to_rungs(ram),
        pct_to_rungs(temp_to_norm_pct(temp_c)),
        st.temp.is_some_and(|t| t.celsius >= HOT_C),
    )
}

impl Module for EqMod {
    const ID: &'static str = "eq";

    fn measure(_st: &State, _out_name: &str, _f: &Fonts, _scale: i32, _vertical: bool) -> i32 {
        // 46 wide on a horizontal bar, 46 tall on a vertical one.
        EQ_W
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        if let Some(act) = popup_action_for(st, Self::ID) {
            ui.zones.push(ui.slot, r, act);
        }
        let t = &st.set.theme;
        let cpu = st.cpu.map_or(0, |c| c.pct);
        let ram = st.ram.map_or(0, |r| r.pct);
        let temp_c = st.temp.map_or(0, |t| t.celsius);
        let (cols, mut border) = eq_palette(t, cpu, ram, temp_c);
        // Same cue as the weather pill: the frame lights up while the `sys` popup is open.
        if popup_open_for(st, Self::ID) {
            border = t.accent;
        }
        let unlit = mix(t.border, t.panel, 55);

        let (bw, bh) = if vertical { (EQ_H, EQ_W) } else { (EQ_W, EQ_H) };
        let bx = r.x + (r.w - bw) / 2;
        let by = r.y + (r.h - bh) / 2;
        ui.cv.rect(bx, by, bw, bh, t.panel);
        ui.cv.outline(bx, by, bw, bh, 1, border);

        for (ci, &(lit, body, cap)) in cols.iter().enumerate() {
            let band = PAD + ci as i32 * COL_STEP;
            for rung in 0..RUNGS {
                let col = if rung < i32::from(lit) {
                    if rung + 1 == i32::from(lit) {
                        cap
                    } else {
                        body
                    }
                } else {
                    unlit
                };
                let off = BASE - rung * RISE;
                if vertical {
                    // Rotated 90deg: bands run down the box. On a left bar the lit rungs grow
                    // left-to-right; a right bar keeps the mirrored (right-to-left) fill.
                    let x = if st.set.bar_pos == BarPos::Left {
                        bx + bw - off - RUNG
                    } else {
                        bx + off
                    };
                    ui.cv.rect(x, by + band, RUNG, COL_W, col);
                } else {
                    ui.cv.rect(bx + band, by + off, COL_W, RUNG, col);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        canvas::Canvas,
        config::Settings,
        msg::{Cpu, PopupKind, Ram, Temp},
        zones::Zones,
    };

    fn state() -> State {
        State {
            set: Settings { bar_pos: BarPos::Left, ..Settings::default() },
            cpu: Some(Cpu { pct: 50 }),
            ram: Some(Ram { pct: 50, used_mb: 8000, total_mb: 16000 }),
            temp: Some(Temp { celsius: 50 }),
            idle_inhibit: true,
            ..State::default()
        }
    }

    fn rgba(c: u32) -> [u8; 4] {
        [
            (c & 0xFF) as u8,
            ((c >> 8) & 0xFF) as u8,
            ((c >> 16) & 0xFF) as u8,
            ((c >> 24) & 0xFF) as u8,
        ]
    }

    fn lum(c: u32) -> u32 {
        ((c >> 16) & 0xFF) + ((c >> 8) & 0xFF) + (c & 0xFF)
    }

    #[test]
    fn pct_maps_onto_five_rungs() {
        assert_eq!(pct_to_rungs(0), 0);
        assert_eq!(pct_to_rungs(1), 1);
        assert_eq!(pct_to_rungs(29), 1);
        assert_eq!(pct_to_rungs(30), 2);
        assert_eq!(pct_to_rungs(49), 2);
        assert_eq!(pct_to_rungs(50), 3);
        assert_eq!(pct_to_rungs(69), 3);
        assert_eq!(pct_to_rungs(70), 4);
        assert_eq!(pct_to_rungs(89), 4);
        assert_eq!(pct_to_rungs(90), 5);
        assert_eq!(pct_to_rungs(100), 5);
        assert_eq!(pct_to_rungs(200), 5, "values above 100% clamp");
    }

    #[test]
    fn temperature_curve_fills_the_gauge_earlier() {
        assert_eq!(isqrt(0), 0);
        assert_eq!(isqrt(1), 1);
        assert_eq!(isqrt(1500), 38);
        assert_eq!(isqrt(10_000), 100);

        assert_eq!(temp_to_norm_pct(0), 0);
        assert_eq!(temp_to_norm_pct(30), 0);
        assert_eq!(temp_to_norm_pct(95), 100);
        assert_eq!(temp_to_norm_pct(120), 100);

        // Rungs per degree, after the sqrt curve.
        let rungs = |t: u8| pct_to_rungs(temp_to_norm_pct(t));
        assert_eq!(rungs(35), 1);
        assert_eq!(rungs(40), 2, "40degC must not look like an empty gauge");
        assert_eq!(rungs(48), 3);
        assert_eq!(rungs(55), 3);
        assert_eq!(rungs(65), 4);
        assert_eq!(rungs(75), 4);
        assert_eq!(rungs(85), 5);
        assert_eq!(rungs(95), 5);
    }

    #[test]
    fn box_is_fixed_46_wide_and_columns_sit_on_the_spec_grid() {
        let mut fonts = Fonts::new();
        let st = state();
        assert_eq!(EqMod::measure(&st, "eDP-1", &fonts, 1, false), 46);
        assert_eq!(EqMod::measure(&st, "eDP-1", &fonts, 1, true), 46);

        let mut buf = vec![0u8; (80 * 34 * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 80, 34, 1, true).unwrap();
        let mut zones = Zones::new();
        let r = Rect { x: 10, y: 0, w: 46, h: 34 };
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            EqMod::draw(&mut ui, &st, "eDP-1", r, false);
        }
        let t = &st.set.theme;
        let (cols, border) = eq_palette(t, 50, 50, 50);
        let unlit = mix(t.border, t.panel, 55);

        // Box: 46x22 centred in the 34px-tall slot -> y = 6.
        assert_eq!(cv.pixel_at_phys(10, 6), rgba(border));
        assert_eq!(cv.pixel_at_phys(55, 6), rgba(border));
        assert_eq!(cv.pixel_at_phys(30, 7), rgba(t.panel));
        // Click zone covers the full bar height.
        assert!(zones.hit((30.0, 17.0)).is_some());

        // Columns at x = 10 + 6 + ci * 13, five rungs from y = 6 + 16 upwards.
        for (ci, &(lit, body, cap)) in cols.iter().enumerate() {
            let cx = 10 + 6 + ci as i32 * 13;
            for rung in 0..5i32 {
                let y = 6 + 16 - rung * 3;
                let want = if rung < i32::from(lit) {
                    if rung + 1 == i32::from(lit) {
                        cap
                    } else {
                        body
                    }
                } else {
                    unlit
                };
                assert_eq!(
                    cv.pixel_at_phys(cx, y),
                    rgba(want),
                    "col {ci} rung {rung} at ({cx},{y})"
                );
                assert_eq!(cv.pixel_at_phys(cx + 7, y + 1), rgba(want));
            }
            // 1px air between two rungs (rungs sit at y = 22, 19, 16, 13, 10).
            assert_eq!(cv.pixel_at_phys(cx, 6 + 15), rgba(t.panel));
        }
        // 5px inner padding on both sides plus the 1px frame.
        for x in [11, 12, 14, 52, 53, 54] {
            assert_eq!(cv.pixel_at_phys(x, 8), rgba(t.panel), "padding column {x}");
        }
    }

    #[test]
    fn vertical_box_keeps_the_mirrored_fill_on_a_right_bar() {
        let mut fonts = Fonts::new();
        let mut st = state();
        st.set.bar_pos = BarPos::Right;
        let mut buf = vec![0u8; (34 * 60 * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 34, 60, 1, true).unwrap();
        let mut zones = Zones::new();
        let r = Rect { x: 0, y: 5, w: 34, h: 46 };
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            EqMod::draw(&mut ui, &st, "eDP-1", r, true);
        }
        let t = &st.set.theme;
        let (cols, _) = eq_palette(t, 50, 50, 50);
        let unlit = mix(t.border, t.panel, 55);
        let (lit, body, cap) = cols[0];
        // Right bar: rung r sits at x = 6 + 16 - r * 3, so 0% is at the right edge.
        for rung in 0..5i32 {
            let x = 6 + 16 - rung * 3;
            let want = if rung < i32::from(lit) {
                if rung + 1 == i32::from(lit) {
                    cap
                } else {
                    body
                }
            } else {
                unlit
            };
            assert_eq!(cv.pixel_at_phys(x, 11), rgba(want), "rung {rung}");
        }
        // The leftmost rung stays unlit for anything under 90%.
        assert_eq!(cv.pixel_at_phys(6 + 4, 11), rgba(unlit));
    }

    #[test]
    fn three_columns_fade_left_to_right_with_caps_on_top() {
        let t = &Settings::default().theme;
        let (cols, _) = eq_palette(t, 100, 100, 70);
        let (cpu, ram, temp) = (cols[0], cols[1], cols[2]);
        assert_eq!((cpu.0, ram.0, temp.0), (5, 5, 4), "70degC sits on the fourth rung");
        assert!(lum(cpu.2) > lum(cpu.1), "cpu cap brighter than body");
        assert!(lum(cpu.1) > lum(ram.1), "cpu body brighter than ram body");
        assert!(lum(ram.2) > lum(ram.1), "ram cap brighter than body");
        assert!(lum(ram.1) > lum(temp.2), "ram body brighter than temp cap");
        assert!(lum(temp.2) > lum(temp.1), "temp cap brighter than body");
        // 100% / 95degC lights every column.
        let (full, _) = eq_palette(t, 100, 100, 95);
        assert_eq!(full.iter().map(|c| c.0).collect::<Vec<_>>(), vec![5, 5, 5]);
    }

    #[test]
    fn hot_cpu_turns_the_frame_and_temperature_bar_red() {
        let t = &Settings::default().theme;
        let (_, cool_border) = eq_palette(t, 10, 10, 74);
        let (cols, hot_border) = eq_palette(t, 10, 10, 75);
        assert_eq!(cool_border, t.border);
        assert_ne!(hot_border, t.border);
        // The hot frame leans red: red channel well above green.
        assert!(((hot_border >> 16) & 0xFF) > ((hot_border >> 8) & 0xFF) + 8);
        // Temperature bar switches to the error palette.
        let cool_cap = eq_palette(t, 10, 10, 74).0[2].2;
        assert_ne!(cols[2].2, cool_cap, "temperature cap switches to the hot tint");
        assert_eq!(cols[2].2, t.err);
        assert_eq!(cols[0].2, t.accent, "cpu cap is untouched by the temperature");
    }

    #[test]
    fn signature_only_moves_between_rungs() {
        let mut st = state();
        st.cpu = Some(Cpu { pct: 12 });
        let base = rung_signature(&st);
        st.cpu = Some(Cpu { pct: 14 });
        assert_eq!(rung_signature(&st), base, "12% -> 14% stays inside one rung");
        st.cpu = Some(Cpu { pct: 30 });
        assert_ne!(rung_signature(&st), base, "30% crosses into the second rung");
        let hot = rung_signature(&{
            let mut s = state();
            s.temp = Some(Temp { celsius: 90 });
            s
        });
        assert!(hot.3, "90degC is hot");
    }

    #[test]
    fn frame_lights_up_only_while_the_sys_popup_is_open() {
        let mut fonts = Fonts::new();
        let mut zones = Zones::new();
        let draw = |st: &State, fonts: &mut Fonts, zones: &mut Zones| {
            let mut buf = vec![0u8; (80 * 34 * 4) as usize];
            let mut cv = Canvas::new(&mut buf, 80, 34, 1, true).unwrap();
            let r = Rect { x: 10, y: 0, w: 46, h: 34 };
            {
                let mut ui = Ui { cv: &mut cv, fonts, zones, slot: 0, scale: 1 };
                EqMod::draw(&mut ui, st, "eDP-1", r, false);
            }
            cv.pixel_at_phys(10, 6)
        };

        let mut st = state();
        assert_eq!(draw(&st, &mut fonts, &mut zones), rgba(st.set.theme.border));
        st.popup = Some(crate::modules::test_popup(PopupKind::Sys));
        assert_eq!(draw(&st, &mut fonts, &mut zones), rgba(st.set.theme.accent));
        // A different popup must not light the box up.
        st.popup = Some(crate::modules::test_popup(PopupKind::Cal));
        assert_eq!(draw(&st, &mut fonts, &mut zones), rgba(st.set.theme.border));
    }

    #[test]
    fn vertical_box_is_rotated_on_a_left_bar() {
        let mut fonts = Fonts::new();
        let st = state();
        let mut buf = vec![0u8; (34 * 60 * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 34, 60, 1, true).unwrap();
        let mut zones = Zones::new();
        let r = Rect { x: 0, y: 5, w: 34, h: 46 };
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            EqMod::draw(&mut ui, &st, "eDP-1", r, true);
        }
        let t = &st.set.theme;
        let (cols, border) = eq_palette(t, 50, 50, 50);
        let unlit = mix(t.border, t.panel, 55);
        // 22x46 box centred in the 34px slot -> x = 6, y = 5.
        assert_eq!(cv.pixel_at_phys(6, 5), rgba(border));
        assert_eq!(cv.pixel_at_phys(27, 50), rgba(border));
        let (lit, body, cap) = cols[0];
        // Band 0 starts at y = 5 + 6; rung r sits at x = 6 + 4 + r * 3, so the lit
        // rungs grow left-to-right on a left bar.
        for rung in 0..5i32 {
            let x = 6 + 4 + rung * 3;
            let want = if rung < i32::from(lit) {
                if rung + 1 == i32::from(lit) {
                    cap
                } else {
                    body
                }
            } else {
                unlit
            };
            assert_eq!(cv.pixel_at_phys(x, 11), rgba(want), "rung {rung}");
            assert_eq!(cv.pixel_at_phys(x + 1, 18), rgba(want), "rung {rung} bottom");
        }
        // 1px air between two rungs along the long axis (rung 0 covers x = 10..11).
        assert_eq!(cv.pixel_at_phys(6 + 6, 11), rgba(t.panel));
    }

    #[test]
    fn vertical_eq_opens_sys_even_when_popup_map_omits_eq() {
        use crate::msg::Act;

        let mut st = state();
        st.set.popup = [
            ("clock", "cal"),
            ("cpu", "sys"),
            ("ram", "sys"),
            ("temp", "sys"),
            ("vol", "sound"),
            ("bat", "cc"),
            ("power", "cc"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();

        let mut fonts = Fonts::new();
        let mut zones = Zones::new();
        let mut buf = vec![0u8; (34 * 60 * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 34, 60, 1, true).unwrap();
        let r = Rect { x: 0, y: 5, w: 34, h: 46 };
        {
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            EqMod::draw(&mut ui, &st, "eDP-1", r, true);
        }
        assert_eq!(zones.hit((17.0, 28.0)), Some(&Act::PopupToggle(PopupKind::Sys)));

        // Lighting follows the fallback too when the `sys` popup is open.
        st.popup = Some(crate::modules::test_popup(PopupKind::Sys));
        assert!(popup_open_for(&st, EqMod::ID));
        let mut buf2 = vec![0u8; (34 * 60 * 4) as usize];
        let mut cv2 = Canvas::new(&mut buf2, 34, 60, 1, true).unwrap();
        {
            let mut ui =
                Ui { cv: &mut cv2, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            EqMod::draw(&mut ui, &st, "eDP-1", r, true);
        }
        assert_eq!(cv2.pixel_at_phys(6, 5), rgba(st.set.theme.accent));

        // Explicit empty mapping disables the click zone.
        st.set.popup.insert("eq".to_string(), String::new());
        zones.clear_all();
        zones.begin_slot(0);
        let mut buf3 = vec![0u8; (34 * 60 * 4) as usize];
        let mut cv3 = Canvas::new(&mut buf3, 34, 60, 1, true).unwrap();
        {
            let mut ui =
                Ui { cv: &mut cv3, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            EqMod::draw(&mut ui, &st, "eDP-1", r, true);
        }
        assert_eq!(zones.hit((17.0, 28.0)), None);
    }
}
