use crate::{
    canvas::Canvas,
    config::BarPos,
    font::Fonts,
    modules::{self, Ui},
    msg::{Rect, State},
    zones::Zones,
};

pub const PAD_MAIN: i32 = 12;
pub const GAP_MOD: i32 = 8;

pub const DIRTY_CLOCK: u16 = 1 << 0;
pub const DIRTY_BAT: u16 = 1 << 1;
pub const DIRTY_CPU: u16 = 1 << 2;
pub const DIRTY_VOL: u16 = 1 << 3;
pub const DIRTY_WS: u16 = 1 << 4;
pub const DIRTY_TITLE: u16 = 1 << 5;
#[allow(dead_code)]
pub const DIRTY_TRAY: u16 = 1 << 6;
pub const DIRTY_RAM: u16 = 1 << 7;
pub const DIRTY_TEMP: u16 = 1 << 8;
pub const DIRTY_BACKLIGHT: u16 = 1 << 9;
pub const DIRTY_ALL: u16 = 0xFFFF;

pub fn module_dirty_bit(id: &str) -> u16 {
    match id {
        "clock" => DIRTY_CLOCK,
        "bat" | "power" => DIRTY_BAT,
        "cpu" => DIRTY_CPU,
        "ram" => DIRTY_RAM,
        "temp" => DIRTY_TEMP,
        "backlight" => DIRTY_BACKLIGHT,
        "vol" => DIRTY_VOL,
        "ws" => DIRTY_WS,
        "title" => DIRTY_TITLE,
        "tray" => DIRTY_TRAY,
        _ => 0,
    }
}

fn measure_group(
    ids: &[String],
    st: &State,
    out_name: &str,
    fonts: &Fonts,
    scale: i32,
    vertical: bool,
) -> i32 {
    let mut total = 0i32;
    let mut count = 0i32;
    for id in ids {
        let size = modules::measure_module(id, st, out_name, fonts, scale, vertical);
        if size > 0 {
            if count > 0 {
                total += GAP_MOD;
            }
            total += size;
            count += 1;
        }
    }
    total
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupOffsets {
    pub start: i32,
    pub center: i32,
    pub end: i32,
}

pub fn compute_group_offsets(
    main_len: i32,
    start_w: i32,
    center_w: i32,
    end_w: i32,
) -> GroupOffsets {
    let start = PAD_MAIN;
    let end = (main_len - PAD_MAIN - end_w).max(start);

    let min_center = if start_w > 0 { start + start_w + GAP_MOD } else { start };
    let max_center = if end_w > 0 {
        (end - GAP_MOD - center_w).max(min_center)
    } else {
        (main_len - PAD_MAIN - center_w).max(min_center)
    };
    let center = ((main_len - center_w) / 2).clamp(min_center, max_center);

    GroupOffsets { start, center, end }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_bar(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    mod_rects: &mut Vec<Rect>,
    st: &State,
    out_name: &str,
    w: i32,
    h: i32,
    vertical: bool,
) {
    zones.clear_all();
    mod_rects.clear();

    let scale = cv.scale;
    let start_w = measure_group(&st.set.bar_left, st, out_name, fonts, scale, vertical);
    let center_w = measure_group(&st.set.bar_center, st, out_name, fonts, scale, vertical);
    let end_w = measure_group(&st.set.bar_right, st, out_name, fonts, scale, vertical);

    let main_len = if vertical { h } else { w };
    let offsets = compute_group_offsets(main_len, start_w, center_w, end_w);

    let mut slot = 0usize;
    let groups = [
        (&st.set.bar_left, offsets.start),
        (&st.set.bar_center, offsets.center),
        (&st.set.bar_right, offsets.end),
    ];

    for (ids, mut pos) in groups {
        for id in ids {
            let size = modules::measure_module(id, st, out_name, fonts, scale, vertical);
            if size <= 0 {
                continue;
            }
            let r = if vertical {
                Rect { x: 0, y: pos, w, h: size }
            } else {
                Rect { x: pos, y: 0, w: size, h }
            };
            mod_rects.push(r);
            zones.begin_slot(slot);
            let mut ui = Ui { cv, fonts, zones, slot, scale };
            modules::draw_module(id, &mut ui, st, out_name, r, vertical);
            pos += size + GAP_MOD;
            slot += 1;
        }
    }

    if !st.set.bar_float {
        let border = st.set.theme.border;
        match st.set.bar_pos {
            BarPos::Top => cv.rect(0, (h - 1).max(0), w, 1, border),
            BarPos::Bottom => cv.rect(0, 0, w, 1, border),
            BarPos::Left => cv.rect((w - 1).max(0), 0, 1, h, border),
            BarPos::Right => cv.rect(0, 0, 1, h, border),
        }
    }

    if let Some(p) = st.popup.as_ref().filter(|p| p.out_name == out_name) {
        let accent = st.set.theme.accent;
        match st.set.bar_pos {
            BarPos::Top => cv.rect(p.anchor_rect.x, (h - 1).max(0), p.anchor_rect.w, 1, accent),
            BarPos::Bottom => cv.rect(p.anchor_rect.x, 0, p.anchor_rect.w, 1, accent),
            BarPos::Left => cv.rect((w - 1).max(0), p.anchor_rect.y, 1, p.anchor_rect.h, accent),
            BarPos::Right => cv.rect(0, p.anchor_rect.y, 1, p.anchor_rect.h, accent),
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn try_partial_redraw(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    prev_rects: &[Rect],
    damaged_out: &mut Vec<Rect>,
    st: &State,
    out_name: &str,
    w: i32,
    h: i32,
    vertical: bool,
    dirty_mask: u16,
) -> bool {
    damaged_out.clear();
    let scale = cv.scale;
    let start_w = measure_group(&st.set.bar_left, st, out_name, fonts, scale, vertical);
    let center_w = measure_group(&st.set.bar_center, st, out_name, fonts, scale, vertical);
    let end_w = measure_group(&st.set.bar_right, st, out_name, fonts, scale, vertical);

    let main_len = if vertical { h } else { w };
    let offsets = compute_group_offsets(main_len, start_w, center_w, end_w);
    let groups = [
        (&st.set.bar_left, offsets.start),
        (&st.set.bar_center, offsets.center),
        (&st.set.bar_right, offsets.end),
    ];

    // Pass 1: verify layout invariance (every active module Rect must match prev_rects).
    let mut slot = 0usize;
    for (ids, mut pos) in groups {
        for id in ids {
            let size = modules::measure_module(id, st, out_name, fonts, scale, vertical);
            if size <= 0 {
                continue;
            }
            let r = if vertical {
                Rect { x: 0, y: pos, w, h: size }
            } else {
                Rect { x: pos, y: 0, w: size, h }
            };
            if prev_rects.get(slot) != Some(&r) {
                return false;
            }
            pos += size + GAP_MOD;
            slot += 1;
        }
    }
    if slot != prev_rects.len() {
        return false;
    }

    // Pass 2: repaint only dirty module slots in-place.
    let mut slot = 0usize;
    for (ids, mut pos) in groups {
        for id in ids {
            let size = modules::measure_module(id, st, out_name, fonts, scale, vertical);
            if size <= 0 {
                continue;
            }
            let r = prev_rects[slot];
            if (dirty_mask & module_dirty_bit(id)) != 0 {
                let cr = if st.set.bar_float {
                    r
                } else {
                    match st.set.bar_pos {
                        BarPos::Top => Rect { x: r.x, y: r.y, w: r.w, h: (r.h - 1).max(0) },
                        BarPos::Bottom => Rect { x: r.x, y: r.y + 1, w: r.w, h: (r.h - 1).max(0) },
                        BarPos::Left => Rect { x: r.x, y: r.y, w: (r.w - 1).max(0), h: r.h },
                        BarPos::Right => Rect { x: r.x + 1, y: r.y, w: (r.w - 1).max(0), h: r.h },
                    }
                };
                cv.clear_rect(cr.x, cr.y, cr.w, cr.h, st.set.theme.bg);
                zones.begin_slot(slot);
                let mut ui = Ui { cv, fonts, zones, slot, scale };
                modules::draw_module(id, &mut ui, st, out_name, r, vertical);
                damaged_out.push(cr);
            }
            pos += size + GAP_MOD;
            let _ = pos;
            slot += 1;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::{
        config::Settings,
        msg::{Bat, Clock, Cpu, SysHistory, Vol},
    };

    #[test]
    fn center_clamping_prevents_overlap() {
        let off = compute_group_offsets(180, 60, 50, 60);
        // start occupies [12, 72), end starts at 108
        assert_eq!(off.start, 12);
        assert!(off.center >= 12 + 60 + GAP_MOD);
        assert!(off.end >= 108);

        let voff = compute_group_offsets(200, 40, 60, 50);
        assert_eq!(voff.start, 12);
        assert!(voff.center >= 12 + 40 + GAP_MOD);
    }

    #[test]
    fn two_pass_horizontal_and_vertical_draw() {
        let mut fonts = Fonts::new();
        let set = Settings {
            bar_left: vec!["cpu".to_string()],
            bar_center: vec!["clock".to_string()],
            bar_right: vec!["bat".to_string()],
            ..Settings::default()
        };

        let st = State {
            set,
            clock: Clock { year: 2026, month: 12, day: 16, weekday: 3, h: 22, m: 50, s: 10 },
            bat: Some(Bat { pct: 88, charging: false }),
            cpu: Some(Cpu { pct: 23 }),
            ram: None,
            temp: None,
            backlight: None,
            sys_hist: SysHistory::default(),
            vol: Vol::default(),
            vol_known: false,
            ws: Vec::new(),
            titles: HashMap::new(),
            popup: None,
            osd: None,
            #[cfg(feature = "tray")]
            tray_open: false,
            #[cfg(feature = "tray")]
            tray: Vec::new(),
        };

        // Horizontal 1280x32
        let mut hbuf = vec![0u8; 1280 * 32 * 4];
        let mut hcv = Canvas::new(&mut hbuf, 1280, 32, 1, true).unwrap();
        hcv.fill(st.set.theme.bg);
        let mut zones = Zones::new();
        let mut rects = Vec::new();
        draw_bar(&mut hcv, &mut fonts, &mut zones, &mut rects, &st, "DP-1", 1280, 32, false);
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].x, PAD_MAIN);
        assert!(rects[1].x > rects[0].x + rects[0].w);
        assert!(rects[2].x > rects[1].x + rects[1].w);
        assert!(zones.hit((f64::from(rects[1].x + 2), 16.0)).is_some());

        // Vertical 40x800
        let mut vbuf = vec![0u8; 40 * 800 * 4];
        let mut vcv = Canvas::new(&mut vbuf, 40, 800, 1, true).unwrap();
        vcv.fill(st.set.theme.bg);
        draw_bar(&mut vcv, &mut fonts, &mut zones, &mut rects, &st, "DP-1", 40, 800, true);
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].y, PAD_MAIN);
        assert!(rects[1].y > rects[0].y + rects[0].h);
        assert!(rects[2].y > rects[1].y + rects[1].h);
    }

    #[test]
    fn partial_redraw_repaints_only_dirty_slot_and_detects_reflow() {
        let mut fonts = Fonts::new();
        let set = Settings {
            bar_left: vec!["cpu".to_string()],
            bar_center: vec!["clock".to_string()],
            bar_right: vec!["bat".to_string()],
            ..Settings::default()
        };
        let mut st = State {
            set,
            clock: Clock { year: 2026, month: 12, day: 16, weekday: 3, h: 12, m: 34, s: 0 },
            bat: Some(Bat { pct: 80, charging: false }),
            cpu: Some(Cpu { pct: 12 }),
            ram: None,
            temp: None,
            backlight: None,
            sys_hist: SysHistory::default(),
            vol: Vol::default(),
            vol_known: false,
            ws: Vec::new(),
            titles: HashMap::new(),
            popup: None,
            osd: None,
            #[cfg(feature = "tray")]
            tray_open: false,
            #[cfg(feature = "tray")]
            tray: Vec::new(),
        };

        let mut buf = vec![0u8; 800 * 32 * 4];
        let mut zones = Zones::new();
        let mut rects = Vec::new();
        let mut damaged = Vec::new();
        {
            let mut cv = Canvas::new(&mut buf, 800, 32, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            draw_bar(&mut cv, &mut fonts, &mut zones, &mut rects, &st, "DP-1", 800, 32, false);
        }

        // Paint a sentinel pixel outside clock rect to verify partial redraw doesn't touch it
        {
            let mut cv = Canvas::new(&mut buf, 800, 32, 1, true).unwrap();
            cv.rect(200, 10, 4, 4, 0xFFFF_00FF);
            st.clock.m = 35;
            let ok = try_partial_redraw(
                &mut cv,
                &mut fonts,
                &mut zones,
                &rects,
                &mut damaged,
                &st,
                "DP-1",
                800,
                32,
                false,
                DIRTY_CLOCK,
            );
            assert!(ok);
            assert_eq!(
                damaged,
                vec![Rect { x: rects[1].x, y: 0, w: rects[1].w, h: rects[1].h - 1 }]
            );
            assert_eq!(cv.pixel_at_phys(200, 10), [0xFF, 0x00, 0xFF, 0xFF]);
        }

        // Changing cpu width (12% -> 100%) triggers reflow -> partial returns false
        st.cpu = Some(Cpu { pct: 100 });
        let mut cv = Canvas::new(&mut buf, 800, 32, 1, true).unwrap();
        let ok = try_partial_redraw(
            &mut cv,
            &mut fonts,
            &mut zones,
            &rects,
            &mut damaged,
            &st,
            "DP-1",
            800,
            32,
            false,
            DIRTY_CPU,
        );
        assert!(!ok);
    }
}
